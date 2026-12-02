# ADR: Optional VCS-neutral content addressing on `SourceAnchor`

Status: proposed — the digest and snapshot members are designed; `SourceAnchor` remains a closed object without them
Date: 2026-12-02

## Problem

`SourceAnchor` points at a source artifact span with an opaque `source_id`, an optional unit-less `span` of `{start, end}`, `label` and `mime_type` (`.agents/specs/protocol/spoke-data-model.md` lines 762–772; `schemas/data/source-anchor.schema.json`). The locator is product grammar and the span is a position. Neither says *which bytes* were there when the entry was written, so a KnowledgeEntry cannot tell whether the manuscript it cites has since moved under it. Products detect that drift privately or not at all.

Mindcore's public gap record at commit `6adc565a` names the same absence and fills it under `source_anchor.extensions.mindcore` with a document version, section id, byte range and span digest (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). That is evidence of a shared functional need, which the placement rule sends to a core optional member rather than to a product bag; it is not a requirement to adopt Mindcore's shape.

A naming hazard constrains the fix. Memory already has `content_digest`: a bare 64-hex SHA-256 string over the JCS-canonical `proposed.content` (`.agents/specs/memory/spoke-memory.md` lines 288, 295). Reusing that name for a digest over *source bytes* with a *named algorithm* would make one word mean two different objects with two different types.

## Proposal

Add two optional members to `SourceAnchor`; the object stays closed.

```ts
interface SourceAnchor {
  // ...existing members
  span_digest?: { algorithm: "sha256"; value: string };  // value: 64 lowercase hex
  source_snapshot?: { system?: string; revision: string };  // revision: immutable id
}
```

- **`span_digest`** is the digest of the bytes the anchor names: the span's bytes when `span` is present, the whole source's bytes when it is not. `algorithm` is mandatory and named; the only value defined is `sha256`. The digest covers raw bytes in the source's own encoding, not a canonical JSON form. It never authenticates the source and grants no access.
- **`source_snapshot`** names the immutable version the digest was taken at. `revision` MUST be an immutable identifier — a commit hash, a content id, a published version — never a moving ref such as a branch name. `system` is an open string naming the versioning system (`git`, a document store, a product id) and is optional because `revision` plus the product's `source_id` grammar usually identify it. "VCS-neutral" means the protocol requires immutability and nothing else: no VCS command, repository layout or hash format is assumed.
- **Each member is independent.** A digest without a snapshot is allowed and says "these bytes, at an unnamed version"; a snapshot without a digest is allowed and says "this version, unverified". Validators check only shape.
- **Memory stays distinct.** Memory `content_digest` is a bare string over canonical JSON of a Memory candidate's content; `span_digest` is an object with a named algorithm over source bytes. The names, types and scopes do not collide.
- **Drift is a Finding.** Whether a current source still hashes to the anchor is a product checker's job. A checker that finds a mismatch emits a `Finding` with an open `kind` (for example `source_anchor_drift`) under the existing Finding shape and never mutates the anchor or the entry. The protocol supplies no re-hashing, fetching or repair helper.

## Alternatives considered

- **Name the member `content_digest` to match Memory.** Rejected. One name would denote a bare hex string over canonical JSON in one object and an algorithm-tagged object over raw bytes in another; readers and generated types would conflate them.
- **A bare hex string with a fixed implicit SHA-256.** Rejected. A named algorithm lets a future digest be added without reinterpreting existing values, and Memory's implicit-SHA-256 form is exactly the pattern this member avoids repeating.
- **Store the digest under `source_anchor.extensions.<product>` as Mindcore does.** Rejected for the standard. It works for one product, but no other host can validate or compare it, and content addressing is cross-product functional data.
- **Require `span` to be byte-addressed.** Rejected. `span` is unit-less today (`schemas/data/source-anchor.schema.json` description: "byte or character span"); the digest is over the resolved bytes either way, and the unit stays with the product's `source_id` grammar.
- **A protocol drift checker that re-fetches and compares.** Rejected. Fetching the source is host-local I/O (`spoke-ops.md` § `extract` → `promote`: "source loading is host-local"), and the family keeps checkers product-local.
- **Do nothing; each product digests privately.** Rejected. The need is shared and the cost of a closed optional member is one schema addition.

## Acceptance criteria

- `source-anchor.schema.json` and both generated packages carry the two optional members; an anchor without them is byte-identical to today's.
- A pure validator accepts `{algorithm: "sha256", value: <64 lowercase hex>}` and rejects an uppercase value, a wrong length, a missing `algorithm` and an unknown `algorithm`; it rejects `source_snapshot` without `revision`.
- RFC 8785 canonical bytes of a `RevisionSnapshot` containing an anchored entry are identical across two providers.
- A product checker that compares a drifted source emits a `Finding` with `target_entry_id` set and leaves the stored anchor unchanged in the next revision.
- No helper fetches a source, and no VCS-specific field (branch, remote, commit prefix grammar) exists in the schema.

## Risks

- A digest for a source with no snapshot cannot say *when* it was true, only *that* it was; products that need time pin `source_snapshot.revision`.
- Immutability of `revision` is a producer obligation the validator cannot check; a producer that puts a branch name there gets an anchor that silently tracks a moving target.
- Span bytes depend on the product's `source_id` resolution, so two products can compute different digests for the "same" span; the digest is comparable only within one `source_id` grammar.
