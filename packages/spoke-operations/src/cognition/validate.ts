import type { CognitionRecord } from "@42ch/spoke-schemas";

import {
  compareStrictInstants,
  isStrictTimestamp,
  parseStrictInstant,
  type StrictInstant,
} from "../timestamp.js";
import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeReject,
  type SpokeResult,
} from "../result.js";

/**
 * View a carrier or projection demands of its records. `memory` is the
 * `Memory.Content.cognition` placement: recorded-at-view and lineage-free.
 * `recorded_at` keeps that view check for projections of explicitly supplied
 * historical records, which do carry lineage.
 */
type CognitionPlacement = "authority" | "memory" | "recorded_at";

const PLACEMENT_VIEWS: Record<CognitionPlacement, string> = {
  authority: "current",
  memory: "recorded_at",
  recorded_at: "recorded_at",
};

const REFERENCE_KINDS: Record<string, true> = {
  knowledge_entry: true,
  timeline_event: true,
  memory_record: true,
  memory_subject: true,
  principal: true,
  world: true,
  external: true,
};
const TARGET_KINDS: Record<string, true> = {
  proposition: true,
  question: true,
  perceived_content: true,
  episode: true,
};
const ASSERTIONS: Record<string, true> = {
  belief_attribution: true,
  actual_capture: true,
  knowledge_criterion: true,
  ignorance_criterion: true,
  assessor_indeterminacy: true,
};
const CALIBRATION_STATUSES: Record<string, true> = {
  calibrated: true,
  uncalibrated: true,
  unknown: true,
};
const ACQUISITION_PATHS: Record<string, true> = {
  Narration: true,
  Perception: true,
  Memory: true,
  Testimony: true,
  Inference: true,
  Imagination: true,
  Unknown: true,
};
const UNCERTAINTY_KINDS: Record<string, true> = {
  subjective_credible: true,
  statistical_confidence: true,
  other: true,
};
const ASSESSOR_ROLES: Record<string, true> = {
  holder_self_report: true,
  external_judgment: true,
  product_assessment: true,
};
const TRUTHS: Record<string, true> = { True: true, False: true, Unknown: true };
const ACCESSES: Record<string, true> = {
  Private: true,
  Shared: true,
  Public: true,
};
const REPRESENTATIONS: Record<string, true> = {
  Explicit: true,
  Implicit: true,
};
const CONTENT_TYPES: Record<string, true> = {
  Location: true,
  "Contents/Physical State": true,
  "Identity/Relation": true,
  Epistemic: true,
  "Desire/Intention": true,
  Emotion: true,
  "Trait/Value": true,
  "Action/Event": true,
};
const BELIEF_CONTEXTS: Record<string, true> = {
  Deceptive: true,
  Temporal: true,
  Counterfactual: true,
  Neutral: true,
};
const EPISTATES: Record<string, true> = {
  known: true,
  ignorant: true,
  undetermined: true,
};
const CATEGORIES: Record<string, true> = {
  epistemic: true,
  perception: true,
  belief: true,
};
const VIEWS: Record<string, true> = { current: true, recorded_at: true };
const PRESENCES: Record<string, true> = { assessed: true, no_record: true };
const EPISODE_KINDS: Record<string, true> = {
  timeline_event: true,
  memory_record: true,
  external: true,
};

const KEY_ESTIMAND: Record<string, string> = {
  b: "holder_credence",
  p: "capture",
  f: "correspondence",
  k: "knowledge_criterion",
  r: "recording_fidelity",
};
const CATEGORY_METRIC_KEYS: Record<string, string[]> = {
  belief: ["b", "r"],
  perception: ["p", "f", "r"],
  epistemic: ["k", "r"],
};
const EPISTEMIC_ASSERTIONS: Record<string, string> = {
  known: "knowledge_criterion",
  ignorant: "ignorance_criterion",
  undetermined: "assessor_indeterminacy",
};

const REFERENCE_KEYS: Record<string, true> = {
  kind: true,
  id: true,
  namespace: true,
};
const TARGET_KEYS: Record<string, true> = {
  carrier: true,
  target_id: true,
  kind: true,
  text: true,
  about: true,
};
const CONTEXT_KEYS: Record<string, true> = { context_id: true, fork_id: true };
const CRITERION_KEYS: Record<string, true> = {
  criterion_id: true,
  expression: true,
};
const BASIS_KEYS: Record<string, true> = {
  kind: true,
  evidence: true,
  description: true,
  acquisition: true,
};
const UNCERTAINTY_KEYS: Record<string, true> = {
  kind: true,
  lower: true,
  upper: true,
  level: true,
  description: true,
};
const Q_KEYS: Record<string, true> = {
  value: true,
  assertion: true,
  method: true,
  calibration: true,
  uncertainty: true,
};
const METRIC_KEYS: Record<string, true> = {
  value: true,
  estimand: true,
  assessor: true,
  assessor_role: true,
  basis: true,
  context: true,
  effective_at: true,
  assessed_at: true,
  method: true,
  criterion: true,
  calibration: true,
  uncertainty: true,
};
const METRICS_KEYS: Record<string, true> = {
  b: true,
  p: true,
  f: true,
  k: true,
  r: true,
};
const LINEAGE_KEYS: Record<string, true> = {
  supersedes_record_id: true,
  valid_from: true,
  valid_until: true,
};
const BELIEF_KEYS: Record<string, true> = {
  kind: true,
  record_id: true,
  holder: true,
  target: true,
  assessor: true,
  assessor_role: true,
  basis: true,
  assessment_context: true,
  effective_at: true,
  assessed_at: true,
  view: true,
  criterion: true,
  q: true,
  metrics: true,
  extensions: true,
  order: true,
  truth: true,
  access: true,
  representation: true,
  content_type: true,
  source: true,
  context: true,
  ...LINEAGE_KEYS,
};
const EPISTEMIC_KEYS: Record<string, true> = {
  kind: true,
  record_id: true,
  holder: true,
  target: true,
  assessor: true,
  assessor_role: true,
  basis: true,
  assessment_context: true,
  effective_at: true,
  assessed_at: true,
  view: true,
  state: true,
  criterion: true,
  classification_policy: true,
  q: true,
  metrics: true,
  extensions: true,
  ...LINEAGE_KEYS,
};
const PERCEPTION_KEYS: Record<string, true> = {
  kind: true,
  record_id: true,
  holder: true,
  target: true,
  assessor: true,
  assessor_role: true,
  basis: true,
  assessment_context: true,
  effective_at: true,
  assessed_at: true,
  view: true,
  episode: true,
  content: true,
  access: true,
  criterion: true,
  q: true,
  metrics: true,
  extensions: true,
  ...LINEAGE_KEYS,
};
const WORLD_FACT_KEYS: Record<string, true> = {
  fact_id: true,
  holder: true,
  target: true,
  order: true,
  truth: true,
  access: true,
  representation: true,
  content_type: true,
  source: true,
  context: true,
  assessment_context: true,
  effective_at: true,
  recorded_at: true,
  extensions: true,
};
const MODULE_KEYS: Record<string, true> = {
  records: true,
  world_facts: true,
  extensions: true,
};
const OBSERVATION_MODULE_KEYS: Record<string, true> = {
  observers: true,
  access: true,
};
const FILTER_KEYS: Record<string, true> = {
  holder: true,
  target: true,
  assessment_context: true,
  category: true,
  state: true,
  q: true,
  order: true,
  truth: true,
  access: true,
  representation: true,
  content_type: true,
  source: true,
  belief_context: true,
  effective_at: true,
};
const TARGET_PREDICATE_KEYS: Record<string, true> = {
  carrier: true,
  target_id: true,
  kind: true,
};
const CONTEXT_PREDICATE_KEYS: Record<string, true> = {
  context_id: true,
  fork_id: true,
};
const QRANGE_KEYS: Record<string, true> = { min: true, max: true };
const EFFECTIVE_AT_KEYS: Record<string, true> = { max: true };
const POLICY_KEYS: Record<string, true> = {
  policy_id: true,
  policy_version: true,
};
const SELECTION_TRACE_KEYS: Record<string, true> = {
  policy: true,
  input_record_ids: true,
  selected_record_id: true,
};
const PROJECTION_KEYS: Record<string, true> = {
  view: true,
  items: true,
  extensions: true,
};
const PROJECTION_ITEM_KEYS: Record<string, true> = {
  holder: true,
  target: true,
  assessment_context: true,
  presence: true,
  assessments: true,
  selection: true,
};

const NAMESPACE_RE = /^[a-z][a-z0-9_-]*$/;

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonEmptyTrimmedString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.length > 0;
}

function hasOnlyKeys(
  value: Record<string, unknown>,
  keys: Record<string, true>,
): boolean {
  for (const key of Object.keys(value)) {
    if (keys[key] !== true) {
      return false;
    }
  }
  return true;
}

function isExtensionMap(value: unknown): boolean {
  return isPlainObject(value) &&
    Object.entries(value).every(([key, entry]) => NAMESPACE_RE.test(key) && isPlainObject(entry));
}

function isProbability01(value: unknown): value is number {
  return (
    typeof value === "number" &&
    Number.isFinite(value) &&
    value >= 0 &&
    value <= 1
  );
}
type Problem = string | null;

/**
 * Filter shape problem plus the cutoff bound parsed during the same pass, so
 * callers that build a predicate never parse `effective_at.max` twice.
 */
type FilterCheck = {
  problem: Problem | undefined;
  bound: StrictInstant | undefined;
};

const MEMBER_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;

function renderMember(name: string): string {
  return MEMBER_NAME_RE.test(name) ? name : `[${JSON.stringify(name)}]`;
}

function childPath(name: string, problem: Problem): string {
  if (problem === null) {
    return name;
  }
  return problem.startsWith("[")
    ? `${name}${problem}`
    : `${name}.${problem}`;
}

function firstUnknownKey(
  value: Record<string, unknown>,
  keys: Record<string, true>,
): string | undefined {
  return Object.keys(value).find((key) => keys[key] !== true);
}

function checkOptional(
  value: Record<string, unknown>,
  key: string,
  check: (child: unknown) => Problem | undefined,
): Problem | undefined {
  if (value[key] === undefined) {
    return undefined;
  }
  const problem = check(value[key]);
  return problem === undefined ? undefined : childPath(key, problem);
}

function checkCognitionReference(value: unknown): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const unknown = firstUnknownKey(value, REFERENCE_KEYS);
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  if (typeof value.kind !== "string" || REFERENCE_KINDS[value.kind] !== true) {
    return "kind";
  }
  if (!isNonEmptyString(value.id)) {
    return "id";
  }
  if (typeof value.namespace !== "string" || !NAMESPACE_RE.test(value.namespace)) {
    return "namespace";
  }
  return undefined;
}

function isCognitionReference(value: unknown): value is Record<string, unknown> {
  return checkCognitionReference(value) === undefined;
}

function isCognitionTarget(value: unknown, depth: number): boolean {
  if (depth > 2 || !isPlainObject(value) || !hasOnlyKeys(value, TARGET_KEYS)) {
    return false;
  }
  if (
    !isCognitionReference(value.carrier) ||
    !isNonEmptyString(value.target_id) ||
    typeof value.kind !== "string" ||
    TARGET_KINDS[value.kind] !== true
  ) {
    return false;
  }
  if (value.text !== undefined && typeof value.text !== "string") {
    return false;
  }
  if (value.about !== undefined && !isCognitionTarget(value.about, depth + 1)) {
    return false;
  }
  return true;
}

function targetChainLength(value: Record<string, unknown>): number {
  const about = value.about;
  if (isPlainObject(about)) {
    return 1 + targetChainLength(about);
  }
  return 1;
}

function isCognitionContext(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, CONTEXT_KEYS)) {
    return false;
  }
  if (!isNonEmptyString(value.context_id)) {
    return false;
  }
  return value.fork_id === undefined || isNonEmptyString(value.fork_id);
}

function isCognitionCriterion(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, CRITERION_KEYS)) {
    return false;
  }
  return (
    isNonEmptyString(value.criterion_id) &&
    (value.expression === undefined || typeof value.expression === "string")
  );
}

function isAssessmentBasis(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, BASIS_KEYS)) {
    return false;
  }
  if (
    value.acquisition !== undefined &&
    (typeof value.acquisition !== "string" ||
      ACQUISITION_PATHS[value.acquisition] !== true)
  ) {
    return false;
  }
  if (value.kind === "evidence") {
    return (
      value.description === undefined &&
      Array.isArray(value.evidence) &&
      value.evidence.length > 0 &&
      value.evidence.every(isCognitionReference)
    );
  }
  if (value.kind === "prior") {
    return value.evidence === undefined && isNonEmptyTrimmedString(value.description);
  }
  return false;
}

function isProbabilityUncertainty(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, UNCERTAINTY_KEYS)) {
    return false;
  }
  if (
    typeof value.kind !== "string" ||
    UNCERTAINTY_KINDS[value.kind] !== true
  ) {
    return false;
  }
  if (
    !isProbability01(value.lower) ||
    !isProbability01(value.upper) ||
    value.lower > value.upper
  ) {
    return false;
  }
  if (
    value.level !== undefined &&
    (typeof value.level !== "number" ||
      !Number.isFinite(value.level) ||
      value.level <= 0 ||
      value.level >= 1)
  ) {
    return false;
  }
  if (value.kind === "other") {
    return isNonEmptyTrimmedString(value.description);
  }
  return value.description === undefined || typeof value.description === "string";
}

function isDeclaredProbability(
  value: unknown,
  assertion: keyof typeof ASSERTIONS,
): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, Q_KEYS)) {
    return false;
  }
  return (
    isProbability01(value.value) &&
    value.assertion === assertion &&
    isNonEmptyString(value.method) &&
    typeof value.calibration === "string" &&
    CALIBRATION_STATUSES[value.calibration] === true &&
    (value.uncertainty === undefined || isProbabilityUncertainty(value.uncertainty))
  );
}

function isTimestamp(value: unknown): boolean {
  return typeof value === "string" && isStrictTimestamp(value);
}

/** One lineage diagnosis; `field` is relative to the record holding it. */
interface CognitionModuleProblem {
  reason:
    | "lineage_member"
    | "lineage_interval_order"
    | "lineage_predecessor_missing"
    | "lineage_target_mismatch"
    | "lineage_cycle";
  field: string;
}

/**
 * Shape of the optional lineage members, in the fixed order the module pass
 * reports: `supersedes_record_id`, `valid_from`, `valid_until`, then the
 * interval relation (an inverted interval names its end bound).
 */
function lineageProblem(record: Record<string, unknown>): CognitionModuleProblem | undefined {
  if (
    record.supersedes_record_id !== undefined &&
    !isNonEmptyString(record.supersedes_record_id)
  ) {
    return { reason: "lineage_member", field: "supersedes_record_id" };
  }
  if (record.valid_from !== undefined && !isTimestamp(record.valid_from)) {
    return { reason: "lineage_member", field: "valid_from" };
  }
  if (record.valid_until !== undefined && !isTimestamp(record.valid_until)) {
    return { reason: "lineage_member", field: "valid_until" };
  }
  if (typeof record.valid_from === "string" && typeof record.valid_until === "string") {
    const from = parseStrictInstant(record.valid_from);
    const until = parseStrictInstant(record.valid_until);
    if (
      from !== undefined &&
      until !== undefined &&
      compareStrictInstants(from, until) > 0
    ) {
      return { reason: "lineage_interval_order", field: "valid_until" };
    }
  }
  return undefined;
}

function isCognitionMetric(value: unknown, estimand: string): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, METRIC_KEYS)) {
    return false;
  }
  if (
    !isProbability01(value.value) ||
    value.estimand !== estimand ||
    !isCognitionReference(value.assessor) ||
    typeof value.assessor_role !== "string" ||
    ASSESSOR_ROLES[value.assessor_role] !== true ||
    !isAssessmentBasis(value.basis) ||
    !isCognitionContext(value.context) ||
    !isTimestamp(value.effective_at) ||
    !isTimestamp(value.assessed_at) ||
    !isNonEmptyString(value.method) ||
    typeof value.calibration !== "string" ||
    CALIBRATION_STATUSES[value.calibration] !== true ||
    (value.uncertainty !== undefined &&
      !isProbabilityUncertainty(value.uncertainty))
  ) {
    return false;
  }
  if (estimand === "knowledge_criterion" || estimand === "correspondence") {
    return isCognitionCriterion(value.criterion);
  }
  return value.criterion === undefined || isCognitionCriterion(value.criterion);
}

function isCognitionMetrics(value: unknown, category: string): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, METRICS_KEYS)) {
    return false;
  }
  const allowed = CATEGORY_METRIC_KEYS[category];
  for (const key of Object.keys(KEY_ESTIMAND)) {
    const metric = value[key];
    if (metric === undefined) {
      continue;
    }
    if (!allowed.includes(key)) {
      return false;
    }
    if (!isCognitionMetric(metric, KEY_ESTIMAND[key])) {
      return false;
    }
  }
  return true;
}

function sameJson(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, i) => sameJson(item, b[i]));
  }
  if (!isPlainObject(a) || !isPlainObject(b)) return false;
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length &&
    keys.every((key) => Object.hasOwn(b, key) && sameJson(a[key], b[key]));
}

function duplicateEstimate(record: Record<string, unknown>, category: string): boolean {
  if (!isPlainObject(record.metrics) || !isPlainObject(record.q)) return false;
  const key = category === "perception" ? "p" : category === "epistemic" &&
    (record.state === "known" || record.state === "ignorant") ? "k" : undefined;
  if (key === undefined || !isPlainObject(record.metrics[key])) return false;
  const metric = record.metrics[key];
  const q = record.q;
  return ["value", "method", "calibration", "uncertainty"].every((field) =>
    sameJson(q[field], metric[field])) &&
    ["assessor", "assessor_role", "basis", "effective_at", "assessed_at"].every((field) =>
      sameJson(record[field], metric[field])) &&
    sameJson(record.assessment_context, metric.context) &&
    (key !== "k" || sameJson(record.criterion, metric.criterion));
}

function isAssessmentMembers(
  value: Record<string, unknown>,
  category: string,
  assertion: keyof typeof ASSERTIONS,
  placement: CognitionPlacement | undefined,
): boolean {
  if (!isNonEmptyString(value.record_id)) {
    return false;
  }
  if (
    !isCognitionReference(value.holder) ||
    value.holder.kind === "world" ||
    !isCognitionTarget(value.target, 0) ||
    !isCognitionReference(value.assessor) ||
    typeof value.assessor_role !== "string" ||
    ASSESSOR_ROLES[value.assessor_role] !== true ||
    !isAssessmentBasis(value.basis) ||
    !isCognitionContext(value.assessment_context) ||
    !isTimestamp(value.effective_at) ||
    !isTimestamp(value.assessed_at)
  ) {
    return false;
  }
  if (
    typeof value.view !== "string" ||
    VIEWS[value.view] !== true ||
    (placement !== undefined && value.view !== PLACEMENT_VIEWS[placement])
  ) {
    return false;
  }
  // Lineage is decided by source: only the Memory content placement refuses it.
  if (
    placement === "memory" &&
    Object.keys(LINEAGE_KEYS).some((key) => value[key] !== undefined)
  ) {
    return false;
  }
  if (
    value.criterion !== undefined && !isCognitionCriterion(value.criterion)
  ) {
    return false;
  }
  if (!isDeclaredProbability(value.q, assertion)) {
    return false;
  }
  if (
    value.metrics !== undefined &&
    !isCognitionMetrics(value.metrics, category)
  ) {
    return false;
  }
  return (
    lineageProblem(value) === undefined &&
    !duplicateEstimate(value, category) &&
    isExtensionMap(value.extensions)
  );
}

function isBeliefRecord(
  value: Record<string, unknown>,
  placement: CognitionPlacement | undefined,
): boolean {
  if (!hasOnlyKeys(value, BELIEF_KEYS)) {
    return false;
  }
  if (
    value.kind !== "belief" ||
    typeof value.order !== "number" ||
    !Number.isInteger(value.order) ||
    value.order < 0 ||
    value.order > 3
  ) {
    return false;
  }
  if (
    (value.truth !== undefined &&
      (typeof value.truth !== "string" || TRUTHS[value.truth] !== true)) ||
    (value.access !== undefined &&
      (typeof value.access !== "string" || ACCESSES[value.access] !== true)) ||
    (value.representation !== undefined &&
      (typeof value.representation !== "string" ||
        REPRESENTATIONS[value.representation] !== true)) ||
    (value.content_type !== undefined &&
      (typeof value.content_type !== "string" ||
        CONTENT_TYPES[value.content_type] !== true)) ||
    (value.source !== undefined &&
      (typeof value.source !== "string" ||
        ACQUISITION_PATHS[value.source] !== true)) ||
    (value.context !== undefined &&
      (typeof value.context !== "string" ||
        BELIEF_CONTEXTS[value.context] !== true))
  ) {
    return false;
  }
  if (!isCognitionTarget(value.target, 0)) {
    return false;
  }
  const order = value.order as number;
  const target = value.target as Record<string, unknown>;
  if (target.kind !== "proposition") return false;
  const chain = targetChainLength(target);
  if (chain > 3) {
    return false;
  }
  if (order === 1 && target.about !== undefined) {
    return false;
  }
  if (
    (order === 2 || order === 3) &&
    (target.about === undefined || chain !== order)
  ) {
    return false;
  }
  return isAssessmentMembers(value, "belief", "belief_attribution", placement);
}

function isEpistemicAssessment(
  value: Record<string, unknown>,
  placement: CognitionPlacement | undefined,
): boolean {
  if (!hasOnlyKeys(value, EPISTEMIC_KEYS)) {
    return false;
  }
  if (
    value.kind !== "epistemic" ||
    typeof value.state !== "string" ||
    EPISTATES[value.state] !== true ||
    !isCognitionCriterion(value.criterion)
  ) {
    return false;
  }
  if (!isPlainObject(value.target) ||
      (value.target.kind !== "proposition" && value.target.kind !== "question")) return false;
  const policy = value.classification_policy;
  if (
    !isPlainObject(policy) ||
    !hasOnlyKeys(policy, POLICY_KEYS) ||
    !isNonEmptyString(policy.policy_id) ||
    !isNonEmptyString(policy.policy_version)
  ) {
    return false;
  }
  return isAssessmentMembers(
    value,
    "epistemic",
    EPISTEMIC_ASSERTIONS[value.state] as keyof typeof ASSERTIONS,
    placement,
  );
}

function isObservationAccess(value: unknown): boolean {
  if (!isPlainObject(value)) {
    return false;
  }
  if (
    value.position !== undefined &&
    typeof value.position !== "string" &&
    !isPlainObject(value.position)
  ) {
    return false;
  }
  for (const field of ["line_of_sight", "hearing_range"] as const) {
    const fieldValue = value[field];
    if (
      fieldValue !== undefined &&
      typeof fieldValue !== "boolean" &&
      !isPlainObject(fieldValue)
    ) {
      return false;
    }
  }
  return (
    value.modality === undefined ||
    (Array.isArray(value.modality) &&
      value.modality.every((m) => typeof m === "string"))
  );
}

function isPerceptionRecord(
  value: Record<string, unknown>,
  placement: CognitionPlacement | undefined,
): boolean {
  if (!hasOnlyKeys(value, PERCEPTION_KEYS)) {
    return false;
  }
  if (
    value.kind !== "perception" ||
    !isCognitionReference(value.episode) ||
    typeof value.episode.kind !== "string" ||
    EPISODE_KINDS[value.episode.kind] !== true ||
    value.content === undefined
  ) {
    return false;
  }
  const target = value.target;
  if (!isCognitionTarget(target, 0)) {
    return false;
  }
  const targetObject = target as Record<string, unknown>;
  if (targetObject.kind !== "perceived_content" && targetObject.kind !== "episode") return false;
  const episode = value.episode as Record<string, unknown>;
  const carrier = targetObject.carrier as Record<string, unknown>;
  if (
    carrier.kind !== episode.kind ||
    carrier.namespace !== episode.namespace ||
    carrier.id !== episode.id
  ) {
    return false;
  }
  if (value.access !== undefined && !isObservationAccess(value.access)) {
    return false;
  }
  return isAssessmentMembers(value, "perception", "actual_capture", placement);
}

function validatePlacedRecord(
  value: unknown,
  placement?: CognitionPlacement,
): value is CognitionRecord {
  if (!isPlainObject(value)) {
    return false;
  }
  if (value.kind === "belief") {
    return isBeliefRecord(value, placement);
  }
  if (value.kind === "epistemic") {
    return isEpistemicAssessment(value, placement);
  }
  if (value.kind === "perception") {
    return isPerceptionRecord(value, placement);
  }
  return false;
}

export function validateCognitionRecord(value: unknown): value is CognitionRecord {
  return validatePlacedRecord(value);
}

function hasDistinctRecordIds(records: readonly CognitionRecord[]): boolean {
  return new Set(records.map((record) => record.record_id)).size === records.length;
}

function validateCarrierRecords(
  value: unknown,
  placement: CognitionPlacement,
): boolean {
  return (
    Array.isArray(value) &&
    value.every((record: unknown) => validatePlacedRecord(record, placement)) &&
    hasDistinctRecordIds(value as CognitionRecord[])
  );
}

export function validateCognitionContent(value: unknown): boolean {
  return isPlainObject(value) &&
    (value.cognition === undefined ||
      validateCarrierRecords(value.cognition, "memory"));
}

function isWorldFactRecord(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, WORLD_FACT_KEYS)) {
    return false;
  }
  if (
    !isNonEmptyString(value.fact_id) ||
    !isCognitionReference(value.holder) ||
    value.holder.kind !== "world" ||
    !isCognitionTarget(value.target, 0) ||
    !isPlainObject(value.target) ||
    value.target.kind !== "proposition" ||
    value.order !== 0 ||
    (value.truth !== undefined &&
      (typeof value.truth !== "string" || TRUTHS[value.truth] !== true)) ||
    (value.access !== undefined &&
      (typeof value.access !== "string" || ACCESSES[value.access] !== true)) ||
    (value.representation !== undefined &&
      (typeof value.representation !== "string" ||
        REPRESENTATIONS[value.representation] !== true)) ||
    (value.content_type !== undefined &&
      (typeof value.content_type !== "string" ||
        CONTENT_TYPES[value.content_type] !== true)) ||
    (value.source !== undefined &&
      (typeof value.source !== "string" ||
        ACQUISITION_PATHS[value.source] !== true)) ||
    (value.context !== undefined &&
      (typeof value.context !== "string" ||
        BELIEF_CONTEXTS[value.context] !== true)) ||
    !isCognitionContext(value.assessment_context) ||
    !isTimestamp(value.effective_at) ||
    !isTimestamp(value.recorded_at) ||
    !isExtensionMap(value.extensions)
  ) {
    return false;
  }
  return targetChainLength(value.target as Record<string, unknown>) <= 3;
}

/** The five parts one lineage link must hold in common (D11). */
function sameLineageIdentity(
  a: Record<string, unknown>,
  b: Record<string, unknown>,
): boolean {
  const aTarget = isPlainObject(a.target) ? a.target : {};
  const bTarget = isPlainObject(b.target) ? b.target : {};
  return (
    sameJson(aTarget.carrier, bTarget.carrier) &&
    aTarget.kind === bTarget.kind &&
    aTarget.target_id === bTarget.target_id &&
    sameJson(a.assessment_context, b.assessment_context)
  );
}

function lineageCycle(
  length: number,
  index: ReadonlyMap<string, Record<string, unknown>>,
  start: Record<string, unknown>,
): boolean {
  let current = start;
  const seen = new Set<string>();
  for (let step = 0; step < length; step += 1) {
    const nextId = current.supersedes_record_id;
    if (typeof nextId !== "string") {
      return false;
    }
    if (nextId === start.record_id || seen.has(nextId)) {
      return true;
    }
    seen.add(nextId);
    const next = index.get(nextId);
    if (next === undefined) {
      return false;
    }
    current = next;
  }
  return false;
}

/**
 * A module record passes when it is authority-placed and otherwise well
 * shaped. A malformed lineage member is left to the lineage pass, which names
 * the failing member instead of reducing it to a shape reject.
 */
function moduleRecordShapeOk(record: unknown): boolean {
  if (validatePlacedRecord(record, "authority")) {
    return true;
  }
  if (!isPlainObject(record) || lineageProblem(record) === undefined) {
    return false;
  }
  const stripped: Record<string, unknown> = { ...record };
  for (const key of Object.keys(LINEAGE_KEYS)) {
    delete stripped[key];
  }
  return validatePlacedRecord(stripped, "authority");
}

/** Module wire shape and record placement, independent of lineage relations. */
function isCognitionModuleShape(value: unknown): value is Record<string, unknown> {
  return (
    isPlainObject(value) &&
    hasOnlyKeys(value, MODULE_KEYS) &&
    Array.isArray(value.records) &&
    value.records.every(moduleRecordShapeOk) &&
    hasDistinctRecordIds(value.records as CognitionRecord[]) &&
    Array.isArray(value.world_facts) &&
    value.world_facts.every(isWorldFactRecord) &&
    isExtensionMap(value.extensions)
  );
}

/**
 * First lineage failure of a `modules.cognition` carrier in supplied `records`
 * order, or `undefined`. Shape comes first inside one record, then the
 * predecessor exists under the same holder, then the five-part identity, then
 * the supersedes chain is acyclic. Fields name `records[<index>].<member>`.
 */
function moduleLineageProblem(value: Record<string, unknown>): CognitionModuleProblem | undefined {
  const records = value.records as unknown[];
  const index = new Map<string, Record<string, unknown>>();
  for (const record of records) {
    if (
      isPlainObject(record) &&
      typeof record.record_id === "string" &&
      !index.has(record.record_id)
    ) {
      index.set(record.record_id, record);
    }
  }
  for (let position = 0; position < records.length; position += 1) {
    const record: unknown = records[position];
    if (!isPlainObject(record)) {
      continue;
    }
    const problem = lineageProblem(record);
    if (problem !== undefined) {
      return { ...problem, field: `records[${position}].${problem.field}` };
    }
    const supersedes = record.supersedes_record_id;
    if (typeof supersedes !== "string") {
      continue;
    }
    const field = `records[${position}].supersedes_record_id`;
    const predecessor = index.get(supersedes);
    // A predecessor on another holder entry is not this carrier's predecessor.
    if (
      predecessor === undefined ||
      !sameJson(predecessor.holder, record.holder)
    ) {
      return { reason: "lineage_predecessor_missing", field };
    }
    if (!sameLineageIdentity(predecessor, record)) {
      return { reason: "lineage_target_mismatch", field };
    }
    if (lineageCycle(records.length, index, record)) {
      return { reason: "lineage_cycle", field };
    }
  }
  return undefined;
}

/**
 * First lineage failure of a `modules.cognition` carrier, or `undefined`. A
 * module that fails record placement or non-lineage shape reports no relation:
 * only a structurally valid module can name a missing predecessor, a target
 * mismatch or a cycle. A malformed lineage member or inverted interval is
 * still named, because that member is the module's own lineage diagnosis.
 */
export function cognitionModuleProblem(
  value: unknown,
): CognitionModuleProblem | undefined {
  return isCognitionModuleShape(value) ? moduleLineageProblem(value) : undefined;
}

/**
 * Wire-shape gate for the KnowledgeEntry `modules.cognition` carrier: closed
 * `{records, world_facts, extensions}` with current-view actor records and
 * order-0 world facts whose holder is kind = "world". Shape and placement are
 * decided before the module lineage pass, whose first failure is reported
 * through {@link cognitionModuleProblem}.
 */
export function validateCognitionModule(value: unknown): boolean {
  return (
    isCognitionModuleShape(value) &&
    moduleLineageProblem(value) === undefined
  );
}

/**
 * Wire-shape gate for the TimelineEvent `modules.observation` carrier.
 * `observers` is required and `[]` is the explicit empty could-perceive set
 * (distinct from a missing module and from an actual Perception record);
 * `access` is open and unknown keys round-trip verbatim.
 */
export function validateObservationModule(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, OBSERVATION_MODULE_KEYS)) {
    return false;
  }
  return (
    Array.isArray(value.observers) &&
    value.observers.every(isCognitionReference) &&
    (value.access === undefined || isObservationAccess(value.access))
  );
}

function checkCategoricalPredicate(
  value: unknown,
  members: Record<string, true>,
): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const keys = Object.keys(value);
  const unknown = keys.find((key) => key !== "eq" && key !== "absent");
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  if (keys.length !== 1) {
    return null;
  }
  const key = keys[0]!;
  if (key === "absent") {
    return value.absent === true ? undefined : "absent";
  }
  if (key !== "eq") {
    return renderMember(key);
  }
  return typeof value.eq === "string" && members[value.eq] === true
    ? undefined
    : "eq";
}

function checkForkIdPredicate(value: unknown): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const keys = Object.keys(value);
  const unknown = keys.find((key) => key !== "eq" && key !== "absent");
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  if (keys.length !== 1) {
    return null;
  }
  const key = keys[0]!;
  if (key === "absent") {
    return value.absent === true ? undefined : "absent";
  }
  if (key !== "eq") {
    return renderMember(key);
  }
  return isNonEmptyString(value.eq) ? undefined : "eq";
}

function checkQRange(value: unknown): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const unknown = firstUnknownKey(value, QRANGE_KEYS);
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  const { min, max } = value;
  if (min === undefined && max === undefined) {
    return null;
  }
  if (min !== undefined && !isProbability01(min)) {
    return "min";
  }
  if (max !== undefined && !isProbability01(max)) {
    return "max";
  }
  return min === undefined || max === undefined || min <= max
    ? undefined
    : null;
}

function checkEffectiveAt(value: unknown): FilterCheck {
  if (!isPlainObject(value)) {
    return { problem: null, bound: undefined };
  }
  const unknown = firstUnknownKey(value, EFFECTIVE_AT_KEYS);
  if (unknown !== undefined) {
    return { problem: renderMember(unknown), bound: undefined };
  }
  if (typeof value.max !== "string") {
    return { problem: "max", bound: undefined };
  }
  const bound = parseStrictInstant(value.max);
  return bound === undefined
    ? { problem: "max", bound: undefined }
    : { problem: undefined, bound };
}

function checkTargetPredicate(value: unknown): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const unknown = firstUnknownKey(value, TARGET_PREDICATE_KEYS);
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  const carrier = checkOptional(value, "carrier", checkCognitionReference);
  if (carrier !== undefined) {
    return carrier;
  }
  if (value.target_id !== undefined && !isNonEmptyString(value.target_id)) {
    return "target_id";
  }
  if (
    value.kind !== undefined &&
    (typeof value.kind !== "string" || TARGET_KINDS[value.kind] !== true)
  ) {
    return "kind";
  }
  return undefined;
}

function checkContextPredicate(value: unknown): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const unknown = firstUnknownKey(value, CONTEXT_PREDICATE_KEYS);
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  if (value.context_id !== undefined && !isNonEmptyString(value.context_id)) {
    return "context_id";
  }
  return checkOptional(value, "fork_id", checkForkIdPredicate);
}

function checkCategoricalMember(
  holder: Record<string, unknown>,
  key: string,
  members: Record<string, true>,
): Problem | undefined {
  const predicate = holder[key];
  if (predicate === undefined) {
    return undefined;
  }
  const problem = checkCategoricalPredicate(predicate, members);
  return problem === undefined ? undefined : childPath(key, problem);
}

function checkOrder(value: unknown): Problem | undefined {
  return typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= 3
    ? undefined
    : null;
}

function cognitionReject(problem: Problem, message: string): SpokeReject {
  return spokeReject(
    SpokeRejectCode.INVALID_INPUT,
    message,
    problem === null ? undefined : { field: problem },
  );
}

function checkCognitionFilter(value: unknown): FilterCheck {
  if (!isPlainObject(value)) {
    return { problem: null, bound: undefined };
  }
  const unknown = firstUnknownKey(value, FILTER_KEYS);
  if (unknown !== undefined) {
    return { problem: renderMember(unknown), bound: undefined };
  }
  let problem = checkOptional(value, "holder", checkCognitionReference);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkOptional(value, "target", checkTargetPredicate);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkOptional(value, "assessment_context", checkContextPredicate);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  let bound: StrictInstant | undefined;
  if (value.effective_at !== undefined) {
    const checked = checkEffectiveAt(value.effective_at);
    if (checked.problem !== undefined) {
      return {
        problem: childPath("effective_at", checked.problem),
        bound: undefined,
      };
    }
    bound = checked.bound;
    if (
      !(
        isPlainObject(value.assessment_context) &&
        isNonEmptyString(value.assessment_context.context_id)
      )
    ) {
      return { problem: "effective_at", bound: undefined };
    }
  }
  if (
    value.category !== undefined &&
    (typeof value.category !== "string" || CATEGORIES[value.category] !== true)
  ) {
    return { problem: "category", bound: undefined };
  }
  if (
    value.state !== undefined &&
    (typeof value.state !== "string" || EPISTATES[value.state] !== true)
  ) {
    return { problem: "state", bound: undefined };
  }
  problem = checkOptional(value, "q", checkQRange);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkOptional(value, "order", checkOrder);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkCategoricalMember(value, "truth", TRUTHS);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkCategoricalMember(value, "access", ACCESSES);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkCategoricalMember(value, "representation", REPRESENTATIONS);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkCategoricalMember(value, "content_type", CONTENT_TYPES);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkCategoricalMember(value, "source", ACQUISITION_PATHS);
  if (problem !== undefined) {
    return { problem, bound: undefined };
  }
  problem = checkCategoricalMember(value, "belief_context", BELIEF_CONTEXTS);
  return {
    problem,
    bound: problem === undefined ? bound : undefined,
  };
}

export type PreparedCognitionCheck = {
  validation: SpokeResult<void>;
  bound: StrictInstant | undefined;
};

/**
 * Internal prepared gate: shape validation plus the cutoff instant parsed in
 * the same pass. Public validators keep their `SpokeResult<void>` signature.
 */
export function prepareCognitionFilter(value: unknown): PreparedCognitionCheck {
  const checked = checkCognitionFilter(value);
  return {
    validation:
      checked.problem === undefined
        ? spokeOk()
        : cognitionReject(
            checked.problem,
            "cognition filter failed wire-shape validation",
          ),
    bound: checked.bound,
  };
}

/**
 * Wire-shape gate for the closed CognitionFilter grammar (see
 * {@link checkCognitionFilter}). A rejection carries `details.field` with the
 * failing member's path relative to the filter; a root failure omits it.
 */
export function validateCognitionFilter(value: unknown): SpokeResult<void> {
  return prepareCognitionFilter(value).validation;
}

function checkSelectionPolicyIdentity(value: unknown): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const unknown = firstUnknownKey(value, POLICY_KEYS);
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  if (!isNonEmptyString(value.policy_id)) {
    return "policy_id";
  }
  return isNonEmptyString(value.policy_version)
    ? undefined
    : "policy_version";
}

function isSelectionPolicyIdentity(value: unknown): boolean {
  return checkSelectionPolicyIdentity(value) === undefined;
}

const SELECTION_KEYS: Record<string, true> = {
  view: true,
  filter: true,
  selection_policy: true,
};

function checkCognitionSelection(value: unknown): FilterCheck {
  if (!isPlainObject(value)) {
    return { problem: null, bound: undefined };
  }
  const unknown = firstUnknownKey(value, SELECTION_KEYS);
  if (unknown !== undefined) {
    return { problem: renderMember(unknown), bound: undefined };
  }
  const filter = checkCognitionFilter(value.filter);
  if (filter.problem !== undefined) {
    return { problem: childPath("filter", filter.problem), bound: undefined };
  }
  if (value.view === "current") {
    if (value.selection_policy === undefined) {
      return { problem: "selection_policy", bound: undefined };
    }
    const policy = checkSelectionPolicyIdentity(value.selection_policy);
    return policy === undefined
      ? { problem: undefined, bound: filter.bound }
      : { problem: childPath("selection_policy", policy), bound: undefined };
  }
  if (value.view === "recorded_at") {
    return Object.hasOwn(value, "selection_policy")
      ? { problem: "selection_policy", bound: undefined }
      : { problem: undefined, bound: filter.bound };
  }
  return { problem: "view", bound: undefined };
}

/** Internal prepared gate for a selection; see {@link PreparedCognitionCheck}. */
export function prepareCognitionSelection(
  value: unknown,
): PreparedCognitionCheck {
  const checked = checkCognitionSelection(value);
  return {
    validation:
      checked.problem === undefined
        ? spokeOk()
        : cognitionReject(
            checked.problem,
            "cognition selection failed wire-shape validation",
          ),
    bound: checked.bound,
  };
}

/**
 * Wire-shape gate for the CognitionSelection union (see
 * {@link checkCognitionSelection}). A rejection carries `details.field` with
 * the failing member's path relative to the selection; a root failure omits
 * it.
 */
export function validateCognitionSelection(value: unknown): SpokeResult<void> {
  return prepareCognitionSelection(value).validation;
}

function isSelectionTrace(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, SELECTION_TRACE_KEYS)) {
    return false;
  }
  return (
    isSelectionPolicyIdentity(value.policy) &&
    Array.isArray(value.input_record_ids) &&
    value.input_record_ids.every((id) => typeof id === "string") &&
    isNonEmptyString(value.selected_record_id) &&
    value.input_record_ids.includes(value.selected_record_id)
  );
}

function isSameGroupMember(
  item: Record<string, unknown>,
  record: CognitionRecord,
): boolean {
  const holder = item.holder as Record<string, unknown>;
  const target = item.target as Record<string, unknown>;
  const carrier = target.carrier as Record<string, unknown>;
  const context = item.assessment_context as Record<string, unknown>;
  return (
    holder.kind === record.holder.kind &&
    holder.namespace === record.holder.namespace &&
    holder.id === record.holder.id &&
    carrier.kind === record.target.carrier.kind &&
    carrier.namespace === record.target.carrier.namespace &&
    carrier.id === record.target.carrier.id &&
    target.kind === record.target.kind &&
    target.target_id === record.target.target_id &&
    context.context_id === record.assessment_context.context_id &&
    context.fork_id === record.assessment_context.fork_id
  );
}

function isCognitionProjectionItem(
  value: unknown,
  placement: CognitionPlacement,
  withSelection: boolean,
): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, PROJECTION_ITEM_KEYS)) {
    return false;
  }
  if (
    !isCognitionReference(value.holder) ||
    !isCognitionTarget(value.target, 0) ||
    !isCognitionContext(value.assessment_context) ||
    typeof value.presence !== "string" ||
    PRESENCES[value.presence] !== true ||
    !Array.isArray(value.assessments) ||
    !value.assessments.every((record) =>
      validatePlacedRecord(record, placement),
    )
  ) {
    return false;
  }
  if ((value.presence === "no_record") !== (value.assessments.length === 0)) {
    return false;
  }
  const assessments = value.assessments as CognitionRecord[];
  const recordIds = assessments.map((record) => record.record_id);
  if (!assessments.every((record) => isSameGroupMember(value, record))) {
    return false;
  }
  if (withSelection) {
    if (value.selection === undefined || !isSelectionTrace(value.selection)) {
      return false;
    }
    const trace = value.selection as {
      input_record_ids: string[];
      selected_record_id: string;
    };
    return (
      recordIds.every((id) => trace.input_record_ids.includes(id)) &&
      trace.input_record_ids.every((id) => recordIds.includes(id)) &&
      recordIds.includes(trace.selected_record_id)
    );
  }
  return value.selection === undefined;
}

/**
 * Wire-shape gate for an attribution-preserving CognitionProjection. Every
 * assessment must carry the projection's own view (current projections carry
 * current-view records; recorded-at-time projections carry recorded-at-time
 * records) and match its item's holder, target identity and assessment
 * context. A current `assessed` item must carry a selection trace whose
 * candidates are exactly that item's assessment records and whose
 * `selected_record_id` names one of them.
 */
export function validateCognitionProjection(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, PROJECTION_KEYS)) {
    return false;
  }
  if (
    typeof value.view !== "string" ||
    VIEWS[value.view] !== true ||
    !isExtensionMap(value.extensions) ||
    !Array.isArray(value.items)
  ) {
    return false;
  }
  const placement: CognitionPlacement =
    value.view === "current" ? "authority" : "recorded_at";
  return value.items.every((item) => {
    const withSelection =
      value.view === "current" &&
      isPlainObject(item) &&
      item.presence === "assessed";
    return isCognitionProjectionItem(item, placement, withSelection);
  });
}
