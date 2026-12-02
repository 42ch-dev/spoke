# `spoke-cognition` data contract

> **Status:** Normative data contract
> **Wire SSOT:** `schemas/`, especially `schemas/data/cognition.schema.json`

## Scope

This page documents the landed wire shapes of the `spoke-cognition` family: closed standard assessment records (Belief, epistemic assessment, actual Perception), narrated WorldFacts, observation access, derivative MindState and deltas, the selection-filter and attribution-preserving projection grammar, and the Memory recorded-at-time carrier with its lifecycle, byte-accounting, cursor and reflection-basis rules. JSON Schema under `schemas/` remains the executable wire authority; this page states the shapes and their deterministic validation rules. Served-surface conformance and public library boundaries are defined by the consumer contract; no retrieval, inference, merge, replay or scoring engine is specified here.

## Current state

Authority and rationale: [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md), [`2026-12-02-cognition-supersession-and-scope.md`](../../adr/implemented/architecture/2026-12-02-cognition-supersession-and-scope.md) and [`2026-12-02-cognition-temporal-cutoff.md`](../../adr/implemented/architecture/2026-12-02-cognition-temporal-cutoff.md). Served-surface behavior: [`spoke-cognition-consumer-contract.md`](spoke-cognition-consumer-contract.md).

### 1. Common wire notation

The TypeScript-like notation below documents the landed JSON shapes; JSON Schema remains the wire authority. `?` means the key may be absent. Absent is not serialized as `null`. Objects in the closed cognition family use `additionalProperties: false`, except `ObservationAccess`, `MentalFieldMap` and existing extension/opaque-content surfaces. Arrays preserve input order unless an existing consumer owns a deterministic order.

```ts
type Timestamp = string;            // RFC 3339 date-time with offset
type OpaqueJson = unknown;
type ExtensionMap = Record<string, Record<string, unknown>>;

type CognitionReferenceKind =
  | "knowledge_entry" | "timeline_event" | "memory_record"
  | "memory_subject" | "principal" | "world" | "external";

type AssessorRole = "holder_self_report" | "external_judgment" | "product_assessment";
type AcquisitionPath =
  | "Narration" | "Perception" | "Memory" | "Testimony"
  | "Inference" | "Imagination" | "Unknown";
type CalibrationStatus = "calibrated" | "uncalibrated" | "unknown";
type CognitiveView = "current" | "recorded_at";
```

Cognition timestamps may denote fictional time and are primarily ordered within an identified context. Validation is deterministic and offline: calendar/offset syntax is checked, and second `60` is admitted only when offset adjustment places it at a structurally possible UTC month-end. No historical IERS lookup or cross-context total order is implied.

#### 1.1 References and targets

```ts
interface CognitionReference {
  kind: CognitionReferenceKind;
  id: string;                 // non-empty, opaque within kind/namespace
  namespace: string;          // ^[a-z][a-z0-9_-]*$
}

interface CognitionContext {
  context_id: string;         // non-empty; product-selected
  fork_id?: string;           // opaque L5 fork identity
}

type CognitionTargetKind = "proposition" | "question" | "perceived_content" | "episode";

interface CognitionTarget {
  carrier: CognitionReference;
  target_id: string;          // non-empty and stable within carrier
  kind: CognitionTargetKind;
  text?: string;              // content, never identity
  about?: CognitionTarget;    // higher-order target, bounded by Belief order <= 3
}
```

Reference identity is the complete `(kind, namespace, id)` tuple. Target identity is `(carrier, kind, target_id, assessment_context.context_id, assessment_context.fork_id)`. Pure validation never resolves a registry or performs I/O. `Memory.subject_id` is not implicitly a holder; use `memory_subject` explicitly when intended. `world` is invalid as the holder of Belief, epistemic or Perception records. Evidence references identify support but neither authenticate it nor grant access.

### 2. Attribution, probability and metrics

#### 2.1 Basis and criterion

```ts
type AssessmentBasis =
  | { kind: "evidence"; evidence: CognitionReference[]; acquisition?: AcquisitionPath }
  | { kind: "prior"; description: string; acquisition?: AcquisitionPath };

interface CognitionCriterion {
  criterion_id: string;
  expression?: string;        // readable rule, not executable protocol logic
}

interface ProbabilityUncertainty {
  kind: "subjective_credible" | "statistical_confidence" | "other";
  lower: number;              // 0 <= lower <= upper <= 1
  upper: number;
  level?: number;             // 0 < level < 1 when declared by kind
  description?: string;       // required for kind = other
}
```

Every completed assessment has non-empty `evidence` or a non-empty explicit subjective/prior/model `prior.description`. Raw/unassessed material has no `AssessmentBasis` and is not a completed record. Uncertainty is optional; absence never fabricates a zero-width interval. Calibration declares estimator/method status and supplies no default probability.

#### 2.2 Mandatory `q`

```ts
type CognitiveAssertion =
  | "belief_attribution" | "actual_capture" | "knowledge_criterion"
  | "ignorance_criterion" | "assessor_indeterminacy";

interface DeclaredProbability {
  value: number;              // finite, 0..1
  assertion: CognitiveAssertion;
  method: string;             // non-empty
  calibration: CalibrationStatus;
  uncertainty?: ProbabilityUncertainty;
}
```

`q` is mandatory for every Belief, epistemic and Perception record. Its assertion, enclosing holder/target/assessor/basis/context/criterion/times and view form the estimand identity. `q` never means world truth. Values 0 and 1 are deliberate estimates, not categorical defaults.

#### 2.3 Optional metrics

```ts
type MetricEstimand =
  | "holder_credence" | "capture" | "correspondence"
  | "knowledge_criterion" | "recording_fidelity";

interface CognitionMetric {
  value: number;              // finite, 0..1
  estimand: MetricEstimand;
  assessor: CognitionReference;
  assessor_role: AssessorRole;
  basis: AssessmentBasis;
  context: CognitionContext;
  effective_at: Timestamp;
  assessed_at: Timestamp;
  method: string;
  criterion?: CognitionCriterion; // required for knowledge_criterion/correspondence
  calibration: CalibrationStatus;
  uncertainty?: ProbabilityUncertainty;
}

interface CognitionMetrics {
  b?: CognitionMetric;         // holder_credence
  p?: CognitionMetric;         // capture
  f?: CognitionMetric;         // correspondence
  k?: CognitionMetric;         // knowledge_criterion
  r?: CognitionMetric;         // recording_fidelity
}
```

A key exists only when its distinct estimate exists. Belief permits `b`/`r`; Perception permits `p`/`f`/`r`; epistemic permits `k`/`r`. Duplicate same-estimand and category-incompatible metrics reject. `q` may reuse `p`, `k` or `1-k` only for the exact same estimand; the duplicate metric is then absent. No arithmetic, complement, independence, cutoff or calibration is inferred across metrics.

### 3. Completed standard records

All three variants carry these members:

```ts
interface AssessmentMembers {
  record_id: string;          // non-empty, unique within carrier
  holder: CognitionReference;
  target: CognitionTarget;
  assessor: CognitionReference;
  assessor_role: AssessorRole;
  basis: AssessmentBasis;
  assessment_context: CognitionContext;
  effective_at: Timestamp;
  assessed_at: Timestamp;
  view: CognitiveView;
  criterion?: CognitionCriterion;
  q: DeclaredProbability;
  metrics?: CognitionMetrics;
  extensions: ExtensionMap;
}
```

`view = "current"` is valid only in holder-side current input/authority. `view = "recorded_at"` is required in Memory and valid for explicitly supplied historical input. The carrier guards reject a repeated `record_id` within `modules.cognition.records` and within one `Content.cognition` array; ids are never compared across carriers.

#### 3.1 Belief

```ts
type BeliefOrder = 0 | 1 | 2 | 3;
type Truth = "True" | "False" | "Unknown";
type BeliefAccess = "Private" | "Shared" | "Public";
type Representation = "Explicit" | "Implicit";
type BeliefContentType =
  | "Location" | "Contents/Physical State" | "Identity/Relation" | "Epistemic"
  | "Desire/Intention" | "Emotion" | "Trait/Value" | "Action/Event";
type BeliefSource = AcquisitionPath;
type BeliefContext = "Deceptive" | "Temporal" | "Counterfactual" | "Neutral";

interface BeliefRecord extends AssessmentMembers {
  kind: "belief";
  target: CognitionTarget;    // proposition or higher-order proposition
  order: BeliefOrder;
  truth?: Truth;
  access?: BeliefAccess;      // distribution label, not authorization
  representation?: Representation;
  content_type?: BeliefContentType;
  source?: BeliefSource;      // acquisition label, not actual-capture proof
  context?: BeliefContext;
  q: DeclaredProbability;     // assertion = belief_attribution
}
```

For order 1, `target.about` is absent. Orders 2 and 3 require a consistent `about` chain; the chain never exceeds 3. Actor Belief normally uses orders 1–3; order 0 is retained for the shared vocabulary and narrated facts use `WorldFactRecord`.

#### 3.2 Epistemic assessment

```ts
type EpistemicState = "known" | "ignorant" | "undetermined";

interface EpistemicAssessment extends AssessmentMembers {
  kind: "epistemic";
  target: CognitionTarget;    // proposition or question
  state: EpistemicState;
  criterion: CognitionCriterion;
  classification_policy: { policy_id: string; policy_version: string };
  q: DeclaredProbability;
}
```

`known` uses `knowledge_criterion`, `ignorant` uses `ignorance_criterion`, and `undetermined` uses `assessor_indeterminacy`. No-record is a projection state, not a fourth enum. Undetermined supplies no knowledge bound and does not validate another metric.

#### 3.3 Perception

```ts
interface PerceptionRecord extends AssessmentMembers {
  kind: "perception";
  target: CognitionTarget;    // perceived_content or episode
  episode: CognitionReference; // timeline_event, memory_record or external
  content: OpaqueJson;        // required actual experienced/captured content
  access?: ObservationAccess; // actual-capture constraints, not event observability
  q: DeclaredProbability;     // assertion = actual_capture
}
```

Target carrier/episode identity agrees with `episode`. Partial, misleading, illusory and disbelieved content remain valid; correspondence is separately assessed by optional `metrics.f`.

#### 3.4 Lineage and validity

`modules.cognition.records` and a projection item's `assessments` carry `LineageCognitionRecord`; the Memory `Content.cognition` and retained-record element type stays the closed `CognitionRecord` union and carries none of the members below.

```ts
interface LineageMembers {
  supersedes_record_id?: string; // non-empty; names a record_id in the same carrier
  valid_from?: Timestamp;        // situation-interval start
  valid_until?: Timestamp;       // situation-interval end
}

type LineageCognitionRecord =
  | (BeliefRecord & LineageMembers)
  | (EpistemicAssessment & LineageMembers)
  | (PerceptionRecord & LineageMembers);
```

`supersedes_record_id` names one predecessor, never a list. `valid_from` and `valid_until` are independently optional — a record may declare one bound, both, or neither — and they narrow when inside the existing `assessment_context` a record applies; they add no second context axis, and `effective_at` keeps its own ordering role. A supplied bound is compared by its instant and carried by its spelling: typed carriers (`LineageCognitionRecord` in the projection and in the AssemblePacket copy) serialize `valid_from` and `valid_until` exactly as supplied, so a four-digit bound that crosses UTC year 10000 — for example `9999-12-31T23:30:00-01:00` — stays inside the strict grammar instead of rendering a five-digit year. No member named `supersedes_item_key`, `supersedes_fact_id`, `supersedes` or `epistemic_status` exists, and `WorldFactRecord` refuses all three members.

Record-level validation checks the members' shape only: one non-empty predecessor id, each supplied bound against the strict timestamp grammar, and — only when both bounds are supplied — `valid_from <= valid_until` (equal bounds accept, an inverted interval rejects). Relations need the whole carrier, so `validateCognitionModule` / `validate_cognition_module` decides module shape and record placement first, then reports the first lineage failure in supplied `records` order:

| Reason | Rejection condition |
|---|---|
| `lineage_member` | `supersedes_record_id` is not one non-empty string, or a supplied bound fails the strict timestamp grammar |
| `lineage_interval_order` | `valid_from > valid_until` when both bounds are supplied |
| `lineage_predecessor_missing` | `supersedes_record_id` names no record of the same carrier under the same `holder`; a predecessor on another holder entry is reported here |
| `lineage_target_mismatch` | The predecessor differs in `target.carrier`, `target.kind`, `target.target_id`, `assessment_context.context_id` or `assessment_context.fork_id` |
| `lineage_cycle` | Following `supersedes_record_id` from a record reaches itself or a record already on the path |

`field` is `records[<index>].<member>`. TypeScript's `validateCognitionModule` returns a boolean, and its `cognitionModuleProblem` returns that first `{reason, field}` or `undefined`; Rust's `validate_cognition_module` rejects with the same `{reason, field}` in `details`. Only module validation traverses a lineage chain, and only to reject a cycle: selection and projection apply their predicates and grouping without walking it. A malformed lineage member or an inverted interval is named even though the record would otherwise pass shape; a carrier that fails non-lineage shape reports no lineage relation at all. `record_id` is carrier-local, so lineage is validated inside one carrier and never across entries. Two successors may supersede the same predecessor.

Recording a successor reference has no implicit side effect on any existing record: no rewrite, exclusion or ranking follows from it, and no filter excludes a superseded record or prefers a successor. Preserving a predecessor's stored data when a writer submits an explicit entry update is the writer's obligation, not something lineage validation or a helper performs. No helper evaluates whether an interval is in force at a moment, and current-view selection stays the injected product policy, which may read the members. The Memory placement rejects them, because a recorded capture is immutable and a reassessment appends a separately identified record. A `recorded_at` projection over explicitly supplied historical records may therefore carry the members; a projection derived from Memory content cannot, because that carrier never carries them.

### 4. Authority, WorldFact, observation and temporal derivatives

#### 4.1 KnowledgeEntry modules

```ts
interface CognitionModule {
  records: LineageCognitionRecord[];
  world_facts: WorldFactRecord[];
  extensions: ExtensionMap;
}

type CognitionRecord = BeliefRecord | EpistemicAssessment | PerceptionRecord;

interface WorldFactRecord {
  fact_id: string;
  holder: CognitionReference; // kind = world
  target: CognitionTarget;    // proposition
  order: 0;
  truth?: Truth;
  access?: BeliefAccess;
  representation?: Representation;
  content_type?: BeliefContentType;
  source?: BeliefSource;
  context?: BeliefContext;
  assessment_context: CognitionContext;
  effective_at: Timestamp;
  recorded_at: Timestamp;
  extensions: ExtensionMap;
}
```

`KnowledgeEntry.modules.cognition` carries this closed module. Current actor records live on the holder's entry. World facts live on the designated world-state entry and have no `q`, `metrics`, assessor or assessment basis. `modules.mental` retains open optional `identity`, `beliefs`, `attention`, `goals`, `intentions`, `emotions`, `dispositions`, `norms` and `constraints`; only `beliefs` is restricted to derivative summary/count/reference data.

#### 4.2 Observation access

```ts
interface ObservationModule {
  observers: CognitionReference[];
  access?: ObservationAccess;
}

interface ObservationAccess {
  position?: string | Record<string, unknown>;
  line_of_sight?: boolean | Record<string, unknown>;
  hearing_range?: boolean | Record<string, unknown>;
  modality?: string[];
  [extension_key: string]: unknown;
}
```

`TimelineEvent.modules.observation` records could-perceive metadata. Missing module means no metadata, `observers: []` means an explicit empty could-perceive set, and a Perception record means actual capture. None normalizes into another. Unknown access keys round-trip verbatim.

#### 4.3 MindState and MindDelta

`MindState` retains its ids, holder, timing, open `snapshot`, `deltas`, `source_anchor` and extensions, plus optional `cognition?: CognitionProjection`. `canonical_name` and `occurred_at` remain optional. `snapshot` uses the nine-field vocabulary; `snapshot.beliefs` is derivative only.

`MindDelta.path` is an RFC 6901 JSON Pointer rooted at one of:

- `/modules/mental/<field>...`;
- `/modules/cognition/records/...`;
- `/modules/cognition/world_facts/...`.

Validation covers the pointer/root and previous/next shapes only. MindState never applies deltas, replays history or becomes authority.

### 5. Selection and projection

#### 5.1 Filter grammar

```ts
type CategoricalPredicate<T> = { eq: T } | { absent: true };

interface TargetPredicate {
  carrier?: CognitionReference;
  target_id?: string;
  kind?: CognitionTargetKind;
}

interface ContextPredicate {
  context_id?: string;
  fork_id?: CategoricalPredicate<string>;
}

interface QRange {
  min?: number;               // inclusive, finite 0..1
  max?: number;               // inclusive, finite 0..1; min <= max
}                             // at least one bound required

interface SelectionPolicyIdentity {
  policy_id: string;
  policy_version: string;
}

interface CognitionFilter {
  holder?: CognitionReference;
  target?: TargetPredicate;
  assessment_context?: ContextPredicate;
  category?: "epistemic" | "perception" | "belief";
  state?: EpistemicState;
  q?: QRange;
  order?: BeliefOrder;
  truth?: CategoricalPredicate<Truth>;
  access?: CategoricalPredicate<BeliefAccess>;
  representation?: CategoricalPredicate<Representation>;
  content_type?: CategoricalPredicate<BeliefContentType>;
  source?: CategoricalPredicate<BeliefSource>;
  belief_context?: CategoricalPredicate<BeliefContext>;
  effective_at?: { max: Timestamp };  // inclusive bound; requires an exact context_id
}

type CognitionSelection =
  | { view: "current"; filter: CognitionFilter; selection_policy: SelectionPolicyIdentity }
  | { view: "recorded_at"; filter: CognitionFilter };
```

All predicates AND on one record with the same holder/target/context. Reference comparisons use the complete tuple. `q` bounds are inclusive over declared `q.value`, including uncalibrated values. The core grammar has no OR, text similarity, ranking, implicit default cutoff, optional-metric filter or implicit source/calibration/criterion constraint.

`effective_at.max` is an inclusive upper bound conjoined with every other predicate on the same record. It requires an explicit `assessment_context.context_id`; the omitted-`fork_id` wildcard is unchanged and no fork is required, so a valid cutoff filter carries `{ assessment_context: { context_id, fork_id?: { eq } }, effective_at: { max } }`. The member has no default and no lower-bound sibling. A filter that carries the bound without an exact `context_id` is a typed filter-grammar failure reported at `effective_at`; a bound that fails the strict timestamp grammar is the raw wire grammar's failure reported at `effective_at.max`. Neither is silently ignored or narrowed away, and a served selection answers `invalid_input` with `details.reason = "unsupported_cognition_requirement"` and that field. The bound is compared as a typed instant, not as a string: offset and `Z` spellings, leap second and the following minute, and padded or truncated fractions compare by instant order. Rust revalidates a typed filter by serializing the original wire spelling and re-running the same raw four-digit grammar, so the re-check never sees a normalized UTC form and a four-digit raw year whose UTC instant is larger is still accepted. On `current` the bound applies before the injected policy, so a policy sees only records at or before it; on `recorded_at` it applies to each `Content.cognition` entry like every other predicate.

`assessment_context.context_id` is exact. Omitted `fork_id` is a wildcard over forked and no-fork contexts; `{eq: fork}` selects one fork and `{absent: true}` selects exactly the no-fork identity. The `eq` and `absent` arms are mutually exclusive. For optional categorical fields, `{eq}` excludes a missing field and `{absent:true}` matches only explicit absence. Required fields cannot use `absent`.

#### 5.2 Unsupported versus missing

Unknown predicates, known-but-unimplemented views/dimensions/metric filters and unavailable source views reject the whole request with `invalid_input`, `details.reason = "unsupported_cognition_requirement"` and the requirement's carrier-relative path in `details.field`. No filter is stripped and no partial/unfiltered success is returned. Invalid completed records instead use `details.reason = "invalid_cognition_record"`.

Absent optional fields, absent observation metadata and no matching records are ordinary missing data, not unsupported features. `no_record` follows only §5.3.

#### 5.3 Attribution-preserving projection

```ts
interface CognitionProjectionItem {
  holder: CognitionReference;
  target: CognitionTarget;
  assessment_context: CognitionContext;
  presence: "assessed" | "no_record";
  assessments: LineageCognitionRecord[];
  selection?: {
    policy: SelectionPolicyIdentity;
    input_record_ids: string[];
    selected_record_id: string;
  };
}

interface CognitionProjection {
  view: CognitiveView;
  items: CognitionProjectionItem[];
  extensions: ExtensionMap;
}
```

Every item carries its own source `assessment_context`; there is no projection-global effective or assessment context. Multi-context matches remain separate, and an empty projection infers no context. Records group by `(holder, target.carrier, target.kind, target.target_id, assessment_context.context_id, assessment_context.fork_id)`. Groups retain first-match order and assessments retain input order.

For current assessed items, `selection` is required and identifies the explicitly injected product policy; `selected_record_id` must be one of `input_record_ids`. All attributed disagreements remain in `assessments`. Recorded-at-time projection has no current selection. The protocol supplies no policy algorithm. One item stays self-consistent: every assessment carries the item's holder, target identity and assessment context, `input_record_ids` name exactly that item's assessments, and `selected_record_id` names one of them. `record_id` stays carrier-local, so two separate carriers may each contribute the same `record_id` to one item; ids are never compared across items or carriers.

A filter exactly addresses a source key only when it supplies the complete holder and target identities, `assessment_context.context_id`, and an explicit fork predicate. Before optional `category`, `state`, `q`, `order`, `effective_at` or Belief-dimension predicates, the authorized source is checked for the selected `view` and complete key. If absent, exactly one `no_record` item carries the addressed holder/target/context, `assessments: []` and no `selection`. If any source record exists, `no_record` is never emitted even when optional predicates exclude every record — a record excluded only by the cutoff bound still suppresses it; the result is then an empty projection for that key. Wildcard or partially addressed empty results are always `items: []`. Emitted `no_record` items follow assessed items.

### 6. Memory content and lifecycle

#### 6.1 Recorded-at-time carrier and Content states

`Content` has optional `cognition?: CognitionRecord[]`, with every entry `view = "recorded_at"` and no lineage member. Three wire states are distinct: absent, explicitly present `[]`, and non-empty. In the in-process TypeScript API a key present with value `undefined` is the absent state, as for every other optional member. Explicit `null` is invalid. Present `[]` is preserved and included in byte accounting, but is not cognition substance for classification and cannot keep a contentless candidate alive. Placement alone never converts raw material into completed cognition.

Updates preserve original holder, assessor, criterion/policy, basis/evidence, context, `effective_at` and `assessed_at`. Reassessment appends a separately identified and attributed recorded-at-time assessment; it neither rewrites retained attribution nor mutates/synchronizes holder-side current authority.

#### 6.2 Lifecycle

| Surface | Cognition behavior |
|---|---|
| `memory.capture` | Validate before admission; existing grant/scope/idempotency apply; no retained record or KnowledgeEntry is created |
| Pending candidate | `proposed.content` uses Content; non-empty cognition counts as content; pending review confers no authority |
| Candidate review | Validate every `content_override` and fragment before state change; existing grants and immutable capture scope remain; a valid override wins |
| Consumed candidate | Scrubbed shell has no `proposed.content`; existing digest still commits to consumed content |
| Record create/update | Validate every entry; existing records_write, placement, CAS, idempotency and revision rules apply |
| Promote/retention | Placement changes only; no KnowledgeEntry output or mutation |
| Delete/scrub/tombstone | Tombstone content is exactly `{text: ""}` with no structured or cognition content; later exports contain none |
| Export/chunks | Cognition participates in canonical JCS bundle/chunk bytes and SHA-256 digests |
| Import/stage | Validate translated Content and all cognition references before activation |
| List/get | Return authorized selected recorded-at-time content under existing exclusions |

Cognition grants no additional permission, placement, CAS, idempotency or disclosure privilege. Assessment roles are not Memory roles.

#### 6.3 Transfer reference translation

Existing `TranslationMaps.subject_id_map`, `record_id_map` and `candidate_id_map` retain their purposes. Transfer also accepts explicit `(from, to)` CognitionReference pairs containing complete `(kind, namespace, id)` identities. Translation recursively covers records, targets/`about`, assessors, basis evidence, metric attribution/basis, episode references and projection traces where present.

Exact pairs translate every identity component, including namespace. `memory_subject` and `memory_record` id maps apply only within an unchanged namespace; missing or ambiguous assignments fail. Other changed references require exact pairs. Unpaired `external` references may remain unchanged with their complete identity preserved. Record, target, criterion and policy ids remain stable within the translated carrier. Bare-id matching and silent preservation of an unresolved source id as a target id are forbidden.

#### 6.4 Byte accounting

Admission `max_content_bytes` uses complete canonical Content bytes, including cognition, with top-level explicit null members omitted by the canonical measurement form. Recall `budget.max_bytes` uses emitted engine-wire Content bytes, also including cognition. Neither path substitutes text-only length or drops cognition. Over-budget admission uses the existing `INVALID_INPUT` and `details.limit = "max_content_bytes"` branch.

### 7. Authorized source sets, cursors and reflection

`MemoryRecordsListRequest`, `MemoryRecallRequest`, `MemoryReflectionsStateRequest`, `MemoryReflectionsGenerateRequest` and `MemoryReflectionsListRequest` have optional `cognition_filter?: CognitionFilter`. `Reflection` optionally pins that filter in its basis. Existing selection and provenance filters compose by AND.

For fixed principal, space, subject, selection, provenance filter, cognition filter, snapshot and engine policy:

1. Exclude unauthorized, placement/provenance-ineligible, candidate and tombstoned records under existing rules.
2. Apply the cognition filter to each record's entries. One entry must satisfy the entire conjunction; entries never jointly satisfy different conjuncts.
3. The resulting single authorized filtered source set feeds counts, list pages, recall and reflection. Only then apply provider ranking/tie-break, cursor offset, item limits and byte budgets.
4. `total_authorized` counts this eligible set; returned pages/recall may be bounded subsets.
5. Cursor identity binds the cognition filter — including `effective_at.max` — with existing principal/space/subject/selection/filter/snapshot/policy identity. The bound joins the identity exactly as supplied: identity preserves the typed spelling instead of normalizing it, so two offset-equivalent spellings of one instant are two identities. A changed predicate, bound or bound spelling invalidates reuse with `CURSOR_INVALID`; unchanged pinned pages are stable and non-overlapping.
6. `ReflectionBasis` includes `cognition_filter`, `engine_policy_version`, provenance `filter`, `profile_revisions`, `selection` and sorted source `{record_id, revision}` entries. The pinned filter is a typed carrier value whose cutoff keeps the supplied spelling, and an absent member is never synthesized: a filter without `effective_at` serializes byte-identically to a filter that never carried the member, while a present bound changes `state_digest` without normalizing its spelling. A reflection pinned under one spelling is not listed under an offset-equivalent spelling. `source_set_digest` remains id+revision; `state_digest` changes when filter or source set changes. Content revision already changes the basis; no content-byte hash is added.
7. If the first ranked eligible record exceeds `max_bytes`, return that whole record, set `overflow_record_id` and mark truncation under existing rules; never drop it or substitute a lower-ranked record.

### 8. Pure validation and helper boundary

Pure validators enforce required/variant fields, closed/open keys, enum/range/timestamp rules, namespaces, target/order consistency, basis, assertion/metric compatibility, view/placement, lineage shape, filter grammar, projection trace and Memory recorded-at-time shape. TypeScript's `validateCognitionModule` returns a boolean over shape, placement and the module lineage relation pass, and `cognitionModuleProblem(value)` returns that pass's first `{reason, field}` or `undefined`; Rust's `validate_cognition_module` decides the same and rejects with `{reason, field}` in `details`. Selection helpers evaluate supplied records only. They never resolve references, judge evidence sufficiency, calculate probabilities, merge disagreements, replay deltas, evaluate validity intervals, walk lineage chains, negotiate capabilities, rank/retrieve, access storage or perform network calls.

The family includes only the validators, predicates, projection and carrier-integration helpers required by these consumers. It adds no delta application, cognition ordering, merge, scoring, retrieval or Finding-checker helper family.

## Invariants

- Objects in the closed cognition family use `additionalProperties: false`, except `ObservationAccess`, `MentalFieldMap` and existing extension/opaque-content surfaces; absent optional keys are never serialized as `null`.
- `q` is mandatory for every Belief, epistemic and Perception record; its assertion together with the enclosing holder, target, assessor, basis, context, criterion, times and view forms the estimand identity, and `q` never means world truth.
- A metric key exists only when its distinct estimate exists: Belief permits `b`/`r`, Perception `p`/`f`/`r`, epistemic permits `k`/`r`; duplicate same-estimand and category-incompatible metrics reject, and no arithmetic, complement, independence, cutoff or calibration is inferred across metrics.
- `view = "current"` is valid only in holder-side current input/authority, `view = "recorded_at"` is required in Memory and valid for explicitly supplied historical input; a repeated `record_id` rejects within `modules.cognition.records` and within one `Content.cognition` array, and ids are never compared across carriers.
- `modules.cognition.records` and projection `assessments` carry `LineageCognitionRecord` with the optional `supersedes_record_id`, `valid_from` and `valid_until` members; the root `CognitionRecord`, `WorldFactRecord` and `Content.cognition` carry none of them, a predecessor must exist in the same carrier under the same holder with the same target identity and assessment context, and only module validation traverses a chain, and only to reject a cycle, while no filter or projection walks it or evaluates an interval.
- `effective_at.max` is an inclusive upper bound that requires an exact `assessment_context.context_id`: without it the whole request rejects as an unsupported cognition requirement at `effective_at`, a malformed bound rejects at `effective_at.max`, and cursor and reflection identity preserve the supplied spelling instead of normalizing it.
- WorldFact records live on the designated world-state entry with `holder.kind = "world"` and `order = 0`; they carry no `q`, `metrics`, assessor or assessment basis.
- Unknown predicates, known-but-unimplemented views/dimensions/metric filters and unavailable source views reject the whole request with `invalid_input` and `details.reason = "unsupported_cognition_requirement"`; absent optional fields, absent observation metadata and no matching records are ordinary missing data instead.
- A `no_record` item is emitted only for an exactly addressed holder/target/context key whose authorized selected view holds no source record before optional predicates; every projection item carries its own source context and wildcard or partially addressed empty results are always `items: []`.
- Validation is deterministic, offline and pure: validators never resolve references or registries, judge evidence sufficiency, calculate probabilities, merge disagreements, replay deltas, rank or retrieve, access storage or perform network calls.

## Where it lives

- Closed-record SSOT: `schemas/data/cognition.schema.json`.
- Carriers: `schemas/data/{knowledge-entry,mind-state,assemble-packet,memory-candidate,retained-record,reflection,memory-export-bundle}.schema.json`, the shared `Scope` in `schemas/common/common.schema.json`, and the five Memory query-request schemas under `schemas/ops/`.
- Generated declarations: `packages/spoke-schemas/src/generated/data/cognition.ts`, `crates/spoke-schemas/src/generated/data/cognition.rs`; `CognitionProjection` and `CognitionProjectionItem` belong to the generated MindState, AssemblePacket and assemble-response carrier modules, not to `cognition.ts`/`cognition.rs`.
- Validators and selection predicates: `packages/spoke-operations/src/cognition/{validate,select}.ts`, `crates/spoke-operations/src/cognition.rs`.
- Instant identity and ordering: `packages/spoke-operations/src/timestamp.ts` (`parseStrictInstant`, `compareStrictInstants`), `crates/spoke-schemas/src/timestamp.rs` (`parse_strict`, `compare_strict`, `CognitionTimestamp`).
- Decision records: `.agents/adr/implemented/architecture/2026-11-07-spoke-cognition-family.md` (family and authority), `2026-12-02-cognition-supersession-and-scope.md` (lineage and validity), `2026-12-02-cognition-temporal-cutoff.md` (`effective_at` cutoff).

## Change obligations

- Change a cognition field, enum, closed/open key boundary or timestamp rule → `schemas/data/cognition.schema.json` and §1–§3 of this page in the same PR, then regenerate both packages (`pnpm run verify-codegen`).
- Carry cognition on a new carrier, or change an existing carrier member → name the carrier in §4 here and update the generated declarations; generated output is never hand-edited.
- Change the lineage members or their relation rules → §3.4 here, the `WithLineage` schema definitions, `cognitionModuleProblem` / the Rust module lineage pass, and the shared vectors in `fixtures/cognition/validator-vectors.json` in the same PR. Their spelling-preserving carriers are produced by the codegen lineage-bound rewrite, so a member rename or retype also updates `tooling/codegen/rust-gen`.
- Change the filter grammar, projection grouping or `no_record` rule → §5 here plus `cognition/select.ts` and `cognition.rs`, and the affected served-surface row in the consumer contract.
- Change the cutoff grammar, its context requirement or instant comparison → §5.1 and §7 here plus `timestamp.ts` / `timestamp.rs`, the shared `fixtures/timestamp-parity-cases.json` vectors and the shared selection vectors in `fixtures/cognition/`. A change to the typed carrier spelling preservation also touches the codegen cutoff rewrite and the Memory cursor and reflection basis.
- Change Memory content states, reference translation or byte accounting → §6 here plus §6 and §9 of the memory page and the transfer helpers under `spoke-operations/src/memory/`.
- Change cursor identity, the authorized source set or the reflection basis → §7 here plus anchors `MEM-R026` and `MEM-R013` in the memory page.
- Change a validator's accepted shape → §8 here and the matching tests in `packages/spoke-operations/src/cognition/validate.test.ts`.
