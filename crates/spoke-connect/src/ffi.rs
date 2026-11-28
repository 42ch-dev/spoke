//! uniffi-exported sync-core facade, behind the non-default `ffi` feature.
//!
//! This module is the FFI contract for foreign-language bindings (Swift
//! first — see the crate README "Binding facade" section). It re-exposes the
//! pure session core ([`crate::core`]) with a uniffi-compatible surface:
//! every exported function and object maps 1:1 onto a core rule, and the
//! core itself stays untouched, dependency-pure, and uniffi-free.
//!
//! Boundary conventions:
//! - Keys cross as raw `Vec<u8>` — uniffi has no fixed-size array type — and
//!   are validated to exactly 32 bytes inside the wrapper.
//! - Peer ids cross as `String`; the host manifest and the hello envelope
//!   cross as JSON strings, deserialized with `serde_json` inside Rust, so
//!   no generated schema types appear on the FFI surface.
//! - Errors map to thin FFI-facing enums that mirror
//!   [`crate::core::CoreError`] / [`crate::core::CoreInvokeError`]
//!   variant-for-variant; the core enums are unchanged.
//!
//! ## Envelope-auth deferral (no new FFI APIs)
//!
//! The v2 envelope-authentication helpers ([`crate::core::envelope_auth`]:
//! `authenticate_*` / `verify_*` for `ConnectSession`, `ConnectInvokeRequest`,
//! `ConnectInvokeResponse`) are deliberately **not** exposed through this
//! facade. The frozen envelope-auth contract §9 locks "no new FFI APIs":
//! bindings keep calling the encapsulated RemoteAdapter / connect-client
//! surfaces, which attach and verify authenticators internally — verify
//! helpers are never host-callable (encapsulation hard rule), so widening the
//! FFI surface would add binding-parity surface for no consumer benefit. The
//! parity gate for the new auth surface is the TS↔Rust session core
//! (`crates/spoke-connect/src/core/envelope_auth.rs` ↔
//! `packages/spoke-connect-ts/src/core/envelope-auth.ts`): canonical bytes,
//! algorithm ids, and verify outcomes. Binding golden-parity smokes covering
//! hello stay green and are not extended to envelope auth.

use std::any::Any;
use std::sync::{Arc, Mutex};
#[cfg(feature = "ffi")]
use std::sync::OnceLock;

#[cfg(feature = "ffi")]
static FFI_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

/// Process-wide tokio runtime for the FFI surface (AR-1: multi-thread).
#[cfg(feature = "ffi")]
pub(crate) fn ffi_runtime() -> &'static tokio::runtime::Runtime {
    FFI_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("cdylib tokio runtime initializes once")
    })
}


/// Extract a human-readable message from a `catch_unwind` payload.
fn panic_payload_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message.to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

// ── Foreign-callback `Transport` over the async seam (AR-2 / AR-3) ───────
//
// The `RemoteAdapter`'s `Transport` seam is async (`send`/`recv`/`close`,
// `Send + Sync`). Over FFI the binding implements a *synchronous* callback
// `Transport` — a binding's `recv` blocks until an envelope arrives or the
// connection closes (the message-transport model). [`ForeignCallbackTransport`]
// bridges the two: each foreign callback is run through the shared runtime's
// `spawn_blocking` pool so a blocking `recv` never monopolizes an async
// worker (AR-2), and close ordering is fixed end-to-end (AR-3) — a foreign
// `close` makes a pending/next `recv` fail fast with [`TransportError::Closed`].
#[cfg(feature = "remote-adapter")]
mod foreign_transport {
    use async_trait::async_trait;
    use std::future::Future;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::Arc;

    use crate::remote::transport;
    use crate::remote::transport::Transport as RemoteAsyncTransport;

    use super::{ffi_runtime, panic_payload_message};

    fn ffi_block_on_transport<F, T>(future: F) -> Result<T, TransportError>
    where
        F: Future<Output = Result<T, transport::TransportError>>,
    {
        match catch_unwind(AssertUnwindSafe(|| ffi_runtime().block_on(future))) {
            Ok(result) => result.map_err(Into::into),
            Err(payload) => Err(TransportError::Io(format!(
                "internal panic: {}",
                panic_payload_message(payload)
            ))),
        }
    }

    /// FFI-facing mirror of [`transport::TransportError`] — the
    /// callback `Transport`'s own error vocabulary. 1:1 with the remote
    /// error; the bridge maps both directions.
    #[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
    pub enum TransportError {
        /// The transport is closed. A pending `recv` must fail fast on
        /// connection loss so the adapter can fail its in-flight invokes.
        #[error("transport is closed")]
        Closed,
        /// Transport-level I/O failure.
        #[error("transport I/O error: {0}")]
        Io(String),
    }

    impl From<transport::TransportError> for TransportError {
        fn from(error: transport::TransportError) -> Self {
            match error {
                transport::TransportError::Closed => TransportError::Closed,
                transport::TransportError::Io(message) => TransportError::Io(message),
            }
        }
    }

    impl From<TransportError> for transport::TransportError {
        fn from(error: TransportError) -> Self {
            match error {
                TransportError::Closed => transport::TransportError::Closed,
                TransportError::Io(message) => transport::TransportError::Io(message),
            }
        }
    }

    /// Message-oriented transport implemented by the foreign binding.
    ///
    /// Mirrors the async [`transport::Transport`] seam 1:1 over the
    /// FFI boundary (frozen contract §2.1): `send` accepts exactly one
    /// envelope's bytes, `recv` returns the next inbound envelope and fails
    /// fast on close, `close` is idempotent resource release.
    #[uniffi::export(callback_interface)]
    pub trait Transport: Send + Sync {
        /// Send one envelope. Resolves when the transport has accepted the
        /// bytes.
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError>;
        /// Receive the next inbound envelope. Errors when the transport
        /// closes.
        fn recv(&self) -> Result<Vec<u8>, TransportError>;
        /// Release resources. Idempotent.
        fn close(&self) -> Result<(), TransportError>;
    }

    /// Async bridge from a synchronous foreign-callback [`Transport`] to the
    /// async [`transport::Transport`] seam (AR-2).
    ///
    /// Each callback call is executed via `runtime.spawn_blocking(...)` on
    /// the shared FFI runtime, so a blocking foreign `recv` runs on the
    /// runtime's blocking thread pool — never on an async worker. The
    /// `RemoteAdapter`'s receive loop stays a normal async task; only the
    /// foreign-callback invocation is offloaded.
    #[derive(Clone)]
    pub struct ForeignCallbackTransport {
        inner: Arc<dyn Transport>,
    }

    impl ForeignCallbackTransport {
        /// Wrap a foreign-callback [`Transport`] into an async-capable
        /// transport.
        #[must_use]
        pub fn new(inner: Arc<dyn Transport>) -> Self {
            Self { inner }
        }
    }

    #[async_trait]
    impl transport::Transport for ForeignCallbackTransport {
        async fn send(&self, envelope: &[u8]) -> Result<(), transport::TransportError> {
            let inner = Arc::clone(&self.inner);
            let envelope = envelope.to_vec();
            ffi_runtime()
                .spawn_blocking(move || inner.send(envelope))
                .await
                .map_err(|join| {
                    transport::TransportError::Io(format!("send task failed: {join}"))
                })?
                .map_err(Into::into)
        }

        async fn recv(&self) -> Result<Vec<u8>, transport::TransportError> {
            let inner = Arc::clone(&self.inner);
            ffi_runtime()
                .spawn_blocking(move || inner.recv())
                .await
                .map_err(|join| {
                    transport::TransportError::Io(format!("recv task failed: {join}"))
                })?
                .map_err(Into::into)
        }

        async fn close(&self) -> Result<(), transport::TransportError> {
            let inner = Arc::clone(&self.inner);
            ffi_runtime()
                .spawn_blocking(move || inner.close())
                .await
                .map_err(|join| {
                    transport::TransportError::Io(format!("close task failed: {join}"))
                })?
                .map_err(Into::into)
        }
    }

    /// One end of an in-memory loopback connection, exposed over FFI (AR-7)
    /// so a binding can exercise the callback `Transport` surface without a
    /// real network carrier. `send` delivers to the peer's `recv`; `close`
    /// closes the whole connection (both directions). Each method
    /// `block_on`s the shared runtime — the same synchronous block-on-async
    /// surface a binding uses (AR-1 / AR-6).
    #[derive(uniffi::Object)]
    pub struct LoopbackTransport {
        inner: transport::LoopbackTransport,
    }

    #[uniffi::export]
    impl LoopbackTransport {
        /// Send one envelope; delivered to the peer end's `recv`.
        pub fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_block_on_transport(self.inner.send(&envelope))
        }

        /// Receive the next inbound envelope. Errors when the connection
        /// closes.
        pub fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_block_on_transport(self.inner.recv())
        }

        /// Close the whole connection (both directions). Idempotent.
        pub fn close(&self) -> Result<(), TransportError> {
            ffi_block_on_transport(self.inner.close())
        }
    }

    impl LoopbackTransport {
        fn from_remote(inner: transport::LoopbackTransport) -> Arc<Self> {
            Arc::new(Self { inner })
        }

        /// Clone the async loopback end wrapped by this FFI object.
        pub(crate) fn clone_async_inner(&self) -> transport::LoopbackTransport {
            self.inner.clone()
        }
    }

    /// Back-to-back loopback transport pair — `client` and `server` ends of
    /// the same in-memory connection (mirror of
    /// [`transport::loopback_transport_pair`]).
    #[derive(uniffi::Object)]
    pub struct LoopbackTransportPair {
        client: Arc<LoopbackTransport>,
        server: Arc<LoopbackTransport>,
    }

    #[uniffi::export]
    impl LoopbackTransportPair {
        /// The client end of the connection.
        pub fn client(&self) -> Arc<LoopbackTransport> {
            Arc::clone(&self.client)
        }

        /// The server end of the connection.
        pub fn server(&self) -> Arc<LoopbackTransport> {
            Arc::clone(&self.server)
        }
    }

    /// Create a back-to-back loopback transport pair (client + server ends).
    #[uniffi::export]
    pub fn loopback_transport_pair() -> LoopbackTransportPair {
        let pair = transport::loopback_transport_pair();
        LoopbackTransportPair {
            client: LoopbackTransport::from_remote(pair.client),
            server: LoopbackTransport::from_remote(pair.server),
        }
    }
}

#[cfg(feature = "remote-adapter")]
pub use foreign_transport::{
    loopback_transport_pair, ForeignCallbackTransport, LoopbackTransport, LoopbackTransportPair,
    Transport, TransportError,
};

// ── Foreign-callback `ToolHandler` over the async seam (D16) ─────────────
//
// The library serving faces register `remote::ToolHandler` — an async
// `Fn(Value) -> BoxFuture<'static, SpokeResult<Value>>`. Over FFI the
// binding implements a *synchronous* callback `ToolHandler`
// (`handle(arguments_json) -> Result<String, FfiError>`).
// [`into_remote_handler`] bridges the two: each callback call runs through
// the shared runtime's `spawn_blocking` pool (the `ForeignCallbackTransport`
// precedent — a blocking foreign call never monopolizes an async worker),
// and the outcome classes map per D16: `Ok(json)` parses into the success
// `Value` (malformed → containment); `Err(Rejected{..})` passes through as
// an application `SpokeReject` (kind / wire_code re-hung onto `details` —
// the inverse of `map_spoke_reject`); `Err(Dial{..})` (non-contract) and
// `JoinError` (foreign-crash signal) map to the `INTERNAL_ERROR` reject with
// `details: None`, mirroring the library `catch_unwind` containment — the
// serve loop's own `catch_unwind` at the future-poll boundary stays the
// last line of defense.
#[cfg(feature = "remote-adapter")]
mod foreign_tool_handler {
    use std::sync::Arc;

    use serde_json::Value;
    use spoke_operations::{SpokeReject, SpokeRejectCode, SpokeResult};

    use crate::remote::ToolHandler as RemoteToolHandler;

    use super::{ffi_runtime, remote_adapter_ffi::FfiError};

    /// Foreign-callback tool handler (D16): the native binding implements
    /// this synchronous face; [`into_remote_handler`] bridges it into the
    /// async [`crate::remote::ToolHandler`] the library serving path runs.
    ///
    /// `Ok(json)` → the tool's result `Value` (parsed inside the bridge;
    /// malformed JSON is contained). `Err(FfiError::Rejected{..})` → an
    /// application `SpokeReject` passes through verbatim. Any other outcome
    /// (`Dial`, foreign exception, panic) is contained to `INTERNAL_ERROR`
    /// with `details: None` — handlers should only throw `Rejected`.
    #[uniffi::export(callback_interface)]
    pub trait ToolHandler: Send + Sync {
        fn handle(&self, arguments_json: String) -> Result<String, FfiError>;
    }

    /// Containment reject (D16): `INTERNAL_ERROR` with `details: None`,
    /// mirroring the library `catch_unwind` at the future-poll boundary.
    /// Generic over the result payload so the tool and ports bridges share
    /// the row.
    pub(super) fn containment_reject<T>(message: String) -> SpokeResult<T> {
        SpokeResult::Reject(SpokeReject {
            code: SpokeRejectCode::InternalError,
            message,
            details: None,
        })
    }

    /// Re-hang `kind` / `wire_code` onto a `details` map — the inverse of
    /// `map_spoke_reject`'s extraction (D16 passthrough row). `None` when
    /// neither field is present.
    pub(super) fn rehang_details(
        kind: Option<String>,
        wire_code: Option<String>,
    ) -> Option<serde_json::Map<String, Value>> {
        let mut details = serde_json::Map::new();
        if let Some(kind) = kind {
            details.insert("kind".into(), Value::String(kind));
        }
        if let Some(wire_code) = wire_code {
            details.insert("wire_code".into(), Value::String(wire_code));
        }
        (!details.is_empty()).then_some(details)
    }

    /// Bridge a foreign-callback [`ToolHandler`] into the library
    /// [`crate::remote::ToolHandler`] type (D16 threading model).
    ///
    /// The callback is long-held via `Arc::from(box)` and each call runs as
    /// `ffi_runtime().spawn_blocking(move || handler.handle(json))` — a
    /// blocking foreign call never monopolizes an async worker (the
    /// `ForeignCallbackTransport` precedent). A `JoinError` from the
    /// blocking task is the foreign-crash signal and maps to containment.
    pub fn into_remote_handler(handler: Box<dyn ToolHandler>) -> RemoteToolHandler {
        let handler: Arc<dyn ToolHandler> = Arc::from(handler);
        Arc::new(move |arguments: Value| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                let arguments_json =
                    serde_json::to_string(&arguments).expect("tool arguments serialize");
                // The handler's returned JSON parses inside the same
                // blocking task — foreign-produced output never lands on
                // an async worker (the same D16 threading principle as
                // the callback call itself).
                let handled = ffi_runtime()
                    .spawn_blocking(move || {
                        handler
                            .handle(arguments_json)
                            .map(|json| serde_json::from_str::<Value>(&json))
                    })
                    .await;
                match handled {
                    Ok(Ok(Ok(value))) => SpokeResult::Ok(value),
                    Ok(Ok(Err(error))) => containment_reject(format!(
                        "foreign tool handler returned malformed JSON: {error}"
                    )),
                    Ok(Err(FfiError::Rejected {
                        code,
                        message,
                        kind,
                        wire_code,
                    })) => SpokeResult::Reject(SpokeReject {
                        // The foreign binding throws locked wire codes; an
                        // unknown code is foreign misuse and falls back to
                        // the containment code (the message is preserved).
                        code: SpokeRejectCode::try_from_str(&code)
                            .unwrap_or(SpokeRejectCode::InternalError),
                        message,
                        details: rehang_details(kind, wire_code),
                    }),
                    Ok(Err(FfiError::Dial { kind, message })) => containment_reject(format!(
                        "foreign tool handler threw Dial({kind}): {message}"
                    )),
                    Err(join) => containment_reject(format!(
                        "foreign tool handler task failed: {join}"
                    )),
                }
            })
        })
    }
}

#[cfg(feature = "remote-adapter")]
pub use foreign_tool_handler::ToolHandler;

// ── Foreign-callback `PortsHandler` over the async ports seam (D16) ──────
//
// The library responder serves `port.*` plus the core `extract` op through
// the async `remote::RemoteServePorts` seam. Over FFI the binding implements
// a *synchronous* callback `PortsHandler` — the exact D4 serve catalogue
// (the nine baseline serve ops + the three optional families;
// `getHostCapabilityManifest` is a session-cache face, not a D4 serve op,
// and stays out) plus the core-op `extract` service (F1/F3) with
// `Result<String, FfiError>` boundaries.
// [`into_remote_serve_ports`] bridges the two with the `ToolHandler`
// threading + outcome model: every call runs through the shared runtime's
// `spawn_blocking` pool (a blocking foreign call never monopolizes an async
// worker), `Ok(json)` parses into the typed success value inside the same
// blocking task (malformed → containment), `Err(Rejected{..})` passes
// through as an application `SpokeReject` with `kind` / `wire_code`
// re-hung onto `details`, and `Err(Dial{..})` / `JoinError` (foreign-crash
// signal) map to the `INTERNAL_ERROR` containment row with `details: None`
// — the serve loop survives. Capability gating stays in the library
// responder (gate → probe → serve/deny), and a callback rejecting an op it
// does not serve is ordinary deny, not containment.
//
// Re-entrancy caveat (the `ToolHandler` rule, D16 §8.5): a binding must
// NOT call back into the FFI surface from inside a ports callback — the
// callback runs on the blocking pool while the calling thread blocks on
// the invoke. Ports callbacks behave like tool handlers: demand-driven,
// one blocking-pool thread per in-flight callback.
#[cfg(feature = "remote-adapter")]
mod foreign_ports_handler {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::Arc;

    use async_trait::async_trait;
    use serde::de::DeserializeOwned;
    use spoke_operations::{
        BaselinePorts, ComputablePort, FindingPort, ForkTimelineQueryPort, HostManifestPort,
        KnowledgeEntryPort, KnowledgeQueryPort, RelationPort, RuleQueryPort, ScopedKnowledgePort,
        ScopeQueryPort, SpokeReject, SpokeRejectCode, SpokeResult,
    };
    use spoke_schemas::{
        ComputeRequest, ComputeResponse, ExtractRequest, ExtractResponse, Finding,
        HostCapabilityManifest, KnowledgeEntry, ProjectRequest, ProjectResponse, Relation, Rule,
        Scope, TimelineEvent,
    };

    use crate::remote::{
        KnowledgeAdmission, RemoteExtractService, RemoteKnowledgeFace, RemoteServePorts,
        RemoteServePortsComposite,
    };

    use super::ffi_runtime;
    use super::foreign_tool_handler::{containment_reject, rehang_details};
    use super::panic_payload_message;
    use super::remote_adapter_ffi::FfiError;

    /// Foreign-callback responder ports face (D16): the native binding
    /// implements this synchronous D4 catalogue; [`into_remote_serve_ports`]
    /// bridges it into the async [`crate::remote::RemoteServePorts`] type
    /// the library responder serves through.
    ///
    /// `Ok(json)` → the port method's success value `T` as JSON (parsed
    /// inside the bridge; malformed JSON is contained). `Err(FfiError::Rejected{..})`
    /// → an application `SpokeReject` passes through verbatim — rejecting
    /// an op the binding does not serve is ordinary deny, not containment.
    /// Any other outcome (`Dial`, foreign exception, panic) is contained to
    /// `INTERNAL_ERROR` with `details: None`. `getHostCapabilityManifest`
    /// is NOT in the catalogue — it is a session-cache face, not a D4 serve
    /// op; the bridge answers an internal error if it is ever reached.
    ///
    /// Re-entrancy caveat: never call back into the FFI surface from inside
    /// a ports callback (the `ToolHandler` rule, D16 §8.5).
    #[uniffi::export(callback_interface)]
    pub trait PortsHandler: Send + Sync {
        fn get_knowledge_entry(&self, entry_id: String) -> Result<String, FfiError>;
        fn put_knowledge_entry(
            &self,
            entry_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError>;
        fn get_relation(&self, relation_id: String) -> Result<String, FfiError>;
        fn put_relation(
            &self,
            relation_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError>;
        fn list_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError>;
        fn list_timeline_events(&self, scope_json: String) -> Result<String, FfiError>;

        /// Whether this handler serves the scoped knowledge face. `false`
        /// means the face is absent: the responder answers the missing-face
        /// deny branch and never calls the four knowledge callbacks below.
        /// The C carrier derives it from a NULL `knowledge_scope` pointer.
        fn serves_knowledge(&self) -> bool;

        /// The `Scope` JSON the authenticated peer may read and write. The
        /// scope never comes from the wire, and a refusal (an error return)
        /// is the responder's `NOT_AUTHORIZED` row with no existence detail.
        fn knowledge_scope(&self, peer_id: String) -> Result<String, FfiError>;

        /// Scoped `get`/`put`/`list`: the admitted scope crosses as JSON in
        /// front of the same payload the unscoped callback carries.
        fn get_scoped_knowledge_entry(
            &self,
            scope_json: String,
            entry_id: String,
        ) -> Result<String, FfiError>;
        fn put_scoped_knowledge_entry(
            &self,
            scope_json: String,
            entry_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError>;
        fn list_scoped_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError>;
        fn put_findings(&self, findings_json: String) -> Result<String, FfiError>;
        fn list_rules(&self, rule_refs: Vec<String>) -> Result<String, FfiError>;
        fn list_peer_host_capability_manifests(&self) -> Result<String, FfiError>;
        fn project(&self, project_request_json: String) -> Result<String, FfiError>;
        fn compute(&self, compute_request_json: String) -> Result<String, FfiError>;
        fn list_fork_timeline_events(&self, scope_json: String) -> Result<String, FfiError>;

        /// Core `extract` op (F1/F3) — a service face, not a D4 port method:
        /// the callback runs the whole host-local extraction (loader,
        /// extractor, provisional-candidate assembly) and answers the wire
        /// [`ExtractResponse`] JSON. The loaded input value is host-local and
        /// never a parameter here.
        ///
        /// `Ok(json)` → the success branch (parsed inside the bridge; its
        /// `error` branch is normalized by the library responder's F1 path,
        /// never relayed as a nested success). `Err(FfiError::Rejected{..})`
        /// → an application reject passes through verbatim (a callback that
        /// declines to serve extraction locks
        /// `CAPABILITY_PORT_MISSING`, not a fabricated `op_unsupported`);
        /// malformed output / `Dial` / panic → `INTERNAL_ERROR` containment.
        fn extract(&self, extract_request_json: String) -> Result<String, FfiError>;
    }

    /// Map one callback outcome to the library `SpokeResult` (D16 strict
    /// outcome map — the `into_remote_handler` rows mirrored for the ports
    /// face; the typed `T` replaces the tool bridge's opaque `Value`).
    fn map_handled<T: DeserializeOwned>(
        what: &str,
        handled: Result<Result<Result<T, serde_json::Error>, FfiError>, tokio::task::JoinError>,
    ) -> SpokeResult<T> {
        match handled {
            Ok(Ok(Ok(value))) => SpokeResult::Ok(value),
            Ok(Ok(Err(error))) => containment_reject(format!(
                "foreign ports handler returned malformed JSON for {what}: {error}"
            )),
            Ok(Err(FfiError::Rejected {
                code,
                message,
                kind,
                wire_code,
            })) => SpokeResult::Reject(SpokeReject {
                // The foreign binding throws locked wire codes; an
                // unknown code is foreign misuse and falls back to the
                // containment code (the message is preserved).
                code: SpokeRejectCode::try_from_str(&code)
                    .unwrap_or(SpokeRejectCode::InternalError),
                message,
                details: rehang_details(kind, wire_code),
            }),
            Ok(Err(FfiError::Dial { kind, message })) => containment_reject(format!(
                "foreign ports handler threw Dial({kind}) for {what}: {message}"
            )),
            Err(join) => containment_reject(format!(
                "foreign ports handler task failed for {what}: {join}"
            )),
        }
    }

    /// Run one foreign callback call through the shared runtime's
    /// `spawn_blocking` pool. The handler's returned JSON parses into `T`
    /// inside the same blocking task — foreign-produced output never lands
    /// on an async worker (the D16 threading principle).
    async fn call_ports<T, F>(handler: Arc<dyn PortsHandler>, what: &str, f: F) -> SpokeResult<T>
    where
        T: DeserializeOwned + Send + 'static,
        F: FnOnce(Arc<dyn PortsHandler>) -> Result<String, FfiError> + Send + 'static,
    {
        let handled = ffi_runtime()
            .spawn_blocking(move || f(handler).map(|json| serde_json::from_str::<T>(&json)))
            .await;
        map_handled(what, handled)
    }

    /// Run the synchronous `knowledge_scope` resolver.
    ///
    /// The responder calls this from its own blocking task, because admission
    /// is inside the serve-wait budget: a resolver MUST return within that
    /// budget on its own. The blocking thread cannot be cancelled, so the
    /// responder's bound — not a forced stop — is what the caller is
    /// guaranteed, and a resolver that blocks forever leaks its blocking
    /// thread. A foreign panic is contained to an error instead of unwinding
    /// the serve loop.
    fn resolve_scope(handler: Arc<dyn PortsHandler>, peer_id: String) -> Result<String, FfiError> {
        match catch_unwind(AssertUnwindSafe(|| handler.knowledge_scope(peer_id))) {
            Ok(result) => result,
            Err(payload) => Err(FfiError::Dial {
                kind: "panic".into(),
                message: format!(
                    "knowledge_scope panicked: {}",
                    panic_payload_message(payload)
                ),
            }),
        }
    }

    /// Which responder faces a foreign ports handler provides.
    ///
    /// The uniffi callback interface always serves every family (no face has
    /// a way to say "absent"), so that route passes [`ServedFaces::all`]. A
    /// carrier that sees a host's callback table can tell which families the
    /// host actually filled in, and passes that here so an empty family stays
    /// absent instead of becoming a stub the responder would serve (B6).
    #[derive(Clone, Copy, Debug)]
    pub struct ServedFaces {
        pub baseline: bool,
        pub computable: bool,
        pub fork: bool,
        pub extract: bool,
    }

    impl ServedFaces {
        /// Every face present — the uniffi callback contract.
        #[must_use]
        pub const fn all() -> Self {
            Self {
                baseline: true,
                computable: true,
                fork: true,
                extract: true,
            }
        }
    }

    /// Bridge a foreign-callback [`PortsHandler`] into the library
    /// [`crate::remote::RemoteServePorts`] type (D16 threading model).
    ///
    /// The callback is long-held via `Arc::from(box)` and each call runs as
    /// `ffi_runtime().spawn_blocking(...)` — a blocking foreign call never
    /// monopolizes an async worker (the `ToolHandler` precedent). Capability
    /// gating stays in the library responder (gate → probe → serve/deny), and
    /// a callback rejecting an op it does not serve is ordinary deny, not
    /// containment.
    ///
    /// The bridge carries the baseline / computable / fork faces *and* the
    /// `extract` service (F3), so the returned face is an explicit
    /// [`RemoteServePortsComposite`] with
    /// [`with_extract`](RemoteServePortsComposite::with_extract): composing
    /// through the composite is what opts extraction in — the full-optional
    /// blanket impl answers `None` from `as_extract` and would mask the
    /// callback as an absent provider.
    ///
    /// `faces` says which families the host actually provided, so an absent
    /// family stays absent rather than becoming a stub (B6). A caller that
    /// cannot tell passes [`ServedFaces::all`] — the uniffi callback contract.
    pub fn into_remote_serve_ports(
        handler: Box<dyn PortsHandler>,
        faces: ServedFaces,
    ) -> Arc<dyn RemoteServePorts + Send + Sync> {
        let serves_knowledge = handler.serves_knowledge();
        let bridge = Arc::new(RemoteServePortsBridge {
            handler: Arc::from(handler),
        });
        // One callback object, five faces: the plain `let` bindings are what
        // coerce the concrete `Arc` into each trait object.
        let baseline: Arc<dyn BaselinePorts + Send + Sync> = bridge.clone();
        let computable: Arc<dyn ComputablePort + Send + Sync> = bridge.clone();
        let fork: Arc<dyn ForkTimelineQueryPort + Send + Sync> = bridge.clone();
        let extract: Arc<dyn RemoteExtractService> = bridge.clone();
        let composite = RemoteServePortsComposite::faces(
            faces.baseline.then_some(baseline),
            faces.computable.then_some(computable),
            faces.fork.then_some(fork),
        );
        let composite = if faces.extract {
            composite.with_extract(extract)
        } else {
            composite
        };
        // A handler with no resolver exposes no knowledge face at all: the
        // three ops answer the responder's missing-face deny branch and the
        // scoped callbacks stay unreachable.
        if !serves_knowledge {
            return Arc::new(composite);
        }
        let store: Arc<dyn ScopedKnowledgePort + Send + Sync> = bridge.clone();
        let admission_handler = Arc::clone(&bridge.handler);
        let admission: KnowledgeAdmission = Arc::new(move |peer_id: &str| {
            let refused = || {
                SpokeResult::Reject(SpokeReject {
                    code: SpokeRejectCode::NotAuthorized,
                    message: "knowledge scope not authorized".into(),
                    details: None,
                })
            };
            match resolve_scope(Arc::clone(&admission_handler), peer_id.to_owned()) {
                Ok(scope_json) => match serde_json::from_str(&scope_json) {
                    Ok(scope) => SpokeResult::Ok(scope),
                    Err(_) => refused(),
                },
                Err(_) => refused(),
            }
        });
        Arc::new(composite.with_knowledge(Arc::new(RemoteKnowledgeFace { store, admission })))
    }

    /// The bridge face: one callback call per D4 serve op.
    struct RemoteServePortsBridge {
        handler: Arc<dyn PortsHandler>,
    }

    #[async_trait]
    impl KnowledgeEntryPort for RemoteServePortsBridge {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            let handler = Arc::clone(&self.handler);
            let entry_id = entry_id.to_owned();
            call_ports(handler, "get_knowledge_entry", move |handler| {
                handler.get_knowledge_entry(entry_id)
            })
            .await
        }

        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            let handler = Arc::clone(&self.handler);
            let entry_json = serde_json::to_string(&entry).expect("knowledge entry serializes");
            call_ports(handler, "put_knowledge_entry", move |handler| {
                handler.put_knowledge_entry(entry_json, expected_base_revision)
            })
            .await
        }
    }

    #[async_trait]
    impl RelationPort for RemoteServePortsBridge {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            let handler = Arc::clone(&self.handler);
            let relation_id = relation_id.to_owned();
            call_ports(handler, "get_relation", move |handler| {
                handler.get_relation(relation_id)
            })
            .await
        }

        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            let handler = Arc::clone(&self.handler);
            let relation_json = serde_json::to_string(&relation).expect("relation serializes");
            call_ports(handler, "put_relation", move |handler| {
                handler.put_relation(relation_json, expected_base_revision)
            })
            .await
        }
    }

    #[async_trait]
    impl KnowledgeQueryPort for RemoteServePortsBridge {
        async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            let handler = Arc::clone(&self.handler);
            let scope_json = serde_json::to_string(scope).expect("scope serializes");
            call_ports(handler, "list_knowledge_entries", move |handler| {
                handler.list_knowledge_entries(scope_json)
            })
            .await
        }
    }

    #[async_trait]
    impl ScopedKnowledgePort for RemoteServePortsBridge {
        async fn get_scoped_knowledge_entry(
            &self,
            scope: &Scope,
            entry_id: &str,
        ) -> SpokeResult<KnowledgeEntry> {
            let handler = Arc::clone(&self.handler);
            let scope_json = serde_json::to_string(scope).expect("scope serializes");
            let entry_id = entry_id.to_owned();
            call_ports(handler, "get_scoped_knowledge_entry", move |handler| {
                handler.get_scoped_knowledge_entry(scope_json, entry_id)
            })
            .await
        }

        async fn put_scoped_knowledge_entry(
            &self,
            scope: &Scope,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            let handler = Arc::clone(&self.handler);
            let scope_json = serde_json::to_string(scope).expect("scope serializes");
            let entry_json = serde_json::to_string(&entry).expect("knowledge entry serializes");
            call_ports(handler, "put_scoped_knowledge_entry", move |handler| {
                handler.put_scoped_knowledge_entry(scope_json, entry_json, expected_base_revision)
            })
            .await
        }

        async fn list_scoped_knowledge_entries(
            &self,
            scope: &Scope,
        ) -> SpokeResult<Vec<KnowledgeEntry>> {
            let handler = Arc::clone(&self.handler);
            let scope_json = serde_json::to_string(scope).expect("scope serializes");
            call_ports(handler, "list_scoped_knowledge_entries", move |handler| {
                handler.list_scoped_knowledge_entries(scope_json)
            })
            .await
        }
    }

    #[async_trait]
    impl ScopeQueryPort for RemoteServePortsBridge {
        async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            let handler = Arc::clone(&self.handler);
            let scope_json = serde_json::to_string(scope).expect("scope serializes");
            call_ports(handler, "list_timeline_events", move |handler| {
                handler.list_timeline_events(scope_json)
            })
            .await
        }
    }

    #[async_trait]
    impl FindingPort for RemoteServePortsBridge {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            let handler = Arc::clone(&self.handler);
            let findings_json = serde_json::to_string(&findings).expect("findings serialize");
            call_ports(handler, "put_findings", move |handler| {
                handler.put_findings(findings_json)
            })
            .await
        }
    }

    #[async_trait]
    impl RuleQueryPort for RemoteServePortsBridge {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            let handler = Arc::clone(&self.handler);
            let rule_refs = rule_refs.to_vec();
            call_ports(handler, "list_rules", move |handler| {
                handler.list_rules(rule_refs)
            })
            .await
        }
    }

    #[async_trait]
    impl HostManifestPort for RemoteServePortsBridge {
        async fn get_host_capability_manifest(&self) -> SpokeResult<HostCapabilityManifest> {
            // Not a D4 serve op (session-cache face — the responder never
            // dispatches it through the ports catalogue); unreachable via
            // serving, answered with the containment row if a future path
            // ever calls it.
            containment_reject(
                "get_host_capability_manifest is not served through the foreign ports handler"
                    .into(),
            )
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<HostCapabilityManifest>> {
            let handler = Arc::clone(&self.handler);
            call_ports(handler, "list_peer_host_capability_manifests", |handler| {
                handler.list_peer_host_capability_manifests()
            })
            .await
        }
    }

    #[async_trait]
    impl ComputablePort for RemoteServePortsBridge {
        async fn project(&self, request: ProjectRequest) -> SpokeResult<ProjectResponse> {
            let handler = Arc::clone(&self.handler);
            let request_json = serde_json::to_string(&request).expect("project request serializes");
            call_ports(handler, "project", move |handler| {
                handler.project(request_json)
            })
            .await
        }

        async fn compute(&self, request: ComputeRequest) -> SpokeResult<ComputeResponse> {
            let handler = Arc::clone(&self.handler);
            let request_json = serde_json::to_string(&request).expect("compute request serializes");
            call_ports(handler, "compute", move |handler| {
                handler.compute(request_json)
            })
            .await
        }
    }

    #[async_trait]
    impl ForkTimelineQueryPort for RemoteServePortsBridge {
        async fn list_fork_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            let handler = Arc::clone(&self.handler);
            let scope_json = serde_json::to_string(scope).expect("scope serializes");
            call_ports(handler, "list_fork_timeline_events", move |handler| {
                handler.list_fork_timeline_events(scope_json)
            })
            .await
        }
    }

    /// The core-op service face (F1/F3). The request crosses as the
    /// `ExtractRequest` JSON — no loader value is a parameter, and the
    /// callback performs the whole host-local extraction.
    ///
    /// An `Ok(json)` that decodes into the `ExtractResponse` error branch is
    /// returned as that value, not re-mapped here: the library responder's F1
    /// path (`from_error_envelope`) is the single normalization point, so the
    /// foreign face cannot drift from the Rust/TS service contract.
    #[async_trait]
    impl RemoteExtractService for RemoteServePortsBridge {
        async fn extract(&self, request: ExtractRequest) -> SpokeResult<ExtractResponse> {
            let handler = Arc::clone(&self.handler);
            let request_json = serde_json::to_string(&request).expect("extract request serializes");
            call_ports(handler, "extract", move |handler| {
                handler.extract(request_json)
            })
            .await
        }
    }
}

#[cfg(feature = "remote-adapter")]
pub use foreign_ports_handler::{PortsHandler, ServedFaces};

// ── Sync `RemoteAdapterFFI` over the async adapter (AR-4 / AR-5 / AR-6) ───
#[cfg(feature = "remote-adapter")]
mod remote_adapter_ffi {
    use std::any::Any;
    #[cfg(test)]
    use std::cell::Cell;
    use std::future::Future;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::Arc;

    use serde::de::DeserializeOwned;
    use serde::Serialize;
    use serde_json::Value;
    use spoke_operations::{
        parse_tool_capability_id, ComputablePort, FindingPort, ForkTimelineQueryPort,
        HostManifestPort, KnowledgeEntryPort, KnowledgeQueryPort, RelationPort, RuleQueryPort,
        ScopeQueryPort, SpokeReject, SpokeResult,
    };
    use spoke_schemas::{
        ComputeRequest, ExtractRequest, Finding, HostCapabilityManifest, KnowledgeEntry,
        ProjectRequest, Relation, Scope,
    };

    use crate::remote::{
        connect_remote_adapter, RemoteAdapter, RemoteAdapterError, RemoteAdapterOptions,
        RemoteIdentity,
    };

    use super::foreign_tool_handler::{into_remote_handler, ToolHandler as FfiToolHandler};
    use super::foreign_transport::ForeignCallbackTransport;
    use super::foreign_transport::Transport as FfiTransport;
    use super::{ffi_runtime, panic_payload_message};

    #[cfg(test)]
    thread_local! {
        static INJECT_PANIC_ON_NEXT_FFI_BLOCK_ON: Cell<bool> = Cell::new(false);
    }

    fn map_block_on_panic(payload: Box<dyn Any + Send>) -> FfiError {
        FfiError::Rejected {
            code: "INTERNAL_ERROR".into(),
            message: panic_payload_message(payload),
            kind: Some("panic".into()),
            wire_code: None,
        }
    }

    #[cfg(not(test))]
    pub(super) fn ffi_block_on<F, T>(future: F) -> Result<T, FfiError>
    where
        F: Future<Output = T>,
    {
        match catch_unwind(AssertUnwindSafe(|| ffi_runtime().block_on(future))) {
            Ok(value) => Ok(value),
            Err(payload) => Err(map_block_on_panic(payload)),
        }
    }

    #[cfg(test)]
    pub(super) fn ffi_block_on<F, T>(future: F) -> Result<T, FfiError>
    where
        F: Future<Output = T>,
    {
        let future = async {
            if INJECT_PANIC_ON_NEXT_FFI_BLOCK_ON.with(|flag| {
                let should_panic = flag.get();
                if should_panic {
                    flag.set(false);
                }
                should_panic
            }) {
                panic!("injected ffi block_on panic");
            }
            future.await
        };
        match catch_unwind(AssertUnwindSafe(|| ffi_runtime().block_on(future))) {
            Ok(value) => Ok(value),
            Err(payload) => Err(map_block_on_panic(payload)),
        }
    }

    pub(super) fn ffi_block_on_void<F>(future: F)
    where
        F: Future<Output = ()>,
    {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            ffi_runtime().block_on(future);
        })) {
            eprintln!(
                "ffi: swallowed panic during close: {}",
                panic_payload_message(payload)
            );
        }
    }

    #[cfg(test)]
    pub(super) fn inject_panic_on_next_block_on_for_test() {
        INJECT_PANIC_ON_NEXT_FFI_BLOCK_ON.with(|flag| flag.set(true));
    }


    /// FFI error surface — 1:1 with frozen-contract D7 (AR-5).
    ///
    /// - [`FfiError::Dial`] — constructor / dial failures before an adapter
    ///   exists (`config` / `handshake` / `timeout`).
    /// - [`FfiError::Rejected`] — invoke-path `SpokeResult::Reject` passthrough:
    ///   application codes preserved; `INTERNAL_ERROR` rows carry `kind`;
    ///   dispatch deny and unknown wire codes carry `wire_code`.
    #[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
    pub enum FfiError {
        #[error("dial failed ({kind}): {message}")]
        Dial { kind: String, message: String },
        #[error("rejected ({code}): {message}")]
        Rejected {
            code: String,
            message: String,
            kind: Option<String>,
            wire_code: Option<String>,
        },
    }

    /// Map [`RemoteAdapterError`] (dial-only) to [`FfiError::Dial`] (D7 last row).
    fn map_dial_error(error: RemoteAdapterError) -> FfiError {
        match error {
            RemoteAdapterError::Config(message) => FfiError::Dial {
                kind: "config".into(),
                message,
            },
            RemoteAdapterError::Handshake(message) => FfiError::Dial {
                kind: "handshake".into(),
                message,
            },
            RemoteAdapterError::ProtocolVersionMismatch(message) => FfiError::Dial {
                kind: "protocol_version_mismatch".into(),
                message,
            },
            RemoteAdapterError::Timeout(message) => FfiError::Dial {
                kind: "timeout".into(),
                message,
            },
        }
    }

    fn detail_string(details: &Option<serde_json::Map<String, Value>>, key: &str) -> Option<String> {
        details
            .as_ref()
            .and_then(|details| details.get(key))
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    /// Map invoke-path `SpokeReject` to [`FfiError::Rejected`] — faithful D7
    /// passthrough (AR-5): no invented, merged, or dropped error classes.
    pub(super) fn map_spoke_reject(reject: SpokeReject) -> FfiError {
        FfiError::Rejected {
            code: reject.code.as_str().to_string(),
            message: reject.message,
            kind: detail_string(&reject.details, "kind"),
            wire_code: detail_string(&reject.details, "wire_code"),
        }
    }

    pub(super) fn map_spoke_result<T: Serialize>(result: SpokeResult<T>) -> Result<String, FfiError> {
        match result {
            SpokeResult::Ok(value) => serde_json::to_string(&value).map_err(|error| {
                FfiError::Rejected {
                    code: "INTERNAL_ERROR".into(),
                    message: format!("response serialize failed: {error}"),
                    kind: Some("transport".into()),
                    wire_code: None,
                }
            }),
            SpokeResult::Reject(reject) => Err(map_spoke_reject(reject)),
        }
    }

    pub(super) fn parse_json_field<T: DeserializeOwned>(json: &str, what: &str) -> Result<T, FfiError> {
        serde_json::from_str(json).map_err(|error| FfiError::Rejected {
            code: "INVALID_INPUT".into(),
            message: format!("invalid {what} JSON: {error}"),
            kind: None,
            wire_code: None,
        })
    }

    pub(super) fn ed25519_seed(bytes: Vec<u8>) -> Result<[u8; 32], FfiError> {
        bytes.try_into().map_err(|_| FfiError::Dial {
            kind: "config".into(),
            message: "local seed must be exactly 32 bytes".into(),
        })
    }

    fn ed25519_pubkey(bytes: Vec<u8>) -> Result<[u8; 32], FfiError> {
        bytes.try_into().map_err(|_| FfiError::Dial {
            kind: "config".into(),
            message: "remote public key must be exactly 32 bytes".into(),
        })
    }

    #[derive(uniffi::Object)]
    pub struct RemoteAdapterFFI {
        inner: Arc<RemoteAdapter>,
    }

    #[uniffi::export]
    impl RemoteAdapterFFI {
        pub fn state(&self) -> String {
            self.inner.state().as_str().to_string()
        }

        pub fn session_id(&self) -> Option<String> {
            self.inner.session_id()
        }

        pub fn remote_peer_id(&self) -> Option<String> {
            self.inner.remote_peer_id()
        }

        pub fn remote_manifest(&self) -> Option<String> {
            self.inner.remote_manifest().and_then(|manifest| {
                serde_json::to_string(&manifest).ok()
            })
        }

        pub fn get_host_capability_manifest(&self) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.inner.get_host_capability_manifest())?)
        }

        pub fn get_knowledge_entry(&self, entry_id: String) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.inner.get_knowledge_entry(&entry_id))?)
        }

        pub fn put_knowledge_entry(
            &self,
            entry_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            let entry: KnowledgeEntry = parse_json_field(&entry_json, "knowledge entry")?;
            map_spoke_result(ffi_block_on(
                self.inner
                    .put_knowledge_entry(entry, expected_base_revision),
            )?)
        }

        pub fn get_relation(&self, relation_id: String) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.inner.get_relation(&relation_id))?)
        }

        pub fn put_relation(
            &self,
            relation_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            let relation: Relation = parse_json_field(&relation_json, "relation")?;
            map_spoke_result(ffi_block_on(
                self.inner.put_relation(relation, expected_base_revision),
            )?)
        }

        pub fn list_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError> {
            let scope: Scope = parse_json_field(&scope_json, "scope")?;
            map_spoke_result(ffi_block_on(self.inner.list_knowledge_entries(&scope))?)
        }

        pub fn list_timeline_events(&self, scope_json: String) -> Result<String, FfiError> {
            let scope: Scope = parse_json_field(&scope_json, "scope")?;
            map_spoke_result(ffi_block_on(self.inner.list_timeline_events(&scope))?)
        }

        pub fn put_findings(&self, findings_json: String) -> Result<String, FfiError> {
            let findings: Vec<Finding> = parse_json_field(&findings_json, "findings")?;
            map_spoke_result(ffi_block_on(self.inner.put_findings(findings))?)
        }

        pub fn list_rules(&self, rule_refs: Vec<String>) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.inner.list_rules(&rule_refs))?)
        }

        pub fn list_peer_host_capability_manifests(&self) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.inner.list_peer_host_capability_manifests())?)
        }

        /// Optional l2-computable face (D4 catalogue): project the session's
        /// computable view on the remote peer. `project_request_json` in,
        /// JSON-string `ProjectResponse` out; malformed request JSON rejects
        /// `INVALID_INPUT` with zero wire traffic (`parse_json_field`). No
        /// local pre-gate — a peer that did not negotiate `l2-computable`
        /// answers the responder's capability-gate deny, mapped through the
        /// D7 row to `CAPABILITY_PORT_MISSING` with
        /// `wire_code: "op_unsupported"` (same rows as the baseline port
        /// methods).
        pub fn project(&self, project_request_json: String) -> Result<String, FfiError> {
            let request: ProjectRequest = parse_json_field(&project_request_json, "project request")?;
            map_spoke_result(ffi_block_on(self.inner.project(request))?)
        }

        /// Optional l2-computable face (D4 catalogue): apply / settle
        /// computable updates on the remote peer. Same boundary and deny
        /// mapping as `project`.
        pub fn compute(&self, compute_request_json: String) -> Result<String, FfiError> {
            let request: ComputeRequest = parse_json_field(&compute_request_json, "compute request")?;
            map_spoke_result(ffi_block_on(self.inner.compute(request))?)
        }

        /// Optional l5-fork face (D4 catalogue): query the remote peer's
        /// fork-branch timeline, scoped like `list_timeline_events` with the
        /// `fork_id` carried on the `Scope`. Same boundary and deny mapping
        /// as `project` / `compute`.
        pub fn list_fork_timeline_events(&self, scope_json: String) -> Result<String, FfiError> {
            let scope: Scope = parse_json_field(&scope_json, "scope")?;
            map_spoke_result(ffi_block_on(self.inner.list_fork_timeline_events(&scope))?)
        }

        /// Core `extract` op (F1/F3): delegate the whole extraction to a peer
        /// that negotiated `ke-extraction` and return its wire
        /// `ExtractResponse` success branch as a JSON string. The payload is
        /// the `ExtractRequest` itself — no wrapper, and no loader value is an
        /// argument here or a field on the wire.
        ///
        /// `extract_request_json` parses at the FFI boundary (malformed →
        /// `FfiError::Rejected { code: "INVALID_INPUT", kind: None,
        /// wire_code: None }` with zero wire traffic). No local capability
        /// pre-gate: the responder answers the deny and the D7 rows map it to
        /// `CAPABILITY_PORT_MISSING` with `wire_code: "op_unsupported"`
        /// preserved, exactly like the port methods.
        pub fn extract(&self, extract_request_json: String) -> Result<String, FfiError> {
            let request: ExtractRequest =
                parse_json_field(&extract_request_json, "extract request")?;
            map_spoke_result(ffi_block_on(self.inner.extract(request))?)
        }

        /// Reverse-invoke face (D15): issue a `tools.<ns>.<tool_id>` invoke
        /// toward the remote peer and return the tool's `result` payload as
        /// a JSON string.
        ///
        /// `capability_id` must match the `tools.<ns>.<tool_id>` grammar —
        /// a non-`tools.` id fails fast with
        /// `FfiError::Rejected { code: "INVALID_INPUT", .. }` (the library
        /// grammar reject passes through; the offending id rides in
        /// `message`) and zero wire traffic. `arguments_json` parses at the
        /// FFI boundary via the module's JSON convention (malformed →
        /// `INVALID_INPUT`, also zero wire traffic). Deny / timeout /
        /// session failures map through the D7 rows (see D15 error table).
        pub fn invoke_tool(
            &self,
            capability_id: String,
            arguments_json: String,
        ) -> Result<String, FfiError> {
            let arguments: Value = parse_json_field(&arguments_json, "tool arguments")?;
            map_spoke_result(ffi_block_on(
                self.inner.invoke_tool(&capability_id, arguments),
            )?)
        }

        /// Dialer-side tool-serving registration (D16): serve `tools.*`
        /// reverse invokes from the remote peer with a foreign-callback
        /// handler.
        ///
        /// `capability_id` is pre-validated with `parse_tool_capability_id`
        /// (the `spoke-operations` public API) before the library call — a
        /// non-`tools.` id rejects `FfiError::Rejected { code:
        /// "INVALID_INPUT", kind: None, wire_code: None }` with the
        /// offending id in `message` and zero side effect (the library's
        /// grammar panic stays unreachable through FFI). A valid id
        /// registers on the library face — last-wins overwrite, and the
        /// registry never mutates the manifest.
        pub fn register_tool_handler(
            &self,
            capability_id: String,
            handler: Box<dyn FfiToolHandler>,
        ) -> Result<(), FfiError> {
            match parse_tool_capability_id(&capability_id) {
                SpokeResult::Ok(_) => {}
                SpokeResult::Reject(reject) => return Err(map_spoke_reject(reject)),
            }
            self.inner
                .register_tool_handler(&capability_id, into_remote_handler(handler));
            Ok(())
        }

        pub fn close(&self) {
            ffi_block_on_void(async {
                self.inner.close();
            });
        }
    }

    impl RemoteAdapterFFI {
        pub(crate) fn inner_adapter(&self) -> Arc<RemoteAdapter> {
            Arc::clone(&self.inner)
        }
    }

    #[uniffi::export]
    pub fn connect_remote_adapter_ffi(
        transport: Box<dyn FfiTransport>,
        local_seed: Vec<u8>,
        local_manifest_json: String,
        remote_pubkey: Vec<u8>,
        allowlist: Vec<String>,
        invoke_timeout_ms: Option<u64>,
    ) -> Result<Arc<RemoteAdapterFFI>, FfiError> {
        let local_manifest: HostCapabilityManifest = serde_json::from_str(&local_manifest_json)
            .map_err(|error| FfiError::Dial {
                kind: "config".into(),
                message: format!("invalid local host manifest JSON: {error}"),
            })?;
        let adapter = ffi_block_on(connect_remote_adapter(RemoteAdapterOptions {
                transport: Arc::new(ForeignCallbackTransport::new(Arc::from(transport))),
                local_identity: RemoteIdentity {
                    seed: ed25519_seed(local_seed)?,
                },
                local_manifest,
                remote_pubkey: ed25519_pubkey(remote_pubkey)?,
                allowlist,
                invoke_timeout_ms,
                capability_token: None,
            }))?
            .map_err(map_dial_error)?;
        Ok(Arc::new(RemoteAdapterFFI { inner: adapter }))
    }


    #[cfg(test)]
    mod ffi_error_mapping_unit_tests {
        use serde_json::json;
        use spoke_operations::{SpokeReject, SpokeRejectCode};

        use super::{map_dial_error, map_spoke_reject, FfiError};
        use crate::remote::RemoteAdapterError;

        #[test]
        fn maps_dial_errors_to_ffi_dial_kinds() {
            for (error, kind) in [
                (
                    RemoteAdapterError::Config("bad config".into()),
                    "config",
                ),
                (
                    RemoteAdapterError::Handshake("bad hello".into()),
                    "handshake",
                ),
                (
                    RemoteAdapterError::ProtocolVersionMismatch(
                        "unsupported protocol_version 2 (expected 1)".into(),
                    ),
                    "protocol_version_mismatch",
                ),
                (
                    RemoteAdapterError::Timeout("connect: hello timed out".into()),
                    "timeout",
                ),
            ] {
                let ffi = map_dial_error(error);
                assert!(matches!(ffi, FfiError::Dial { kind: k, .. } if k == kind));
            }
        }

        #[test]
        fn maps_internal_error_kinds_verbatim() {
            for kind in [
                "transport",
                "session_closed",
                "timeout",
                "correlation_mismatch",
                "sequence_exhausted",
                "envelope_auth_missing",
                "envelope_auth_invalid",
                "envelope_auth_session_unbound",
                "panic",
            ] {
                let reject = SpokeReject {
                    code: SpokeRejectCode::InternalError,
                    message: format!("{kind} failure"),
                    details: Some(json!({ "kind": kind }).as_object().unwrap().clone()),
                };
                let ffi = map_spoke_reject(reject);
                assert!(matches!(
                    ffi,
                    FfiError::Rejected {
                        code,
                        kind: Some(k),
                        wire_code: None,
                        ..
                    } if code == "INTERNAL_ERROR" && k == kind
                ));
            }
        }

        #[test]
        fn maps_application_reject_without_kind_or_wire_code() {
            let reject = SpokeReject {
                code: SpokeRejectCode::RevisionConflict,
                message: "revision mismatch".into(),
                details: None,
            };
            let ffi = map_spoke_reject(reject);
            assert!(matches!(
                ffi,
                FfiError::Rejected {
                    code,
                    kind: None,
                    wire_code: None,
                    ..
                } if code == "REVISION_CONFLICT"
            ));
        }

        #[test]
        fn maps_dispatch_deny_with_wire_code() {
            let reject = SpokeReject {
                code: SpokeRejectCode::CapabilityPortMissing,
                message: "op denied".into(),
                details: Some(json!({ "wire_code": "op_unsupported" }).as_object().unwrap().clone()),
            };
            let ffi = map_spoke_reject(reject);
            assert!(matches!(
                ffi,
                FfiError::Rejected {
                    code,
                    kind: None,
                    wire_code: Some(wire),
                    ..
                } if code == "CAPABILITY_PORT_MISSING" && wire == "op_unsupported"
            ));
        }

        #[test]
        fn maps_unknown_wire_code_to_invalid_input() {
            let reject = SpokeReject {
                code: SpokeRejectCode::InvalidInput,
                message: "unknown host code".into(),
                details: Some(json!({ "wire_code": "totally_unknown" }).as_object().unwrap().clone()),
            };
            let ffi = map_spoke_reject(reject);
            assert!(matches!(
                ffi,
                FfiError::Rejected {
                    code,
                    wire_code: Some(wire),
                    ..
                } if code == "INVALID_INPUT" && wire == "totally_unknown"
            ));
        }
    }

    #[cfg(test)]
    impl RemoteAdapterFFI {
        pub(crate) fn from_adapter(adapter: Arc<RemoteAdapter>) -> Arc<Self> {
            Arc::new(Self { inner: adapter })
        }
    }
}

// ── Sync `ConnectResponderFFI` over the async responder (D16) ────────────
#[cfg(feature = "remote-adapter")]
mod connect_responder_ffi {
    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::Value;
    use spoke_operations::{parse_tool_capability_id, SpokeResult};
    use spoke_schemas::HostCapabilityManifest;

    use crate::remote::{
        connect_responder, ConnectResponder, ConnectResponderOptions, RemoteIdentity,
    };

    use super::foreign_ports_handler::{
        into_remote_serve_ports, PortsHandler as FfiPortsHandler, ServedFaces,
    };
    use super::foreign_tool_handler::{into_remote_handler, ToolHandler as FfiToolHandler};
    use super::foreign_transport::ForeignCallbackTransport;
    use super::foreign_transport::Transport as FfiTransport;
    use super::remote_adapter_ffi::{
        ed25519_seed, ffi_block_on, ffi_block_on_void, map_spoke_reject, map_spoke_result,
        parse_json_field, FfiError,
    };

    /// Sync wrapper over the library [`ConnectResponder`] (D16): the
    /// host-accepted callback [`FfiTransport`] plus the responder lifecycle
    /// — session info, tool serving (`register_tool_handler`), the reverse
    /// tool invoke face (`invoke_tool`), and `close`.
    #[derive(uniffi::Object)]
    pub struct ConnectResponderFFI {
        inner: Arc<ConnectResponder>,
    }

    #[uniffi::export]
    impl ConnectResponderFFI {
        /// One of `Disconnected` / `Handshaking` / `Established` / `Closed`.
        pub fn state(&self) -> String {
            self.inner.state().as_str().to_string()
        }

        pub fn session_id(&self) -> Option<String> {
            self.inner.session_id()
        }

        pub fn remote_peer_id(&self) -> Option<String> {
            self.inner.remote_peer_id()
        }

        /// The dialer's `HostCapabilityManifest` (hello `host`, cached at
        /// session establish) as a JSON string — same shape as
        /// `RemoteAdapterFFI::remote_manifest`.
        pub fn remote_manifest(&self) -> Option<String> {
            self.inner.remote_manifest().and_then(|manifest| {
                serde_json::to_string(&manifest).ok()
            })
        }

        /// Responder-side tool-serving registration (D16): `capability_id`
        /// is pre-validated with `parse_tool_capability_id` before the
        /// library call — a non-`tools.` id rejects
        /// `FfiError::Rejected { code: "INVALID_INPUT", kind: None,
        /// wire_code: None }` with the offending id in `message` and zero
        /// side effect (the library's grammar panic stays unreachable
        /// through FFI). A valid id registers last-wins on the library face.
        pub fn register_tool_handler(
            &self,
            capability_id: String,
            handler: Box<dyn FfiToolHandler>,
        ) -> Result<(), FfiError> {
            match parse_tool_capability_id(&capability_id) {
                SpokeResult::Ok(_) => {}
                SpokeResult::Reject(reject) => return Err(map_spoke_reject(reject)),
            }
            self.inner
                .register_tool_handler(&capability_id, into_remote_handler(handler));
            Ok(())
        }

        /// Responder→dialer reverse invoke (D16): same face and error rows
        /// as `RemoteAdapterFFI::invoke_tool` (the D15 table applies by
        /// reference).
        pub fn invoke_tool(
            &self,
            capability_id: String,
            arguments_json: String,
        ) -> Result<String, FfiError> {
            let arguments: Value = parse_json_field(&arguments_json, "tool arguments")?;
            map_spoke_result(ffi_block_on(
                self.inner.invoke_tool(&capability_id, arguments),
            )?)
        }

        pub fn close(&self) {
            ffi_block_on_void(async {
                self.inner.close();
            });
        }
    }

    /// Accept-side constructor (D16): wraps a *connected* (host-accepted)
    /// callback [`FfiTransport`] into the library [`connect_responder`] —
    /// symmetric with `connect_remote_adapter_ffi`, which takes a connected
    /// outbound transport; the host product owns listen/accept in its own
    /// network stack.
    ///
    /// Constructor semantics are library-faithful (D16): the block-on
    /// covers ONLY the factory future, which completes immediately — the
    /// responder returns in `Handshaking` (the dialer hello is the sync
    /// point; the library factory has no error path, D14 divergence). The
    /// `Result` slot carries FFI-side config-validation failures only:
    /// seed length, manifest JSON, or peer-key length →
    /// `FfiError::Dial { kind: "config" }`. Handshake failures (allowlist
    /// deny, hello-verify deny) produce NO error row — they surface as
    /// `state() → "Closed"` with `session_id() → None`.
    ///
    /// `ports` is an OPTIONAL foreign-callback ports face (D16): passing a
    /// [`PortsHandler`] serves `port.*` invokes (baseline + optional
    /// families) through the callback bridge; passing `None` preserves the
    /// documented absent-ports deny branch. The binding must not call back
    /// into the FFI surface from inside a ports callback (re-entrancy
    /// caveat, same rule as tool handlers).
    #[uniffi::export]
    pub fn connect_responder_ffi(
        transport: Box<dyn FfiTransport>,
        seed: Vec<u8>,
        manifest_json: String,
        allowlist: Vec<String>,
        peer_keys: HashMap<String, Vec<u8>>,
        ports: Option<Box<dyn FfiPortsHandler>>,
        invoke_timeout_ms: Option<u64>,
    ) -> Result<Arc<ConnectResponderFFI>, FfiError> {
        connect_responder_ffi_with_faces(
            transport,
            seed,
            manifest_json,
            allowlist,
            peer_keys,
            ports,
            ServedFaces::all(),
            invoke_timeout_ms,
        )
    }

    /// [`connect_responder_ffi`] for a carrier that knows which port families
    /// its callback table actually fills in (B6). Not exported to the
    /// bindings: the uniffi callback interface always serves every family.
    #[allow(clippy::too_many_arguments)]
    pub fn connect_responder_ffi_with_faces(
        transport: Box<dyn FfiTransport>,
        seed: Vec<u8>,
        manifest_json: String,
        allowlist: Vec<String>,
        peer_keys: HashMap<String, Vec<u8>>,
        ports: Option<Box<dyn FfiPortsHandler>>,
        faces: ServedFaces,
        invoke_timeout_ms: Option<u64>,
    ) -> Result<Arc<ConnectResponderFFI>, FfiError> {
        let manifest: HostCapabilityManifest = serde_json::from_str(&manifest_json)
            .map_err(|error| FfiError::Dial {
                kind: "config".into(),
                message: format!("invalid host manifest JSON: {error}"),
            })?;
        let peer_keys = peer_keys
            .into_iter()
            .map(|(peer_id, key_bytes)| {
                let key: [u8; 32] = key_bytes.try_into().map_err(|_| FfiError::Dial {
                    kind: "config".into(),
                    message: format!("peer key for {peer_id} must be exactly 32 bytes"),
                })?;
                Ok((peer_id, key))
            })
            .collect::<Result<HashMap<_, _>, FfiError>>()?;
        let responder = ffi_block_on(connect_responder(ConnectResponderOptions {
            transport: Arc::new(ForeignCallbackTransport::new(Arc::from(transport))),
            identity: RemoteIdentity {
                seed: ed25519_seed(seed)?,
            },
            manifest,
            allowlist,
            peer_keys,
            ports: ports.map(|handler| into_remote_serve_ports(handler, faces)),
            invoke_timeout_ms,
        }))?;
        Ok(Arc::new(ConnectResponderFFI { inner: responder }))
    }
}

// ── Sync `MultiPeerRouterFFI` over the async router (AR-6 / D11) ─────────
//
// The router FFI mirrors the library `MultiPeerRouter` 1:1 (registry +
// the fixed six-family surface + the tool invoke face). Optional port
// families (`port.computable.*` / `port.fork.*`) ride the per-peer
// adapter: a router consumer lists peers via `list_peers` and drives the
// optional ops on the corresponding `RemoteAdapterFFI` — the router's
// capability gate tables keep the optional ops capability-mapped and never
// ungated.
#[cfg(feature = "remote-adapter")]
mod multi_peer_router_ffi {
    use std::sync::Arc;

    use serde_json::Value;
    use spoke_operations::{
        FindingPort, HostManifestPort, KnowledgeEntryPort, KnowledgeQueryPort, RelationPort,
        RuleQueryPort, ScopeQueryPort,
    };
    use spoke_schemas::{Finding, KnowledgeEntry, Relation, Scope};

    use crate::remote::{
        connect_multi_peer_router, MultiPeerRouter, MultiPeerRouterError,
        MultiPeerRouterOptions,
    };

    use super::remote_adapter_ffi::{
        ffi_block_on, map_spoke_result, parse_json_field, FfiError, RemoteAdapterFFI,
    };

    fn map_register_error(error: MultiPeerRouterError) -> FfiError {
        FfiError::Rejected {
            code: "INVALID_INPUT".into(),
            message: error.to_string(),
            kind: None,
            wire_code: None,
        }
    }

    #[derive(uniffi::Object)]
    pub struct MultiPeerRouterFFI {
        router: MultiPeerRouter,
    }

    #[uniffi::export]
    impl MultiPeerRouterFFI {
        pub fn register_peer(&self, adapter: Arc<RemoteAdapterFFI>) -> Result<String, FfiError> {
            self.router
                .register_peer(adapter.inner_adapter())
                .map_err(map_register_error)
        }

        pub fn unregister_peer(&self, peer_id: String) {
            self.router.unregister_peer(&peer_id);
        }

        pub fn list_peers(&self) -> Vec<String> {
            self.router.list_peers()
        }

        pub fn get_host_capability_manifest(&self) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.router.get_host_capability_manifest())?)
        }

        pub fn get_knowledge_entry(&self, entry_id: String) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.router.get_knowledge_entry(&entry_id))?)
        }

        pub fn put_knowledge_entry(
            &self,
            entry_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            let entry: KnowledgeEntry = parse_json_field(&entry_json, "knowledge entry")?;
            map_spoke_result(ffi_block_on(
                self.router
                    .put_knowledge_entry(entry, expected_base_revision),
            )?)
        }

        pub fn get_relation(&self, relation_id: String) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.router.get_relation(&relation_id))?)
        }

        pub fn put_relation(
            &self,
            relation_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            let relation: Relation = parse_json_field(&relation_json, "relation")?;
            map_spoke_result(ffi_block_on(
                self.router.put_relation(relation, expected_base_revision),
            )?)
        }

        pub fn list_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError> {
            let scope: Scope = parse_json_field(&scope_json, "scope")?;
            map_spoke_result(ffi_block_on(self.router.list_knowledge_entries(&scope))?)
        }

        pub fn list_timeline_events(&self, scope_json: String) -> Result<String, FfiError> {
            let scope: Scope = parse_json_field(&scope_json, "scope")?;
            map_spoke_result(ffi_block_on(self.router.list_timeline_events(&scope))?)
        }

        pub fn put_findings(&self, findings_json: String) -> Result<String, FfiError> {
            let findings: Vec<Finding> = parse_json_field(&findings_json, "findings")?;
            map_spoke_result(ffi_block_on(self.router.put_findings(findings))?)
        }

        pub fn list_rules(&self, rule_refs: Vec<String>) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.router.list_rules(&rule_refs))?)
        }

        pub fn list_peer_host_capability_manifests(&self) -> Result<String, FfiError> {
            map_spoke_result(ffi_block_on(self.router.list_peer_host_capability_manifests())?)
        }

        /// Reverse-invoke face (D15): route a `tools.<ns>.<tool_id>` invoke
        /// to the registered peer whose cached hello manifest advertises the
        /// exact tool capability (deterministic lowest-`peer_id` tie-break),
        /// and return the serving peer's tool `result` payload as a JSON
        /// string. The library router does all selection — this face adds no
        /// routing logic of its own; with no capable peer the terminal
        /// `Rejected { code: "CAPABILITY_PORT_MISSING", kind:
        /// Some("no_capable_peer"), wire_code: Some("no_capable_peer") }`
        /// crosses with the capability id embedded in `message`.
        ///
        /// Same boundary conventions as
        /// [`RemoteAdapterFFI::invoke_tool`]: a non-`tools.` id and
        /// malformed `arguments_json` both fail fast with
        /// `FfiError::Rejected { code: "INVALID_INPUT", .. }` before any
        /// peer selection, with zero wire traffic.
        pub fn invoke_tool(
            &self,
            capability_id: String,
            arguments_json: String,
        ) -> Result<String, FfiError> {
            let arguments: Value = parse_json_field(&arguments_json, "tool arguments")?;
            map_spoke_result(ffi_block_on(
                self.router.invoke_tool(&capability_id, arguments),
            )?)
        }
    }

    #[uniffi::export]
    pub fn new_multi_peer_router_ffi() -> Arc<MultiPeerRouterFFI> {
        Arc::new(MultiPeerRouterFFI {
            router: connect_multi_peer_router(MultiPeerRouterOptions::default()),
        })
    }
}


// ── Loopback smoke host (binding smokes) ─────────────────────────────────
#[cfg(feature = "ffi-smoke-host")]
mod loopback_smoke_host {
    use std::sync::Arc;

    use spoke_operations::FullPorts;

    use crate::core::derive_peer_id_from_ed25519_pubkey;
    use crate::test_support::loopback_oracle::{
        manifest, pubkey_client, seed_host, start_loopback_host, LoopbackHost,
        LoopbackHostOptions,
    };
    use crate::test_support::smoke_baseline_adapter::SmokeBaselineAdapter;

    use super::foreign_transport::LoopbackTransport;

    /// Reference loopback host for binding smokes (in-crate empty-store adapter,
    /// fixed test seeds). Serves the server end of a [`loopback_transport_pair`].
    #[derive(uniffi::Object)]
    pub struct LoopbackSmokeHost {
        host: LoopbackHost,
    }

    #[uniffi::export]
    impl LoopbackSmokeHost {
        /// Fixed loopback session id (`test-session-loopback-0001`).
        pub fn session_id(&self) -> String {
            self.host.session_id().to_string()
        }

        /// Close the connection (fails the client's pending recv / invokes).
        pub fn close(&self) {
            super::remote_adapter_ffi::ffi_block_on_void(async {
                self.host.close();
            });
        }
    }

    fn start_loopback_smoke_host_inner(
        server: Arc<LoopbackTransport>,
        host_seed: [u8; 32],
        host_manifest: spoke_schemas::HostCapabilityManifest,
        adapter: Arc<dyn FullPorts + Send + Sync>,
    ) -> Result<Arc<LoopbackSmokeHost>, super::remote_adapter_ffi::FfiError> {
        let transport = Arc::new(server.clone_async_inner());
        let host = super::remote_adapter_ffi::ffi_block_on(start_loopback_host(LoopbackHostOptions {
            transport,
            host_seed,
            host_manifest,
            allowlist: vec![derive_peer_id_from_ed25519_pubkey(&pubkey_client())],
            adapter,
            delay: Box::new(|_| 0),
            response_override: None,
            session_peer_ids: None,
        }))?;
        Ok(Arc::new(LoopbackSmokeHost { host }))
    }

    /// Start the reference loopback smoke host on the server end of a
    /// loopback pair. Uses the same seeds and manifests as the Rust FFI parity
    /// tests with an in-crate empty-store baseline adapter.
    #[uniffi::export]
    pub fn start_loopback_smoke_host(
        server: Arc<LoopbackTransport>,
    ) -> Arc<LoopbackSmokeHost> {
        // UniFFI export has no error slot; re-panic with the mapped FfiError message.
        start_loopback_smoke_host_inner(
            server,
            seed_host(),
            manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
            Arc::new(SmokeBaselineAdapter::default()),
        )
        .unwrap_or_else(|error| panic!("loopback smoke host start: {error}"))
    }

    /// Parametric loopback smoke host for multi-peer routing smokes: fixed
    /// client allowlist (`seed_client`), caller-supplied host seed + manifest.
    /// Uses the in-crate empty-store smoke adapter (same as Rust
    /// `multi_peer_router_ffi` loopback proofs). `ffi-smoke-host` only — not in
    /// production cdylib.
    #[uniffi::export]
    pub fn start_loopback_smoke_host_variant(
        server: Arc<LoopbackTransport>,
        host_seed: Vec<u8>,
        host_manifest_json: String,
    ) -> Result<Arc<LoopbackSmokeHost>, super::remote_adapter_ffi::FfiError> {
        let host_seed: [u8; 32] = host_seed.try_into().map_err(|_| {
            super::remote_adapter_ffi::FfiError::Dial {
                kind: "config".into(),
                message: "host seed must be exactly 32 bytes".into(),
            }
        })?;
        let host_manifest: spoke_schemas::HostCapabilityManifest =
            serde_json::from_str(&host_manifest_json).map_err(|error| {
                super::remote_adapter_ffi::FfiError::Dial {
                    kind: "config".into(),
                    message: format!("invalid host manifest JSON: {error}"),
                }
            })?;
        start_loopback_smoke_host_inner(
            server,
            host_seed,
            host_manifest,
            Arc::new(SmokeBaselineAdapter::default()),
        )
    }
}

#[cfg(feature = "remote-adapter")]
pub use remote_adapter_ffi::{connect_remote_adapter_ffi, FfiError, RemoteAdapterFFI};
#[cfg(feature = "remote-adapter")]
pub use connect_responder_ffi::{
    connect_responder_ffi, connect_responder_ffi_with_faces, ConnectResponderFFI,
};
#[cfg(feature = "remote-adapter")]
pub use multi_peer_router_ffi::{new_multi_peer_router_ffi, MultiPeerRouterFFI};
#[cfg(feature = "ffi-smoke-host")]
pub use loopback_smoke_host::{start_loopback_smoke_host, start_loopback_smoke_host_variant, LoopbackSmokeHost};

use spoke_schemas::connect::connect_hello::HostCapabilityManifest;
use spoke_schemas::connect::ConnectHello;

use crate::core::{CoreError as CoreErrorImpl, CoreInvokeError as CoreInvokeErrorImpl};

/// FFI-facing mirror of [`crate::core::CoreError`] (hello-gate / identity
/// failures). Mapped 1:1 in [`From<CoreErrorImpl>`].
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    /// The hello signature did not verify against the peer's public key (or
    /// the signature is not valid base64url / not 64 bytes).
    #[error("hello signature invalid")]
    InvalidHelloSignature,
    /// The `(peer_id, nonce)` pair was already accepted.
    #[error("hello nonce replayed")]
    NonceReplay,
    /// Handshake-level failure (peer id binding, dial binding, …).
    #[error("handshake failed: {reason}")]
    HandshakeFailed { reason: String },
    /// The hello nonce does not satisfy the wire constraints (minLength 16).
    #[error("invalid hello nonce: {message}")]
    InvalidNonce { message: String },
    /// Cryptography-level failure (invalid key bytes, base64 decoding, …).
    #[error("crypto: {message}")]
    Crypto { message: String },
    /// RFC 8785 JCS canonicalization / serialization of the signed object
    /// failed.
    #[error("JCS canonicalization failed: {message}")]
    Jcs { message: String },
    /// A capability-token proof failed validation (malformed shape, bad
    /// signature, untrusted issuer, subject/audience/expiry mismatch, or
    /// claim-rule violation).
    #[error("capability token invalid: {message}")]
    TokenInvalid { message: String },
    /// The hello's `protocol_version` does not match the core protocol
    /// version — a mixed-version peer or a downgrade attempt. Dedicated
    /// classification for version negotiation failure, distinct from other
    /// handshake faults (spec §Error mapping: `details.kind =
    /// protocol_version_mismatch`). Appended after `TokenInvalid` so the
    /// pre-existing variants keep their binding ordinals.
    #[error("protocol version mismatch: {reason}")]
    ProtocolVersionMismatch { reason: String },
}

impl From<CoreErrorImpl> for CoreError {
    fn from(error: CoreErrorImpl) -> Self {
        match error {
            CoreErrorImpl::InvalidHelloSignature => Self::InvalidHelloSignature,
            CoreErrorImpl::NonceReplay => Self::NonceReplay,
            CoreErrorImpl::HandshakeFailed { reason } => Self::HandshakeFailed { reason },
            CoreErrorImpl::ProtocolVersionMismatch { reason } => Self::ProtocolVersionMismatch { reason },
            CoreErrorImpl::InvalidNonce(message) => Self::InvalidNonce { message },
            CoreErrorImpl::Crypto(message) => Self::Crypto { message },
            CoreErrorImpl::Jcs(message) => Self::Jcs { message },
            CoreErrorImpl::TokenInvalid(message) => Self::TokenInvalid { message },
        }
    }
}

/// FFI-facing mirror of [`crate::core::CoreInvokeError`] (invoke-path
/// sequence / correlation failures). Mapped 1:1 in
/// [`From<CoreInvokeErrorImpl>`].
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreInvokeError {
    /// The session's outbound sequence space (2⁵³−1) is exhausted; the
    /// session must be closed and reopened — sequences never wrap.
    #[error("sequence space exhausted — reopen session")]
    SequenceExhausted,
    /// An inbound invoke `sequence` is not the next expected one (replay or
    /// out-of-order); the invoke must not be dispatched.
    #[error("inbound sequence {actual} is not the next expected {expected}")]
    InboundSequenceMismatch { expected: u64, actual: i64 },
    /// A response did not echo the request's `session_id` / `sequence` /
    /// `request_id`.
    #[error("request/response mismatch")]
    CorrelationMismatch,
}

impl From<CoreInvokeErrorImpl> for CoreInvokeError {
    fn from(error: CoreInvokeErrorImpl) -> Self {
        match error {
            CoreInvokeErrorImpl::SequenceExhausted => Self::SequenceExhausted,
            CoreInvokeErrorImpl::InboundSequenceMismatch { expected, actual } => {
                Self::InboundSequenceMismatch { expected, actual }
            }
            CoreInvokeErrorImpl::CorrelationMismatch => Self::CorrelationMismatch,
        }
    }
}

/// Require `bytes` to be exactly 32 bytes (an Ed25519 secret or public key).
fn ed25519_key(bytes: Vec<u8>, what: &str) -> Result<[u8; 32], CoreError> {
    let len = bytes.len();
    bytes.try_into().map_err(|_| CoreError::Crypto {
        message: format!("expected a 32-byte {what}, got {len}"),
    })
}

/// Derive the wire `peer_id` string for a 32-byte Ed25519 public key.
///
/// The result matches rust-libp2p `PeerId::to_string()` for the same key
/// (locked by the golden-vector tests).
#[uniffi::export]
pub fn derive_peer_id_from_ed25519_pubkey(pubkey: Vec<u8>) -> Result<String, CoreError> {
    let pubkey = ed25519_key(pubkey, "Ed25519 public key")?;
    Ok(crate::core::derive_peer_id_from_ed25519_pubkey(&pubkey))
}

/// Sign a hello with a raw Ed25519 secret key (32 bytes), returning the
/// signed `ConnectHello` envelope as a JSON string.
///
/// `nonce` must meet the wire floor (minLength 16). `host_json` is the
/// canonical JSON of the `HostCapabilityManifest` embedded in
/// `ConnectHello.host`.
#[uniffi::export]
pub fn sign_hello_ed25519(
    secret: Vec<u8>,
    nonce: String,
    host_json: String,
) -> Result<String, CoreError> {
    let secret = ed25519_key(secret, "Ed25519 secret key")?;
    // The FFI boundary cannot carry the typed `HostCapabilityManifest`, so
    // it crosses as JSON; a parse failure is a malformed-input handshake
    // failure (the core takes the typed manifest and never sees raw JSON).
    let manifest: HostCapabilityManifest =
        serde_json::from_str(&host_json).map_err(|e| CoreError::HandshakeFailed {
            reason: format!("invalid host manifest JSON: {e}"),
        })?;
    let hello =
        crate::core::sign_hello_ed25519(&secret, &nonce, &manifest, None).map_err(CoreError::from)?;
    // Every envelope field is serializable, so a failure here is a
    // serialization defect — mapped to the canonicalization-family variant.
    serde_json::to_string(&hello).map_err(|e| CoreError::Jcs {
        message: format!("serialize hello: {e}"),
    })
}

/// Verify a received hello against a 32-byte Ed25519 public key.
///
/// `expected_peer_id` is the authenticated remote peer; `hello_json` is the
/// JSON string of the received `ConnectHello` envelope. Fails on protocol
/// version mismatch, public-key / peer-id binding mismatch, or an invalid
/// signature.
#[uniffi::export]
pub fn verify_hello_ed25519(
    public_key: Vec<u8>,
    expected_peer_id: String,
    hello_json: String,
) -> Result<(), CoreError> {
    let public_key = ed25519_key(public_key, "Ed25519 public key")?;
    let hello: ConnectHello =
        serde_json::from_str(&hello_json).map_err(|e| CoreError::HandshakeFailed {
            reason: format!("invalid hello JSON: {e}"),
        })?;
    crate::core::verify_hello_ed25519(&public_key, &expected_peer_id, &hello, None)
        .map_err(CoreError::from)
}

/// Single-use `(peer_id, nonce)` replay store — thread-safe FFI wrapper over
/// the core store.
#[derive(uniffi::Object)]
pub struct NonceStore {
    inner: Mutex<crate::core::NonceStore>,
}

#[uniffi::export]
impl NonceStore {
    /// Creates an empty store.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(crate::core::NonceStore::new()),
        })
    }

    /// Records `(peer_id, nonce)` unless it was already accepted; returns
    /// `false` on replay. Call only after the hello passed every earlier
    /// gate (allowlist, signature) so a rejected hello is not burned.
    #[must_use]
    pub fn check_and_record(&self, peer_id: String, nonce: String) -> bool {
        // Poisoning is unreachable today (no panicking payloads), but a
        // poisoned lock must not permanently brick the FFI object.
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .check_and_record(&peer_id, &nonce)
    }
}

/// Whether `peer_id` is on the allowlist. Fails closed: an empty allowlist
/// rejects every peer.
#[uniffi::export]
#[must_use]
pub fn is_allowlisted(allowlist: Vec<String>, peer_id: String) -> bool {
    crate::core::is_allowlisted(&allowlist, &peer_id)
}

/// Outbound sequence counter — thread-safe FFI wrapper over the core
/// counter, starting at 0.
#[derive(uniffi::Object)]
pub struct OutboundSequence {
    inner: Mutex<crate::core::OutboundSequence>,
}

#[uniffi::export]
impl OutboundSequence {
    /// Creates a counter starting at 0 (the first allocate returns 0).
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(crate::core::OutboundSequence::new()),
        })
    }

    /// Assigns the next outbound sequence; on exhaustion (past the JSON-safe
    /// wire maximum) `SequenceExhausted` is returned and the counter stays
    /// exhausted — sequences never wrap. The caller must close the session.
    pub fn allocate(&self) -> Result<u64, CoreInvokeError> {
        // Poisoning is unreachable today (no panicking payloads), but a
        // poisoned lock must not permanently brick the FFI object.
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .allocate()
            .map_err(CoreInvokeError::from)
    }
}

/// Inbound sequence expectation — thread-safe FFI wrapper over the core
/// expectation, starting at 0.
#[derive(uniffi::Object)]
pub struct InboundSequence {
    inner: Mutex<crate::core::InboundSequence>,
}

#[uniffi::export]
impl InboundSequence {
    /// Creates an expectation starting at 0 (the first accepted sequence).
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(crate::core::InboundSequence::new()),
        })
    }

    /// Accepts `sequence` iff it equals the next expected inbound sequence;
    /// on acceptance the expectation advances by 1 and the new expectation
    /// is returned. A replayed or out-of-order sequence yields
    /// `InboundSequenceMismatch` and the expectation is left unchanged — the
    /// caller must reject the invoke without dispatching it.
    pub fn advance(&self, sequence: i64) -> Result<u64, CoreInvokeError> {
        // Poisoning is unreachable today (no panicking payloads), but a
        // poisoned lock must not permanently brick the FFI object.
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .advance(sequence)
            .map_err(CoreInvokeError::from)
    }
}

/// Checks that a response echoes the request's `session_id` / `sequence` /
/// `request_id` — the three echo fields, flattened to primitives.
#[uniffi::export]
pub fn check_response_correlation(
    expected_session_id: String,
    expected_sequence: u64,
    expected_request_id: String,
    actual_session_id: String,
    actual_sequence: u64,
    actual_request_id: String,
) -> Result<(), CoreInvokeError> {
    // Wire sequences are i64; a value above i64::MAX can never match a wire
    // echo, so it fails correlation.
    let expected_sequence =
        i64::try_from(expected_sequence).map_err(|_| CoreInvokeError::CorrelationMismatch)?;
    let actual_sequence =
        i64::try_from(actual_sequence).map_err(|_| CoreInvokeError::CorrelationMismatch)?;
    crate::core::check_response_correlation(
        &crate::core::Correlation {
            session_id: expected_session_id,
            sequence: expected_sequence,
            request_id: expected_request_id,
        },
        &crate::core::Correlation {
            session_id: actual_session_id,
            sequence: actual_sequence,
            request_id: actual_request_id,
        },
    )
    .map_err(CoreInvokeError::from)
}

/// Whether `op` may be dispatched in a session with
/// `negotiated_capabilities`. Fails closed: an unknown `op` has no core-table
/// requirement and is not authorized by this gate (hosts answer
/// `op_unsupported`).
#[uniffi::export]
#[must_use]
pub fn dispatch_allowed(op: String, negotiated_capabilities: Vec<String>) -> bool {
    crate::core::dispatch_allowed(&op, &negotiated_capabilities)
}

/// The capability required to dispatch `op`, per the protocol v1 core-op
/// table; `None` for product-defined ops.
#[uniffi::export]
#[must_use]
pub fn required_capability(op: String) -> Option<String> {
    crate::core::required_capability(&op).map(str::to_owned)
}

/// The connect protocol version exchanged in `ConnectHello` (protocol
/// version 1 is current).
#[uniffi::export]
#[must_use]
pub fn protocol_version() -> u64 {
    crate::core::PROTOCOL_VERSION
}

#[cfg(feature = "ffi")]
#[cfg(test)]
mod runtime_tests {
    use super::ffi_runtime;
    use std::thread;

    #[test]
    fn ffi_runtime_is_lazy_initialized_once_and_reused_across_threads() {
        let main_runtime = ffi_runtime();
        main_runtime.handle().block_on(async {});

        let main_addr = main_runtime as *const tokio::runtime::Runtime as usize;
        let handles: Vec<_> = (0..2)
            .map(|_| {
                thread::spawn(|| {
                    let thread_runtime = ffi_runtime();
                    thread_runtime.handle().block_on(async {});
                    thread_runtime as *const tokio::runtime::Runtime as usize
                })
            })
            .collect();

        for handle in handles {
            let thread_addr = handle.join().expect("thread joined");
            assert_eq!(main_addr, thread_addr);
            assert_eq!(main_addr, ffi_runtime() as *const tokio::runtime::Runtime as usize);
        }
    }
}

#[cfg(feature = "remote-adapter")]
#[cfg(test)]
mod foreign_transport_tests {
    use super::*;

    use crate::remote::transport::Transport as RemoteAsyncTransport;
    /// Rust impl of the callback [`Transport`] wrapping a loopback end — the
    /// same synchronous block-on-async surface a foreign binding uses. Sends
    /// and receives through the real in-repo loopback, so it exercises the
    /// callback → [`ForeignCallbackTransport`] bridge → async-trait path end
    /// to end (AR-2).
    struct LoopbackCallback {
        inner: crate::remote::transport::LoopbackTransport,
    }

    impl Transport for LoopbackCallback {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(Into::into)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    #[test]
    fn foreign_callback_transport_round_trips_send_recv_close_through_bridge() {
        let pair = crate::remote::transport::loopback_transport_pair();
        // Each end is bridged through the async↔callback seam: the callback
        // is a Rust impl of the FFI `Transport`, exactly what a binding
        // provides.
        let client = ForeignCallbackTransport::new(Arc::new(LoopbackCallback {
            inner: pair.client,
        }));
        let server = ForeignCallbackTransport::new(Arc::new(LoopbackCallback {
            inner: pair.server,
        }));

        ffi_runtime().handle().block_on(async {
            // client → server
            client
                .send(b"hello from client")
                .await
                .expect("client send delivers to server recv");
            let got = server.recv().await.expect("server recv");
            assert_eq!(got, b"hello from client");

            // server → client
            server
                .send(b"reply from server")
                .await
                .expect("server send delivers to client recv");
            let got = client.recv().await.expect("client recv");
            assert_eq!(got, b"reply from server");

            // Close fails the peer's pending recv fast (AR-3): fails fast at
            // the transport level, the same error the adapter receive loop
            // converts into close_session.
            server.close().await.expect("server close");
            let err = client
                .recv()
                .await
                .expect_err("client recv after peer close fails fast");
            assert_eq!(err, crate::remote::transport::TransportError::Closed);
        });
    }

    #[test]
    fn ffi_loopback_pair_smoke_round_trips_send_recv_close() {
        // The binding-facing loopback object surface: send/recv/close via the
        // shared runtime, mirroring the callback trait's block-on-async shape.
        let pair = loopback_transport_pair();
        pair.client().send(b"ping".to_vec()).expect("client send");
        let got = pair.server().recv().expect("server recv");
        assert_eq!(got, b"ping");

        pair.client().close().expect("client close");
        let err = pair.server().recv().expect_err("server recv after close");
        assert_eq!(err, TransportError::Closed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::golden::{golden, golden_pubkey, golden_seed};

    /// Golden key pair (seed bytes 1..=32) — the same fixtures as the core
    /// golden-vector tests, so these wrapper tests assert byte parity with
    /// the core surface. Loaded from the shared cross-language fixture
    /// `tests/fixtures/golden-hello.json` (SSOT); the golden signature,
    /// peer id, and manifest JSON are the fixture's pinned output bytes.

    #[test]
    fn derive_peer_id_via_ffi_matches_golden() {
        assert_eq!(
            derive_peer_id_from_ed25519_pubkey(golden_pubkey().to_vec()).expect("derives"),
            golden().peer_id
        );
    }

    #[test]
    fn derive_peer_id_rejects_wrong_key_length() {
        let err = derive_peer_id_from_ed25519_pubkey(vec![0u8; 31]).expect_err("short key");
        assert!(matches!(err, CoreError::Crypto { .. }));
        let err = derive_peer_id_from_ed25519_pubkey(vec![0u8; 33]).expect_err("long key");
        assert!(matches!(err, CoreError::Crypto { .. }));
    }

    #[test]
    fn sign_hello_via_ffi_matches_golden_signature() {
        let hello_json = sign_hello_ed25519(
            golden_seed().to_vec(),
            golden().nonce.clone(),
            golden().manifest_json.clone(),
        )
        .expect("signs");
        let hello: ConnectHello = serde_json::from_str(&hello_json).expect("hello JSON parses");
        assert_eq!(hello.peer_id.as_str(), golden().peer_id.as_str());
        assert_eq!(hello.signature.as_str(), golden().signature_b64u.as_str());
    }

    #[test]
    fn sign_verify_round_trip_via_ffi_json() {
        let hello_json = sign_hello_ed25519(
            golden_seed().to_vec(),
            golden().nonce.clone(),
            golden().manifest_json.clone(),
        )
        .expect("signs");
        verify_hello_ed25519(
            golden_pubkey().to_vec(),
            golden().peer_id.clone(),
            hello_json,
        )
        .expect("verifies");
    }

    #[test]
    fn tampered_hello_json_fails_verification_with_mapped_error() {
        let hello_json = sign_hello_ed25519(
            golden_seed().to_vec(),
            golden().nonce.clone(),
            golden().manifest_json.clone(),
        )
        .expect("signs");
        let tampered = hello_json.replace("data-store", "checker");
        let err = verify_hello_ed25519(
            golden_pubkey().to_vec(),
            golden().peer_id.clone(),
            tampered,
        )
        .expect_err("tampered host");
        assert!(matches!(err, CoreError::InvalidHelloSignature));
    }

    #[test]
    fn malformed_hello_json_fails_verification_with_mapped_error() {
        // Non-JSON input and valid JSON with the wrong shape both fail
        // serde parsing, which the wrapper maps to a handshake failure —
        // the same mapping as malformed host manifest JSON on the sign path
        // (sign_hello_ed25519 also returns HandshakeFailed for unparseable
        // JSON), so sign and verify are consistent.
        for malformed in ["not json".to_owned(), r#"{"not":"a-hello"}"#.to_owned()] {
            let err = verify_hello_ed25519(
                golden_pubkey().to_vec(),
                golden().peer_id.clone(),
                malformed,
            )
            .expect_err("malformed hello");
            assert!(matches!(err, CoreError::HandshakeFailed { .. }));
        }
    }

    #[test]
    fn mixed_version_hello_maps_to_protocol_version_mismatch_via_ffi_mirror() {
        // The standalone `verify_hello_ed25519` FFI export surfaces the
        // dedicated mirror variant (`CoreError::ProtocolVersionMismatch`) for
        // a mixed-version hello — the new `From<CoreErrorImpl>` arm (T3).
        // The version gate runs before signature verification, so the
        // mutated JSON is rejected with the dedicated kind even though the
        // (v1-signed) signature no longer matches.
        let hello_json = sign_hello_ed25519(
            golden_seed().to_vec(),
            golden().nonce.clone(),
            golden().manifest_json.clone(),
        )
        .expect("signs");
        let mut hello: serde_json::Value =
            serde_json::from_str(&hello_json).expect("hello JSON parses");
        hello["protocol_version"] = serde_json::json!(2);
        let err = verify_hello_ed25519(
            golden_pubkey().to_vec(),
            golden().peer_id.clone(),
            hello.to_string(),
        )
        .expect_err("mixed-version hello");
        assert!(
            matches!(
                &err,
                CoreError::ProtocolVersionMismatch { reason }
                    if reason.contains("unsupported protocol_version 2 (expected 1)")
            ),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn bad_nonce_and_bad_manifest_json_map_to_errors() {        let err = sign_hello_ed25519(
            golden_seed().to_vec(),
            ["short"].join("-"),
            golden().manifest_json.clone(),
        )
        .expect_err("short nonce");
        assert!(matches!(err, CoreError::InvalidNonce { .. }));

        let err = sign_hello_ed25519(
            golden_seed().to_vec(),
            golden().nonce.clone(),
            "not json".to_owned(),
        )
        .expect_err("malformed manifest");
        assert!(matches!(err, CoreError::HandshakeFailed { .. }));
    }

    #[test]
    fn nonce_store_object_rejects_replay() {
        let store = NonceStore::new();
        assert!(store.check_and_record("peer-a".to_owned(), "nonce-1".to_owned()));
        assert!(!store.check_and_record("peer-a".to_owned(), "nonce-1".to_owned()));
        // Nonce scoping is per sender peer_id.
        assert!(store.check_and_record("peer-b".to_owned(), "nonce-1".to_owned()));
    }

    #[test]
    fn allowlist_check_via_ffi_fails_closed() {
        let allowlist = vec!["peer-a".to_owned(), "peer-b".to_owned()];
        assert!(is_allowlisted(allowlist.clone(), "peer-a".to_owned()));
        assert!(!is_allowlisted(allowlist, "peer-c".to_owned()));
        assert!(!is_allowlisted(Vec::new(), "peer-a".to_owned()));
    }

    #[test]
    fn sequence_objects_allocate_and_advance() {
        let outbound = OutboundSequence::new();
        assert_eq!(outbound.allocate().expect("first"), 0);
        assert_eq!(outbound.allocate().expect("second"), 1);

        let inbound = InboundSequence::new();
        assert_eq!(inbound.advance(0).expect("first"), 1);
        let err = inbound.advance(0).expect_err("replay");
        assert!(matches!(
            err,
            CoreInvokeError::InboundSequenceMismatch {
                expected: 1,
                actual: 0
            }
        ));
    }

    #[test]
    fn outbound_sequence_exhaustion_maps_through_wrapper() {
        // Position the core counter at the wire maximum via the test-only
        // setter (no 2^53 allocations), then drive exhaustion through the
        // FFI wrapper to exercise the error mapping end to end.
        let mut core_seq = crate::core::OutboundSequence::new();
        core_seq.set_next(crate::core::MAX_SEQUENCE);
        let outbound = OutboundSequence {
            inner: Mutex::new(core_seq),
        };
        assert_eq!(
            outbound.allocate().expect("last valid"),
            crate::core::MAX_SEQUENCE
        );
        let err = outbound.allocate().expect_err("exhausted");
        assert!(matches!(err, CoreInvokeError::SequenceExhausted));
        // Still exhausted — no wrap-around.
        let err = outbound.allocate().expect_err("still exhausted");
        assert!(matches!(err, CoreInvokeError::SequenceExhausted));
    }

    #[test]
    fn correlation_check_via_flattened_primitives() {
        check_response_correlation(
            "sess-1".to_owned(),
            0,
            "req-1".to_owned(),
            "sess-1".to_owned(),
            0,
            "req-1".to_owned(),
        )
        .expect("exact echo passes");

        let err = check_response_correlation(
            "sess-1".to_owned(),
            0,
            "req-1".to_owned(),
            "sess-1".to_owned(),
            1,
            "req-1".to_owned(),
        )
        .expect_err("sequence mismatch");
        assert!(matches!(err, CoreInvokeError::CorrelationMismatch));
    }

    #[test]
    fn correlation_sequences_above_i64_max_fail_guarded() {
        // Wire sequences are i64; a u64 above i64::MAX can never match a
        // wire echo, so the guard fails correlation on either side.
        let over_i64 = i64::MAX as u64 + 1;
        let err = check_response_correlation(
            "sess-1".to_owned(),
            over_i64,
            "req-1".to_owned(),
            "sess-1".to_owned(),
            0,
            "req-1".to_owned(),
        )
        .expect_err("expected sequence above i64::MAX");
        assert!(matches!(err, CoreInvokeError::CorrelationMismatch));

        let err = check_response_correlation(
            "sess-1".to_owned(),
            0,
            "req-1".to_owned(),
            "sess-1".to_owned(),
            over_i64,
            "req-1".to_owned(),
        )
        .expect_err("actual sequence above i64::MAX");
        assert!(matches!(err, CoreInvokeError::CorrelationMismatch));
    }

    #[test]
    fn dispatch_gate_required_capability_and_protocol_version() {
        assert!(dispatch_allowed(
            "check".to_owned(),
            vec!["spoke-baseline".to_owned()]
        ));
        assert!(!dispatch_allowed(
            "check".to_owned(),
            vec!["l2-computable".to_owned()]
        ));
        assert!(!dispatch_allowed(
            "custom-op".to_owned(),
            vec!["spoke-baseline".to_owned()]
        ));
        assert_eq!(
            required_capability("check".to_owned()).as_deref(),
            Some("spoke-baseline")
        );
        assert_eq!(
            required_capability("project".to_owned()).as_deref(),
            Some("l2-computable")
        );
        assert_eq!(required_capability("custom-op".to_owned()), None);
        assert_eq!(protocol_version(), 1);
    }
}


#[cfg(all(test, feature = "remote-adapter"))]
mod remote_adapter_ffi_tests {
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::thread;

    use serde_json::json;
    use spoke_fixture_toy_world::ToyWorldAdapter;
    use spoke_operations::spoke_ok;
    use spoke_schemas::KnowledgeEntry;

    use crate::remote::{connect_responder, ConnectResponderOptions};

    use crate::core::derive_peer_id_from_ed25519_pubkey;
    use crate::core::golden::{golden, golden_pubkey, golden_seed};
    use crate::remote::transport::Transport as RemoteAsyncTransport;

    use crate::test_support::loopback_oracle::{
        dial, fresh_entry, manifest, pubkey_client, pubkey_host, seed_client, seed_host,
        start_loopback_host, DialOptions, LoopbackHostOptions,
    };
    use super::foreign_transport::{ForeignCallbackTransport, Transport, TransportError};
    use super::remote_adapter_ffi::{
        connect_remote_adapter_ffi, FfiError, RemoteAdapterFFI,
    };
    use super::ffi_runtime;

    struct LoopbackCallback {
        inner: crate::remote::transport::LoopbackTransport,
    }

    impl Transport for LoopbackCallback {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(Into::into)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    fn client_manifest_json() -> String {
        serde_json::to_string(&manifest("test-client", &["spoke-baseline", "spoke-knowledge"])).expect("manifest")
    }

    /// Callback transport that signals once after the first post-dial `send` succeeds
    /// (invoke request on the wire, waiting for host response).
    struct InvokeInFlightCallback {
        inner: crate::remote::transport::LoopbackTransport,
        in_flight_tx: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    }

    impl Transport for InvokeInFlightCallback {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            let result = ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into);
            if result.is_ok() {
                if let Some(tx) = self.in_flight_tx.lock().expect("in-flight tx lock").take() {
                    let _ = tx.send(());
                }
            }
            result
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(Into::into)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    /// Callback transport that rewrites the responder hello's
    /// `protocol_version` to 2 on its first `recv` — a mixed-version peer on
    /// the wire. The version gate runs before signature verification
    /// (`verify_hello_ed25519` step 1), so the mutated JSON still surfaces
    /// the dedicated `protocol_version_mismatch` kind even though
    /// re-serializing the object invalidates its v1 signature.
    struct VersionMismatchHelloCallback {
        inner: crate::remote::transport::LoopbackTransport,
        rewritten: Mutex<bool>,
    }

    impl Transport for VersionMismatchHelloCallback {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            let bytes = ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(TransportError::from)?;
            if !*self.rewritten.lock().expect("rewritten lock") {
                *self.rewritten.lock().expect("rewritten lock") = true;
                let mut hello: spoke_schemas::connect::ConnectHello =
                    serde_json::from_slice(&bytes).expect("responder hello parses");
                hello.protocol_version = std::num::NonZeroU64::new(2).expect("non-zero");
                return Ok(serde_json::to_vec(&hello).expect("mutated hello serializes"));
            }
            Ok(bytes)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    fn dial_ffi(client: crate::remote::transport::LoopbackTransport) -> Arc<RemoteAdapterFFI> {
        let callback = Box::new(LoopbackCallback { inner: client });
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());
        connect_remote_adapter_ffi(
            callback,
            seed_client().to_vec(),
            client_manifest_json(),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            None,
        )
        .expect("ffi dial")
    }

    #[test]
    fn connect_remote_adapter_ffi_rejects_allowlist_miss() {
        let pair = crate::remote::transport::loopback_transport_pair();
        let callback = Box::new(LoopbackCallback { inner: pair.client });
        let err = match connect_remote_adapter_ffi(
            callback,
            seed_client().to_vec(),
            client_manifest_json(),
            pubkey_host().to_vec(),
            vec![],
            None,
        ) {
            Err(err) => err,
            Ok(_) => panic!("empty allowlist fails closed"),
        };
        assert!(matches!(err, FfiError::Dial { kind, .. } if kind == "config"));
    }

    #[test]
    fn connect_remote_adapter_ffi_rejects_invalid_local_manifest_json() {
        let pair = crate::remote::transport::loopback_transport_pair();
        let callback = Box::new(LoopbackCallback { inner: pair.client });
        let err = match connect_remote_adapter_ffi(
            callback,
            seed_client().to_vec(),
            "{ not json".to_string(),
            pubkey_host().to_vec(),
            vec![derive_peer_id_from_ed25519_pubkey(&pubkey_host())],
            None,
        ) {
            Err(err) => err,
            Ok(_) => panic!("invalid manifest JSON must fail at dial"),
        };
        assert!(matches!(err, FfiError::Dial { kind, .. } if kind == "config"));
    }


    #[test]
    fn remote_adapter_ffi_put_get_round_trip_and_session_info() {
        let (async_client, host) = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            dial(host_adapter, DialOptions::default()).await
        });
        let ffi = RemoteAdapterFFI::from_adapter(async_client);

        assert_eq!(ffi.state(), "Established");
        assert_eq!(ffi.session_id().as_deref(), Some(host.session_id()));
        assert_eq!(
            ffi.remote_peer_id().as_deref(),
            Some(derive_peer_id_from_ed25519_pubkey(&pubkey_host()).as_str())
        );
        let remote_manifest = ffi.remote_manifest().expect("remote manifest json");
        let manifest: serde_json::Value = serde_json::from_str(&remote_manifest).expect("json");
        assert_eq!(manifest.get("host_id").and_then(|v| v.as_str()), Some("test-host"));

        let entry = fresh_entry("kb_ffi_cartographer", "FFI Cartographer");
        let entry_json = serde_json::to_string(&entry).expect("entry json");
        let put_json = ffi
            .put_knowledge_entry(entry_json, None)
            .expect("put succeeds");
        let put_entry: KnowledgeEntry = serde_json::from_str(&put_json).expect("put entry");
        assert_eq!(put_entry.entry_id.as_str(), "kb_ffi_cartographer");

        let get_json = ffi
            .get_knowledge_entry("kb_ffi_cartographer".to_string())
            .expect("get succeeds");
        let got: KnowledgeEntry = serde_json::from_str(&get_json).expect("get entry");
        assert_eq!(got.entry_id.as_str(), "kb_ffi_cartographer");

        host.close();
    }

    #[test]
    fn connect_remote_adapter_ffi_dials_over_foreign_callback_transport() {
        let (client, host) = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            let pair = crate::remote::transport::loopback_transport_pair();
            let host = crate::test_support::loopback_oracle::start_loopback_host(
                crate::test_support::loopback_oracle::LoopbackHostOptions {
                    transport: Arc::new(pair.server),
                    host_seed: seed_host(),
                    host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                    allowlist: vec![derive_peer_id_from_ed25519_pubkey(
                        &crate::test_support::loopback_oracle::pubkey_client(),
                    )],
                    adapter: Arc::new(host_adapter),
                    delay: Box::new(|_| 0),
                    response_override: None,
                    session_peer_ids: None,
                },
            )
            .await;

            (pair.client, host)
        });
        let ffi = dial_ffi(client);

        assert_eq!(ffi.state(), "Established");
        assert_eq!(
            ffi.remote_peer_id().as_deref(),
            Some(derive_peer_id_from_ed25519_pubkey(&pubkey_host()).as_str())
        );

        let entry = fresh_entry("kb_ffi_callback", "Callback Cartographer");
        let entry_json = serde_json::to_string(&entry).expect("entry json");
        ffi.put_knowledge_entry(entry_json, None)
            .expect("put over ffi dial");
        ffi.get_knowledge_entry("kb_ffi_callback".to_string())
            .expect("get over ffi dial");
        ffi.close();
        drop(host);
    }

    #[test]
    fn remote_adapter_ffi_close_rejects_port_calls_with_session_closed() {
        let (async_client, host) = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            dial(host_adapter, DialOptions::default()).await
        });
        let ffi = RemoteAdapterFFI::from_adapter(async_client);
        ffi.close();
        assert_eq!(ffi.state(), "Closed");
        let err = ffi
            .get_knowledge_entry("kb_tw_mira".to_string())
            .expect_err("post-close port call rejects");
        assert!(matches!(
            err,
            FfiError::Rejected { code, kind: Some(kind), .. }
                if code == "INTERNAL_ERROR" && kind == "session_closed"
        ));
        host.close();
    }

    #[test]
    fn remote_adapter_ffi_close_closes_loopback_transport() {
        let pair = crate::remote::transport::loopback_transport_pair();
        let peer_client = pair.client.clone();
        let peer_server = pair.server.clone();
        let host = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            start_loopback_host(LoopbackHostOptions {
                transport: Arc::new(pair.server),
                host_seed: seed_host(),
                host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                allowlist: vec![derive_peer_id_from_ed25519_pubkey(&pubkey_client())],
                adapter: Arc::new(host_adapter),
                delay: Box::new(|_| 0),
                response_override: None,
                session_peer_ids: None,
            })
            .await
        });
        let ffi = dial_ffi(pair.client);
        assert_eq!(ffi.state(), "Established");
        ffi.close();
        assert_eq!(ffi.state(), "Closed");

        let client_recv = ffi_runtime().block_on(peer_client.recv());
        assert!(
            matches!(
                client_recv,
                Err(crate::remote::transport::TransportError::Closed)
            ),
            "client transport should report closed after ffi close: {client_recv:?}"
        );
        let server_recv = ffi_runtime().block_on(peer_server.recv());
        assert!(
            matches!(
                server_recv,
                Err(crate::remote::transport::TransportError::Closed)
            ),
            "server transport should report closed after ffi close: {server_recv:?}"
        );
        host.close();
    }


    #[test]
    fn remote_adapter_ffi_concurrent_invokes_from_os_threads() {
        let (async_client, host) = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            dial(host_adapter, DialOptions::default()).await
        });
        let ffi = Arc::new(RemoteAdapterFFI::from_adapter(async_client));

        let handles: Vec<_> = (0..2)
            .map(|_| {
                let ffi = Arc::clone(&ffi);
                thread::spawn(move || {
                    ffi.get_knowledge_entry("kb_tw_mira".to_string())
                        .expect("concurrent get")
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("thread join");
        }
        host.close();
    }

    // ── D7 parity gate: async adapter ↔ FFI error surface (AR-5) ───────────

    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use serde_json::Value;
    use spoke_operations::{KnowledgeEntryPort, SpokeReject, SpokeRejectCode, SpokeResult};

    use crate::remote::{
        connect_remote_adapter, loopback_transport_pair, RemoteAdapter, RemoteAdapterError,
        RemoteAdapterOptions, RemoteIdentity,
    };
    use crate::test_support::loopback_oracle::LoopbackHost;

    struct AsyncCallbackTransport {
        inner: Arc<dyn RemoteAsyncTransport>,
    }

    impl Transport for AsyncCallbackTransport {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(Into::into)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    struct TamperCallbackTransport {
        inner: Arc<dyn RemoteAsyncTransport>,
        outbound: Option<Arc<dyn Fn(Value) -> Option<Value> + Send + Sync>>,
    }

    #[async_trait]
    impl RemoteAsyncTransport for TamperCallbackTransport {
        async fn send(&self, envelope: &[u8]) -> Result<(), crate::remote::transport::TransportError> {
            let Some(mutate) = self.outbound.as_ref() else {
                return self.inner.send(envelope).await;
            };
            let doc: Value = serde_json::from_slice(envelope)
                .map_err(|_| crate::remote::transport::TransportError::Closed)?;
            match mutate(doc) {
                Some(mutated) => {
                    let bytes = serde_json::to_vec(&mutated)
                        .map_err(|_| crate::remote::transport::TransportError::Closed)?;
                    self.inner.send(&bytes).await
                }
                None => self.inner.send(envelope).await,
            }
        }

        async fn recv(&self) -> Result<Vec<u8>, crate::remote::transport::TransportError> {
            self.inner.recv().await
        }

        async fn close(&self) -> Result<(), crate::remote::transport::TransportError> {
            self.inner.close().await
        }
    }

    struct FailSendAfter {
        inner: Arc<dyn RemoteAsyncTransport>,
        count: AtomicUsize,
        fail_after: usize,
    }

    #[async_trait]
    impl RemoteAsyncTransport for FailSendAfter {
        async fn send(&self, envelope: &[u8]) -> Result<(), crate::remote::transport::TransportError> {
            let n = self.count.fetch_add(1, Ordering::SeqCst);
            if n >= self.fail_after {
                return Err(crate::remote::transport::TransportError::Io(
                    "injected transport send failure".into(),
                ));
            }
            self.inner.send(envelope).await
        }

        async fn recv(&self) -> Result<Vec<u8>, crate::remote::transport::TransportError> {
            self.inner.recv().await
        }

        async fn close(&self) -> Result<(), crate::remote::transport::TransportError> {
            self.inner.close().await
        }
    }

    struct HangingRecvTransport {
        state: Arc<HangingRecvState>,
    }

    struct HangingRecvState {
        closed: std::sync::atomic::AtomicBool,
        parked: Mutex<Vec<std::thread::Thread>>,
    }

    impl HangingRecvTransport {
        fn new() -> Self {
            Self {
                state: Arc::new(HangingRecvState {
                    closed: std::sync::atomic::AtomicBool::new(false),
                    parked: Mutex::new(Vec::new()),
                }),
            }
        }

        fn parked_thread_count(&self) -> usize {
            self.state.parked.lock().expect("parked lock").len()
        }
    }

    struct HangingRecvTransportHolder(Arc<HangingRecvTransport>);

    impl Transport for HangingRecvTransportHolder {
        fn send(&self, _envelope: Vec<u8>) -> Result<(), TransportError> {
            self.0.send(_envelope)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            self.0.recv()
        }

        fn close(&self) -> Result<(), TransportError> {
            self.0.close()
        }
    }

    impl Transport for HangingRecvTransport {
        fn send(&self, _envelope: Vec<u8>) -> Result<(), TransportError> {
            Ok(())
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            if self.state.closed.load(std::sync::atomic::Ordering::Acquire) {
                return Err(TransportError::Closed);
            }
            let current = std::thread::current();
            self.state
                .parked
                .lock()
                .expect("parked lock")
                .push(current);
            if self.state.closed.load(std::sync::atomic::Ordering::Acquire) {
                return Err(TransportError::Closed);
            }
            std::thread::park();
            if self.state.closed.load(std::sync::atomic::Ordering::Acquire) {
                Err(TransportError::Closed)
            } else {
                unreachable!("parked recv should not return without close")
            }
        }

        fn close(&self) -> Result<(), TransportError> {
            self.state
                .closed
                .store(true, std::sync::atomic::Ordering::Release);
            let parked = std::mem::take(&mut *self.state.parked.lock().expect("parked lock"));
            for thread in parked {
                thread.unpark();
            }
            Ok(())
        }
    }

    struct HangingAsyncRecvTransport;

    #[async_trait]
    impl RemoteAsyncTransport for HangingAsyncRecvTransport {
        async fn send(&self, _envelope: &[u8]) -> Result<(), crate::remote::transport::TransportError> {
            Ok(())
        }

        async fn recv(&self) -> Result<Vec<u8>, crate::remote::transport::TransportError> {
            std::future::pending().await
        }

        async fn close(&self) -> Result<(), crate::remote::transport::TransportError> {
            Ok(())
        }
    }

    fn reject_kind(result: &SpokeResult<KnowledgeEntry>) -> Option<&str> {
        match result {
            SpokeResult::Reject(reject) => reject
                .details
                .as_ref()
                .and_then(|details| details.get("kind"))
                .and_then(Value::as_str),
            SpokeResult::Ok(_) => None,
        }
    }

    fn reject_wire_code(result: &SpokeResult<KnowledgeEntry>) -> Option<&str> {
        match result {
            SpokeResult::Reject(reject) => reject
                .details
                .as_ref()
                .and_then(|details| details.get("wire_code"))
                .and_then(Value::as_str),
            SpokeResult::Ok(_) => None,
        }
    }

    fn assert_ffi_matches_spoke_reject(label: &str, ffi_err: FfiError, reject: &SpokeReject) {
        match ffi_err {
            FfiError::Rejected {
                code,
                kind,
                wire_code,
                ..
            } => {
                assert_eq!(code, reject.code.as_str(), "{label}: code");
                let expected_kind = reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let expected_wire = reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("wire_code"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                assert_eq!(kind, expected_kind, "{label}: kind");
                assert_eq!(wire_code, expected_wire, "{label}: wire_code");
            }
            other => panic!("expected Rejected, got {other:?}"),
        }
    }

    /// One invoke-phase parity case (I-000183): the same stimulus must reject
    /// with the same code/kind/wire_code on the async adapter and the FFI
    /// surface. `fresh_pair` rows dial twice because the transport mutant they
    /// inject (or the failure it induces) is single-use.
    struct InvokeParityCase {
        label: &'static str,
        dial: fn() -> DialOptions,
        fresh_pair: bool,
        kind: Option<&'static str>,
        wire_code: Option<&'static str>,
        code: Option<SpokeRejectCode>,
        invoke_async: fn(&Arc<RemoteAdapter>) -> SpokeResult<KnowledgeEntry>,
        invoke_ffi: fn(&Arc<RemoteAdapterFFI>) -> FfiError,
    }

    fn dial_parity_pair(
        options: DialOptions,
    ) -> (Arc<RemoteAdapter>, Arc<RemoteAdapterFFI>, LoopbackHost) {
        let (client, host) = ffi_runtime().block_on(async {
            dial(ToyWorldAdapter::with_committed_fixtures(), options).await
        });
        let ffi = RemoteAdapterFFI::from_adapter(Arc::clone(&client));
        (client, ffi, host)
    }

    fn reject_code(result: &SpokeResult<KnowledgeEntry>) -> Option<SpokeRejectCode> {
        match result {
            SpokeResult::Reject(reject) => Some(reject.code),
            SpokeResult::Ok(_) => None,
        }
    }

    fn assert_invoke_parity(case: &InvokeParityCase) {
        let (async_result, ffi_err) = if case.fresh_pair {
            // Each side dials its own adapter: the injected mutant is
            // single-use, so reusing one session would poison the second half.
            // The FFI leg goes through the callback transport bridge so that a
            // callback-layer mapping regression still fails this gate.
            let (client, _, host) = dial_parity_pair((case.dial)());
            let async_result = (case.invoke_async)(&client);
            host.close();
            let (ffi, host) = dial_ffi_with((case.dial)());
            let ffi_err = (case.invoke_ffi)(&ffi);
            host.close();
            (async_result, ffi_err)
        } else {
            let (client, ffi, host) = dial_parity_pair((case.dial)());
            let async_result = (case.invoke_async)(&client);
            let ffi_err = (case.invoke_ffi)(&ffi);
            host.close();
            (async_result, ffi_err)
        };
        let SpokeResult::Reject(reject) = &async_result else {
            panic!("{}: async invoke must reject: {async_result:?}", case.label);
        };
        assert_ffi_matches_spoke_reject(case.label, ffi_err, reject);
        if let Some(kind) = case.kind {
            assert_eq!(reject_kind(&async_result), Some(kind), "{}: kind", case.label);
        }
        if let Some(wire_code) = case.wire_code {
            assert_eq!(
                reject_wire_code(&async_result),
                Some(wire_code),
                "{}: wire_code",
                case.label
            );
        }
        if let Some(code) = case.code {
            assert_eq!(reject_code(&async_result), Some(code), "{}: code", case.label);
        }
    }

    fn dial_ffi_with(options: DialOptions) -> (Arc<RemoteAdapterFFI>, LoopbackHost) {
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let pair = loopback_transport_pair();
        let (client, host) = ffi_runtime().block_on(async {
            let host = start_loopback_host(LoopbackHostOptions {
                transport: Arc::new(pair.server),
                host_seed: seed_host(),
                host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                allowlist: options
                    .host_allowlist
                    .clone()
                    .unwrap_or_else(|| vec![peer_id_client.clone()]),
                adapter: Arc::new(ToyWorldAdapter::default()),
                delay: options
                    .host_delay
                    .unwrap_or_else(|| Box::new(|_| 0)),
                response_override: options.host_response_override,
                session_peer_ids: None,
            })
            .await;
            let client = match options.client_transport {
                Some(wrap) => wrap(Arc::new(pair.client)),
                None => Arc::new(pair.client) as Arc<dyn RemoteAsyncTransport>,
            };
            (client, host)
        });
        let callback = Box::new(AsyncCallbackTransport { inner: client });
        let manifest_json = serde_json::to_string(
            &options
                .client_manifest
                .unwrap_or_else(|| manifest("test-client", &["spoke-baseline", "spoke-knowledge"])),
        )
        .expect("manifest");
        let ffi = connect_remote_adapter_ffi(
            callback,
            seed_client().to_vec(),
            manifest_json,
            pubkey_host().to_vec(),
            options
                .allowlist
                .unwrap_or_else(|| vec![peer_id_host.clone()]),
            options.invoke_timeout_ms,
        )
        .expect("ffi dial");
        (ffi, host)
    }

    #[test]
    fn ffi_error_parity_invoke_phase_table() {
        for case in &[
            InvokeParityCase {
                label: "invoke_timeout",
                // The invoke timeout also gates the dial handshake, so keep it
                // well above the handshake's worst-case latency under
                // parallel-suite load (a 20ms budget here flakes the dial with
                // "server hello timed out").
                dial: || DialOptions {
                    invoke_timeout_ms: Some(100),
                    host_delay: Some(Box::new(|_| 200)),
                    ..Default::default()
                },
                fresh_pair: false,
                kind: Some("timeout"),
                wire_code: None,
                code: None,
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_tw_mira"))
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "session_closed_mid_flight",
                dial: || DialOptions {
                    host_delay: Some(Box::new(|_| 100)),
                    ..Default::default()
                },
                fresh_pair: false,
                kind: None,
                wire_code: None,
                code: None,
                invoke_async: |client| {
                    let async_pending = client.get_knowledge_entry("kb_tw_mira");
                    ffi_runtime().block_on(async {
                        tokio::task::yield_now().await;
                    });
                    client.close();
                    ffi_runtime().block_on(async_pending)
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "transport_io_on_invoke",
                dial: || DialOptions {
                    client_transport: Some(Box::new(
                        |client_end: Arc<dyn RemoteAsyncTransport>| {
                            Arc::new(FailSendAfter {
                                inner: client_end,
                                count: AtomicUsize::new(0),
                                fail_after: 1,
                            }) as Arc<dyn RemoteAsyncTransport>
                        },
                    )),
                    ..Default::default()
                },
                fresh_pair: true,
                kind: Some("transport"),
                wire_code: None,
                code: None,
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_tw_mira"))
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "correlation_mismatch",
                dial: || DialOptions {
                    host_response_override: Some(Box::new(
                        |request: &spoke_schemas::connect::connect_invoke_request::ConnectInvokeRequest| {
                            Some(json!({
                                "session_id": request.session_id,
                                "sequence": request.sequence + 1,
                                "request_id": request.request_id,
                                "payload": {},
                                "extensions": {},
                            }))
                        },
                    )),
                    ..Default::default()
                },
                fresh_pair: true,
                kind: Some("correlation_mismatch"),
                wire_code: None,
                code: None,
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_tw_mira"))
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "dispatch_deny_op_unsupported",
                dial: || DialOptions {
                    // No spoke-knowledge ⇒ negotiated set is
                    // ["spoke-baseline"] ⇒ the host dispatch gate denies
                    // the knowledge op.
                    client_manifest: Some(manifest("test-client", &["spoke-baseline"])),
                    ..Default::default()
                },
                fresh_pair: false,
                kind: None,
                wire_code: Some("op_unsupported"),
                code: None,
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_tw_mira"))
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "envelope_auth_missing",
                dial: || DialOptions {
                    client_transport: Some(Box::new(
                        |client_end: Arc<dyn RemoteAsyncTransport>| {
                            Arc::new(TamperCallbackTransport {
                                inner: client_end,
                                outbound: Some(Arc::new(|doc| {
                                    if doc.get("op").is_some() {
                                        let mut doc = doc;
                                        if let Some(object) = doc.as_object_mut() {
                                            object.remove("signature");
                                        }
                                        return Some(doc);
                                    }
                                    None
                                })),
                            }) as Arc<dyn RemoteAsyncTransport>
                        },
                    )),
                    ..Default::default()
                },
                fresh_pair: true,
                kind: Some("envelope_auth_missing"),
                wire_code: None,
                code: None,
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_tw_mira"))
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "envelope_auth_invalid",
                dial: || DialOptions {
                    client_transport: Some(Box::new(
                        |client_end: Arc<dyn RemoteAsyncTransport>| {
                            Arc::new(TamperCallbackTransport {
                                inner: client_end,
                                outbound: Some(Arc::new(|doc| {
                                    if doc.get("op").is_some() {
                                        let mut doc = doc;
                                        doc["payload"]["tampered"] = json!(true);
                                        return Some(doc);
                                    }
                                    None
                                })),
                            }) as Arc<dyn RemoteAsyncTransport>
                        },
                    )),
                    ..Default::default()
                },
                fresh_pair: true,
                kind: Some("envelope_auth_invalid"),
                wire_code: None,
                code: None,
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_tw_mira"))
                },
                invoke_ffi: |ffi| match ffi.get_knowledge_entry("kb_tw_mira".to_string()) {
                    Err(err) => err,
                    Ok(_) => panic!("ffi invoke must reject"),
                },
            },
            InvokeParityCase {
                label: "application_revision_conflict",
                dial: DialOptions::default,
                fresh_pair: false,
                kind: None,
                wire_code: None,
                code: Some(SpokeRejectCode::RevisionConflict),
                invoke_async: |client| {
                    // `kb_tw_mira` is already present in committed fixtures;
                    // create-without-revision must reject.
                    let duplicate = fresh_entry("kb_tw_mira", "Duplicate Mira");
                    ffi_runtime().block_on(client.put_knowledge_entry(duplicate, None))
                },
                invoke_ffi: |ffi| {
                    let duplicate = fresh_entry("kb_tw_mira", "Duplicate Mira");
                    let duplicate_json = serde_json::to_string(&duplicate).expect("entry json");
                    match ffi.put_knowledge_entry(duplicate_json, None) {
                        Err(err) => err,
                        Ok(_) => panic!("ffi invoke must reject"),
                    }
                },
            },
            InvokeParityCase {
                label: "knowledge_entry_not_found",
                dial: DialOptions::default,
                fresh_pair: false,
                kind: None,
                wire_code: None,
                code: Some(SpokeRejectCode::KnowledgeEntryNotFound),
                invoke_async: |client| {
                    ffi_runtime().block_on(client.get_knowledge_entry("kb_ffi_missing_entry"))
                },
                invoke_ffi: |ffi| {
                    match ffi.get_knowledge_entry("kb_ffi_missing_entry".to_string()) {
                        Err(err) => err,
                        Ok(value) => panic!("ffi invoke must reject, got {value}"),
                    }
                },
            },
        ] {
            assert_invoke_parity(case);
        }
    }

    #[test]
    fn ffi_error_parity_dial_handshake_when_host_rejects_hello() {
        let other_peer = derive_peer_id_from_ed25519_pubkey(&[0x20u8; 32]);
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());
        let async_err = ffi_runtime().block_on(async {
            let pair = loopback_transport_pair();
            let host = start_loopback_host(LoopbackHostOptions {
                transport: Arc::new(pair.server),
                host_seed: seed_host(),
                host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                allowlist: vec![other_peer.clone()],
                adapter: Arc::new(ToyWorldAdapter::default()),
                delay: Box::new(|_| 0),
                response_override: None,
                session_peer_ids: None,
            })
            .await;
            let err = match connect_remote_adapter(RemoteAdapterOptions {
                transport: Arc::new(pair.client),
                local_identity: RemoteIdentity {
                    seed: seed_client(),
                },
                local_manifest: manifest("test-client", &["spoke-baseline", "spoke-knowledge"]),
                remote_pubkey: pubkey_host(),
                allowlist: vec![peer_id_host.clone()],
                invoke_timeout_ms: Some(2000),
                capability_token: None,
            })
            .await
            {
                Err(error) => error,
                Ok(_) => panic!("async dial must fail handshake"),
            };
            host.close();
            err
        });
        let pair = loopback_transport_pair();
        let host = ffi_runtime().block_on(async {
            start_loopback_host(LoopbackHostOptions {
                transport: Arc::new(pair.server),
                host_seed: seed_host(),
                host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                allowlist: vec![other_peer],
                adapter: Arc::new(ToyWorldAdapter::default()),
                delay: Box::new(|_| 0),
                response_override: None,
                session_peer_ids: None,
            })
            .await
        });
        let ffi_err = match connect_remote_adapter_ffi(
            Box::new(LoopbackCallback {
                inner: pair.client,
            }),
            seed_client().to_vec(),
            serde_json::to_string(&manifest("test-client", &["spoke-baseline", "spoke-knowledge"])).expect("manifest"),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            Some(2000),
        ) {
            Err(error) => error,
            Ok(_) => panic!("ffi dial must fail handshake"),
        };
        assert!(matches!(async_err, RemoteAdapterError::Handshake(_)));
        assert!(matches!(ffi_err, FfiError::Dial { kind, .. } if kind == "handshake"));
        host.close();
    }

    #[test]
    fn connect_remote_adapter_ffi_dial_surfaces_protocol_version_mismatch_kind() {
        // A mixed-version responder hello (protocol_version != core) must
        // surface the DEDICATED FFI dial kind — `FfiError::Dial { kind:
        // "protocol_version_mismatch" }` — not the generic
        // `Dial { kind: "handshake" }` (D7 last row, plan T3). The version
        // gate runs before signature verification, so the dial rejects the
        // wrong-version hello even though the mutated object no longer
        // carries a valid v1 signature.
        let pair = crate::remote::transport::loopback_transport_pair();
        let host = ffi_runtime().block_on(async {
            start_loopback_host(LoopbackHostOptions {
                transport: Arc::new(pair.server),
                host_seed: seed_host(),
                host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                allowlist: vec![derive_peer_id_from_ed25519_pubkey(&pubkey_client())],
                adapter: Arc::new(ToyWorldAdapter::default()),
                delay: Box::new(|_| 0),
                response_override: None,
                session_peer_ids: None,
            })
            .await
        });
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());
        let ffi_err = match connect_remote_adapter_ffi(
            Box::new(VersionMismatchHelloCallback {
                inner: pair.client,
                rewritten: Mutex::new(false),
            }),
            seed_client().to_vec(),
            client_manifest_json(),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            Some(2000),
        ) {
            Err(error) => error,
            Ok(_) => panic!("mixed-version responder hello must fail the ffi dial"),
        };
        assert!(
            matches!(&ffi_err, FfiError::Dial { kind, .. } if kind == "protocol_version_mismatch"),
            "unexpected ffi dial error: {ffi_err:?}"
        );
        host.close();
    }

    #[test]
    fn ffi_error_parity_dial_timeout_on_never_responding_server() {
        let async_err = ffi_runtime().block_on(async {
            match connect_remote_adapter(RemoteAdapterOptions {
                transport: Arc::new(HangingAsyncRecvTransport),
                local_identity: RemoteIdentity {
                    seed: seed_client(),
                },
                local_manifest: manifest("test-client", &["spoke-baseline", "spoke-knowledge"]),
                remote_pubkey: pubkey_host(),
                allowlist: vec![derive_peer_id_from_ed25519_pubkey(&pubkey_host())],
                invoke_timeout_ms: Some(50),
                capability_token: None,
            })
            .await
            {
                Err(error) => error,
                Ok(_) => panic!("async dial must timeout"),
            }
        });
        let hanging = Arc::new(HangingRecvTransport::new());
        let ffi_err = match connect_remote_adapter_ffi(
            Box::new(HangingRecvTransportHolder(Arc::clone(&hanging))),
            seed_client().to_vec(),
            serde_json::to_string(&manifest("test-client", &["spoke-baseline", "spoke-knowledge"])).expect("manifest"),
            pubkey_host().to_vec(),
            vec![derive_peer_id_from_ed25519_pubkey(&pubkey_host())],
            Some(50),
        ) {
            Err(error) => error,
            Ok(_) => panic!("ffi dial must timeout"),
        };
        assert!(matches!(async_err, RemoteAdapterError::Timeout(_)));
        assert!(matches!(ffi_err, FfiError::Dial { kind, .. } if kind == "timeout"));
        hanging.close().expect("close unparks blocked recv");
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(
            hanging.parked_thread_count(),
            0,
            "HangingRecvTransport must not leak parked threads after close"
        );
    }

    #[test]
    fn remote_adapter_ffi_invoke_future_panic_surfaces_as_ffi_rejected() {
        let (async_client, host) = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            dial(host_adapter, DialOptions::default()).await
        });
        let ffi = RemoteAdapterFFI::from_adapter(async_client);
        super::remote_adapter_ffi::inject_panic_on_next_block_on_for_test();
        let err = ffi
            .get_knowledge_entry("kb_tw_mira".to_string())
            .expect_err("panicking future must not unwind across ffi");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                wire_code: None,
                ..
            } if code == "INTERNAL_ERROR" && kind == "panic"
        ));
        host.close();
    }

    #[test]
    fn ffi_callback_transport_mid_flight_close_rejects_pending_invoke_session_closed() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;

        use crate::remote::{
            connect_remote_adapter, RemoteAdapterOptions, RemoteIdentity,
        };

        let delay_active = Arc::new(AtomicBool::new(true));
        let delay_active_host = Arc::clone(&delay_active);
        let pair = crate::remote::transport::loopback_transport_pair();
        let in_flight_tx_slot = Arc::new(Mutex::new(None));
        let bridge = Arc::new(ForeignCallbackTransport::new(Arc::new(InvokeInFlightCallback {
            inner: pair.client,
            in_flight_tx: Arc::clone(&in_flight_tx_slot),
        })));
        let bridge_for_close = Arc::clone(&bridge);
        let host = ffi_runtime().block_on(async {
            start_loopback_host(LoopbackHostOptions {
                transport: Arc::new(pair.server),
                host_seed: seed_host(),
                host_manifest: manifest("test-host", &["spoke-baseline", "spoke-knowledge"]),
                allowlist: vec![derive_peer_id_from_ed25519_pubkey(&pubkey_client())],
                adapter: Arc::new(ToyWorldAdapter::default()),
                delay: Box::new(move |_| {
                    if delay_active_host.load(Ordering::Relaxed) {
                        200
                    } else {
                        0
                    }
                }),
                response_override: None,
                session_peer_ids: None,
            })
            .await
        });
        let adapter = ffi_runtime()
            .block_on(connect_remote_adapter(RemoteAdapterOptions {
                transport: bridge,
                local_identity: RemoteIdentity {
                    seed: seed_client(),
                },
                local_manifest: serde_json::from_str(&client_manifest_json())
                    .expect("client manifest"),
                remote_pubkey: pubkey_host(),
                allowlist: vec![derive_peer_id_from_ed25519_pubkey(&pubkey_host())],
                invoke_timeout_ms: None,
                capability_token: None,
            }))
            .expect("dial over ForeignCallbackTransport bridge");
        let ffi = Arc::new(RemoteAdapterFFI::from_adapter(adapter));
        let (invoke_in_flight_tx, invoke_in_flight_rx) = mpsc::channel();
        *in_flight_tx_slot.lock().expect("in-flight tx slot lock") = Some(invoke_in_flight_tx);
        let invoke_slot = Arc::new(Mutex::new(None));
        let invoke_slot_thread = Arc::clone(&invoke_slot);
        let ffi_thread = Arc::clone(&ffi);
        let invoke_handle = thread::spawn(move || {
            let result = ffi_thread.get_knowledge_entry("kb_tw_mira".to_string());
            *invoke_slot_thread.lock().expect("invoke slot lock") = Some(result);
        });
        invoke_in_flight_rx
            .recv()
            .expect("invoke send must complete before close");
        ffi_runtime()
            .block_on(bridge_for_close.close())
            .expect("close via ForeignCallbackTransport spawn_blocking path");
        invoke_handle.join().expect("invoke thread joined");
        let err = invoke_slot
            .lock()
            .expect("invoke slot lock")
            .take()
            .expect("invoke result")
            .expect_err("pending invoke must reject when transport closes");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                ..
            } if code == "INTERNAL_ERROR" && kind == "session_closed"
        ));
        delay_active.store(false, Ordering::Relaxed);
        host.close();
    }

    #[test]
    fn hanging_recv_transport_releases_blocked_thread_on_close() {
        use std::time::Duration;

        let transport = Arc::new(HangingRecvTransport::new());
        let transport_recv = Arc::clone(&transport);
        let recv_handle = thread::spawn(move || transport_recv.recv());
        thread::sleep(Duration::from_millis(20));
        assert!(
            !recv_handle.is_finished(),
            "recv should block until transport close"
        );
        transport.close().expect("transport close unparks recv");
        let recv_result = recv_handle.join().expect("recv thread joined");
        assert!(matches!(recv_result, Err(TransportError::Closed)));
        assert_eq!(
            transport.parked_thread_count(),
            0,
            "no parked threads should remain after close"
        );
    }

    #[test]
    fn golden_hello_peer_id_matches_ffi_session_after_callback_dial() {
        let (client, host) = ffi_runtime().block_on(async {
            let host_adapter = ToyWorldAdapter::with_committed_fixtures();
            let pair = crate::remote::transport::loopback_transport_pair();
            let host = crate::test_support::loopback_oracle::start_loopback_host(
                crate::test_support::loopback_oracle::LoopbackHostOptions {
                    transport: Arc::new(pair.server),
                    host_seed: golden_seed(),
                    host_manifest: manifest("golden-host", &["spoke-baseline", "spoke-knowledge"]),
                    allowlist: vec![derive_peer_id_from_ed25519_pubkey(&golden_pubkey())],
                    adapter: Arc::new(host_adapter),
                    delay: Box::new(|_| 0),
                    response_override: None,
                    session_peer_ids: None,
                },
            )
            .await;

            (pair.client, host)
        });
        let ffi = connect_remote_adapter_ffi(
            Box::new(LoopbackCallback { inner: client }),
            golden_seed().to_vec(),
            serde_json::to_string(&manifest("golden-client", &["spoke-baseline", "spoke-knowledge"]))
                .expect("manifest"),
            golden_pubkey().to_vec(),
            vec![golden().peer_id.clone()],
            None,
        )
        .expect("golden ffi dial");
        assert_eq!(ffi.remote_peer_id().as_deref(), Some(golden().peer_id.as_str()));
        ffi.close();
        drop(host);
    }

    // ── D15: `RemoteAdapterFFI.invoke_tool` (reverse-invoke FFI face) ─────

    /// Tool-carrying manifest: every tool capability ∈ capabilities[] so the
    /// negotiated set includes the `tools.*` ops (D13 dispatch gate).
    fn tool_manifest(host_id: &str) -> spoke_schemas::HostCapabilityManifest {
        serde_json::from_value(json!({
            "schema_version": 1,
            "host_id": host_id,
            "roles": ["data-store"],
            "capabilities": [
                "spoke-baseline",
                "tools.math.add",
                "tools.echo.echo",
                "tools.echo.boom",
            ],
            "namespaces": ["math", "echo", "toy_world"],
            "extensions": {},
            "tools": [
                {
                    "schema_version": 1,
                    "capability_id": "tools.math.add",
                    "op": "tools.math.add",
                    "description": "Add two integers",
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                },
                {
                    "schema_version": 1,
                    "capability_id": "tools.echo.echo",
                    "op": "tools.echo.echo",
                    "description": "Echo the arguments",
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                },
                {
                    "schema_version": 1,
                    "capability_id": "tools.echo.boom",
                    "op": "tools.echo.boom",
                    "description": "Explodes",
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                },
            ],
        }))
        .expect("valid tool manifest")
    }

    fn tool_manifest_json(host_id: &str) -> String {
        serde_json::to_string(&tool_manifest(host_id)).expect("tool manifest json")
    }

    /// Records the arguments object and returns `{ "sum": a + b }`.
    fn add_handler(calls: Arc<Mutex<Vec<Value>>>) -> crate::remote::ToolHandler {
        Arc::new(move |args: Value| {
            let calls = Arc::clone(&calls);
            Box::pin(async move {
                calls.lock().expect("calls lock").push(args.clone());
                let a = args.get("a").and_then(Value::as_i64).unwrap_or(0);
                let b = args.get("b").and_then(Value::as_i64).unwrap_or(0);
                spoke_ok(json!({ "sum": a + b }))
            })
        })
    }

    /// Dial the FFI adapter with a tool-carrying local manifest (the tool
    /// capability must be in the negotiated set for the serving gate).
    fn dial_ffi_with_tools(
        client: crate::remote::transport::LoopbackTransport,
        invoke_timeout_ms: Option<u64>,
    ) -> Arc<RemoteAdapterFFI> {
        let callback = Box::new(LoopbackCallback { inner: client });
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());
        connect_remote_adapter_ffi(
            callback,
            seed_client().to_vec(),
            tool_manifest_json("test-client"),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            invoke_timeout_ms,
        )
        .expect("ffi dial")
    }

    /// Loopback pair: the production `connect_responder` (serving double for
    /// `tools.*` per the D14 topology note) on the server end + the raw
    /// client transport end for the FFI callback dial.
    fn dial_responder(
        responder_timeout_ms: Option<u64>,
    ) -> (
        Arc<crate::remote::ConnectResponder>,
        crate::remote::transport::LoopbackTransport,
    ) {
        ffi_runtime().block_on(async {
            let pair = crate::remote::transport::loopback_transport_pair();
            let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
            let responder = connect_responder(ConnectResponderOptions {
                transport: Arc::new(pair.server.clone()),
                identity: RemoteIdentity {
                    seed: seed_host(),
                },
                manifest: tool_manifest("test-responder"),
                allowlist: vec![peer_id_client.clone()],
                peer_keys: HashMap::from([(peer_id_client.clone(), pubkey_client())]),
                ports: None,
                invoke_timeout_ms: responder_timeout_ms,
            })
            .await;
            (responder, pair.client)
        })
    }

    #[test]
    fn ffi_invoke_tool_round_trips_the_serving_sides_tool_result() {
        let calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let (responder, client) = dial_responder(None);
        responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&calls)));
        let ffi = dial_ffi_with_tools(client, None);
        assert_eq!(ffi.state(), "Established");

        let result_json = ffi
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 21, "b": 21}"#.to_string())
            .expect("tool invoke succeeds");
        let result: Value = serde_json::from_str(&result_json).expect("result json");
        assert_eq!(result, json!({ "sum": 42 }));
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_invoke_tool_fails_fast_on_a_non_tool_capability_id_with_zero_wire_traffic() {
        let calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let (responder, client) = dial_responder(None);
        responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&calls)));
        let ffi = dial_ffi_with_tools(client, None);

        let err = ffi
            .invoke_tool("port.x".to_string(), r#"{}"#.to_string())
            .expect_err("non-tools id must reject");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                message,
                kind: None,
                wire_code: None,
                ..
            } if code == "INVALID_INPUT" && message.contains("port.x")
        ));
        assert!(
            calls.lock().expect("calls lock").is_empty(),
            "grammar fail-fast must not reach the serving double"
        );
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_invoke_tool_rejects_malformed_arguments_json_with_zero_wire_traffic() {
        let calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let (responder, client) = dial_responder(None);
        responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&calls)));
        let ffi = dial_ffi_with_tools(client, None);

        let err = ffi
            .invoke_tool("tools.math.add".to_string(), "{ not json".to_string())
            .expect_err("malformed arguments json must reject");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                message,
                kind: None,
                wire_code: None,
                ..
            } if code == "INVALID_INPUT"
                && message.contains("invalid tool arguments JSON")
                && message.contains("key must be a string")
        ));
        assert!(
            calls.lock().expect("calls lock").is_empty(),
            "malformed arguments must not reach the wire"
        );
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_invoke_tool_maps_op_unsupported_deny_with_wire_code() {
        let (responder, client) = dial_responder(None);
        // tools.echo.boom IS negotiated but the responder serves no handler
        // for it — fail-closed deny → op_unsupported → D7 dispatch-deny row.
        let ffi = dial_ffi_with_tools(client, None);

        let err = ffi
            .invoke_tool("tools.echo.boom".to_string(), r#"{}"#.to_string())
            .expect_err("unserved tool must deny");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: None,
                wire_code: Some(wire),
                ..
            } if code == "CAPABILITY_PORT_MISSING" && wire == "op_unsupported"
        ));
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_invoke_tool_times_out_waiter_only_and_session_stays_usable() {
        let (responder, client) = dial_responder(None);
        // Never-answering serving double: the handler never settles, so the
        // responder never answers the invoke — the dialer's per-waiter
        // timeout must fire and fail only that waiter.
        responder.register_tool_handler(
            "tools.echo.boom",
            Arc::new(|_args: Value| {
                Box::pin(async move { futures::future::pending::<SpokeResult<Value>>().await })
            }),
        );
        let ffi = dial_ffi_with_tools(client, Some(100));
        assert_eq!(ffi.state(), "Established");

        let timed_out = ffi
            .invoke_tool("tools.echo.boom".to_string(), r#"{}"#.to_string())
            .expect_err("never-answering double must time out");
        assert!(matches!(
            timed_out,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                wire_code: None,
                ..
            } if code == "INTERNAL_ERROR" && kind == "timeout"
        ));

        // Waiter-only: the session stays usable — a healthy tool still serves.
        let retry_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        responder.register_tool_handler(
            "tools.math.add",
            add_handler(Arc::clone(&retry_calls)),
        );
        let retry = ffi
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 40, "b": 2}"#.to_string())
            .expect("session stays usable after invoke timeout");
        let result: Value = serde_json::from_str(&retry).expect("retry result json");
        assert_eq!(result, json!({ "sum": 42 }));
        ffi.close();
        responder.close();
    }

    // ── Task 5: concurrency + close semantics over the tool faces ─────────

    #[test]
    fn ffi_invoke_tool_concurrent_invokes_from_os_threads_block_on_independently() {
        let calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let (responder, client) = dial_responder(None);
        responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&calls)));
        let ffi = Arc::new(dial_ffi_with_tools(client, None));
        assert_eq!(ffi.state(), "Established");

        // Multiple OS threads block on the same adapter concurrently — each
        // call blocks its own calling thread while the shared runtime
        // multiplexes the library futures (D15 concurrency / AR-6 pattern).
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let ffi = Arc::clone(&ffi);
                thread::spawn(move || {
                    let result_json = ffi
                        .invoke_tool(
                            "tools.math.add".to_string(),
                            format!(r#"{{"a": {i}, "b": 1}}"#),
                        )
                        .expect("concurrent tool invoke");
                    let result: Value =
                        serde_json::from_str(&result_json).expect("result json");
                    assert_eq!(result, json!({ "sum": i + 1 }));
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("thread join");
        }
        assert_eq!(
            calls.lock().expect("calls lock").len(),
            4,
            "every concurrent invoke was served"
        );
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_close_mid_wait_settles_pending_invoke_tool_session_closed_and_post_close_rejects() {
        use std::time::{Duration, Instant};

        let (responder, client) = dial_responder(None);
        // Never-answering serving double: the handler never settles, so the
        // dialer's tool invoke stays pending until close.
        let boom_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let boom_calls_handler = Arc::clone(&boom_calls);
        responder.register_tool_handler(
            "tools.echo.boom",
            Arc::new(move |args: Value| {
                let boom_calls = Arc::clone(&boom_calls_handler);
                Box::pin(async move {
                    boom_calls.lock().expect("calls lock").push(args.clone());
                    futures::future::pending::<SpokeResult<Value>>().await
                })
            }),
        );
        let ffi = Arc::new(dial_ffi_with_tools(client, None));
        assert_eq!(ffi.state(), "Established");

        let invoke_slot = Arc::new(Mutex::new(None));
        let invoke_slot_thread = Arc::clone(&invoke_slot);
        let ffi_thread = Arc::clone(&ffi);
        let invoke_handle = thread::spawn(move || {
            let result =
                ffi_thread.invoke_tool("tools.echo.boom".to_string(), r#"{}"#.to_string());
            *invoke_slot_thread.lock().expect("invoke slot lock") = Some(result);
        });
        // The request hit the wire once the serving double's handler ran —
        // the dialer's waiter registers before the send (D10), so a close at
        // this point must settle the pending invoke with `session_closed`.
        let deadline = Instant::now() + Duration::from_secs(5);
        while boom_calls.lock().expect("calls lock").is_empty() {
            assert!(
                Instant::now() < deadline,
                "invoke never reached the serving double"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        ffi.close();
        assert_eq!(ffi.state(), "Closed");
        invoke_handle.join().expect("invoke thread joined");
        let err = invoke_slot
            .lock()
            .expect("invoke slot lock")
            .take()
            .expect("invoke result")
            .expect_err("pending invoke must settle session_closed on close");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                wire_code: None,
                ..
            } if code == "INTERNAL_ERROR" && kind == "session_closed"
        ));

        // Post-close `invoke_tool` rejects the same row (D15 session-closed).
        let err = ffi
            .invoke_tool("tools.math.add".to_string(), r#"{}"#.to_string())
            .expect_err("post-close tool invoke must reject");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                wire_code: None,
                ..
            } if code == "INTERNAL_ERROR" && kind == "session_closed"
        ));
        responder.close();
    }

    #[test]
    fn ffi_register_tool_handler_after_close_behaves_per_d16() {
        let (responder, client) = dial_responder(None);
        let ffi = dial_ffi_with_tools(client, None);
        assert_eq!(ffi.state(), "Established");
        ffi.close();
        assert_eq!(ffi.state(), "Closed");

        // Registration is a registry-only operation with no session-state
        // check (D13): a valid id still registers on the library face after
        // close — the session is closed, so the handler can never serve, but
        // the call itself is not an error row (D16 has no close row for
        // registration; the wrapper's grammar pre-validation is the whole
        // FFI-side contract).
        let (handler, calls) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "sum": 42 })));
        ffi.register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers after close");

        // Grammar pre-validation still applies after close (D16 row).
        let (bad_handler, _) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({})));
        let err = ffi
            .register_tool_handler("port.x".to_string(), bad_handler)
            .expect_err("invalid grammar rejects after close");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                message,
                kind: None,
                wire_code: None,
                ..
            } if code == "INVALID_INPUT" && message.contains("port.x")
        ));

        // The registry entry is inert: the closed session cannot serve.
        assert!(calls.lock().expect("calls lock").is_empty());
        let err = ffi
            .invoke_tool("tools.math.add".to_string(), r#"{}"#.to_string())
            .expect_err("post-close invoke stays rejected");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                ..
            } if code == "INTERNAL_ERROR" && kind == "session_closed"
        ));
        responder.close();
    }

    // ── D16: foreign-callback `ToolHandler` + dialer-side serving ─────────

    use super::foreign_tool_handler::{into_remote_handler, ToolHandler as FfiToolHandler};

    /// Controllable foreign-callback behavior for the bridge / serving
    /// tests — one impl covers every D16 outcome class.
    #[derive(Clone)]
    enum ForeignHandlerBehavior {
        /// Return `Ok` with this JSON value.
        Ok(Value),
        /// Return `Ok` with malformed JSON (bridge containment).
        MalformedOk,
        /// Throw an application reject (verbatim passthrough).
        Rejected {
            code: String,
            message: String,
            kind: Option<String>,
            wire_code: Option<String>,
        },
        /// Throw a non-contract `Dial` error (bridge containment).
        Dial,
        /// Panic inside the foreign impl (bridge `JoinError` containment).
        Panic,
    }

    /// Test foreign `ToolHandler` impl: records the `arguments_json` it
    /// received and behaves per the shared `behavior` state.
    struct TestForeignToolHandler {
        behavior: Arc<Mutex<ForeignHandlerBehavior>>,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl FfiToolHandler for TestForeignToolHandler {
        fn handle(&self, arguments_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("handler calls lock")
                .push(arguments_json.clone());
            match &*self.behavior.lock().expect("handler behavior lock") {
                ForeignHandlerBehavior::Ok(value) => {
                    Ok(serde_json::to_string(value).expect("handler value serializes"))
                }
                ForeignHandlerBehavior::MalformedOk => Ok("{ not json".to_string()),
                ForeignHandlerBehavior::Rejected {
                    code,
                    message,
                    kind,
                    wire_code,
                } => Err(FfiError::Rejected {
                    code: code.clone(),
                    message: message.clone(),
                    kind: kind.clone(),
                    wire_code: wire_code.clone(),
                }),
                ForeignHandlerBehavior::Dial => Err(FfiError::Dial {
                    kind: "config".into(),
                    message: "non-contract handler dial".into(),
                }),
                ForeignHandlerBehavior::Panic => panic!("foreign tool handler panicked"),
            }
        }
    }

    fn test_foreign_handler(
        behavior: ForeignHandlerBehavior,
    ) -> (Box<TestForeignToolHandler>, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            Box::new(TestForeignToolHandler {
                behavior: Arc::new(Mutex::new(behavior)),
                calls: Arc::clone(&calls),
            }),
            calls,
        )
    }

    #[test]
    fn into_remote_handler_bridge_maps_every_foreign_outcome_class() {
        // Ok(json) → SpokeResult::Ok with the parsed value.
        let (handler, calls) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "sum": 42 })));
        let remote = into_remote_handler(handler);
        let result = ffi_runtime().block_on(remote(json!({ "a": 21, "b": 21 })));
        assert!(
            matches!(&result, SpokeResult::Ok(value) if value == &json!({ "sum": 42 })),
            "expected success payload, got {result:?}"
        );
        assert_eq!(
            calls.lock().expect("calls lock").as_slice(),
            &[r#"{"a":21,"b":21}"#.to_string()],
            "handler received the serialized arguments"
        );

        // Ok(malformed json) → containment: INTERNAL_ERROR, details None.
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::MalformedOk);
        let remote = into_remote_handler(handler);
        let result = ffi_runtime().block_on(remote(json!({})));
        assert!(
            matches!(
                &result,
                SpokeResult::Reject(reject)
                    if reject.code == SpokeRejectCode::InternalError && reject.details.is_none()
            ),
            "expected containment reject, got {result:?}"
        );

        // Err(Rejected{..}) → verbatim application passthrough with kind /
        // wire_code re-hung onto details (the inverse of map_spoke_reject).
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Rejected {
            code: "INVALID_INPUT".into(),
            message: "bad arguments".into(),
            kind: None,
            wire_code: Some("op_unsupported".into()),
        });
        let remote = into_remote_handler(handler);
        let result = ffi_runtime().block_on(remote(json!({})));
        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
                assert_eq!(reject.message, "bad arguments");
                let details = reject.details.expect("details re-hung");
                assert_eq!(
                    details.get("wire_code").and_then(Value::as_str),
                    Some("op_unsupported")
                );
            }
            other => panic!("expected verbatim reject passthrough, got {other:?}"),
        }

        // Err(Rejected{ code: <unknown> }) → downgrade: the foreign code
        // string is not in the locked wire vocabulary and cannot be
        // represented by the typed SpokeRejectCode, so the bridge contains
        // it to INTERNAL_ERROR — the message stays preserved and kind /
        // wire_code still re-hang onto details (locked codes pass through
        // verbatim, asserted above).
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Rejected {
            code: "NOT_A_WIRE_CODE".into(),
            message: "unknown code message".into(),
            kind: Some("some_kind".into()),
            wire_code: None,
        });
        let remote = into_remote_handler(handler);
        let result = ffi_runtime().block_on(remote(json!({})));
        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InternalError);
                assert_eq!(reject.message, "unknown code message");
                let details = reject.details.expect("details re-hung");
                assert_eq!(
                    details.get("kind").and_then(Value::as_str),
                    Some("some_kind")
                );
            }
            other => panic!("expected INTERNAL_ERROR downgrade, got {other:?}"),
        }

        // Err(Dial{..}) (non-contract) → containment: INTERNAL_ERROR,
        // details None.
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Dial);
        let remote = into_remote_handler(handler);
        let result = ffi_runtime().block_on(remote(json!({})));
        assert!(
            matches!(
                &result,
                SpokeResult::Reject(reject)
                    if reject.code == SpokeRejectCode::InternalError && reject.details.is_none()
            ),
            "expected containment reject for Dial, got {result:?}"
        );

        // Panic inside the foreign impl → spawn_blocking JoinError →
        // containment: INTERNAL_ERROR, details None.
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Panic);
        let remote = into_remote_handler(handler);
        let result = ffi_runtime().block_on(remote(json!({})));
        assert!(
            matches!(
                &result,
                SpokeResult::Reject(reject)
                    if reject.code == SpokeRejectCode::InternalError && reject.details.is_none()
            ),
            "expected containment reject for foreign panic, got {result:?}"
        );
    }

    /// Dial a tool-carrying FFI adapter against a tool-carrying library
    /// responder, so `tools.*` is in the negotiated capabilities and the
    /// responder can drive responder→dialer reverse invokes served by the
    /// dialer's registered foreign handler (D16 accept topology, dialer-side
    /// serving).
    fn dial_ffi_against_responder(
        invoke_timeout_ms: Option<u64>,
    ) -> (Arc<RemoteAdapterFFI>, Arc<crate::remote::ConnectResponder>) {
        let (responder, client) = dial_responder(invoke_timeout_ms);
        let ffi = dial_ffi_with_tools(client, None);
        assert_eq!(ffi.state(), "Established");
        (ffi, responder)
    }

    #[test]
    fn ffi_register_tool_handler_serves_a_responder_to_dialer_reverse_invoke() {
        let (ffi, responder) = dial_ffi_against_responder(None);
        let (handler, calls) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "sum": 42 })));
        ffi.register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers");

        let result = ffi_runtime().block_on(responder.invoke_tool(
            "tools.math.add",
            json!({ "a": 21, "b": 21 }),
        ));
        match result {
            SpokeResult::Ok(value) => assert_eq!(value, json!({ "sum": 42 })),
            other => panic!("expected success payload, got {other:?}"),
        }
        assert_eq!(
            calls.lock().expect("calls lock").as_slice(),
            &[r#"{"a":21,"b":21}"#.to_string()],
            "the foreign handler received the arguments JSON"
        );
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_tool_handler_reject_passes_through_verbatim_on_the_wire() {
        let (ffi, responder) = dial_ffi_against_responder(None);
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Rejected {
            code: "REVISION_CONFLICT".into(),
            message: "foreign handler rejected".into(),
            kind: None,
            wire_code: Some("op_unsupported".into()),
        });
        ffi.register_tool_handler("tools.math.add".to_string(), handler)
            .expect("register");

        let result = ffi_runtime().block_on(responder.invoke_tool("tools.math.add", json!({})));
        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::RevisionConflict);
                assert_eq!(reject.message, "foreign handler rejected");
                let details = reject.details.expect("details re-hung");
                assert_eq!(
                    details.get("wire_code").and_then(Value::as_str),
                    Some("op_unsupported")
                );
            }
            other => panic!("expected verbatim reject on the wire, got {other:?}"),
        }
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_tool_handler_unknown_reject_code_downgrades_to_internal_error_on_the_wire() {
        let (ffi, responder) = dial_ffi_against_responder(None);
        // A foreign code string outside the locked wire vocabulary cannot
        // be represented by the typed SpokeRejectCode — the bridge
        // downgrades it to INTERNAL_ERROR while the peer still observes
        // the original message and the re-hung details.
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Rejected {
            code: "NOT_A_WIRE_CODE".into(),
            message: "unknown code message".into(),
            kind: None,
            wire_code: Some("op_unsupported".into()),
        });
        ffi.register_tool_handler("tools.math.add".to_string(), handler)
            .expect("register");

        let result = ffi_runtime().block_on(responder.invoke_tool("tools.math.add", json!({})));
        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InternalError);
                assert_eq!(reject.message, "unknown code message");
                let details = reject.details.expect("details re-hung");
                assert_eq!(
                    details.get("wire_code").and_then(Value::as_str),
                    Some("op_unsupported")
                );
            }
            other => panic!("expected INTERNAL_ERROR downgrade on the wire, got {other:?}"),
        }
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_tool_handler_contains_dial_and_panic_and_keeps_the_serve_loop_alive() {
        let (ffi, responder) = dial_ffi_against_responder(None);

        // Non-contract `Dial` throw → INTERNAL_ERROR with details None.
        let (dial_handler, _) = test_foreign_handler(ForeignHandlerBehavior::Dial);
        ffi.register_tool_handler("tools.math.add".to_string(), dial_handler)
            .expect("register dial handler");
        let result = ffi_runtime().block_on(responder.invoke_tool("tools.math.add", json!({})));
        assert!(
            matches!(
                &result,
                SpokeResult::Reject(reject)
                    if reject.code == SpokeRejectCode::InternalError && reject.details.is_none()
            ),
            "expected containment reject for Dial, got {result:?}"
        );

        // Foreign panic → JoinError → the same containment row.
        let (panic_handler, _) = test_foreign_handler(ForeignHandlerBehavior::Panic);
        ffi.register_tool_handler("tools.math.add".to_string(), panic_handler)
            .expect("register panic handler");
        let result = ffi_runtime().block_on(responder.invoke_tool("tools.math.add", json!({})));
        assert!(
            matches!(
                &result,
                SpokeResult::Reject(reject)
                    if reject.code == SpokeRejectCode::InternalError && reject.details.is_none()
            ),
            "expected containment reject for foreign panic, got {result:?}"
        );

        // The serve loop survived: a healthy handler still serves the next
        // reverse invoke.
        let (ok_handler, calls) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "sum": 42 })));
        ffi.register_tool_handler("tools.math.add".to_string(), ok_handler)
            .expect("register healthy handler");
        let result = ffi_runtime().block_on(responder.invoke_tool(
            "tools.math.add",
            json!({ "a": 1, "b": 2 }),
        ));
        match result {
            SpokeResult::Ok(value) => assert_eq!(value, json!({ "sum": 42 })),
            other => panic!("expected success after containment, got {other:?}"),
        }
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_register_tool_handler_rejects_non_tools_grammar_with_zero_side_effect() {
        let (ffi, responder) = dial_ffi_against_responder(None);

        for bad in ["port.x", "tools.9bad.id", "tools.math.", "nottools.a.b"] {
            let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({})));
            let err = ffi
                .register_tool_handler(bad.to_string(), handler)
                .expect_err("invalid grammar must reject");
            assert!(
                matches!(
                    &err,
                    FfiError::Rejected {
                        code,
                        kind: None,
                        wire_code: None,
                        ..
                    } if code == "INVALID_INPUT"
                ),
                "unexpected error row for {bad:?}: {err:?}"
            );
            assert!(
                format!("{err:?}").contains(bad),
                "offending id rides in the error message: {err:?}"
            );
        }

        // Zero side effect: nothing was registered for the rejected ids — a
        // valid registration still works and the session stays usable.
        let (handler, _) = test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "ok": true })));
        ffi.register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid id registers");
        let result = ffi_runtime().block_on(responder.invoke_tool("tools.math.add", json!({})));
        assert!(
            matches!(&result, SpokeResult::Ok(value) if value == &json!({ "ok": true })),
            "expected the registered handler to serve, got {result:?}"
        );
        ffi.close();
        responder.close();
    }

    #[test]
    fn ffi_register_tool_handler_last_wins_overwrite() {
        let (ffi, responder) = dial_ffi_against_responder(None);
        let (first, first_calls) =
            test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "winner": false })));
        ffi.register_tool_handler("tools.math.add".to_string(), first)
            .expect("register first handler");
        let (second, second_calls) =
            test_foreign_handler(ForeignHandlerBehavior::Ok(json!({ "winner": true })));
        ffi.register_tool_handler("tools.math.add".to_string(), second)
            .expect("register second handler");

        let result = ffi_runtime().block_on(responder.invoke_tool("tools.math.add", json!({})));
        match result {
            SpokeResult::Ok(value) => assert_eq!(value, json!({ "winner": true })),
            other => panic!("expected the last-wins payload, got {other:?}"),
        }
        assert_eq!(
            first_calls.lock().expect("first calls lock").len(),
            0,
            "the first handler was overwritten and must not be called"
        );
        assert_eq!(second_calls.lock().expect("second calls lock").len(), 1);
        ffi.close();
        responder.close();
    }

    // ── Optional-port delegation over FFI (port.computable.* / port.fork.*) ──
    // Parity mirror of the plan-1 library round-trips at the FFI boundary:
    // JSON-string args in / JSON-string results out, `parse_json_field`
    // pre-validation, and the responder-side capability-gate deny mapped
    // through the D7 row (no local dialer pre-gate).

    /// Host + client manifest declaring the optional families (happy path —
    /// the negotiated set must include l2-computable / l5-fork).
    fn optional_manifest(host_id: &str) -> spoke_schemas::HostCapabilityManifest {
        manifest(host_id, &["spoke-baseline", "l2-computable", "l5-fork"])
    }

    /// Dial the FFI adapter against a loopback host whose hello manifests
    /// (both ends) declare the optional families.
    fn dial_ffi_with_optional_families() -> (Arc<RemoteAdapterFFI>, LoopbackHost) {
        let optional = optional_manifest("test-host");
        let (client, host) = ffi_runtime().block_on(async {
            dial(
                ToyWorldAdapter::with_committed_fixtures(),
                DialOptions {
                    host_manifest: Some(optional.clone()),
                    client_manifest: Some(optional),
                    ..Default::default()
                },
            )
            .await
        });
        (RemoteAdapterFFI::from_adapter(client), host)
    }

    fn project_request_json() -> String {
        json!({
            "session_id": "sess_tw_dawn_arrival",
            "entry_id": "kb_tw_harbor",
            "state": { "tide_level": 2.1, "cargo_tons": 40 },
        })
        .to_string()
    }

    fn compute_request_json() -> String {
        json!({
            "session_id": "sess_tw_dawn_arrival",
            "entry_id": "kb_tw_harbor",
            "computable": { "tide_level": 2.5, "cargo_tons": 37 },
            "settle": true,
        })
        .to_string()
    }

    fn fork_scope_json() -> String {
        json!({
            "scope_id": "pkt_tw_scope",
            "fork_id": "fork_tw_storm_branch",
        })
        .to_string()
    }

    #[test]
    fn remote_adapter_ffi_round_trips_project_over_the_loopback() {
        let (ffi, host) = dial_ffi_with_optional_families();
        let result_json = ffi
            .project(project_request_json())
            .expect("project round-trip succeeds");
        let result: Value = serde_json::from_str(&result_json).expect("result json");
        assert_eq!(result["session_id"], "sess_tw_dawn_arrival");
        assert_eq!(result["entry_id"], "kb_tw_harbor");
        // The committed project fixture's computable view is echoed.
        assert_eq!(
            result["computable"],
            json!({ "tide_level": 2.4, "cargo_tons": 38 })
        );
        let stats = host.stats();
        assert_eq!(stats.invokes_dispatched, 1);
        assert_eq!(stats.dispatch_denials, 0);
        ffi.close();
        host.close();
    }

    #[test]
    fn remote_adapter_ffi_round_trips_compute_over_the_loopback() {
        let (ffi, host) = dial_ffi_with_optional_families();
        let result_json = ffi
            .compute(compute_request_json())
            .expect("compute round-trip succeeds");
        let result: Value = serde_json::from_str(&result_json).expect("result json");
        assert_eq!(result["session_id"], "sess_tw_dawn_arrival");
        assert_eq!(result["entry_id"], "kb_tw_harbor");
        // The request computable is echoed and the settle response carries
        // the merged static state.
        assert_eq!(
            result["computable"],
            json!({ "tide_level": 2.5, "cargo_tons": 37 })
        );
        assert_eq!(
            result["state"],
            json!({ "tide_level": 2.5, "cargo_tons": 37 })
        );
        let stats = host.stats();
        assert_eq!(stats.invokes_dispatched, 1);
        assert_eq!(stats.dispatch_denials, 0);
        ffi.close();
        host.close();
    }

    #[test]
    fn remote_adapter_ffi_round_trips_list_fork_timeline_events_over_the_loopback() {
        let (ffi, host) = dial_ffi_with_optional_families();
        let events_json = ffi
            .list_fork_timeline_events(fork_scope_json())
            .expect("fork round-trip succeeds");
        let events: Value = serde_json::from_str(&events_json).expect("events json");
        // The committed fixtures carry exactly one fork-branch event —
        // proves the payload carried the fork_id through the loopback.
        assert_eq!(events.as_array().expect("array").len(), 1);
        assert_eq!(events[0]["timeline_event_id"], "evt_tw_harbor_storm_delay");
        assert_eq!(events[0]["fork_id"], "fork_tw_storm_branch");
        let stats = host.stats();
        assert_eq!(stats.invokes_dispatched, 1);
        assert_eq!(stats.dispatch_denials, 0);
        ffi.close();
        host.close();
    }

    #[test]
    fn remote_adapter_ffi_maps_the_capability_gate_deny_for_optional_ops() {
        // Default manifests advertise spoke-baseline only ⇒ the negotiated
        // set lacks l2-computable / l5-fork ⇒ the host's dispatch gate
        // denies wire `op_unsupported` ⇒ the D7 row maps to
        // CAPABILITY_PORT_MISSING with details.wire_code preserved (no
        // local dialer pre-gate — the deny is responder-side).
        let (ffi, host) = dial_ffi_with(DialOptions::default());
        for invoke in [
            |ffi: &RemoteAdapterFFI| ffi.project(project_request_json()),
            |ffi: &RemoteAdapterFFI| ffi.compute(compute_request_json()),
            |ffi: &RemoteAdapterFFI| ffi.list_fork_timeline_events(fork_scope_json()),
        ] {
            let err = invoke(&ffi).expect_err("capability-gate deny must reject");
            assert!(
                matches!(
                    err,
                    FfiError::Rejected {
                        ref code,
                        kind: None,
                        ref wire_code,
                        ..
                    } if code == "CAPABILITY_PORT_MISSING"
                        && wire_code.as_deref() == Some("op_unsupported")
                ),
                "expected capability-gate deny row, got {err:?}"
            );
        }
        let stats = host.stats();
        assert_eq!(stats.dispatch_denials, 3);
        assert_eq!(stats.invokes_dispatched, 0);
        ffi.close();
        host.close();
    }

    #[test]
    fn remote_adapter_ffi_optional_ops_reject_malformed_json_with_zero_wire_traffic() {
        let (ffi, host) = dial_ffi_with_optional_families();
        for invoke in [
            |ffi: &RemoteAdapterFFI| ffi.project("{ not json".to_string()),
            |ffi: &RemoteAdapterFFI| ffi.compute("{ not json".to_string()),
            |ffi: &RemoteAdapterFFI| ffi.list_fork_timeline_events("{ not json".to_string()),
        ] {
            let err = invoke(&ffi).expect_err("malformed JSON must reject");
            assert!(
                matches!(
                    err,
                    FfiError::Rejected {
                        ref code,
                        kind: None,
                        wire_code: None,
                        ..
                    } if code == "INVALID_INPUT"
                ),
                "expected INVALID_INPUT, got {err:?}"
            );
        }
        let stats = host.stats();
        assert_eq!(stats.invokes_dispatched, 0);
        assert_eq!(stats.dispatch_denials, 0);
        ffi.close();
        host.close();
    }
}

#[cfg(all(test, feature = "remote-adapter"))]
mod connect_responder_ffi_tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};

    use crate::core::derive_peer_id_from_ed25519_pubkey;
    use crate::remote::transport::Transport as RemoteAsyncTransport;
    use crate::test_support::loopback_oracle::{
        pubkey_client, pubkey_host, seed_client, seed_host,
    };

    use super::connect_responder_ffi::{connect_responder_ffi, ConnectResponderFFI};
    use super::foreign_ports_handler::PortsHandler;
    use super::foreign_transport::Transport as FfiTransport;
    use super::foreign_transport::TransportError;
    use super::foreign_tool_handler::ToolHandler as FfiToolHandler;
    use super::ffi_runtime;
    use super::multi_peer_router_ffi::new_multi_peer_router_ffi;
    use super::remote_adapter_ffi::{connect_remote_adapter_ffi, FfiError, RemoteAdapterFFI};

    /// Callback `Transport` impl over the loopback end — exactly what a
    /// native binding implements (D16 accept topology: the host product
    /// owns listen/accept and wraps the connected socket as its callback
    /// `Transport`).
    struct LoopbackCallback {
        inner: crate::remote::transport::LoopbackTransport,
    }

    impl FfiTransport for LoopbackCallback {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(Into::into)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    /// Tool-carrying manifest — every tool capability also sits in
    /// `capabilities[]` so the negotiated set includes the `tools.*` ops
    /// (D13 dispatch gate).
    fn tool_manifest(host_id: &str) -> spoke_schemas::HostCapabilityManifest {
        serde_json::from_value(json!({
            "schema_version": 1,
            "host_id": host_id,
            "roles": ["data-store"],
            "capabilities": [
                "spoke-baseline",
                "tools.math.add",
                "tools.echo.echo",
                "tools.echo.boom",
            ],
            "namespaces": ["math", "echo", "toy_world"],
            "extensions": {},
            "tools": [
                {
                    "schema_version": 1,
                    "capability_id": "tools.math.add",
                    "op": "tools.math.add",
                    "description": "Add two integers",
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                },
                {
                    "schema_version": 1,
                    "capability_id": "tools.echo.echo",
                    "op": "tools.echo.echo",
                    "description": "Echo the arguments",
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                },
                {
                    "schema_version": 1,
                    "capability_id": "tools.echo.boom",
                    "op": "tools.echo.boom",
                    "description": "Explodes",
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                },
            ],
        }))
        .expect("valid tool manifest")
    }

    fn tool_manifest_json(host_id: &str) -> String {
        serde_json::to_string(&tool_manifest(host_id)).expect("tool manifest json")
    }

    /// Foreign `ToolHandler` impl (D16): records the arguments JSON and
    /// returns `{ "sum": a + b }` — the binding-side success path.
    struct SumForeignToolHandler {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl FfiToolHandler for SumForeignToolHandler {
        fn handle(&self, arguments_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("handler calls lock")
                .push(arguments_json.clone());
            let args: Value =
                serde_json::from_str(&arguments_json).expect("test handler receives JSON");
            let a = args.get("a").and_then(Value::as_i64).unwrap_or(0);
            let b = args.get("b").and_then(Value::as_i64).unwrap_or(0);
            Ok(serde_json::to_string(&json!({ "sum": a + b })).expect("handler value serializes"))
        }
    }

    fn sum_handler() -> (Box<SumForeignToolHandler>, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            Box::new(SumForeignToolHandler {
                calls: Arc::clone(&calls),
            }),
            calls,
        )
    }

    /// Never-answering foreign `ToolHandler` (D16): records the arguments
    /// JSON and parks forever — a binding whose `handle` never returns, the
    /// pending-serving double for the mid-wait close row. The parked
    /// blocking-pool thread is test-only and inert (no CPU; the serve task
    /// stays parked until process exit, the accepted F-005 pattern).
    struct PendingForeignToolHandler {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl FfiToolHandler for PendingForeignToolHandler {
        fn handle(&self, arguments_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("handler calls lock")
                .push(arguments_json);
            loop {
                std::thread::park();
            }
        }
    }

    fn pending_handler() -> (Box<PendingForeignToolHandler>, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            Box::new(PendingForeignToolHandler {
                calls: Arc::clone(&calls),
            }),
            calls,
        )
    }

    /// Bounded poll for the handshake to settle — the responder constructor
    /// returns immediately in `Handshaking` (D16 constructor semantics: the
    /// block-on covers only the factory future; the dialer hello is the
    /// sync point).
    fn wait_for<F: Fn() -> bool>(what: &str, check: F) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !check() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Loopback pair through both FFI faces (D16 accept topology): the
    /// responder FFI owns the server end (host-accepted transport), the
    /// dialer FFI owns the client end. Both ends establish.
    fn dial_responder_ffi() -> (Arc<ConnectResponderFFI>, Arc<RemoteAdapterFFI>) {
        let pair = crate::remote::transport::loopback_transport_pair();
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());

        let responder = connect_responder_ffi(
            Box::new(LoopbackCallback { inner: pair.server }),
            seed_host().to_vec(),
            tool_manifest_json("test-responder"),
            vec![peer_id_client.clone()],
            HashMap::from([(peer_id_client.clone(), pubkey_client().to_vec())]),
            // ports: absent → the documented absent-ports deny branch.
            None,
            None,
        )
        .expect("responder constructs");
        // The constructor returns in `Handshaking` (D16: no library
        // constructor error path — block-on covers only the factory future).
        assert_eq!(responder.state(), "Handshaking");

        let dialer = connect_remote_adapter_ffi(
            Box::new(LoopbackCallback { inner: pair.client }),
            seed_client().to_vec(),
            tool_manifest_json("test-client"),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            None,
        )
        .expect("ffi dial");
        assert_eq!(dialer.state(), "Established");
        wait_for("responder handshake to establish", || {
            responder.state() == "Established"
        });
        (responder, dialer)
    }

    #[test]
    fn connect_responder_ffi_establishes_pair_and_serves_responder_reverse_invoke() {
        let (responder, dialer) = dial_responder_ffi();

        // The dialer serves responder→dialer reverse invokes through its
        // foreign `ToolHandler` (D16 dialer-side serving face).
        let (handler, dialer_calls) = sum_handler();
        dialer
            .register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers");

        // Session info matches on both ends.
        let responder_session = responder.session_id().expect("responder session id");
        assert_eq!(
            dialer.session_id().as_deref(),
            Some(responder_session.as_str()),
            "both ends bind the same session"
        );
        assert_eq!(
            responder.remote_peer_id().as_deref(),
            Some(derive_peer_id_from_ed25519_pubkey(&pubkey_client()).as_str()),
            "responder sees the dialer's peer id"
        );
        assert_eq!(
            dialer.remote_peer_id().as_deref(),
            Some(derive_peer_id_from_ed25519_pubkey(&pubkey_host()).as_str()),
            "dialer sees the responder's peer id"
        );
        let responder_view: Value =
            serde_json::from_str(&responder.remote_manifest().expect("responder manifest"))
                .expect("manifest json");
        assert_eq!(responder_view["host_id"], "test-client");
        let dialer_view: Value =
            serde_json::from_str(&dialer.remote_manifest().expect("dialer manifest"))
                .expect("manifest json");
        assert_eq!(dialer_view["host_id"], "test-responder");

        // The responder's reverse invoke reaches the dialer's foreign
        // handler and returns the tool result JSON.
        let result = responder
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 21, "b": 21}"#.to_string())
            .expect("responder reverse invoke succeeds");
        assert_eq!(
            serde_json::from_str::<Value>(&result).expect("result json"),
            json!({ "sum": 42 })
        );
        assert_eq!(
            dialer_calls.lock().expect("calls lock").len(),
            1,
            "the dialer's foreign handler served the invoke"
        );
        dialer.close();
        responder.close();
    }

    // ── Task 5 fix wave: responder-face invoke_tool rows (D15 by
    // reference — the adapter-face rows mirrored on the responder face) ──

    #[test]
    fn connect_responder_ffi_invoke_tool_fails_fast_on_a_non_tool_capability_id_with_zero_wire_traffic() {
        let (responder, dialer) = dial_responder_ffi();
        let (handler, dialer_calls) = sum_handler();
        dialer
            .register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers");

        let err = responder
            .invoke_tool("port.x".to_string(), r#"{}"#.to_string())
            .expect_err("non-tools id must reject");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref message,
                    ref kind,
                    ref wire_code,
                    ..
                } if code == "INVALID_INPUT"
                    && message.contains("port.x")
                    && kind.is_none()
                    && wire_code.is_none()
            ),
            "unexpected error row: {err:?}"
        );
        assert!(
            dialer_calls.lock().expect("calls lock").is_empty(),
            "grammar fail-fast must not reach the serving foreign handler"
        );
        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_invoke_tool_rejects_malformed_arguments_json_with_zero_wire_traffic() {
        let (responder, dialer) = dial_responder_ffi();
        let (handler, dialer_calls) = sum_handler();
        dialer
            .register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers");

        let err = responder
            .invoke_tool("tools.math.add".to_string(), "{ not json".to_string())
            .expect_err("malformed arguments json must reject");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref message,
                    ref kind,
                    ref wire_code,
                    ..
                } if code == "INVALID_INPUT"
                    && message.contains("invalid tool arguments JSON")
                    && message.contains("key must be a string")
                    && kind.is_none()
                    && wire_code.is_none()
            ),
            "unexpected error row: {err:?}"
        );
        assert!(
            dialer_calls.lock().expect("calls lock").is_empty(),
            "malformed arguments must not reach the wire"
        );
        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_close_mid_wait_settles_pending_reverse_invoke_session_closed() {
        let (responder, dialer) = dial_responder_ffi();
        // Never-answering foreign handler on the dialer: the responder's
        // reverse invoke stays pending until close (the adapter-face
        // mid-wait row mirrored for the responder→dialer direction).
        let (handler, dialer_calls) = pending_handler();
        dialer
            .register_tool_handler("tools.echo.boom".to_string(), handler)
            .expect("valid grammar registers");

        let invoke_slot = Arc::new(Mutex::new(None));
        let invoke_slot_thread = Arc::clone(&invoke_slot);
        let responder_thread = Arc::clone(&responder);
        let invoke_handle = std::thread::spawn(move || {
            let result = responder_thread.invoke_tool(
                "tools.echo.boom".to_string(),
                r#"{}"#.to_string(),
            );
            *invoke_slot_thread.lock().expect("invoke slot lock") = Some(result);
        });
        // The reverse invoke hit the wire once the dialer's foreign handler
        // ran — the responder's waiter registers before the send (D10), so
        // a close at this point must settle the pending invoke with
        // `session_closed`.
        wait_for("reverse invoke to reach the dialer's foreign handler", || {
            !dialer_calls.lock().expect("calls lock").is_empty()
        });
        responder.close();
        assert_eq!(responder.state(), "Closed");
        invoke_handle.join().expect("invoke thread joined");
        let err = invoke_slot
            .lock()
            .expect("invoke slot lock")
            .take()
            .expect("invoke result")
            .expect_err("pending reverse invoke must settle session_closed on close");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref kind,
                    ref wire_code,
                    ..
                } if code == "INTERNAL_ERROR"
                    && kind.as_deref() == Some("session_closed")
                    && wire_code.is_none()
            ),
            "unexpected error row: {err:?}"
        );
        dialer.close();
    }

    // ── Task 5: both-directions integration over the router ──────────────

    #[test]
    fn both_ends_register_handlers_and_invoke_in_both_directions_over_the_router() {
        let (responder, dialer) = dial_responder_ffi();

        // Both ends register handlers: the dialer serves responder→dialer
        // reverse invokes (D16 dialer-side serving face), the responder
        // serves dialer→responder invokes (D16 accept topology).
        let (dialer_handler, dialer_calls) = sum_handler();
        dialer
            .register_tool_handler("tools.echo.echo".to_string(), dialer_handler)
            .expect("dialer registers");
        let (responder_handler, responder_calls) = sum_handler();
        responder
            .register_tool_handler("tools.math.add".to_string(), responder_handler)
            .expect("responder registers");

        // Dialer→responder over the router: the dialer's established adapter
        // is the router's only registered peer; the router selects it from
        // the cached hello manifest (tools.math.add) and delegates through
        // the adapter's tool face.
        let router = new_multi_peer_router_ffi();
        router
            .register_peer(Arc::clone(&dialer))
            .expect("register dialer peer");
        let result_json = router
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 20, "b": 22}"#.to_string())
            .expect("router routes the dialer→responder invoke");
        assert_eq!(
            serde_json::from_str::<Value>(&result_json).expect("result json"),
            json!({ "sum": 42 })
        );
        assert_eq!(
            responder_calls.lock().expect("responder calls lock").len(),
            1,
            "the responder's foreign handler served the dialer→responder invoke"
        );

        // Responder→dialer: the responder's reverse invoke reaches the
        // dialer's foreign handler — both directions serve through
        // registered handlers.
        let result_json = responder
            .invoke_tool("tools.echo.echo".to_string(), r#"{"a": 1, "b": 2}"#.to_string())
            .expect("responder reverse invoke succeeds");
        assert_eq!(
            serde_json::from_str::<Value>(&result_json).expect("result json"),
            json!({ "sum": 3 })
        );
        assert_eq!(
            dialer_calls.lock().expect("dialer calls lock").len(),
            1,
            "the dialer's foreign handler served the responder→dialer invoke"
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_register_tool_handler_after_close_behaves_per_d16() {
        let (responder, dialer) = dial_responder_ffi();
        responder.close();
        assert_eq!(responder.state(), "Closed");

        // Registry-only registration (D13): a valid id still registers on
        // the library face after close — no D16 close row for registration,
        // the wrapper's grammar pre-validation is the whole FFI contract.
        let (handler, _) = sum_handler();
        responder
            .register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers after close");

        // Grammar pre-validation still applies after close (D16 row).
        let (bad_handler, _) = sum_handler();
        let err = responder
            .register_tool_handler("port.x".to_string(), bad_handler)
            .expect_err("invalid grammar rejects after close");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref kind,
                    ref wire_code,
                    ..
                } if code == "INVALID_INPUT" && kind.is_none() && wire_code.is_none()
            ),
            "unexpected error row: {err:?}"
        );

        // The closed session cannot serve or invoke (D15 session-closed row).
        let err = responder
            .invoke_tool("tools.math.add".to_string(), r#"{}"#.to_string())
            .expect_err("post-close reverse invoke rejects");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref kind,
                    ..
                } if code == "INTERNAL_ERROR" && kind.as_deref() == Some("session_closed")
            ),
            "unexpected error row: {err:?}"
        );
        dialer.close();
    }

    #[test]
    fn connect_responder_ffi_serves_tools_through_a_foreign_handler() {
        let (responder, dialer) = dial_responder_ffi();

        let (handler, responder_calls) = sum_handler();
        responder
            .register_tool_handler("tools.math.add".to_string(), handler)
            .expect("valid grammar registers");

        // Dialer → responder: the responder FFI serves the tool through
        // the foreign callback handler (D16 accept topology).
        let result = dialer
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 1, "b": 2}"#.to_string())
            .expect("dialer invoke succeeds");
        assert_eq!(
            serde_json::from_str::<Value>(&result).expect("result json"),
            json!({ "sum": 3 })
        );
        assert_eq!(
            responder_calls.lock().expect("calls lock").len(),
            1,
            "the responder's foreign handler served the invoke"
        );

        // Deny row: negotiated but unregistered tool → fail-closed
        // `op_unsupported` → D7 dispatch-deny row.
        let err = dialer
            .invoke_tool("tools.echo.boom".to_string(), "{}".to_string())
            .expect_err("unregistered tool is denied");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref kind,
                    ref wire_code,
                    ..
                } if code == "CAPABILITY_PORT_MISSING"
                    && kind.is_none()
                    && wire_code.as_deref() == Some("op_unsupported")
            ),
            "expected dispatch-deny row, got {err:?}"
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_port_invoke_hits_the_absent_ports_deny_branch() {
        let (responder, dialer) = dial_responder_ffi();
        let _ = responder;
        // The `ports` constructor parameter defaults to `None` (the
        // optional-`ports` FFI face): a `port.*` op on a responder built
        // without a `PortsHandler` still answers the documented absent-ports
        // deny branch — passing nothing preserves pre-plan behavior.
        let err = dialer
            .get_knowledge_entry("kb_ffi_missing_entry".to_string())
            .expect_err("absent ports deny");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref kind,
                    ref wire_code,
                    ..
                } if code == "CAPABILITY_PORT_MISSING"
                    && kind.is_none()
                    && wire_code.as_deref() == Some("op_unsupported")
            ),
            "expected absent-ports deny row, got {err:?}"
        );
        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_rejects_invalid_config_with_dial_config() {
        let pair = crate::remote::transport::loopback_transport_pair();
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let peer_keys = HashMap::from([(peer_id_client.clone(), pubkey_client().to_vec())]);

        // Wrong seed length → `Dial { kind: "config" }` (dial precedent).
        let err = match connect_responder_ffi(
            Box::new(LoopbackCallback {
                inner: pair.server.clone(),
            }),
            vec![0u8; 31],
            tool_manifest_json("test-responder"),
            vec![peer_id_client.clone()],
            peer_keys.clone(),
            None,
            None,
        ) {
            Err(error) => error,
            Ok(_) => panic!("short seed must fail the constructor"),
        };
        assert!(
            matches!(err, FfiError::Dial { ref kind, .. } if kind == "config"),
            "expected config dial error, got {err:?}"
        );

        // Malformed manifest JSON → `Dial { kind: "config" }` (dial precedent).
        let err = match connect_responder_ffi(
            Box::new(LoopbackCallback {
                inner: pair.server.clone(),
            }),
            seed_host().to_vec(),
            "{ not json".to_string(),
            vec![peer_id_client.clone()],
            peer_keys.clone(),
            None,
            None,
        ) {
            Err(error) => error,
            Ok(_) => panic!("malformed manifest must fail the constructor"),
        };
        assert!(
            matches!(err, FfiError::Dial { ref kind, .. } if kind == "config"),
            "expected config dial error, got {err:?}"
        );

        // Peer key with the wrong length → `Dial { kind: "config" }`.
        let bad_keys = HashMap::from([(peer_id_client.clone(), vec![0u8; 31])]);
        let err = match connect_responder_ffi(
            Box::new(LoopbackCallback {
                inner: pair.server.clone(),
            }),
            seed_host().to_vec(),
            tool_manifest_json("test-responder"),
            vec![peer_id_client],
            bad_keys,
            None,
            None,
        ) {
            Err(error) => error,
            Ok(_) => panic!("short peer key must fail the constructor"),
        };
        assert!(
            matches!(err, FfiError::Dial { ref kind, .. } if kind == "config"),
            "expected config dial error, got {err:?}"
        );
    }

    #[test]
    fn connect_responder_ffi_allowlist_rejection_surfaces_as_closed_not_dial_error() {
        let pair = crate::remote::transport::loopback_transport_pair();
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());

        // Fail-closed responder: the dialer is not allowlisted.
        let responder = connect_responder_ffi(
            Box::new(LoopbackCallback { inner: pair.server }),
            seed_host().to_vec(),
            tool_manifest_json("test-responder"),
            vec![],
            HashMap::from([(peer_id_client, pubkey_client().to_vec())]),
            None,
            None,
        )
        .expect("constructor has no error path for handshake failures");

        let dial_err = match connect_remote_adapter_ffi(
            Box::new(LoopbackCallback { inner: pair.client }),
            seed_client().to_vec(),
            tool_manifest_json("test-client"),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            None,
        ) {
            Err(error) => error,
            Ok(_) => panic!("allowlist deny must fail the dial"),
        };
        assert!(
            matches!(dial_err, FfiError::Dial { ref kind, .. } if kind == "handshake"),
            "expected handshake dial failure, got {dial_err:?}"
        );

        // The responder surfaces the rejection via state — NOT an error
        // row (the library factory has no constructor error path).
        wait_for("responder to close after the rejected handshake", || {
            responder.state() == "Closed"
        });
        assert_eq!(responder.session_id(), None);
    }

    // ── Ports serving through a foreign `PortsHandler` (D16) ──────────────

    /// Manifest (both ends) declaring the optional families — the
    /// negotiated set must include l2-computable / l5-fork for the
    /// responder's capability gate.
    fn ports_manifest_json(host_id: &str) -> String {
        serde_json::to_string(
            &serde_json::from_value::<spoke_schemas::HostCapabilityManifest>(json!({
                "schema_version": 1,
                "host_id": host_id,
                "roles": ["data-store", "l2-computable"],
                "capabilities": [
                    "spoke-baseline",
                    "spoke-knowledge",
                    "l2-computable",
                    "l5-fork",
                ],
                "namespaces": ["toy_world"],
                "extensions": {},
            }))
            .expect("valid ports manifest"),
        )
        .expect("manifest json")
    }

    /// Loopback pair through both FFI faces with an injected foreign
    /// `PortsHandler` (D16): the responder serves `port.*` through the
    /// callback; the dialer drives baseline + optional families.
    fn dial_responder_ffi_with_ports(
        ports: Option<Box<dyn PortsHandler>>,
    ) -> (Arc<ConnectResponderFFI>, Arc<RemoteAdapterFFI>) {
        let pair = crate::remote::transport::loopback_transport_pair();
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());

        let responder = connect_responder_ffi(
            Box::new(LoopbackCallback { inner: pair.server }),
            seed_host().to_vec(),
            ports_manifest_json("test-responder"),
            vec![peer_id_client.clone()],
            HashMap::from([(peer_id_client.clone(), pubkey_client().to_vec())]),
            ports,
            None,
        )
        .expect("responder constructs");
        // The constructor returns in `Handshaking` (D16: no library
        // constructor error path — block-on covers only the factory future).
        assert_eq!(responder.state(), "Handshaking");

        let dialer = connect_remote_adapter_ffi(
            Box::new(LoopbackCallback { inner: pair.client }),
            seed_client().to_vec(),
            ports_manifest_json("test-client"),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            None,
        )
        .expect("ffi dial");
        assert_eq!(dialer.state(), "Established");
        wait_for("responder handshake to establish", || {
            responder.state() == "Established"
        });
        (responder, dialer)
    }

    /// Foreign `PortsHandler` impl (D16): an in-memory knowledge store plus
    /// canned optional-family answers; records every call. Unknown entries
    /// reject with an application `Rejected` (ordinary deny — not
    /// containment); `kb_ffi_ports_boom` panics (the containment row).
    struct TestPortsHandler {
        entries: Arc<Mutex<HashMap<String, Value>>>,
        calls: Arc<Mutex<Vec<String>>>,
    }

    fn ports_handler() -> (
        Box<TestPortsHandler>,
        Arc<Mutex<HashMap<String, Value>>>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let entries = Arc::new(Mutex::new(HashMap::new()));
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            Box::new(TestPortsHandler {
                entries: Arc::clone(&entries),
                calls: Arc::clone(&calls),
            }),
            entries,
            calls,
        )
    }

    fn knowledge_entry_json(entry_id: &str, canonical_name: &str) -> String {
        serde_json::to_string(&json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "knowledge",
            "canonical_name": canonical_name,
            "status": "active",
            "body": { "summary": "served through the foreign ports callback" },
            "extensions": {},
        }))
        .expect("entry json")
    }

    impl PortsHandler for TestPortsHandler {
        fn get_knowledge_entry(&self, entry_id: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(format!("get_knowledge_entry:{entry_id}"));
            if entry_id == "kb_ffi_ports_boom" {
                panic!("foreign ports handler panic (containment row)");
            }
            match self.entries.lock().expect("entries lock").get(&entry_id).cloned() {
                Some(entry) => Ok(serde_json::to_string(&entry).expect("entry serializes")),
                None => Err(FfiError::Rejected {
                    code: "KNOWLEDGE_ENTRY_NOT_FOUND".into(),
                    message: format!("entry {entry_id} not found"),
                    kind: Some("store_miss".into()),
                    wire_code: None,
                }),
            }
        }

        fn put_knowledge_entry(
            &self,
            entry_json: String,
            _expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("put_knowledge_entry".into());
            let entry: Value =
                serde_json::from_str(&entry_json).expect("test handler receives JSON");
            let entry_id = entry["entry_id"].as_str().expect("entry id").to_string();
            self.entries
                .lock()
                .expect("entries lock")
                .insert(entry_id, entry.clone());
            Ok(entry_json)
        }

        fn get_relation(&self, relation_id: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(format!("get_relation:{relation_id}"));
            Err(FfiError::Rejected {
                code: "INVALID_INPUT".into(),
                message: "relation serving not exercised by this test handler".into(),
                kind: None,
                wire_code: None,
            })
        }

        fn put_relation(
            &self,
            _relation_json: String,
            _expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("put_relation".into());
            Err(FfiError::Rejected {
                code: "INVALID_INPUT".into(),
                message: "relation serving not exercised by this test handler".into(),
                kind: None,
                wire_code: None,
            })
        }

        fn list_knowledge_entries(&self, _scope_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("list_knowledge_entries".into());
            let entries: Vec<Value> = self
                .entries
                .lock()
                .expect("entries lock")
                .values()
                .cloned()
                .collect();
            Ok(serde_json::to_string(&entries).expect("entries serialize"))
        }

        fn list_timeline_events(&self, _scope_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("list_timeline_events".into());
            Ok("[]".to_string())
        }

        fn put_findings(&self, _findings_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("put_findings".into());
            Ok("[]".to_string())
        }

        fn list_rules(&self, _rule_refs: Vec<String>) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("list_rules".into());
            Ok("[]".to_string())
        }

        fn list_peer_host_capability_manifests(&self) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("list_peer_host_capability_manifests".into());
            Ok("[]".to_string())
        }

        fn project(&self, project_request_json: String) -> Result<String, FfiError> {
            self.calls.lock().expect("calls lock").push("project".into());
            let request: Value =
                serde_json::from_str(&project_request_json).expect("test handler receives JSON");
            Ok(serde_json::to_string(&json!({
                "session_id": request["session_id"],
                "entry_id": request["entry_id"],
                "computable": { "tide_level": 2.4, "cargo_tons": 38 },
            }))
            .expect("project response serializes"))
        }

        fn compute(&self, compute_request_json: String) -> Result<String, FfiError> {
            self.calls.lock().expect("calls lock").push("compute".into());
            let request: Value =
                serde_json::from_str(&compute_request_json).expect("test handler receives JSON");
            Ok(serde_json::to_string(&json!({
                "session_id": request["session_id"],
                "entry_id": request["entry_id"],
                "computable": request["computable"],
                "state": request["computable"],
            }))
            .expect("compute response serializes"))
        }

        fn list_fork_timeline_events(&self, scope_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("list_fork_timeline_events".into());
            let scope: Value =
                serde_json::from_str(&scope_json).expect("test handler receives JSON");
            let events = if scope["fork_id"] == "fork_tw_ffi_events" {
                vec![json!({
                    "schema_version": 1,
                    "timeline_event_id": "evt_tw_ffi_storm",
                    "canonical_name": "FFI Fork Storm",
                    "fork_id": "fork_tw_ffi_events",
                    "extensions": {},
                })]
            } else {
                vec![]
            };
            Ok(serde_json::to_string(&events).expect("events serialize"))
        }

        /// Serves the core-op face with a successful zero-result batch. This
        /// double covers the D16 port catalogue; the extraction scenarios
        /// (round-trip, the three unavailability paths, containment,
        /// error-branch normalization) live in the `ke_remote_ffi_tests`
        /// battery below.
        fn extract(&self, extract_request_json: String) -> Result<String, FfiError> {
            self.calls
                .lock()
                .expect("calls lock")
                .push("extract".into());
            let request: Value =
                serde_json::from_str(&extract_request_json).expect("test handler receives JSON");
            Ok(serde_json::to_string(&json!({
                "candidates": [],
                "run": { "run_id": request["run_id"] },
            }))
            .expect("extract response serializes"))
        }

        fn serves_knowledge(&self) -> bool {
            true
        }

        /// The admitted scope: this double serves one fixed scope, so the
        /// three knowledge ops are reached through it and never through the
        /// baseline callbacks. The resolver is not counted as a serve call.
        fn knowledge_scope(&self, _peer_id: String) -> Result<String, FfiError> {
            Ok(json!({ "scope_id": "scope_ffi_ports" }).to_string())
        }

        fn get_scoped_knowledge_entry(
            &self,
            _scope_json: String,
            entry_id: String,
        ) -> Result<String, FfiError> {
            self.get_knowledge_entry(entry_id)
        }

        fn put_scoped_knowledge_entry(
            &self,
            _scope_json: String,
            entry_json: String,
            expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            self.put_knowledge_entry(entry_json, expected_base_revision)
        }

        fn list_scoped_knowledge_entries(&self, _scope_json: String) -> Result<String, FfiError> {
            self.list_knowledge_entries(String::new())
        }
    }

    #[test]
    fn connect_responder_ffi_serves_baseline_ports_through_a_foreign_ports_handler() {
        let (handler, _entries, responder_calls) = ports_handler();
        let (responder, dialer) = dial_responder_ffi_with_ports(Some(handler));

        // Put → the callback receives the entry JSON and stores it; the
        // stored entry JSON comes back as the success payload (JSON
        // round-trip through the callback).
        let entry = knowledge_entry_json("kb_ffi_ports_put", "FFI Ports Put");
        let put_json = dialer
            .put_knowledge_entry(entry.clone(), None)
            .expect("put through the foreign ports handler");
        assert_eq!(put_json, entry);

        // Get → the callback serves the stored entry.
        let get_json = dialer
            .get_knowledge_entry("kb_ffi_ports_put".to_string())
            .expect("get through the foreign ports handler");
        assert_eq!(
            serde_json::from_str::<Value>(&get_json).expect("get json")["canonical_name"],
            "FFI Ports Put"
        );

        // Application-reject passthrough: an unknown entry rejects with the
        // callback's locked code + re-hung `kind` (the inverse of
        // `map_spoke_reject`) — ordinary deny, NOT containment.
        let err = dialer
            .get_knowledge_entry("kb_ffi_ports_missing".to_string())
            .expect_err("unknown entry must reject");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    ref kind,
                    wire_code: None,
                    ..
                } if code == "KNOWLEDGE_ENTRY_NOT_FOUND"
                    && kind.as_deref() == Some("store_miss")
            ),
            "expected application passthrough row, got {err:?}"
        );

        // The scoped put pre-reads its destination to enforce anchor
        // immutability and caller OCC, so the handler sees that read before
        // the write. Exact sequence, not just a count: put pre-read, put,
        // round-trip get, denied get.
        let calls = responder_calls.lock().expect("calls lock");
        assert_eq!(
            *calls,
            vec![
                "get_knowledge_entry:kb_ffi_ports_put".to_string(),
                "put_knowledge_entry".to_string(),
                "get_knowledge_entry:kb_ffi_ports_put".to_string(),
                "get_knowledge_entry:kb_ffi_ports_missing".to_string(),
            ],
            "the foreign ports handler served the anchor/OCC pre-read, the put, \
             the round-trip get, then the denied get"
        );
        drop(calls);
        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_serves_optional_port_families_through_a_foreign_ports_handler() {
        let (handler, _entries, responder_calls) = ports_handler();
        let (responder, dialer) = dial_responder_ffi_with_ports(Some(handler));

        // Project round-trip: the callback answers with the materialized
        // computable view; the dialer parses the ProjectResponse JSON.
        let project_json = dialer
            .project(
                json!({
                    "session_id": "sess_ffi_ports",
                    "entry_id": "kb_ffi_ports_proj",
                    "state": { "tide_level": 2.1, "cargo_tons": 40 },
                })
                .to_string(),
            )
            .expect("project through the foreign ports handler");
        let project: Value = serde_json::from_str(&project_json).expect("project json");
        assert_eq!(project["session_id"], "sess_ffi_ports");
        assert_eq!(project["entry_id"], "kb_ffi_ports_proj");
        assert_eq!(
            project["computable"],
            json!({ "tide_level": 2.4, "cargo_tons": 38 })
        );

        // Compute round-trip: request computable echoed + merged state.
        let compute_json = dialer
            .compute(
                json!({
                    "session_id": "sess_ffi_ports",
                    "entry_id": "kb_ffi_ports_cmp",
                    "computable": { "tide_level": 2.5, "cargo_tons": 37 },
                    "settle": true,
                })
                .to_string(),
            )
            .expect("compute through the foreign ports handler");
        let compute: Value = serde_json::from_str(&compute_json).expect("compute json");
        assert_eq!(
            compute["computable"],
            json!({ "tide_level": 2.5, "cargo_tons": 37 })
        );
        assert_eq!(
            compute["state"],
            json!({ "tide_level": 2.5, "cargo_tons": 37 })
        );

        // Fork round-trip: the callback's canned fork-branch event carries
        // the fork_id through the loopback.
        let events_json = dialer
            .list_fork_timeline_events(
                json!({
                    "scope_id": "pkt_tw_scope",
                    "fork_id": "fork_tw_ffi_events",
                })
                .to_string(),
            )
            .expect("fork round-trip through the foreign ports handler");
        let events: Value = serde_json::from_str(&events_json).expect("events json");
        assert_eq!(events.as_array().expect("array").len(), 1);
        assert_eq!(events[0]["timeline_event_id"], "evt_tw_ffi_storm");
        assert_eq!(events[0]["fork_id"], "fork_tw_ffi_events");

        // Baseline serving stays green in the same session (user lock: the
        // callback serves baseline + optional, not baseline-only).
        let err = dialer
            .get_knowledge_entry("kb_ffi_ports_missing_2".to_string())
            .expect_err("absent entry rejects");
        assert!(
            matches!(err, FfiError::Rejected { ref code, .. } if code == "KNOWLEDGE_ENTRY_NOT_FOUND"),
            "expected application passthrough row, got {err:?}"
        );

        let calls = responder_calls.lock().expect("calls lock");
        assert_eq!(
            calls.iter().filter(|call| call.as_str() == "project").count(),
            1,
            "the foreign ports handler served project"
        );
        assert_eq!(
            calls.iter().filter(|call| call.as_str() == "compute").count(),
            1,
            "the foreign ports handler served compute"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.as_str() == "list_fork_timeline_events")
                .count(),
            1,
            "the foreign ports handler served list_fork_timeline_events"
        );
        dialer.close();
        responder.close();
    }

    #[test]
    fn connect_responder_ffi_contains_a_panicking_foreign_ports_handler_and_the_session_survives() {
        let (handler, _entries, _calls) = ports_handler();
        let (responder, dialer) = dial_responder_ffi_with_ports(Some(handler));

        // Foreign panic inside the callback → the bridge's JoinError
        // containment row → INTERNAL_ERROR with details: None (the serve
        // loop's own catch_unwind stays the last line of defense).
        let err = dialer
            .get_knowledge_entry("kb_ffi_ports_boom".to_string())
            .expect_err("panicking handler must be contained");
        assert!(
            matches!(
                err,
                FfiError::Rejected {
                    ref code,
                    kind: None,
                    wire_code: None,
                    ..
                } if code == "INTERNAL_ERROR"
            ),
            "expected containment row, got {err:?}"
        );

        // The session survived: a healthy op still serves through the
        // callback (post-containment healthy invoke).
        let healthy = dialer
            .put_knowledge_entry(
                knowledge_entry_json("kb_ffi_ports_after", "After Containment"),
                None,
            )
            .expect("post-containment put succeeds");
        assert_eq!(
            serde_json::from_str::<Value>(&healthy).expect("put json")["entry_id"].as_str(),
            Some("kb_ffi_ports_after")
        );

        dialer.close();
        responder.close();
    }
}

#[cfg(all(test, feature = "remote-adapter"))]
mod multi_peer_router_ffi_tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;
    use serde_json::{json, Value};
    use spoke_fixture_toy_world::ToyWorldAdapter;
    use spoke_operations::spoke_ok;

    use crate::core::derive_peer_id_from_ed25519_pubkey;
    use crate::remote::{
        connect_remote_adapter, connect_responder, ConnectResponderOptions, RemoteAdapter,
        RemoteAdapterOptions, RemoteIdentity,
    };
    use crate::test_support::loopback_oracle::{
        fresh_entry, manifest, pubkey_client, seed_client, start_loopback_host,
        upsert_request, LoopbackHost, LoopbackHostOptions,
    };

    use super::ffi_runtime;
    use super::multi_peer_router_ffi::{new_multi_peer_router_ffi, MultiPeerRouterFFI};
    use super::remote_adapter_ffi::{FfiError, RemoteAdapterFFI};

    async fn dial_peer(
        host_seed: [u8; 32],
        host_manifest: spoke_schemas::HostCapabilityManifest,
    ) -> (Arc<RemoteAdapter>, LoopbackHost) {
        let host_pubkey = SigningKey::from_bytes(&host_seed)
            .verifying_key()
            .to_bytes();
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&host_pubkey);
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());

        let pair = crate::remote::transport::loopback_transport_pair();
        let host = start_loopback_host(LoopbackHostOptions {
            transport: Arc::new(pair.server),
            host_seed,
            host_manifest,
            allowlist: vec![peer_id_client.clone()],
            adapter: Arc::new(ToyWorldAdapter::default()),
            delay: Box::new(|_| 0),
            response_override: None,
            session_peer_ids: None,
        })
        .await;
        let client = connect_remote_adapter(RemoteAdapterOptions {
            transport: Arc::new(pair.client),
            local_identity: RemoteIdentity {
                seed: seed_client(),
            },
            // Every family the fixtures advertise, so each peer's
            // intersection is non-empty; peer selection still reads each
            // hello's own capabilities.
            local_manifest: manifest(
                "test-client",
                &["spoke-baseline", "spoke-knowledge", "l2-computable"],
            ),
            remote_pubkey: host_pubkey,
            allowlist: vec![peer_id_host],
            invoke_timeout_ms: None,
            capability_token: None,
        })
        .await
        .expect("dial");
        (client, host)
    }


    fn manifest_with(
        host_id: &str,
        capabilities: &[&str],
        roles: &[&str],
        namespaces: &[&str],
    ) -> spoke_schemas::HostCapabilityManifest {
        serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "host_id": host_id,
            "roles": roles,
            "capabilities": capabilities,
            "namespaces": namespaces,
            "extensions": {},
        }))
        .expect("valid HostCapabilityManifest")
    }

    fn parse_manifest_json(json: &str) -> spoke_schemas::HostCapabilityManifest {
        serde_json::from_str(json).expect("manifest JSON")
    }

    fn orchestrate_upsert_via_ffi(router: &MultiPeerRouterFFI, request: &spoke_schemas::UpsertRequest) {
        for entry in &request.knowledge_entries {
            match router.get_knowledge_entry(entry.entry_id.clone()) {
                Ok(_) => {}
                Err(FfiError::Rejected { code, .. }) if code == "KNOWLEDGE_ENTRY_NOT_FOUND" => {}
                Err(err) => panic!("upsert get via ffi router: {err:?}"),
            }
            let entry_json = serde_json::to_string(entry).expect("entry json");
            router
                .put_knowledge_entry(entry_json, None)
                .expect("upsert put via ffi router");
        }
    }

    #[test]
    fn multi_peer_router_ffi_routes_orchestrate_upsert_equivalent_to_capable_peer() {
        let (baseline_adapter, baseline_host) = ffi_runtime().block_on(async {
            dial_peer([0xa1; 32], manifest("host-baseline", &["spoke-baseline", "spoke-knowledge"])).await
        });
        let (computable_adapter, computable_host) = ffi_runtime().block_on(async {
            dial_peer([0xb2; 32], manifest("host-computable", &["l2-computable"])).await
        });

        let router = new_multi_peer_router_ffi();
        let baseline_ffi = RemoteAdapterFFI::from_adapter(baseline_adapter.clone());
        let computable_ffi = RemoteAdapterFFI::from_adapter(computable_adapter.clone());
        router
            .register_peer(baseline_ffi)
            .expect("register baseline");
        router
            .register_peer(computable_ffi)
            .expect("register computable");

        let request = upsert_request(&[fresh_entry("kb_mpr_ffi_upsert", "FFI Router Upsert")]);
        orchestrate_upsert_via_ffi(&router, &request);

        assert_eq!(baseline_host.stats().invokes_dispatched, 2);
        assert_eq!(computable_host.stats().invokes_dispatched, 0);
        assert!(ffi_runtime().block_on(
            baseline_host
                .inner
                .adapter
                .get_knowledge_entry("kb_mpr_ffi_upsert")
        ).is_ok());

        baseline_adapter.close();
        computable_adapter.close();
        baseline_host.close();
        computable_host.close();
    }

    #[test]
    fn multi_peer_router_ffi_rejects_no_capable_peer_for_baseline_ops() {
        let (computable_adapter, computable_host) = ffi_runtime().block_on(async {
            dial_peer([0xb2; 32], manifest("host-computable", &["l2-computable"])).await
        });

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(computable_adapter.clone()))
            .expect("register computable");

        let entry = fresh_entry("kb_mpr_ffi_nomatch", "No Match");
        let err = router
            .put_knowledge_entry(serde_json::to_string(&entry).expect("entry json"), None)
            .expect_err("no capable peer must reject");

        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                kind: Some(kind),
                wire_code: Some(wire),
                ..
            } if code == "CAPABILITY_PORT_MISSING" && kind == "no_capable_peer" && wire == "no_capable_peer"
        ));
        assert_eq!(computable_host.stats().invokes_dispatched, 0);

        computable_adapter.close();
        computable_host.close();
    }

    #[test]
    fn multi_peer_router_ffi_breaks_ties_on_lowest_peer_id() {
        let (alpha_adapter, alpha_host) = ffi_runtime().block_on(async {
            dial_peer([0xc3; 32], manifest("host-alpha", &["spoke-baseline", "spoke-knowledge"])).await
        });
        let (beta_adapter, beta_host) = ffi_runtime().block_on(async {
            dial_peer(
                [0xd4; 32],
                manifest("host-beta", &["spoke-baseline", "l2-computable"]),
            )
            .await
        });
        let (gamma_adapter, gamma_host) = ffi_runtime().block_on(async {
            dial_peer([0xe5; 32], manifest("host-gamma", &["l2-computable"])).await
        });

        let alpha_id = alpha_adapter.remote_peer_id().expect("alpha peer id");
        let beta_id = beta_adapter.remote_peer_id().expect("beta peer id");

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(alpha_adapter.clone()))
            .expect("register alpha");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(beta_adapter.clone()))
            .expect("register beta");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(gamma_adapter.clone()))
            .expect("register gamma");

        let request = upsert_request(&[fresh_entry("kb_mpr_ffi_tiebreak", "Tie-Break")]);
        orchestrate_upsert_via_ffi(&router, &request);

        let (expected_host, other_host) = if alpha_id < beta_id {
            (&alpha_host, &beta_host)
        } else {
            (&beta_host, &alpha_host)
        };
        assert_eq!(expected_host.stats().invokes_dispatched, 2);
        assert_eq!(other_host.stats().invokes_dispatched, 0);
        assert_eq!(gamma_host.stats().invokes_dispatched, 0);

        alpha_adapter.close();
        beta_adapter.close();
        gamma_adapter.close();
        alpha_host.close();
        beta_host.close();
        gamma_host.close();
    }

    #[test]
    fn multi_peer_router_ffi_composes_host_capability_manifest_with_lex_ordered_peers() {
        use serde_json::Value;
        use spoke_schemas::host_capability_manifest::ExtensionKey;

        let (alpha_adapter, alpha_host) = ffi_runtime().block_on(async {
            dial_peer(
                [0xa1; 32],
                manifest_with(
                    "host-alpha",
                    &["spoke-baseline", "spoke-knowledge"],
                    &["data-store"],
                    &["alpha"],
                ),
            )
            .await
        });
        let (beta_adapter, beta_host) = ffi_runtime().block_on(async {
            dial_peer(
                [0xb2; 32],
                manifest_with(
                    "host-beta",
                    &["spoke-baseline", "l2-computable"],
                    &["data-store", "checker"],
                    &["alpha", "beta"],
                ),
            )
            .await
        });

        let alpha_id = alpha_adapter.remote_peer_id().expect("alpha peer id");
        let beta_id = beta_adapter.remote_peer_id().expect("beta peer id");
        let mut expected_peer_order = vec![alpha_id.clone(), beta_id.clone()];
        expected_peer_order.sort();

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(beta_adapter.clone()))
            .expect("register beta");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(alpha_adapter.clone()))
            .expect("register alpha");

        let composed_json = router
            .get_host_capability_manifest()
            .expect("composed manifest via ffi");
        let composed = parse_manifest_json(&composed_json);

        assert_eq!(composed.host_id.as_str(), "multi-peer-router");
        let mut capabilities = composed.capabilities.clone();
        capabilities.sort();
        assert_eq!(
            capabilities,
            vec!["l2-computable", "spoke-baseline", "spoke-knowledge"]
        );
        let mut roles = composed.roles.clone();
        roles.sort();
        assert_eq!(roles, vec!["checker", "data-store"]);
        let mut namespaces: Vec<&str> = composed.namespaces.iter().map(|ns| ns.as_str()).collect();
        namespaces.sort();
        assert_eq!(namespaces, vec!["alpha", "beta"]);
        assert!(composed.authority.is_none());

        let router_ext = composed
            .extensions
            .get(&ExtensionKey::try_from("router").expect("router key"))
            .expect("router extensions");
        let peers = router_ext
            .get("peers")
            .and_then(Value::as_array)
            .expect("peers array");
        let peer_ids: Vec<String> = peers
            .iter()
            .map(|value| value.as_str().expect("peer id string").to_string())
            .collect();
        assert_eq!(peer_ids, expected_peer_order);

        alpha_adapter.close();
        beta_adapter.close();
        alpha_host.close();
        beta_host.close();
    }

    #[test]
    fn multi_peer_router_ffi_lists_peer_manifests_in_lex_peer_id_order() {
        let (alpha_adapter, alpha_host) = ffi_runtime().block_on(async {
            dial_peer(
                [0xa1; 32],
                manifest_with("host-alpha", &["spoke-baseline", "spoke-knowledge"], &["data-store"], &["alpha"]),
            )
            .await
        });
        let (beta_adapter, beta_host) = ffi_runtime().block_on(async {
            dial_peer(
                [0xb2; 32],
                manifest_with("host-beta", &["l2-computable"], &["checker"], &["beta"]),
            )
            .await
        });

        let alpha_id = alpha_adapter.remote_peer_id().expect("alpha peer id");
        let beta_id = beta_adapter.remote_peer_id().expect("beta peer id");
        let (first_host_id, second_host_id) = if alpha_id < beta_id {
            ("host-alpha", "host-beta")
        } else {
            ("host-beta", "host-alpha")
        };

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(beta_adapter.clone()))
            .expect("register beta");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(alpha_adapter.clone()))
            .expect("register alpha");

        let manifests_json = router
            .list_peer_host_capability_manifests()
            .expect("per-peer manifests via ffi");
        let manifests: Vec<spoke_schemas::HostCapabilityManifest> =
            serde_json::from_str(&manifests_json).expect("manifest array JSON");
        let host_ids: Vec<&str> = manifests
            .iter()
            .map(|manifest| manifest.host_id.as_str())
            .collect();
        assert_eq!(host_ids, vec![first_host_id, second_host_id]);

        alpha_adapter.close();
        beta_adapter.close();
        alpha_host.close();
        beta_host.close();
    }

    #[test]
    fn multi_peer_router_ffi_empty_router_returns_empty_manifest_views() {
        let router = new_multi_peer_router_ffi();

        let peers_json = router
            .list_peer_host_capability_manifests()
            .expect("empty per-peer list");
        let peers: Vec<spoke_schemas::HostCapabilityManifest> =
            serde_json::from_str(&peers_json).expect("empty manifest array");
        assert!(peers.is_empty());

        let composed = parse_manifest_json(
            &router
                .get_host_capability_manifest()
                .expect("empty composed manifest"),
        );
        assert_eq!(composed.host_id.as_str(), "multi-peer-router");
        assert!(composed.capabilities.is_empty());
        assert!(composed.roles.is_empty());
        assert!(composed.namespaces.is_empty());
        assert!(composed.authority.is_none());
    }

    #[test]
    fn multi_peer_router_ffi_unregister_leaves_adapter_usable() {
        let (adapter, host) = ffi_runtime().block_on(async {
            dial_peer([0xc3; 32], manifest("host-unreg", &["spoke-baseline", "spoke-knowledge"])).await
        });
        let ffi_adapter = RemoteAdapterFFI::from_adapter(adapter.clone());
        let peer_id = adapter.remote_peer_id().expect("peer id");

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(ffi_adapter.clone())
            .expect("register peer");
        assert_eq!(router.list_peers(), vec![peer_id.clone()]);

        router.unregister_peer(peer_id.clone());
        assert!(router.list_peers().is_empty());

        assert_eq!(ffi_adapter.state(), "Established");
        let manifest = parse_manifest_json(
            &ffi_adapter
                .get_host_capability_manifest()
                .expect("adapter manifest after unregister"),
        );
        assert_eq!(manifest.host_id.as_str(), "host-unreg");

        let entry = fresh_entry("kb_mpr_ffi_after_unregister", "After Unregister");
        ffi_adapter
            .put_knowledge_entry(serde_json::to_string(&entry).expect("entry json"), None)
            .expect("invoke via adapter after router unregister");
        assert_eq!(host.stats().invokes_dispatched, 1);

        adapter.close();
        host.close();
    }

    // ── D15: `MultiPeerRouterFFI.invoke_tool` (router tool face) ──────────

    /// Tool-carrying manifest: every tool capability id appears both in
    /// `capabilities[]` (the router's tools hard filter — the required
    /// capability IS the op string) and in `tools[]` (hello descriptors).
    fn tool_manifest_with(
        host_id: &str,
        capabilities: &[&str],
        tool_ids: &[&str],
    ) -> spoke_schemas::HostCapabilityManifest {
        serde_json::from_value(json!({
            "schema_version": 1,
            "host_id": host_id,
            "roles": ["data-store"],
            "capabilities": capabilities,
            "namespaces": ["math", "echo"],
            "extensions": {},
            "tools": tool_ids
                .iter()
                .map(|id| json!({
                    "schema_version": 1,
                    "capability_id": id,
                    "op": id,
                    "description": id,
                    "input": { "type": "object" },
                    "output": { "type": "object" },
                }))
                .collect::<Vec<_>>(),
        }))
        .expect("valid tool manifest")
    }

    /// Records the arguments object and returns `{ "sum": a + b }`.
    fn add_handler(calls: Arc<Mutex<Vec<Value>>>) -> crate::remote::ToolHandler {
        Arc::new(move |args: Value| {
            let calls = Arc::clone(&calls);
            Box::pin(async move {
                calls.lock().expect("calls lock").push(args.clone());
                let a = args.get("a").and_then(Value::as_i64).unwrap_or(0);
                let b = args.get("b").and_then(Value::as_i64).unwrap_or(0);
                spoke_ok(json!({ "sum": a + b }))
            })
        })
    }

    /// Records the arguments object and returns `{ "echo": args }`.
    fn echo_handler(calls: Arc<Mutex<Vec<Value>>>) -> crate::remote::ToolHandler {
        Arc::new(move |args: Value| {
            let calls = Arc::clone(&calls);
            Box::pin(async move {
                calls.lock().expect("calls lock").push(args.clone());
                spoke_ok(json!({ "echo": args }))
            })
        })
    }

    /// Dial one library adapter against a `connect_responder` serving double
    /// that answers `tools.*` invokes (D14 topology: router tool invokes
    /// travel initiator→responder and are served by the peer's responder-side
    /// tool serving). The dialer advertises the same tool set as its peer so
    /// the negotiated capabilities include the `tools.*` ops (D13 gate).
    async fn dial_tool_peer(
        host_seed: [u8; 32],
        host_manifest: spoke_schemas::HostCapabilityManifest,
    ) -> (Arc<RemoteAdapter>, Arc<crate::remote::ConnectResponder>) {
        let host_pubkey = SigningKey::from_bytes(&host_seed)
            .verifying_key()
            .to_bytes();
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&host_pubkey);
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());

        let pair = crate::remote::transport::loopback_transport_pair();
        let responder = connect_responder(ConnectResponderOptions {
            transport: Arc::new(pair.server),
            identity: RemoteIdentity { seed: host_seed },
            manifest: host_manifest.clone(),
            allowlist: vec![peer_id_client.clone()],
            peer_keys: HashMap::from([(peer_id_client.clone(), pubkey_client())]),
            ports: None,
            invoke_timeout_ms: None,
        })
        .await;
        let client = connect_remote_adapter(RemoteAdapterOptions {
            transport: Arc::new(pair.client),
            local_identity: RemoteIdentity {
                seed: seed_client(),
            },
            local_manifest: host_manifest,
            remote_pubkey: host_pubkey,
            allowlist: vec![peer_id_host],
            invoke_timeout_ms: None,
            capability_token: None,
        })
        .await
        .expect("dial");
        (client, responder)
    }

    #[test]
    fn multi_peer_router_ffi_invoke_tool_routes_to_the_peer_whose_manifest_offers_the_tool() {
        let (add_adapter, add_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf1; 32],
                tool_manifest_with(
                    "host-add",
                    &["spoke-baseline", "tools.math.add"],
                    &["tools.math.add"],
                ),
            )
            .await
        });
        let (echo_adapter, echo_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf2; 32],
                tool_manifest_with(
                    "host-echo",
                    &["spoke-baseline", "tools.echo.echo"],
                    &["tools.echo.echo"],
                ),
            )
            .await
        });
        let add_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let echo_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        add_responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&add_calls)));
        echo_responder.register_tool_handler(
            "tools.echo.echo",
            echo_handler(Arc::clone(&echo_calls)),
        );

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(add_adapter.clone()))
            .expect("register add peer");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(echo_adapter.clone()))
            .expect("register echo peer");

        // tools.math.add is advertised only by the add peer.
        let sum_json = router
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 20, "b": 22}"#.to_string())
            .expect("add routes to the capable peer");
        let sum: Value = serde_json::from_str(&sum_json).expect("sum json");
        assert_eq!(sum, json!({ "sum": 42 }));
        assert_eq!(add_calls.lock().expect("add calls lock").len(), 1);
        assert!(echo_calls.lock().expect("echo calls lock").is_empty());

        // tools.echo.echo is advertised only by the echo peer.
        let echo_json = router
            .invoke_tool("tools.echo.echo".to_string(), r#"{"msg": "hi"}"#.to_string())
            .expect("echo routes to the capable peer");
        let echo: Value = serde_json::from_str(&echo_json).expect("echo json");
        assert_eq!(echo, json!({ "echo": { "msg": "hi" } }));
        assert_eq!(echo_calls.lock().expect("echo calls lock").len(), 1);
        assert_eq!(add_calls.lock().expect("add calls lock").len(), 1);

        add_adapter.close();
        echo_adapter.close();
        add_responder.close();
        echo_responder.close();
    }

    #[test]
    fn multi_peer_router_ffi_invoke_tool_fails_fast_on_bad_input_with_zero_router_traffic() {
        let (add_adapter, add_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf7; 32],
                tool_manifest_with(
                    "host-add",
                    &["spoke-baseline", "tools.math.add"],
                    &["tools.math.add"],
                ),
            )
            .await
        });
        let add_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        add_responder.register_tool_handler(
            "tools.math.add",
            add_handler(Arc::clone(&add_calls)),
        );

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(add_adapter.clone()))
            .expect("register add peer");

        // Non-`tools.` id → INVALID_INPUT with the offending id in message,
        // before any peer selection (D15 grammar fail-fast, zero wire
        // traffic) — even though the registered peer WOULD be capable.
        let err = router
            .invoke_tool("port.x".to_string(), r#"{}"#.to_string())
            .expect_err("non-tools id must reject");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                message,
                kind: None,
                wire_code: None,
                ..
            } if code == "INVALID_INPUT" && message.contains("port.x")
        ));

        // Malformed arguments JSON → INVALID_INPUT with the parse error in
        // message (D15 FFI-boundary parse row), also zero wire traffic.
        let err = router
            .invoke_tool("tools.math.add".to_string(), "{ not json".to_string())
            .expect_err("malformed arguments json must reject");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                message,
                kind: None,
                wire_code: None,
                ..
            } if code == "INVALID_INPUT"
                && message.contains("invalid tool arguments JSON")
                && message.contains("key must be a string")
        ));
        assert!(
            add_calls.lock().expect("add calls lock").is_empty(),
            "fail-fast must not reach any serving double"
        );

        add_adapter.close();
        add_responder.close();
    }

    #[test]
    fn multi_peer_router_ffi_invoke_tool_breaks_ties_on_the_lowest_peer_id() {
        let (alpha_adapter, alpha_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf3; 32],
                tool_manifest_with(
                    "host-alpha",
                    &["spoke-baseline", "tools.math.add"],
                    &["tools.math.add"],
                ),
            )
            .await
        });
        let (beta_adapter, beta_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf4; 32],
                tool_manifest_with(
                    "host-beta",
                    &["spoke-baseline", "tools.math.add"],
                    &["tools.math.add"],
                ),
            )
            .await
        });
        let (gamma_adapter, gamma_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf5; 32],
                tool_manifest_with(
                    "host-gamma",
                    &["spoke-baseline", "tools.echo.echo"],
                    &["tools.echo.echo"],
                ),
            )
            .await
        });
        let alpha_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let beta_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let gamma_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        alpha_responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&alpha_calls)));
        beta_responder.register_tool_handler("tools.math.add", add_handler(Arc::clone(&beta_calls)));
        gamma_responder.register_tool_handler(
            "tools.echo.echo",
            echo_handler(Arc::clone(&gamma_calls)),
        );

        let alpha_id = alpha_adapter.remote_peer_id().expect("alpha peer id");
        let beta_id = beta_adapter.remote_peer_id().expect("beta peer id");

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(beta_adapter.clone()))
            .expect("register beta");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(alpha_adapter.clone()))
            .expect("register alpha");
        router
            .register_peer(RemoteAdapterFFI::from_adapter(gamma_adapter.clone()))
            .expect("register gamma");

        let result_json = router
            .invoke_tool("tools.math.add".to_string(), r#"{"a": 1, "b": 2}"#.to_string())
            .expect("tie-break invoke routes");
        let result: Value = serde_json::from_str(&result_json).expect("result json");
        assert_eq!(result, json!({ "sum": 3 }));

        // Deterministic tie-break: the lowest peer_id (UTF-8 byte order)
        // serves the invoke; the higher matching peer stays idle.
        let (winner_calls, loser_calls) = if alpha_id < beta_id {
            (alpha_calls, beta_calls)
        } else {
            (beta_calls, alpha_calls)
        };
        assert_eq!(
            winner_calls.lock().expect("winner lock").len(),
            1,
            "lowest peer_id must serve the tool invoke"
        );
        assert!(loser_calls.lock().expect("loser lock").is_empty());
        assert!(
            gamma_calls.lock().expect("gamma calls lock").is_empty(),
            "the non-matching third peer must receive zero invokes"
        );

        alpha_adapter.close();
        beta_adapter.close();
        gamma_adapter.close();
        alpha_responder.close();
        beta_responder.close();
        gamma_responder.close();
    }

    #[test]
    fn multi_peer_router_ffi_invoke_tool_rejects_no_capable_peer_with_capability_id_in_message() {
        let (echo_adapter, echo_responder) = ffi_runtime().block_on(async {
            dial_tool_peer(
                [0xf6; 32],
                tool_manifest_with(
                    "host-echo",
                    &["spoke-baseline", "tools.echo.echo"],
                    &["tools.echo.echo"],
                ),
            )
            .await
        });
        let echo_calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        echo_responder.register_tool_handler(
            "tools.echo.echo",
            echo_handler(Arc::clone(&echo_calls)),
        );

        let router = new_multi_peer_router_ffi();
        router
            .register_peer(RemoteAdapterFFI::from_adapter(echo_adapter.clone()))
            .expect("register echo peer");

        // No registered peer advertises tools.math.add → the locked terminal
        // reject, with the capability id embedded in the message.
        let err = router
            .invoke_tool("tools.math.add".to_string(), r#"{}"#.to_string())
            .expect_err("no capable peer must reject");
        assert!(matches!(
            err,
            FfiError::Rejected {
                code,
                message,
                kind: Some(kind),
                wire_code: Some(wire),
                ..
            } if code == "CAPABILITY_PORT_MISSING"
                && kind == "no_capable_peer"
                && wire == "no_capable_peer"
                && message.contains("tools.math.add")
        ));
        assert!(
            echo_calls.lock().expect("echo calls lock").is_empty(),
            "no capable peer must not reach any serving double"
        );

        echo_adapter.close();
        echo_responder.close();
    }


}


// ── KE remote FFI battery: `extract` service + ownership gate (F1–F3) ────
//
// The library battery lives in `tests/remote_loopback.rs`; this one proves the
// *foreign* face mirrors it: the dialer method, the callback method and the
// bridge — the three distinct unavailability paths (unnegotiated capability /
// absent `ports` / a callback that declines to serve), the response
// error-branch normalization, callback containment, and the F2 ownership
// conjunct on the existing `list_knowledge_entries` witness (OQ-FFI-1).
#[cfg(all(test, feature = "remote-adapter"))]
mod ke_remote_ffi_tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};

    use crate::core::derive_peer_id_from_ed25519_pubkey;
    use crate::remote::transport::Transport as RemoteAsyncTransport;
    use crate::test_support::loopback_oracle::{
        pubkey_client, pubkey_host, seed_client, seed_host,
    };

    use super::connect_responder_ffi::{connect_responder_ffi, ConnectResponderFFI};
    use super::ffi_runtime;
    use super::foreign_ports_handler::PortsHandler;
    use super::foreign_transport::{Transport as FfiTransport, TransportError};
    use super::remote_adapter_ffi::{connect_remote_adapter_ffi, FfiError, RemoteAdapterFFI};

    /// Callback `Transport` impl over the loopback end — the same shape the
    /// other FFI batteries use (a binding wraps its connected socket).
    struct LoopbackCallback {
        inner: crate::remote::transport::LoopbackTransport,
    }

    impl FfiTransport for LoopbackCallback {
        fn send(&self, envelope: Vec<u8>) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.send(&envelope))
                .map_err(Into::into)
        }

        fn recv(&self) -> Result<Vec<u8>, TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.recv())
                .map_err(Into::into)
        }

        fn close(&self) -> Result<(), TransportError> {
            ffi_runtime()
                .handle()
                .block_on(self.inner.close())
                .map_err(Into::into)
        }
    }

    /// Both peers' hello manifests: the baseline capability plus whatever the
    /// scenario negotiates — a capability must appear in *both* hellos to be
    /// negotiated, so the omitted side is how the deny scenarios are set up.
    fn ke_manifest_json(host_id: &str, capabilities: &[&str]) -> String {
        let mut all = vec!["spoke-baseline", "spoke-knowledge"];
        all.extend_from_slice(capabilities);
        serde_json::to_string(&json!({
            "schema_version": 1,
            "host_id": host_id,
            "roles": ["data-store"],
            "capabilities": all,
            "namespaces": ["toy_world"],
            "extensions": {},
        }))
        .expect("ke manifest json")
    }

    /// Bounded poll for the handshake to settle — the responder constructor
    /// returns in `Handshaking` (D16: the dialer hello is the sync point).
    fn wait_for<F: Fn() -> bool>(what: &str, check: F) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !check() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Loopback FFI pair for the KE remote battery: the responder serves an
    /// injected foreign `PortsHandler` (or the documented absent-ports deny
    /// when `None`), the dialer drives `extract` / `list_knowledge_entries`.
    fn dial_ke_remote(
        client_capabilities: &[&str],
        responder_capabilities: &[&str],
        ports: Option<Box<dyn PortsHandler>>,
    ) -> (Arc<ConnectResponderFFI>, Arc<RemoteAdapterFFI>) {
        let pair = crate::remote::transport::loopback_transport_pair();
        let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());

        let responder = connect_responder_ffi(
            Box::new(LoopbackCallback { inner: pair.server }),
            seed_host().to_vec(),
            ke_manifest_json("test-responder", responder_capabilities),
            vec![peer_id_client.clone()],
            HashMap::from([(peer_id_client, pubkey_client().to_vec())]),
            ports,
            None,
        )
        .expect("responder constructs");

        let dialer = connect_remote_adapter_ffi(
            Box::new(LoopbackCallback { inner: pair.client }),
            seed_client().to_vec(),
            ke_manifest_json("test-client", client_capabilities),
            pubkey_host().to_vec(),
            vec![peer_id_host],
            None,
        )
        .expect("ffi dial");
        assert_eq!(dialer.state(), "Established");
        wait_for("responder handshake to establish", || {
            responder.state() == "Established"
        });
        (responder, dialer)
    }

    /// An `extract` request for the scenario's run id (`sources` carry
    /// references only — source loading is the serving host's business).
    fn extract_request_json(run_id: &str) -> String {
        json!({
            "run_id": run_id,
            "sources": [
                { "schema_version": 1, "source_id": "manuscript/ch1", "extensions": {} },
                { "schema_version": 1, "source_id": "manuscript/ch2", "extensions": {} },
            ],
        })
        .to_string()
    }

    /// A Scope carrying a reader viewpoint plus opaque extension values the
    /// callback must receive unchanged.
    fn viewpoint_scope_json() -> String {
        json!({
            "scope_id": "toy-scope-001",
            "viewpoint": "kb_tw_mira",
            "entry_types": ["note"],
            "extensions": { "product": { "viewpoint": "decoy", "owner": "someone" } },
        })
        .to_string()
    }

    /// How the foreign handler answers the `knowledge_scope` admission probe.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ScopeAnswer {
        /// Answer immediately with the admitted scope.
        Serve,
        /// Park until the test releases the gate — the responder's worker
        /// must survive a blocking resolver, not strand the request.
        Block,
        /// Panic — the bridge must turn it into the admission refusal instead
        /// of unwinding the responder task.
        Panic,
    }

    /// Coordination point for [`ScopeAnswer::Block`]: the resolver signals it
    /// has parked, then waits until the test releases it — the test drives
    /// the same session in between, and neither side guesses with a sleep.
    struct ScopeGate {
        /// How many resolvers are parked at once.
        entered: Mutex<usize>,
        entered_cv: Condvar,
        released: Mutex<bool>,
        released_cv: Condvar,
    }

    impl ScopeGate {
        fn new() -> Self {
            Self {
                entered: Mutex::new(0),
                entered_cv: Condvar::new(),
                released: Mutex::new(false),
                released_cv: Condvar::new(),
            }
        }

        /// Resolver side: announce the park, then block until released.
        fn block_until_released(&self) {
            *self.entered.lock().expect("entered lock") += 1;
            self.entered_cv.notify_all();
            let mut released = self.released.lock().expect("released lock");
            while !*released {
                released = self.released_cv.wait(released).expect("released wait");
            }
        }

        /// Test side: bounded wait for `wanted` resolvers to be parked at the
        /// same time; `false` when the deadline passes with fewer. A hang
        /// fails the assertion instead of blocking the suite.
        fn wait_for_entered(&self, wanted: usize, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            let mut entered = self.entered.lock().expect("entered lock");
            while *entered < wanted {
                let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                let (guard, _) = self
                    .entered_cv
                    .wait_timeout(entered, remaining)
                    .expect("entered wait");
                entered = guard;
            }
            true
        }

        /// Test side: bounded wait for one resolver to park.
        fn wait_entered(&self, timeout: Duration) {
            assert!(
                self.wait_for_entered(1, timeout),
                "the resolver must park before the timeout"
            );
        }

        /// Test side: let the parked resolver return.
        fn release(&self) {
            *self.released.lock().expect("released lock") = true;
            self.released_cv.notify_all();
        }
    }

    /// Releases the gate when the test leaves by panic: the FFI runtime is
    /// process-wide, so a stranded park would hang the rest of the suite.
    struct ReleaseOnDrop(Arc<ScopeGate>);

    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            self.0.release();
        }
    }

    /// How long the test waits for the resolver to park: far under the 5 s
    /// invoke timeout, so a stranded op fails the assertion, not the suite.
    const SCOPE_RESOLVER_PARK_TIMEOUT: Duration = Duration::from_secs(5);

    /// How long the baseline op may take while every worker is parked: same
    /// bound, so a stranded round trip fails the assertion, not the suite.
    const SCOPE_BASELINE_TIMEOUT: Duration = Duration::from_secs(5);

    /// Worker threads the shared FFI runtime runs with — the runtime's own
    /// rule (`TOKIO_WORKER_THREADS` override, else available parallelism).
    /// The runtime is a process-wide `OnceLock`, so its count cannot be
    /// configured for the test; derive the same number instead.
    fn ffi_worker_threads() -> usize {
        std::env::var("TOKIO_WORKER_THREADS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| {
                std::thread::available_parallelism().map_or(1, |count| count.get())
            })
    }

    /// How the foreign handler answers an `extract` call.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ExtractAnswer {
        /// One provisional candidate per declared source, echoing the run id.
        Batch,
        /// The `ExtractResponse` error branch returned as `Ok` — the shape the
        /// responder normalizes through the library F1 path.
        ErrorBranch,
        /// `Ok` that is not JSON — the bridge containment row.
        Malformed,
        /// An application refusal: this binding does not serve extraction.
        ApplicationRefusal,
    }

    /// Foreign `PortsHandler` double for the KE remote battery: `extract` per
    /// [`ExtractAnswer`], `port.scope.list_knowledge_entries` from a fixed
    /// store; every call and every received request/scope JSON is recorded.
    struct KeRemotePortsHandler {
        answer: ExtractAnswer,
        entries: Vec<Value>,
        /// The `Scope` the resolver admits. A list must name it exactly, so a
        /// battery that lists with a viewpoint admits that viewpoint first.
        admitted_scope_json: String,
        /// How the resolver answers its admission probe.
        scope_answer: ScopeAnswer,
        /// The gate a [`ScopeAnswer::Block`] resolver parks on.
        scope_gate: Option<Arc<ScopeGate>>,
        extract_requests: Arc<Mutex<Vec<Value>>>,
        scope_calls: Arc<Mutex<Vec<Value>>>,
    }

    impl KeRemotePortsHandler {
        /// Admits the reader viewpoint too, so a list that names it serves.
        fn admitting_viewpoint(mut self: Box<Self>, viewpoint: &str) -> Box<Self> {
            self.admitted_scope_json =
                json!({ "scope_id": "toy-scope-001", "viewpoint": viewpoint }).to_string();
            self
        }

        /// Parks the resolver on `gate` until the test releases it.
        fn with_gated_scope(mut self: Box<Self>, gate: Arc<ScopeGate>) -> Box<Self> {
            self.scope_answer = ScopeAnswer::Block;
            self.scope_gate = Some(gate);
            self
        }

        /// Panics from the resolver instead of admitting.
        fn with_panicking_scope(mut self: Box<Self>) -> Box<Self> {
            self.scope_answer = ScopeAnswer::Panic;
            self
        }
    }

    fn ke_ports_handler(
        answer: ExtractAnswer,
        entries: Vec<Value>,
    ) -> (
        Box<KeRemotePortsHandler>,
        Arc<Mutex<Vec<Value>>>,
        Arc<Mutex<Vec<Value>>>,
    ) {
        let extract_requests = Arc::new(Mutex::new(Vec::new()));
        let scope_calls = Arc::new(Mutex::new(Vec::new()));
        (
            Box::new(KeRemotePortsHandler {
                answer,
                entries,
                admitted_scope_json: json!({ "scope_id": "toy-scope-001" }).to_string(),
                scope_answer: ScopeAnswer::Serve,
                scope_gate: None,
                extract_requests: Arc::clone(&extract_requests),
                scope_calls: Arc::clone(&scope_calls),
            }),
            extract_requests,
            scope_calls,
        )
    }

    /// One served `KnowledgeEntry` (schema-valid — the bridge decodes it).
    fn served_entry(entry_id: &str, canonical_name: &str) -> Value {
        json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "knowledge",
            "canonical_name": canonical_name,
            "status": "active",
            "body": { "summary": "served through the foreign ports callback" },
            "extensions": {},
        })
    }

    /// Row for catalogue ops this double does not serve: an ordinary
    /// application reject, never containment.
    fn unserved(op: &str) -> Result<String, FfiError> {
        Err(FfiError::Rejected {
            code: "INVALID_INPUT".into(),
            message: format!("{op} is not served by this test handler"),
            kind: None,
            wire_code: None,
        })
    }

    /// Assert one FFI reject row and return its message.
    fn assert_rejected(
        error: &FfiError,
        code: &str,
        kind: Option<&str>,
        wire_code: Option<&str>,
    ) -> String {
        match error {
            FfiError::Rejected {
                code: actual_code,
                message,
                kind: actual_kind,
                wire_code: actual_wire_code,
            } => {
                assert_eq!(actual_code, code, "reject code (got {error:?})");
                assert_eq!(actual_kind.as_deref(), kind, "details.kind (got {error:?})");
                assert_eq!(
                    actual_wire_code.as_deref(),
                    wire_code,
                    "details.wire_code (got {error:?})"
                );
                message.clone()
            }
            FfiError::Dial { .. } => panic!("expected a reject row, got {error:?}"),
        }
    }

    impl PortsHandler for KeRemotePortsHandler {
        fn extract(&self, extract_request_json: String) -> Result<String, FfiError> {
            let request: Value =
                serde_json::from_str(&extract_request_json).expect("test handler receives JSON");
            self.extract_requests
                .lock()
                .expect("extract requests lock")
                .push(request.clone());
            match self.answer {
                ExtractAnswer::Batch => {
                    let run_id = request["run_id"].as_str().unwrap_or_default().to_owned();
                    let candidates: Vec<Value> = request["sources"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .enumerate()
                        .map(|(index, _)| {
                            json!({
                                "schema_version": 1,
                                "entry_id": format!("ke-ffi-{run_id}-{index}"),
                                "entry_type": "note",
                                "canonical_name": format!("Extracted note {index}"),
                                "status": "provisional",
                                "body": { "summary": format!("provisional candidate {index}") },
                                "extensions": {},
                            })
                        })
                        .collect();
                    Ok(serde_json::to_string(&json!({
                        "candidates": candidates,
                        "run": { "run_id": run_id },
                    }))
                    .expect("extract response serializes"))
                }
                ExtractAnswer::ErrorBranch => Ok(json!({
                    "error": {
                        "code": "KNOWLEDGE_ENTRY_NOT_FOUND",
                        "message": "the extractor's referenced source is gone",
                        "extensions": {},
                    },
                })
                .to_string()),
                ExtractAnswer::Malformed => Ok("not json".to_string()),
                ExtractAnswer::ApplicationRefusal => Err(FfiError::Rejected {
                    code: "CAPABILITY_PORT_MISSING".into(),
                    message: "this binding does not serve extraction".into(),
                    kind: None,
                    wire_code: None,
                }),
            }
        }

        fn list_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError> {
            let scope: Value =
                serde_json::from_str(&scope_json).expect("test handler receives JSON");
            self.scope_calls
                .lock()
                .expect("scope calls lock")
                .push(scope);
            Ok(serde_json::to_string(&self.entries).expect("entries serialize"))
        }

        fn get_knowledge_entry(&self, _entry_id: String) -> Result<String, FfiError> {
            unserved("get_knowledge_entry")
        }

        fn put_knowledge_entry(
            &self,
            _entry_json: String,
            _expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            unserved("put_knowledge_entry")
        }

        fn get_relation(&self, _relation_id: String) -> Result<String, FfiError> {
            unserved("get_relation")
        }

        fn put_relation(
            &self,
            _relation_json: String,
            _expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            unserved("put_relation")
        }

        fn list_timeline_events(&self, _scope_json: String) -> Result<String, FfiError> {
            unserved("list_timeline_events")
        }

        fn put_findings(&self, _findings_json: String) -> Result<String, FfiError> {
            unserved("put_findings")
        }

        fn list_rules(&self, _rule_refs: Vec<String>) -> Result<String, FfiError> {
            unserved("list_rules")
        }

        fn list_peer_host_capability_manifests(&self) -> Result<String, FfiError> {
            unserved("list_peer_host_capability_manifests")
        }

        fn project(&self, _project_request_json: String) -> Result<String, FfiError> {
            unserved("project")
        }

        fn compute(&self, _compute_request_json: String) -> Result<String, FfiError> {
            unserved("compute")
        }

        fn list_fork_timeline_events(&self, _scope_json: String) -> Result<String, FfiError> {
            unserved("list_fork_timeline_events")
        }

        fn serves_knowledge(&self) -> bool {
            true
        }

        fn knowledge_scope(&self, _peer_id: String) -> Result<String, FfiError> {
            match self.scope_answer {
                ScopeAnswer::Serve => {}
                ScopeAnswer::Block => self
                    .scope_gate
                    .as_ref()
                    .expect("a gated resolver carries its gate")
                    .block_until_released(),
                ScopeAnswer::Panic => panic!("knowledge_scope resolver panicked"),
            }
            Ok(self.admitted_scope_json.clone())
        }

        fn get_scoped_knowledge_entry(
            &self,
            _scope_json: String,
            _entry_id: String,
        ) -> Result<String, FfiError> {
            unserved("get_knowledge_entry")
        }

        fn put_scoped_knowledge_entry(
            &self,
            _scope_json: String,
            _entry_json: String,
            _expected_base_revision: Option<u64>,
        ) -> Result<String, FfiError> {
            unserved("put_knowledge_entry")
        }

        fn list_scoped_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError> {
            self.list_knowledge_entries(scope_json)
        }
    }

    #[test]
    fn ke_remote_extract_round_trips_a_provisional_batch_through_the_foreign_callback() {
        let (handler, extract_requests, _scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, Vec::new());
        let (responder, dialer) =
            dial_ke_remote(&["ke-extraction"], &["ke-extraction"], Some(handler));

        let response_json = dialer
            .extract(extract_request_json("run-ffi-ke-1"))
            .expect("extract through the foreign callback");
        let response: Value = serde_json::from_str(&response_json).expect("response json");
        assert_eq!(response["run"]["run_id"], "run-ffi-ke-1");
        let candidates = response["candidates"].as_array().expect("candidates");
        assert_eq!(candidates.len(), 2);
        for candidate in candidates {
            assert_eq!(candidate["status"], "provisional");
        }

        // The callback received the `ExtractRequest` itself: no wrapper and no
        // loader value — only the request carried the source references.
        let requests = extract_requests.lock().expect("extract requests lock");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["run_id"], "run-ffi-ke-1");
        assert_eq!(requests[0]["sources"].as_array().expect("sources").len(), 2);
        assert!(requests[0].get("request").is_none());
        assert!(requests[0].get("arguments").is_none());
        assert!(requests[0].get("input").is_none());
        drop(requests);

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_extract_rejects_malformed_request_json_with_zero_callback_calls() {
        let (handler, extract_requests, _scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, Vec::new());
        let (responder, dialer) =
            dial_ke_remote(&["ke-extraction"], &["ke-extraction"], Some(handler));

        let error = dialer
            .extract("not json".to_string())
            .expect_err("malformed request JSON must reject");
        assert_rejected(&error, "INVALID_INPUT", None, None);
        assert!(
            extract_requests
                .lock()
                .expect("extract requests lock")
                .is_empty(),
            "the malformed request must not reach the wire or the callback"
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_extract_denies_when_ke_extraction_is_not_negotiated() {
        // The callback object exists; neither hello lists `ke-extraction`, so
        // the negotiated intersection lacks it and the responder's static gate
        // denies before any host work.
        let (handler, extract_requests, _scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, Vec::new());
        let (responder, dialer) = dial_ke_remote(&[], &[], Some(handler));

        let error = dialer
            .extract(extract_request_json("run-ffi-unnegotiated"))
            .expect_err("an unnegotiated extract must deny");
        assert_rejected(
            &error,
            "CAPABILITY_PORT_MISSING",
            None,
            Some("op_unsupported"),
        );
        assert!(
            extract_requests
                .lock()
                .expect("extract requests lock")
                .is_empty(),
            "the capability gate denies before the callback"
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_extract_probe_denies_when_ports_are_absent() {
        // `ke-extraction` is negotiated but the responder has no ports face at
        // all: the absent-provider probe deny — distinct from the
        // unnegotiated row above and from a callback's own refusal below.
        let (responder, dialer) = dial_ke_remote(&["ke-extraction"], &["ke-extraction"], None);

        let error = dialer
            .extract(extract_request_json("run-ffi-absent-ports"))
            .expect_err("an absent ports face must deny");
        assert_rejected(
            &error,
            "CAPABILITY_PORT_MISSING",
            None,
            Some("op_unsupported"),
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_extract_passes_a_callback_application_refusal_through() {
        let (handler, extract_requests, _scope_calls) =
            ke_ports_handler(ExtractAnswer::ApplicationRefusal, Vec::new());
        let (responder, dialer) =
            dial_ke_remote(&["ke-extraction"], &["ke-extraction"], Some(handler));

        let error = dialer
            .extract(extract_request_json("run-ffi-refusal"))
            .expect_err("a callback that declines extraction must reject");
        let message = assert_rejected(&error, "CAPABILITY_PORT_MISSING", None, None);
        assert!(
            message.contains("does not serve extraction"),
            "the callback's message must survive: {message}"
        );
        assert_eq!(
            extract_requests
                .lock()
                .expect("extract requests lock")
                .len(),
            1,
            "a refusal is the callback's own answer, not a probe deny"
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_extract_normalizes_the_callback_error_branch_to_the_reject_path() {
        // A callback answering `Ok` with the `ExtractResponse` error branch
        // must travel the library's F1 normalization — never a nested success
        // carrying an error.
        let (handler, _extract_requests, _scope_calls) =
            ke_ports_handler(ExtractAnswer::ErrorBranch, Vec::new());
        let (responder, dialer) =
            dial_ke_remote(&["ke-extraction"], &["ke-extraction"], Some(handler));

        let error = dialer
            .extract(extract_request_json("run-ffi-error-branch"))
            .expect_err("the error branch must not answer success");
        let message = assert_rejected(&error, "KNOWLEDGE_ENTRY_NOT_FOUND", None, None);
        assert!(
            message.contains("referenced source is gone"),
            "the envelope message must survive: {message}"
        );

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_extract_contains_malformed_callback_output_and_the_session_survives() {
        let entries = vec![served_entry("kb_ffi_ke_after", "After Containment")];
        let (handler, _extract_requests, scope_calls) =
            ke_ports_handler(ExtractAnswer::Malformed, entries);
        let (responder, dialer) =
            dial_ke_remote(&["ke-extraction"], &["ke-extraction"], Some(handler));

        // Malformed foreign output → the bridge containment row, NOT an
        // unavailable-capability recast.
        let error = dialer
            .extract(extract_request_json("run-ffi-containment"))
            .expect_err("malformed callback output must be contained");
        assert_rejected(&error, "INTERNAL_ERROR", None, None);

        // The session survived: a healthy op still serves through the same
        // callback.
        let served_json = dialer
            .list_knowledge_entries(json!({ "scope_id": "toy-scope-001" }).to_string())
            .expect("post-containment serving succeeds");
        let served: Value = serde_json::from_str(&served_json).expect("served entries json");
        assert_eq!(served[0]["entry_id"], "kb_ffi_ke_after");
        assert_eq!(scope_calls.lock().expect("scope calls lock").len(), 1);

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_scope_viewpoint_serves_and_preserves_fields_with_ownership_negotiated() {
        let entries = vec![served_entry("kb_ffi_ke_own", "FFI KE Own")];
        let (handler, extract_requests, scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, entries);
        let handler = handler.admitting_viewpoint("kb_tw_mira");
        let (responder, dialer) =
            dial_ke_remote(&["ke-ownership"], &["ke-ownership"], Some(handler));

        // The OQ-FFI-1 witness: the existing Scope method carries the gate —
        // no ownership-specific method or callback is added.
        let served_json = dialer
            .list_knowledge_entries(viewpoint_scope_json())
            .expect("a negotiated viewpoint request must serve");
        let served: Value = serde_json::from_str(&served_json).expect("served entries json");
        assert_eq!(served.as_array().expect("array").len(), 1);
        assert_eq!(served[0]["entry_id"], "kb_ffi_ke_own");
        assert_eq!(served[0]["canonical_name"], "FFI KE Own");

        // The callback received the declared Scope unchanged: the viewpoint and
        // the opaque extension values are not stripped to make the request
        // succeed, and no extraction call was involved.
        let scopes = scope_calls.lock().expect("scope calls lock");
        assert_eq!(scopes.len(), 1, "the callback is reached exactly once");
        assert_eq!(scopes[0]["viewpoint"], "kb_tw_mira");
        assert_eq!(scopes[0]["entry_types"], json!(["note"]));
        assert_eq!(scopes[0]["extensions"]["product"]["viewpoint"], "decoy");
        assert_eq!(scopes[0]["extensions"]["product"]["owner"], "someone");
        drop(scopes);
        assert!(extract_requests
            .lock()
            .expect("extract requests lock")
            .is_empty());

        dialer.close();
        responder.close();
    }

    #[test]
    fn ke_remote_scope_viewpoint_without_negotiated_ownership_refuses_with_zero_callback_calls() {
        // Either hello omitting `ke-ownership` leaves it out of the negotiated
        // intersection: the F2 conjunct refuses before the callback runs.
        for (client_capabilities, responder_capabilities) in [
            (vec!["ke-ownership"], Vec::new()),
            (Vec::new(), vec!["ke-ownership"]),
        ] {
            let entries = vec![served_entry("kb_ffi_ke_denied", "FFI KE Denied")];
            let (handler, _extract_requests, scope_calls) =
                ke_ports_handler(ExtractAnswer::Batch, entries);
            let (responder, dialer) = dial_ke_remote(
                &client_capabilities,
                &responder_capabilities,
                Some(handler),
            );

            let error = dialer
                .list_knowledge_entries(viewpoint_scope_json())
                .expect_err("an unnegotiated viewpoint request must refuse");
            let message = assert_rejected(
                &error,
                "CAPABILITY_PORT_MISSING",
                None,
                Some("op_unsupported"),
            );
            assert!(
                message.contains("ke-ownership"),
                "the deny must name the missing capability: {message}"
            );
            assert!(
                scope_calls.lock().expect("scope calls lock").is_empty(),
                "the gate refuses before the callback is reached"
            );

            dialer.close();
            responder.close();
        }
    }

    /// A resolver that occupies its thread must not wedge the responder: while
    /// it is parked, another op on the same session is served, and the parked
    /// knowledge op then answers with the admitted scope's entries.
    #[test]
    fn ke_remote_blocking_scope_resolver_still_serves_the_op() {
        let entries = vec![served_entry("kb_ffi_ke_blocking", "FFI KE Blocking")];
        let (handler, _extract_requests, scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, entries);
        let gate = Arc::new(ScopeGate::new());
        let (responder, dialer) = dial_ke_remote(
            &[],
            &[],
            Some(handler.with_gated_scope(Arc::clone(&gate))),
        );

        // The knowledge op parks inside the resolver on its own thread, so the
        // test thread can drive this same session while it is blocked.
        let op_dialer = Arc::clone(&dialer);
        let knowledge_op = std::thread::spawn(move || {
            op_dialer.list_knowledge_entries(json!({ "scope_id": "toy-scope-001" }).to_string())
        });

        gate.wait_entered(SCOPE_RESOLVER_PARK_TIMEOUT);
        assert!(
            scope_calls.lock().expect("scope calls lock").is_empty(),
            "the store is untouched while the resolver is parked"
        );

        // A baseline op through the same session answers while the resolver is
        // still parked. The double does not serve relations, so the answer is
        // its refusal — the completed round trip is the point.
        let error = dialer
            .get_relation("rel_ffi_ke_blocking".to_string())
            .expect_err("the double does not serve get_relation");
        assert_rejected(&error, "INVALID_INPUT", None, None);
        assert!(
            scope_calls.lock().expect("scope calls lock").is_empty(),
            "the knowledge op was still inside the resolver, not merely slow"
        );

        gate.release();

        let served_json = knowledge_op
            .join()
            .expect("the knowledge op thread joins")
            .expect("a blocking resolver must still serve the op");
        let served: Value = serde_json::from_str(&served_json).expect("served entries json");
        assert_eq!(served[0]["entry_id"], "kb_ffi_ke_blocking");
        assert_eq!(
            scope_calls.lock().expect("scope calls lock").len(),
            1,
            "the store was reached once, after the resolver returned"
        );

        dialer.close();
        responder.close();
    }

    /// More concurrent parks than runtime workers: `N + 2` knowledge ops
    /// (N = worker threads) each park inside the resolver at once, and a
    /// baseline op on a separate, already-established session still answers
    /// before any resolver is released.
    ///
    /// A regression that runs the resolver synchronously on an async worker
    /// parks at most N resolvers — the bounded wait below fails — and leaves
    /// no worker to answer the baseline op.
    #[test]
    fn ke_remote_resolver_park_exhausts_the_workers_and_still_serves() {
        let workers = ffi_worker_threads().max(4);
        let parked_ops = workers + 2;
        let gate = Arc::new(ScopeGate::new());
        let entries = vec![served_entry("kb_ffi_ke_exhaustion", "FFI KE Exhaustion")];

        // Every session is established before any resolver parks: a handshake
        // needs a worker, so a mid-test dial would hang instead of failing on
        // a deadline.
        let (baseline_handler, _extract_requests, _baseline_scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, Vec::new());
        let (baseline_responder, baseline_dialer) =
            dial_ke_remote(&[], &[], Some(baseline_handler));

        let mut sessions = Vec::new();
        for _ in 0..parked_ops {
            let (handler, _extract_requests, scope_calls) =
                ke_ports_handler(ExtractAnswer::Batch, entries.clone());
            let (responder, dialer) =
                dial_ke_remote(&[], &[], Some(handler.with_gated_scope(Arc::clone(&gate))));
            sessions.push((responder, dialer, scope_calls));
        }

        // A failed assertion must still unpark the resolvers: the runtime is
        // process-wide, so stranded parks would hang the rest of the suite.
        let _release_on_drop = ReleaseOnDrop(Arc::clone(&gate));

        let knowledge_ops: Vec<_> = sessions
            .iter()
            .map(|(_, dialer, _)| {
                let op_dialer = Arc::clone(dialer);
                std::thread::spawn(move || {
                    op_dialer
                        .list_knowledge_entries(json!({ "scope_id": "toy-scope-001" }).to_string())
                })
            })
            .collect();

        // One park per worker plus two: the extra resolvers only fit because
        // every parked resolver handed its worker back to the pool.
        assert!(
            gate.wait_for_entered(parked_ops, SCOPE_RESOLVER_PARK_TIMEOUT),
            "all {parked_ops} resolvers must park at once on {workers} worker threads"
        );
        assert!(
            sessions.iter().all(|(_, _, scope_calls)| scope_calls
                .lock()
                .expect("scope calls lock")
                .is_empty()),
            "no store is reached while its resolver is parked"
        );

        // Every worker is parked in a resolver; the baseline op on its own
        // session still completes its round trip (the double refuses
        // get_relation, so that refusal is the answer).
        let (baseline_tx, baseline_rx) = std::sync::mpsc::channel();
        let baseline_op_dialer = Arc::clone(&baseline_dialer);
        std::thread::spawn(move || {
            let _ = baseline_tx.send(
                baseline_op_dialer.get_relation("rel_ffi_ke_exhaustion".to_string()),
            );
        });
        let baseline_answer = baseline_rx
            .recv_timeout(SCOPE_BASELINE_TIMEOUT)
            .expect("the baseline op must answer while every worker is parked");
        let error = baseline_answer.expect_err("the double does not serve get_relation");
        assert_rejected(&error, "INVALID_INPUT", None, None);
        assert!(
            sessions.iter().all(|(_, _, scope_calls)| scope_calls
                .lock()
                .expect("scope calls lock")
                .is_empty()),
            "the baseline answer did not release the parked resolvers"
        );

        gate.release();

        for op in knowledge_ops {
            let served_json = op
                .join()
                .expect("the knowledge op thread joins")
                .expect("every parked knowledge op is served after release");
            let served: Value = serde_json::from_str(&served_json).expect("served entries json");
            assert_eq!(served[0]["entry_id"], "kb_ffi_ke_exhaustion");
        }
        for (_responder, _dialer, scope_calls) in &sessions {
            assert_eq!(
                scope_calls.lock().expect("scope calls lock").len(),
                1,
                "each parked op reached its store once, after the resolver returned"
            );
        }

        for (responder, dialer, _scope_calls) in sessions {
            dialer.close();
            responder.close();
        }
        baseline_dialer.close();
        baseline_responder.close();
    }

    /// A panicking resolver is contained into the one refusal shape
    /// (`NOT_AUTHORIZED`, no existence detail) and never unwinds the responder
    /// task, which keeps serving other ops.
    #[test]
    fn ke_remote_panicking_scope_resolver_refuses_the_op_and_the_session_survives() {
        let entries = vec![served_entry("kb_ffi_ke_panic", "FFI KE Panic")];
        let (handler, _extract_requests, scope_calls) =
            ke_ports_handler(ExtractAnswer::Batch, entries);
        let (responder, dialer) = dial_ke_remote(&[], &[], Some(handler.with_panicking_scope()));

        let error = dialer
            .list_knowledge_entries(json!({ "scope_id": "toy-scope-001" }).to_string())
            .expect_err("a panicking resolver must refuse the op");
        let message = assert_rejected(&error, "NOT_AUTHORIZED", None, None);
        assert_eq!(message, "knowledge scope not authorized");
        assert!(
            scope_calls.lock().expect("scope calls lock").is_empty(),
            "the refusal precedes the store call"
        );

        // The serve loop survived the foreign panic: a baseline op outside the
        // knowledge face through the same session still answers (with the
        // double's unserved row).
        let error = dialer
            .get_relation("rel_ffi_ke_panic".to_string())
            .expect_err("the double does not serve get_relation");
        assert_rejected(&error, "INVALID_INPUT", None, None);

        dialer.close();
        responder.close();
    }
}
