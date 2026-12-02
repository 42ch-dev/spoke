import type {
  CognitionFilter,
  CognitionReference,
  CognitionSelection,
  MindState,
} from "@42ch/spoke-schemas";

import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeReject,
  type SpokeResult,
} from "../result.js";
import {
  compareStrictInstants,
  parseStrictInstant,
  type StrictInstant,
} from "../timestamp.js";
import { validateCognitionFilter, validateCognitionSelection } from "./validate.js";

type GeneratedCognitionProjection = NonNullable<MindState["cognition"]>;

export type CognitiveView = GeneratedCognitionProjection["view"];

export type CognitionProjection = GeneratedCognitionProjection;

export type CognitionProjectionItem = CognitionProjection["items"][number];

export type LineageCognitionRecord = CognitionProjectionItem["assessments"][number];

export type CognitionProjectionItemSelection = NonNullable<
  CognitionProjectionItem["selection"]
>;

export type CognitionContext = CognitionProjectionItem["assessment_context"];

export type CognitionTarget = CognitionProjectionItem["target"];

export type CurrentViewPolicy = {
  select(input: { assessments: readonly LineageCognitionRecord[] }): string;
};

function sameReference(a: CognitionReference, b: CognitionReference): boolean {
  return a.kind === b.kind && a.namespace === b.namespace && a.id === b.id;
}

function categoricalMatches<V>(
  predicate: { eq: V } | { absent: true } | undefined,
  value: V | undefined,
): boolean {
  if (predicate === undefined) {
    return true;
  }
  if ("eq" in predicate) {
    return value !== undefined && value === predicate.eq;
  }
  return value === undefined;
}

/**
 * Parses the optional cutoff bound of one filter; `undefined` means the filter
 * carries no cutoff (or its `max` is unusable).
 */
function parsedCognitionFilterBound(
  filter: CognitionFilter,
): StrictInstant | undefined {
  return filter.effective_at === undefined
    ? undefined
    : parseStrictInstant(filter.effective_at.max);
}

/**
 * Prepared single-filter predicate: the cutoff bound is parsed once and stays
 * tied to its source filter. Package-internal — not re-exported from the
 * package index; public callers use {@link cognitionRecordMatchesFilter}.
 */
export function cognitionFilterPredicate(
  filter: CognitionFilter,
): (record: LineageCognitionRecord) => boolean {
  const bound = parsedCognitionFilterBound(filter);
  return (record) => recordMatchesFilter(record, filter, bound);
}

/**
 * One-record conjunction over the closed CognitionFilter grammar. Every
 * supplied predicate must hold on the same record; predicates never join
 * across records or targets. Reference predicates compare the complete
 * `(kind, namespace, id)` tuple — never bare ids or equal text.
 */
export function cognitionRecordMatchesFilter(
  record: LineageCognitionRecord,
  filter: CognitionFilter,
): boolean {
  return recordMatchesFilter(record, filter, parsedCognitionFilterBound(filter));
}

function recordMatchesFilter(
  record: LineageCognitionRecord,
  filter: CognitionFilter,
  bound: StrictInstant | undefined,
): boolean {
  if (filter.holder !== undefined && !sameReference(record.holder, filter.holder)) {
    return false;
  }
  if (filter.target !== undefined) {
    const target = filter.target;
    if (
      target.carrier !== undefined &&
      !sameReference(record.target.carrier, target.carrier)
    ) {
      return false;
    }
    if (
      target.target_id !== undefined &&
      record.target.target_id !== target.target_id
    ) {
      return false;
    }
    if (target.kind !== undefined && record.target.kind !== target.kind) {
      return false;
    }
  }
  if (filter.assessment_context !== undefined) {
    const context = filter.assessment_context;
    if (
      context.context_id !== undefined &&
      record.assessment_context.context_id !== context.context_id
    ) {
      return false;
    }
    if (context.fork_id !== undefined) {
      const actual = record.assessment_context.fork_id;
      const matches =
        "eq" in context.fork_id
          ? actual !== undefined && actual === context.fork_id.eq
          : actual === undefined;
      if (!matches) {
        return false;
      }
    }
  }
  if (filter.effective_at !== undefined) {
    const effectiveAt = parseStrictInstant(record.effective_at);
    if (
      bound === undefined ||
      effectiveAt === undefined ||
      compareStrictInstants(effectiveAt, bound) > 0
    ) {
      return false;
    }
  }
  if (filter.category !== undefined && record.kind !== filter.category) {
    return false;
  }
  if (filter.state !== undefined) {
    if (record.kind !== "epistemic" || record.state !== filter.state) {
      return false;
    }
  }
  if (filter.order !== undefined) {
    if (record.kind !== "belief" || record.order !== filter.order) {
      return false;
    }
  }
  if (filter.q !== undefined) {
    const q = record.q.value;
    if (filter.q.min !== undefined && q < filter.q.min) {
      return false;
    }
    if (filter.q.max !== undefined && q > filter.q.max) {
      return false;
    }
  }
  const belief = record.kind === "belief" ? record : undefined;
  const hasBeliefDimension =
    filter.truth !== undefined ||
    filter.access !== undefined ||
    filter.representation !== undefined ||
    filter.content_type !== undefined ||
    filter.source !== undefined ||
    filter.belief_context !== undefined;
  if (hasBeliefDimension && belief === undefined) {
    return false;
  }
  if (!categoricalMatches(filter.truth, belief?.truth)) {
    return false;
  }
  if (!categoricalMatches(filter.access, belief?.access)) {
    return false;
  }
  if (!categoricalMatches(filter.representation, belief?.representation)) {
    return false;
  }
  if (!categoricalMatches(filter.content_type, belief?.content_type)) {
    return false;
  }
  if (!categoricalMatches(filter.source, belief?.source)) {
    return false;
  }
  if (!categoricalMatches(filter.belief_context, belief?.context)) {
    return false;
  }
  return true;
}

function unsupportedRequirement(rejection: SpokeReject): SpokeReject {
  return spokeReject(rejection.code, rejection.message, {
    ...rejection.details,
    reason: "unsupported_cognition_requirement",
  });
}

type CheckedCognitionFilter =
  | { ok: true; matches: (record: LineageCognitionRecord) => boolean }
  | { ok: false; rejection: SpokeReject };

/** Validation plus the parsed cutoff state, produced in one pass. */
function checkCognitionFilter(
  filter: CognitionFilter,
): CheckedCognitionFilter {
  const validation = validateCognitionFilter(filter);
  return validation.ok
    ? { ok: true, matches: cognitionFilterPredicate(filter) }
    : { ok: false, rejection: unsupportedRequirement(validation) };
}

function checkCognitionSelection(
  selection: CognitionSelection,
): CheckedCognitionFilter {
  const validation = validateCognitionSelection(selection);
  return validation.ok
    ? { ok: true, matches: cognitionFilterPredicate(selection.filter) }
    : { ok: false, rejection: unsupportedRequirement(validation) };
}

/**
 * Filters an authorized source record set by the closed filter grammar.
 * Records are returned in input order. A filter that fails the wire-shape
 * gate (unknown predicates, bare numerics, metric filters) rejects the whole
 * request as an unsupported cognition requirement — nothing is stripped.
 */
export function selectCognitionRecords(
  records: readonly LineageCognitionRecord[],
  filter: CognitionFilter,
): SpokeResult<LineageCognitionRecord[]> {
  const checked = checkCognitionFilter(filter);
  if (!checked.ok) {
    return checked.rejection;
  }
  return spokeOk(records.filter(checked.matches));
}

function groupKeyOf(record: LineageCognitionRecord): string {
  return JSON.stringify([
    [record.holder.kind, record.holder.namespace, record.holder.id],
    [
      [record.target.carrier.kind, record.target.carrier.namespace, record.target.carrier.id],
      record.target.kind,
      record.target.target_id,
    ],
    [record.assessment_context.context_id, record.assessment_context.fork_id ?? null],
  ]);
}

function exactSourceContext(filter: CognitionFilter): CognitionContext | undefined {
  const context = filter.assessment_context;
  if (
    filter.holder === undefined ||
    filter.target?.carrier === undefined ||
    filter.target.target_id === undefined ||
    filter.target.kind === undefined ||
    context?.context_id === undefined ||
    context.fork_id === undefined
  ) {
    return undefined;
  }
  return {
    context_id: context.context_id,
    ...("eq" in context.fork_id ? { fork_id: context.fork_id.eq } : {}),
  };
}

/**
 * Attribution-preserving projection (§5.3). Context selection comes only from
 * the filter: matching records from every requested context are grouped by
 * compound item identity in input order, and each item keeps its own
 * `assessment_context` — there is no projection-global effective context and
 * no caller-context intersection. Every retained disagreement stays in
 * `assessments` (never averaged or latest-wins merged). A current view calls
 * the injected policy independently per compound group and writes the policy
 * identity plus all input ids into the trace; recorded-at-time projection
 * takes no callback. A `no_record` item is emitted only under the exact-source
 * rule, and only when the source has no record for that compound key before
 * optional predicates. A wildcard or partially addressed empty result is an
 * ordinary empty projection.
 */
export function projectCognitionRecords(
  records: readonly LineageCognitionRecord[],
  selection: CognitionSelection,
  currentViewPolicy?: CurrentViewPolicy,
): SpokeResult<CognitionProjection> {
  const checked = checkCognitionSelection(selection);
  if (!checked.ok) {
    return checked.rejection;
  }
  const filter = selection.filter;
  const matched = records.filter(
    (record) => record.view === selection.view && checked.matches(record),
  );
  const groups = new Map<string, LineageCognitionRecord[]>();
  for (const record of matched) {
    const key = groupKeyOf(record);
    const group = groups.get(key);
    if (group === undefined) {
      groups.set(key, [record]);
    } else {
      group.push(record);
    }
  }
  const items: CognitionProjectionItem[] = [];
  for (const group of groups.values()) {
    const first = group[0]!;
    const item: CognitionProjectionItem = {
      holder: first.holder,
      target: first.target,
      assessment_context: first.assessment_context,
      presence: "assessed",
      assessments: [...group],
    };
    if (selection.view === "current") {
      if (!currentViewPolicy) {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          "current projection requires a current view policy",
        );
      }
      const selected = currentViewPolicy.select({ assessments: group });
      if (!group.some((record) => record.record_id === selected)) {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          "current view policy must select one of the traced input record ids",
        );
      }
      item.selection = {
        policy: selection.selection_policy,
        input_record_ids: group.map((record) => record.record_id),
        selected_record_id: selected,
      };
    }
    items.push(item);
  }
  const sourceContext = exactSourceContext(filter);
  if (sourceContext !== undefined) {
    const target = filter.target!;
    const sourceHasRecord = records.some(
      (record) =>
        record.view === selection.view &&
        sameReference(record.holder, filter.holder!) &&
        sameReference(record.target.carrier, target.carrier!) &&
        record.target.target_id === target.target_id! &&
        record.target.kind === target.kind! &&
        record.assessment_context.context_id === sourceContext.context_id &&
        record.assessment_context.fork_id === sourceContext.fork_id,
    );
    if (!sourceHasRecord) {
      items.push({
        holder: filter.holder!,
        target: {
          carrier: target.carrier!,
          target_id: target.target_id!,
          kind: target.kind!,
        },
        assessment_context: sourceContext,
        presence: "no_record",
        assessments: [],
      });
    }
  }
  return spokeOk({
    view: selection.view,
    items,
    extensions: {},
  });
}
