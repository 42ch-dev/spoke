/**
 * SPOKE connect session-core barrel (mirrors the `pub use` block of
 * `crates/spoke-connect/src/core/mod.rs`).
 *
 * `derivePeerIdFromEd25519Pubkey` intentionally lives outside this barrel —
 * it is already exported from `src/identity.ts` (AD-P0-3: "already in
 * identity.ts — re-export"), so the root barrel re-exports it from there.
 */

export { PROTOCOL_VERSION } from "./version.js";
export { CoreError, CoreInvokeError } from "./error.js";
export type { CoreErrorCode, CoreInvokeErrorCode } from "./error.js";
export {
  CLOCK_SKEW_SECONDS,
  TOKEN_VERSION,
  issueCapabilityToken,
  verifyCapabilityToken,
} from "./capability-token.js";
export type { CapabilityClaims, CapabilityTokenProof } from "./capability-token.js";
export {
  MAX_SEQUENCE,
  OutboundSequence,
  InboundSequence,
} from "./sequence.js";
export {
  checkResponseCorrelation,
  correlationFromRequest,
  correlationFromResponse,
} from "./correlate.js";
export type { Correlation } from "./correlate.js";
export {
  CAPABILITY_KE_EXTRACTION,
  CAPABILITY_L2_COMPUTABLE,
  CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION,
  CAPABILITY_SPOKE_BASELINE,
  CAPABILITY_SPOKE_COGNITION,
  CAPABILITY_SPOKE_CONNECT,
  CAPABILITY_SPOKE_HISTORY,
  CAPABILITY_SPOKE_JUDGMENT,
  CAPABILITY_SPOKE_KNOWLEDGE_ADOPTION,
  CAPABILITY_SPOKE_KNOWLEDGE_VIEW,
  CAPABILITY_SPOKE_MEMORY,
  CAPABILITY_SPOKE_MEMORY_REFLECTION,
  CAPABILITY_SPOKE_MEMORY_TRANSFER,
  assembleExclusionRequirementPresent,
  cognitionRequirementField,
  cognitionRequirementPresent,
  dispatchAllowed,
  knowledgeViewRequirementPresent,
  requiredCapability,
  reservedPrefixOp,
  tokenAuthorizesOp,
  WIRE_INVALID_INPUT,
} from "./dispatch.js";
export { generateNonce, NonceStore } from "./nonce.js";
export { isAllowlisted } from "./allowlist.js";
export { signHelloEd25519, verifyHelloEd25519 } from "./hello.js";
export {
  negotiatedCapabilities,
  requireNegotiatedCapabilities,
  requireSignedNegotiatedCapabilities,
  Session,
} from "./session.js";
export type { SessionOptions } from "./session.js";
