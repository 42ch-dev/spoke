import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type {
  HostCapabilityManifest,
  HydrationHandle,
  KnowledgeHydrateRequest,
  KnowledgeHydrateSpan,
  Principal,
  Scope,
} from "@42ch/spoke-schemas";
import {
  hydrateKnowledge,
  KNOWLEDGE_VIEW_CAPABILITY,
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type KnowledgeHydrationPort,
  type KnowledgeHydrationPorts,
  type SpokeResult,
} from "@42ch/spoke-operations";
import { ToyWorldAdapter } from "@42ch/spoke-fixture-toy-world";
import {
  connectRemoteAdapter,
  connectResponder,
  HydrationPortService,
  KNOWLEDGE_OP_HYDRATE,
  loopbackTransportPair,
} from "@42ch/spoke-connect/remote";

import { getPublicKeyEd25519 } from "../../src/crypto.js";
import { requiredCapability, reservedPrefixOp } from "../../src/core/dispatch.js";
import { authenticateInvokeRequest } from "../../src/core/envelope-auth.js";
import { signHelloEd25519, verifyHelloEd25519 } from "../../src/core/hello.js";
import { generateNonce } from "../../src/core/nonce.js";
import { decodeJsonMessage, encodeJsonMessage } from "../../src/framing.js";
import { derivePeerIdFromEd25519Pubkey } from "../../src/identity.js";
import { schemaConformantManifest } from "../fixtures/golden.js";
import { startLoopbackHost } from "./loopback-host.js";

/**
 * Executable parity harness for the frozen `knowledge.hydrate` corpus
 * (`fixtures/knowledge-ops/hydration-decision-vectors.json`). It loads the
 * single corpus and runs every vector through the surface that owns its
 * decision: the operations service for the library groups, both Connect
 * surfaces (responder + RemoteAdapter) for `hydrate-connect`, and the
 * exported dispatch rule for the two registration rows. Expected `error`,
 * `spans` and `provider_calls` are asserted verbatim.
 */

interface FixtureSection {
  section_id: string;
  label: string;
  byte_size: number;
  byte_range?: { start: number; end: number };
  digest?: { algorithm: "sha256"; value: string };
  text: string;
}

interface FixtureCatalog {
  id: string;
  entry_id: string;
  revision: number;
  canonical_utf8: string;
  sections: FixtureSection[];
}

interface FixtureSubject {
  entry_id: string;
  entry_type: string;
  revision: number;
  pruned_revisions: number[];
  not_retained_revisions: number[];
}

interface FixtureSpanOverride {
  ref: string;
  text?: string;
  handle?: HydrationHandle;
}

interface FixtureVector {
  id: string;
  group: string;
  structure_only?: boolean;
  input: {
    capabilities?: string[];
    client?: boolean;
    op?: string;
    port?: "present" | "absent";
    service_face?: "absent";
    registration?: string;
    scope_entry_ids?: string[];
    disclosable_entry_ids?: string[];
    request: { handles: unknown };
    provider_spans?: FixtureSpanOverride[];
    provider_reject?: {
      ref: string;
      error: { code: string; details?: Record<string, unknown> };
    };
    transport_spans?: FixtureSpanOverride[];
  };
  expected: {
    success: boolean;
    error?: { code: string; details?: Record<string, unknown> };
    spans: string[];
    provider_calls: { read: number; byte_reads: number };
  };
}

interface Fixture {
  fixture: string;
  version: number;
  groups: Record<string, unknown>;
  subjects: Record<string, FixtureSubject>;
  disclosable_entry_ids: string[];
  section_catalogs: FixtureCatalog[];
  vectors: FixtureVector[];
}

const FIXTURE = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/knowledge-ops/hydration-decision-vectors.json",
    ),
    "utf8",
  ),
) as Fixture;

const OPERATIONS_GROUPS = [
  "hydrate-shape",
  "hydrate-capability",
  "hydrate-authorization",
  "hydrate-pinned",
  "hydrate-fault",
  "hydrate-traversal",
] as const;

/**
 * The capability gate is not part of the library: `hydrateKnowledge` never
 * observes an unnegotiated session. The refusal lives on the Connect
 * dispatch surface, so this id runs through the responder below.
 */
const CAPABILITY_GATE_VECTOR = "hydrate.capability.missing";

const OPERATIONS_VECTORS = FIXTURE.vectors.filter(
  (vector) =>
    (OPERATIONS_GROUPS as readonly string[]).includes(vector.group) &&
    vector.id !== CAPABILITY_GATE_VECTOR,
);

const CONNECT_VECTORS = FIXTURE.vectors.filter(
  (vector) => vector.group === "hydrate-connect",
);

const STRUCTURE_ONLY_VECTOR = "hydrate.connect.op-unsupported-preregistration";

const BY_ID = new Map(FIXTURE.vectors.map((vector) => [vector.id, vector]));

function vector(id: string): FixtureVector {
  const found = BY_ID.get(id);
  if (found === undefined) throw new Error(`missing vector: ${id}`);
  return found;
}

function refOf(handle: HydrationHandle): string {
  return `${handle.entry_id}-r${handle.revision}/${handle.section_id}`;
}

function sectionFor(ref: string): FixtureSection | undefined {
  const [entryRevision, sectionId] = ref.split("/");
  const revisionSeparator = entryRevision.lastIndexOf("-r");
  const entryId = entryRevision.slice(0, revisionSeparator);
  const revision = Number(entryRevision.slice(revisionSeparator + 2));
  return FIXTURE.section_catalogs
    .find((catalog) => catalog.entry_id === entryId && catalog.revision === revision)
    ?.sections.find((section) => section.section_id === sectionId);
}

/** Materialize a catalog reference into the exact `HydrationHandle` it names. */
function catalogHandle(ref: string): HydrationHandle {
  const [entryRevision, sectionId] = ref.split("/");
  const revisionSeparator = entryRevision.lastIndexOf("-r");
  const entryId = entryRevision.slice(0, revisionSeparator);
  const revision = Number(entryRevision.slice(revisionSeparator + 2));
  const catalog = FIXTURE.section_catalogs.find(
    (candidate) => candidate.entry_id === entryId && candidate.revision === revision,
  );
  const section = catalog?.sections.find(
    (candidate) => candidate.section_id === sectionId,
  );
  if (section === undefined) throw new Error(`unknown catalog section: ${ref}`);
  return {
    entry_id: entryId,
    revision,
    section_id: section.section_id,
    label: section.label,
    byte_size: section.byte_size,
    ...(section.byte_range === undefined ? {} : { byte_range: section.byte_range }),
    ...(section.digest === undefined ? {} : { digest: section.digest }),
  };
}

const PRINCIPAL: Principal = { principal_id: "principal-fixture", extensions: {} };

interface Counts {
  read: number;
  byte_reads: number;
}

interface Observation {
  success: boolean;
  code?: string;
  details?: Record<string, unknown>;
  spans: string[];
  calls: Counts;
  called: string[];
}

/**
 * One comparison for both surfaces and both outcomes: frozen success/error,
 * frozen spans (empty on a rejection is data, not an assumption) and the
 * provider/call counts.
 */
function expectObservation(
  observed: Observation,
  expected: FixtureVector["expected"],
  label: string,
): void {
  expect(observed.success, label).toBe(expected.success);
  expect(observed.code, label).toBe(expected.error?.code);
  expect(observed.details, label).toEqual(expected.error?.details);
  expect(observed.spans, label).toEqual(expected.spans);
  expect(observed.calls, label).toEqual(expected.provider_calls);
}

/** Provider-neutral fake: re-authorizes each handle, then answers the pinned span. */
function operationsPort(
  entry: FixtureVector,
  counts: Counts,
  called: string[],
): KnowledgeHydrationPort {
  const disclosable =
    entry.input.disclosable_entry_ids ?? FIXTURE.disclosable_entry_ids;
  const overrides = entry.input.provider_spans;

  return {
    async readKnowledgeHydrationSpan(
      _principal: Principal,
      admittedScope: Scope,
      handle: HydrationHandle,
    ): Promise<SpokeResult<KnowledgeHydrateSpan | undefined>> {
      counts.read += 1;
      const ref = refOf(handle);
      called.push(ref);

      const reject = entry.input.provider_reject;
      if (reject !== undefined && reject.ref === ref) {
        return spokeReject(
          reject.error.code as SpokeRejectCode,
          "fixture provider reject",
          reject.error.details,
        );
      }

      const subject = FIXTURE.subjects[handle.entry_id];
      if (
        subject === undefined ||
        (admittedScope.entry_ids !== undefined &&
          !admittedScope.entry_ids.includes(handle.entry_id)) ||
        !disclosable.includes(handle.entry_id) ||
        subject.pruned_revisions.includes(handle.revision) ||
        subject.not_retained_revisions.includes(handle.revision)
      ) {
        return spokeOk<KnowledgeHydrateSpan | undefined>(undefined);
      }

      const section = sectionFor(ref);
      if (overrides !== undefined) {
        // The override set is complete: an unlisted reference is absence.
        const override = overrides.find((candidate) => candidate.ref === ref);
        const text = override?.text ?? section?.text;
        if (override === undefined || text === undefined) {
          return spokeOk<KnowledgeHydrateSpan | undefined>(undefined);
        }
        counts.byte_reads += 1;
        return spokeOk<KnowledgeHydrateSpan | undefined>({
          handle: override.handle ?? handle,
          text,
        });
      }
      if (section === undefined) {
        return spokeOk<KnowledgeHydrateSpan | undefined>(undefined);
      }
      counts.byte_reads += 1;
      return spokeOk<KnowledgeHydrateSpan | undefined>({ handle, text: section.text });
    },
  };
}

async function runOperationsVector(
  entry: FixtureVector,
): Promise<Observation> {
  const counts: Counts = { read: 0, byte_reads: 0 };
  const called: string[] = [];
  const scope: Scope = {
    scope_id: "scope-fixture",
    ...(entry.input.scope_entry_ids === undefined
      ? {}
      : { entry_ids: entry.input.scope_entry_ids }),
  };
  const port =
    entry.input.port === "absent"
      ? undefined
      : operationsPort(entry, counts, called);
  const ports: KnowledgeHydrationPorts =
    port === undefined ? {} : { asKnowledgeHydration: () => port };

  const result = await hydrateKnowledge(
    ports,
    PRINCIPAL,
    scope,
    entry.input.request,
  );
  if (!result.ok) {
    return {
      success: false,
      code: result.code,
      details: result.details,
      spans: [],
      calls: counts,
      called,
    };
  }
  return {
    success: true,
    spans: result.value.spans.map((span) => refOf(span.handle)),
    calls: counts,
    called,
  };
}

describe("hydration corpus — operations vectors through hydrateKnowledge", () => {
  for (const entry of OPERATIONS_VECTORS) {
    it(entry.id, async () => {
      expectObservation(
        await runOperationsVector(entry),
        entry.expected,
        entry.id,
      );
    });
  }

  it("covers every operations id except the Connect-owned capability gate", () => {
    const operationsIds = FIXTURE.vectors
      .filter((entry) => (OPERATIONS_GROUPS as readonly string[]).includes(entry.group))
      .map((entry) => entry.id);
    const executed = OPERATIONS_VECTORS.map((entry) => entry.id);
    expect(operationsIds).toContain(CAPABILITY_GATE_VECTOR);
    expect(executed).toEqual(
      operationsIds.filter((id) => id !== CAPABILITY_GATE_VECTOR),
    );
    // Every executed operations vector is a negotiated session; the gate
    // vector is the only unnegotiated one.
    for (const entry of OPERATIONS_VECTORS) {
      expect(entry.input.capabilities ?? [], entry.id).toContain(
        KNOWLEDGE_VIEW_CAPABILITY,
      );
    }
    expect(vector(CAPABILITY_GATE_VECTOR).input.capabilities).toEqual([]);
  });

  it("preserves request order, generic absence and stop-on-reject call bounds", async () => {
    const mixed = vector("hydrate.mixed.servable-unservable");
    const observed = await runOperationsVector(mixed);
    expect(observed.called).toEqual([
      "entry-a-r4/intro",
      "entry-a-r4/missing",
      "entry-b-r5/summary",
      "entry-private-r2/notes",
    ]);
    expect(observed.spans).toEqual(["entry-a-r4/intro", "entry-b-r5/summary"]);
    expect(observed.calls).toEqual({ read: 4, byte_reads: 2 });

    const rejected = vector("hydrate.fault.provider-reject");
    const stopped = await runOperationsVector(rejected);
    expect(stopped.called).toEqual(["entry-a-r4/intro", "entry-a-r4/body"]);
    expect(stopped.calls).toEqual({ read: 2, byte_reads: 1 });
  });
});

// ── Connect surfaces ─────────────────────────────────────────────────────

function seed(base: number): Uint8Array {
  return Uint8Array.from({ length: 32 }, (_, index) => base + index);
}

function manifest(
  hostId: string,
  capabilities: readonly string[],
): HostCapabilityManifest {
  return {
    ...schemaConformantManifest(),
    host_id: hostId,
    capabilities: capabilities as [string, ...string[]],
  };
}

/**
 * A vector's `capabilities` is the session's agreed set; `[]` means the
 * hydration capability is unnegotiated. A Connect session cannot open on an
 * empty intersection, so an empty set negotiates `spoke-baseline` only —
 * which gates no hydration op and keeps the vector's refusal intact.
 */
function sessionCapabilities(capabilities: readonly string[]): readonly string[] {
  return capabilities.length === 0 ? ["spoke-baseline"] : capabilities;
}

const RESPONDER_SEED = seed(0xa0);
const CLIENT_SEED = seed(0x10);
const RESPONDER_PUBKEY = getPublicKeyEd25519(RESPONDER_SEED);
const CLIENT_PUBKEY = getPublicKeyEd25519(CLIENT_SEED);
const RESPONDER_PEER_ID = derivePeerIdFromEd25519Pubkey(RESPONDER_PUBKEY);
const CLIENT_PEER_ID = derivePeerIdFromEd25519Pubkey(CLIENT_PUBKEY);

const ADMITTED_SCOPE: Scope = { scope_id: "scope-fixture" };

function stubPort(counts: Counts): KnowledgeHydrationPort {
  return {
    async readKnowledgeHydrationSpan(_principal, _scope, handle) {
      counts.read += 1;
      return spokeOk({ handle, text: "fixture bytes" });
    },
  };
}

async function dialResponder(options: {
  capabilities: readonly string[];
  port?: KnowledgeHydrationPort;
}) {
  const pair = loopbackTransportPair();
  const capabilities = sessionCapabilities(options.capabilities);
  const responder = await connectResponder({
    transport: pair.server,
    identity: { seed: RESPONDER_SEED },
    manifest: manifest("vectors-responder", capabilities),
    allowlist: [CLIENT_PEER_ID],
    peerKeys: { [CLIENT_PEER_ID]: CLIENT_PUBKEY },
    ports:
      options.port === undefined
        ? {}
        : {
            asHydration: () =>
              new HydrationPortService(options.port as KnowledgeHydrationPort, () =>
                spokeOk({ principal: PRINCIPAL, scope: ADMITTED_SCOPE }),
              ),
          },
  });
  const client = await connectRemoteAdapter({
    transport: pair.client,
    localIdentity: { seed: CLIENT_SEED },
    localManifest: manifest("vectors-client", capabilities),
    remotePubkey: RESPONDER_PUBKEY,
    allowlist: [RESPONDER_PEER_ID],
  });
  return { responder, client };
}

/** Typed-client refusal normalized to the frozen wire vocabulary. */
function normalizeReject(
  code: string,
  details: Record<string, unknown> | undefined,
): { code: string; details?: Record<string, unknown> } {
  const wireCode =
    typeof details?.wire_code === "string" ? details.wire_code : undefined;
  if (wireCode === undefined) return { code, details };
  const { wire_code: _wire, ...rest } = details ?? {};
  return {
    code: wireCode,
    details: Object.keys(rest).length === 0 ? undefined : rest,
  };
}

/**
 * Client-visible result normalized to the frozen wire vocabulary. `counts`
 * is the recording port's counters, or an explicitly zeroed object where no
 * provider is attached by construction (the fake host owns no port).
 */
function connectObservation(
  result: SpokeResult<{ spans: { handle: HydrationHandle }[] }>,
  counts: Counts,
): Observation {
  if (result.ok) {
    return {
      success: true,
      spans: result.value.spans.map((span) => refOf(span.handle)),
      calls: counts,
      called: [],
    };
  }
  const normalized = normalizeReject(result.code, result.details);
  return {
    success: false,
    code: normalized.code,
    details: normalized.details,
    spans: [],
    calls: counts,
    called: [],
  };
}

/** Raw wire response mapped into the same complete frozen observation. */
function rawResponseObservation(
  response: {
    error?: { code?: string; details?: Record<string, unknown> };
    payload?: unknown;
  },
  counts: Counts,
): Observation {
  if (response.error === undefined) {
    const spans = Array.isArray(
      (response.payload as { spans?: unknown } | undefined)?.spans,
    )
      ? ((response.payload as { spans: { handle: HydrationHandle }[] }).spans)
      : [];
    return {
      success: true,
      spans: spans.map((span) => refOf(span.handle)),
      calls: counts,
      called: [],
    };
  }
  // Direct wire decode: only the typed-client path substitutes `wire_code`
  // or drops details, so this comparison can catch that substitution.
  return {
    success: false,
    code: response.error.code,
    details: response.error.details,
    spans: [],
    calls: counts,
    called: [],
  };
}

/** No provider is attached on a fake-host client vector. */
function zeroCounts(): Counts {
  return { read: 0, byte_reads: 0 };
}

/** Materialize the fake-transport success payload for a client vector. */
function transportSpans(entry: FixtureVector): { handle: HydrationHandle; text: string }[] {
  const requested = entry.input.request.handles as HydrationHandle[];
  return (entry.input.transport_spans ?? []).map((span) => {
    const handle =
      span.handle ??
      requested.find((candidate) => refOf(candidate) === span.ref) ??
      catalogHandle(span.ref);
    const text = span.text ?? sectionFor(span.ref)?.text;
    if (text === undefined) throw new Error(`no fixture text for ${span.ref}`);
    return { handle, text };
  });
}

async function dialFakeHost(entry: FixtureVector) {
  const capabilities = sessionCapabilities(entry.input.capabilities ?? []);
  const negotiated = capabilities.includes(KNOWLEDGE_VIEW_CAPABILITY);
  const spans = transportSpans(entry);
  const pair = loopbackTransportPair();
  const host = await startLoopbackHost({
    transport: pair.server,
    seed: RESPONDER_SEED,
    clientPubkey: CLIENT_PUBKEY,
    allowlist: [CLIENT_PEER_ID],
    adapter: new ToyWorldAdapter(),
    hostManifest: manifest("vectors-host", capabilities),
    // The unnegotiated vector still needs the host to serve the forged
    // success; the client's own negotiated check is the surface under test.
    opCapabilityRequirements: negotiated
      ? {}
      : { [KNOWLEDGE_OP_HYDRATE]: "spoke-baseline" },
    responseOverride: (request) => ({
      session_id: request.session_id,
      sequence: request.sequence,
      request_id: request.request_id,
      payload: { spans },
      extensions: {},
    }),
  });
  const client = await connectRemoteAdapter({
    transport: pair.client,
    localIdentity: { seed: CLIENT_SEED },
    localManifest: manifest("vectors-client", capabilities),
    remotePubkey: RESPONDER_PUBKEY,
    allowlist: [RESPONDER_PEER_ID],
  });
  return { host, client };
}

const textEncoder = new TextEncoder();

/**
 * Authenticated raw client seam over a loopback responder (the established
 * `knowledge-face` harness pattern): signed hello, verified responder hello,
 * then a properly signed invoke for any op. This is the only way to reach a
 * responder op the public client APIs never emit.
 */
async function dialRawResponder(
  port?: KnowledgeHydrationPort,
  capabilities: readonly string[] = [
    "spoke-baseline",
    KNOWLEDGE_VIEW_CAPABILITY,
  ],
) {
  const pair = loopbackTransportPair();
  const responder = await connectResponder({
    transport: pair.server,
    identity: { seed: RESPONDER_SEED },
    manifest: manifest("vectors-responder", capabilities),
    allowlist: [CLIENT_PEER_ID],
    peerKeys: { [CLIENT_PEER_ID]: CLIENT_PUBKEY },
    ports:
      port === undefined
        ? {}
        : {
            asHydration: () =>
              new HydrationPortService(port, () =>
                spokeOk({ principal: PRINCIPAL, scope: ADMITTED_SCOPE }),
              ),
          },
  });
  const clientEnd = pair.client;
  const nonce = generateNonce();
  await clientEnd.send(
    textEncoder.encode(
      encodeJsonMessage(
        await signHelloEd25519(
          CLIENT_SEED,
          nonce,
          manifest("vectors-client", capabilities),
        ),
      ),
    ),
  );
  const responderHello = decodeJsonMessage(await clientEnd.recv()) as Parameters<
    typeof verifyHelloEd25519
  >[2];
  await verifyHelloEd25519(
    RESPONDER_PUBKEY,
    RESPONDER_PEER_ID,
    responderHello,
    nonce,
  );
  const snapshot = decodeJsonMessage(await clientEnd.recv()) as {
    session_id: string;
  };
  return { responder, clientEnd, sessionId: snapshot.session_id };
}

describe("hydration corpus — Connect vectors", () => {
  it("hydrate.capability.missing refuses through the responder gate with zero calls", async () => {
    const entry = vector(CAPABILITY_GATE_VECTOR);
    const counts = zeroCounts();
    const { responder, client } = await dialResponder({
      capabilities: [],
      port: stubPort(counts),
    });
    try {
      const handles = entry.input.request.handles as HydrationHandle[];
      const result = await client.hydrateKnowledge({
        handles,
      } as unknown as KnowledgeHydrateRequest);
      expectObservation(connectObservation(result, counts), entry.expected, entry.id);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("hydrate.connect.service-missing answers CAPABILITY_PORT_MISSING without a service face", async () => {
    const entry = vector("hydrate.connect.service-missing");
    const { responder, client } = await dialResponder({
      capabilities: [KNOWLEDGE_VIEW_CAPABILITY],
    });
    try {
      const handles = entry.input.request.handles as HydrationHandle[];
      const result = await client.hydrateKnowledge({
        handles,
      } as unknown as KnowledgeHydrateRequest);
      // No hydration face is attached: the responder owns zero port calls.
      expectObservation(
        connectObservation(result, zeroCounts()),
        entry.expected,
        entry.id,
      );
    } finally {
      client.close();
      responder.close();
    }
  });

  it("hydrate.connect.shape-before-gate rejects before the capability gate", async () => {
    const entry = vector("hydrate.connect.shape-before-gate");
    const counts = zeroCounts();
    const { responder, client } = await dialResponder({
      capabilities: [],
      port: stubPort(counts),
    });
    try {
      const handles = entry.input.request.handles as HydrationHandle[];
      const result = await client.hydrateKnowledge({
        handles,
      } as unknown as KnowledgeHydrateRequest);
      expectObservation(connectObservation(result, counts), entry.expected, entry.id);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("hydrate.connect.unknown-reserved-name answers op_unsupported at the responder", async () => {
    const entry = vector("hydrate.connect.unknown-reserved-name");
    const counts = zeroCounts();
    const { responder, clientEnd, sessionId } = await dialRawResponder(
      stubPort(counts),
    );
    try {
      const request = await authenticateInvokeRequest(CLIENT_SEED, {
        session_id: sessionId,
        sequence: 0,
        request_id: "hydrate-unknown-reserved",
        op: entry.input.op as string,
        payload: entry.input.request as Record<string, unknown>,
      });
      await clientEnd.send(textEncoder.encode(encodeJsonMessage(request)));
      const response = decodeJsonMessage(await clientEnd.recv()) as {
        error?: { code?: string; details?: Record<string, unknown> };
        payload?: unknown;
      };
      expect(response.payload, entry.id).toBeUndefined();
      expectObservation(
        rawResponseObservation(response, counts),
        entry.expected,
        entry.id,
      );
    } finally {
      clientEnd.close();
      responder.close();
    }
  });

  it("raw wire errors bypass the typed-client wire_code substitution", () => {
    const entry = vector("hydrate.connect.unknown-reserved-name");
    const substituted = rawResponseObservation(
      { error: { code: "wrong_code", details: { wire_code: "op_unsupported" } } },
      zeroCounts(),
    );
    // Direct wire decode: the code and details are compared as received, so
    // a normalizing substitute cannot make the frozen row pass.
    expect(substituted.code).toBe("wrong_code");
    expect(substituted.details).toEqual({ wire_code: "op_unsupported" });
    expect(() =>
      expectObservation(substituted, entry.expected, "raw-negative-control"),
    ).toThrow();
  });

  for (const entry of CONNECT_VECTORS.filter((candidate) => candidate.input.client === true)) {
    it(entry.id, async () => {
      const { host, client } = await dialFakeHost(entry);
      try {
        const handles = entry.input.request.handles as HydrationHandle[];
        const result = await client.hydrateKnowledge({
          handles,
        } as unknown as KnowledgeHydrateRequest);
        // The fake host owns no hydration port, so a client vector records
        // zero provider calls by construction.
        expectObservation(
          connectObservation(result, zeroCounts()),
          entry.expected,
          entry.id,
        );
      } finally {
        client.close();
        host.close();
      }
    });
  }

  it("hydrate.connect.op-unsupported-preregistration is structure-only after registration", () => {
    const entry = vector(STRUCTURE_ONLY_VECTOR);
    expect(entry.structure_only).toBe(true);
    expect(entry.input.registration).toBe("absent");
    // The operation is registered on the view capability and no longer
    // reserved, so the pre-registration `op_unsupported` state has no
    // executable form.
    expect(requiredCapability(KNOWLEDGE_OP_HYDRATE)).toBe(
      KNOWLEDGE_VIEW_CAPABILITY,
    );
    expect(reservedPrefixOp(KNOWLEDGE_OP_HYDRATE)).toBe(false);
    expect(entry.expected.error).toEqual({ code: "op_unsupported" });
  });

  it("covers every hydrate-connect id with explicit surface ownership", () => {
    expect(CONNECT_VECTORS.map((entry) => entry.id).sort()).toEqual(
      [
        STRUCTURE_ONLY_VECTOR,
        "hydrate.connect.unknown-reserved-name",
        "hydrate.connect.service-missing",
        "hydrate.connect.shape-before-gate",
        "hydrate.connect.client.unnegotiated-success",
        "hydrate.connect.client.unknown-handle",
        "hydrate.connect.client.order",
        "hydrate.connect.client.digest-match",
        "hydrate.connect.client.digest-mismatch",
      ].sort(),
    );
    // Pre-registration is the only structure-only row; the other eight
    // execute at their owning boundary.
    expect(
      CONNECT_VECTORS.filter((entry) => entry.structure_only === true).map(
        (entry) => entry.id,
      ),
    ).toEqual([STRUCTURE_ONLY_VECTOR]);
  });
});
