//! Pure session core — the language-portable session rules of the connect
//! wire family (`.agents/specs/connect/spoke-connect.md` §Session-core state machine).
//!
//! This module has **no** transport or runtime dependencies: no `libp2p`,
//! `tokio`, `Multiaddr`, swarm, `request-response` protocol types, or any
//! I/O — it operates on `spoke-schemas` connect types, plain `String` peer
//! ids, and `serde_json` opaque payloads only. The transport layer converts
//! `libp2p::PeerId` ↔ `String` at the boundary and calls into this module.
//!
//! Everything here is synchronous and pure, which is what makes it the
//! first-binding surface for foreign-language bindings; the sync vs async
//! facade decision and the landed Swift skeleton are recorded in the crate
//! README ("Binding facade").

/// Connect protocol version exchanged in `ConnectHello` (not the data
/// `schema_version`). Protocol version **1** is current.
pub const PROTOCOL_VERSION: u64 = 1;

mod allowlist;
mod capability_token;
mod correlate;
mod dispatch;
mod envelope_auth;
mod error;
#[cfg(test)]
pub(crate) mod golden;
#[cfg(test)]
pub(crate) mod golden_envelope_auth;
mod hello_crypto;
pub(crate) mod jcs;
mod nonce;
mod peer_id;
mod sequence;
mod session;

pub use allowlist::is_allowlisted;
pub use capability_token::{
    issue_capability_token, verify_capability_token, CapabilityClaims, CapabilityTokenProof,
    CLOCK_SKEW_SECONDS, TOKEN_VERSION,
};
pub use correlate::{check_response_correlation, Correlation};
pub use dispatch::{
    assemble_exclusion_requirement_present, capability_satisfies, cognition_requirement_field,
    cognition_requirement_present, dispatch_allowed, knowledge_view_requirement_present,
    required_capability, reserved_prefix_op,
    token_authorizes_op, CAPABILITY_KE_EXTRACTION, CAPABILITY_KE_OWNERSHIP,
    CAPABILITY_L2_COMPUTABLE, CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION, CAPABILITY_SPOKE_BASELINE,
    CAPABILITY_SPOKE_COGNITION, CAPABILITY_SPOKE_CONNECT, CAPABILITY_SPOKE_HISTORY,
    CAPABILITY_SPOKE_JUDGMENT, CAPABILITY_SPOKE_KNOWLEDGE, CAPABILITY_SPOKE_KNOWLEDGE_ADOPTION,
    CAPABILITY_SPOKE_KNOWLEDGE_SCOPED, CAPABILITY_SPOKE_KNOWLEDGE_VIEW, CAPABILITY_SPOKE_MEMORY,
    CAPABILITY_SPOKE_MEMORY_REFLECTION, CAPABILITY_SPOKE_MEMORY_TRANSFER,
};
pub use error::{CoreError, CoreInvokeError};
// Crate-private envelope-auth surface (contract §9 — NOT part of the
// remote-adapter public surface or FFI): authenticate/verify helpers +
// their sign inputs, the locked error kinds, and the algorithm ids.
pub(crate) use envelope_auth::{
    authenticate_invoke_request, authenticate_invoke_response,
    authenticate_invoke_response_with_op, authenticate_session, verify_invoke_request_auth,
    verify_invoke_response_auth, verify_invoke_response_auth_with_op, verify_session_auth,
    EnvelopeAuthError, EnvelopeAuthErrorKind, EnvelopeExtensions, InvokeRequestSignInput,
    InvokeResponseSignInput, SessionSignInput, ALGORITHM_INVOKE_REQUEST_JCS_V1,
    ALGORITHM_INVOKE_RESPONSE_JCS_V1, ALGORITHM_SESSION_JCS_V1,
};
pub use hello_crypto::{sign_hello_ed25519, verify_hello_ed25519};
pub use nonce::NonceStore;
pub use peer_id::{derive_peer_id_from_ed25519_pubkey, ed25519_pubkey_from_peer_id};
pub use sequence::{InboundSequence, OutboundSequence, MAX_SEQUENCE};
pub use session::{
    negotiated_capabilities, require_negotiated_capabilities,
    require_signed_negotiated_capabilities,
};
