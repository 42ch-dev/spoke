# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Release notes for GitHub Releases are extracted from the matching version section here.
## [0.20.2] - 2026-12-30


### Fixed

- **operations,schemas:** Restore v0.20.0 Rust API compatibility for validate_mind_state and CommittedReceipt (#320)

## [0.20.1] - 2026-12-30


### Documentation

- Refresh protocol documentation and package guides (#286)


### Fixed

- **codegen:** Preserve wire shapes with typify 0.10.2

- **connect,operations:** Closed-schema hello validation, frozen narrative exports, one-arg validate_mind_state (#316)


### Internal

- **fixtures:** Drop unused knowledge-ops delivery metadata (#285)

- **harness:** Adopt Morning Star 6.0 harness layout (#296)

- **connect:** Strip QA finding labels from remote comments (#297)

- Run macOS jobs on self-hosted ARM64 runners (#305)

- Run iOS xcframework slices and assemble on self-hosted (#314)

- **connect:** Refresh native carriers from 60bd749d scheduled runs (#315)

- Pin RUSTUP_TOOLCHAIN in xcframework workers (#317)

- **connect:** Refresh native carriers from c6605a70 and de058a32 runs (#318)

## [0.20.0] - 2026-12-04


### Added

- **fixtures:** Add connect message board reference implementation

- **schemas:** Add SlotItem envelope and MindDelta item_key

- **operations:** Validate narrative slot items and item_key deltas

- **operations:** Mirror narrative slot item validation in Rust

- **schemas:** Integrate SlotItem on refreshed codegen baseline

- **ops:** Share closed SourceAnchor validation across guards

- **ops:** Validate SourceAnchor digest and snapshot pins

- **schemas:** Add history list/diff schemas and contracts

- **operations:** Add history cursor codec and deterministic JSON Patch

- **schemas:** Add Narrative SlotItem identity and item-key deltas

- **schemas:** Add narrative participant, dyadic and shared packs

- **operations:** Ship narrative pack inventory and carrier round-trip proofs

- **operations:** Mirror narrative pack inventory in rust

- **schemas:** Integrate Narrative Pack schemas and validation

- **schemas:** Add Narrative Pack carriers and inventories

- **schemas:** Add slot-item lineage and validity members

- **operations:** Add pack-aware narrative module validator

- **operations:** Validate narrative packs in Rust

- **narrative:** Integrate Pack-aware validation

- **narrative:** Add Pack-aware validation and slot lineage

- **knowledge-ops:** Add assemble exclusion schema members

- **knowledge-ops:** Add assemble exclusion builder and capability orchestration

- **knowledge-ops:** Serve assemble over TypeScript Connect with exclusion gate

- **knowledge-ops:** Serve assemble over Rust Connect with exclusion gate

- **timestamp:** Add strict instant comparator and shared vectors

- **cognition:** Validate placement-aware lineage and module chains

- **cognition:** Add shared effective_at cutoff selection gate

- **narrative:** Add OpenLoop schema and Pack version 2

- **narrative:** Validate OpenLoop records and dispatch Pack v2

- **narrative:** Add Rust OpenLoop validation parity

- **spoke-operations:** Add OpenLoop status transition predicate and helper

- **spoke-operations:** Add Rust OpenLoop one-way transition helper parity

- **schemas:** Add optional module_packs manifest member

- **operations:** Narrative Pack manifest helper and requirement derivation

- **connect:** Compose and route narrative module Packs

- **connect:** Route and compose narrative module Packs in Rust

- **narrative:** Merge module packs discovery and negotiation

- **schemas:** Add knowledge view layer contracts

- **operations:** Add capability-gated knowledge view projection

- **operations:** Compose capability-aware knowledge views in assemble

- **connect:** Serve knowledge views over TypeScript Connect

- **connect:** Serve knowledge-view get, list, and assemble

- **narrative:** Land module pack discovery and routing

- **knowledge-ops:** Add hydration decision-vector corpus

- **schemas:** Add knowledge.hydrate request/response contracts

- **operations:** Add knowledge hydration validator, port and service

- **operations:** Add Rust knowledge hydration port and service

- **connect:** Serve knowledge.hydrate and expose RemoteAdapter hydration

- **connect:** Add TypeScript knowledge hydration surfaces

- **connect:** Serve knowledge.hydrate and expose RemoteAdapter hydration

- **connect:** Add Rust knowledge hydration surfaces

- **knowledge:** Implement pinned hydration across TypeScript and Rust


### Breaking

- **schemas:** Add SourceAnchor digest and snapshot pins

- **operations:** Add history revision list and diff port methods

- **operations:** Add rust history revision list and diff port methods

- **schemas:** Add lineage cognition carriers and switch selection types


### Changed

- **comments:** Remove declared-prefix comment corpus

- **connect:** Replace duplicated session-core module headers with contract pointers

- **operations:** Replace duplicated module headers with contract pointers

- **connect:** Drop decorative section dividers in tests and router

- **connect-capi:** Drop decorative section dividers

- **schemas:** Drop redundant numeric tail comments

- **operations:** Drop section banners and contract restatement

- **connect:** Bound shortcut markers and drop task banners

- **operations:** Decode known mental slots without extra-key retention

- **ops:** Pin SourceAnchor digest and snapshot carriers

- **schemas:** Assert serialized history diff null presence

- **connect:** Prove the history list object guard

- **connect:** Share canonical history list and diff vectors

- **connect:** Close history vector review findings

- **connect:** Close history revalidation follow-ups

- **remote:** Implement list/diff HistoryPort arms on pinned stub

- **operations:** Cover top-level constructor namespace round-trip

- **operations:** Guard pack inventory immutability and envelope contracts

- **operations:** Tighten version-vs-slot first-failure vectors

- **operations:** Enforce exact narrative parity assertions

- **operations:** Use independent Pack expectation

- **narrative:** Compare rejection details strictly

- **knowledge-ops:** Pin disclosure before assemble revision gate and exclusion

- **knowledge-ops:** Drop the redundant pair revision rewrite

- **knowledge-ops:** Assert shared assemble-exclusion vectors and close consumer docs

- **knowledge-ops:** Close assemble vector review findings

- **timestamp:** Pin truncation boundary and year-zero leap day

- **cognition:** Prove cutoff carrier parity across Memory and Connect

- **cognition:** Prove recall cutoff exclusion without a cursor

- **operations:** Drop fixture-shape transition matrix assertion

- **narrative:** Add shared module_packs decision vectors and coverage guard

- **narrative:** Harden decision vectors and guard shapes

- **narrative:** Require a surviving Pack in composed expectations

- **narrative:** Pin first-offender order, integer domain and routing boundaries

- **connect:** Pin hello module_packs golden vectors and older-peer parity

- **connect:** Assert the current manifest accepts module_packs

- **connect:** Assert current manifest accepts module_packs

- **operations:** Split out-of-domain Pack coverage at both boundaries

- **operations:** Split out-of-domain Pack coverage at both boundaries

- **schemas:** Add typed response fixture and trim source-shape pins

- **connect:** Prove the pre-accessor deadline guard deterministically

- **connect:** Make the serve clock per-responder and scripted

- **knowledge:** Execute shared M4 view vectors and document the surface

- **knowledge:** Tighten M4 view vector invariants and docs

- **knowledge:** Compare ordered view handles and align refusal docs

- **connect:** Cover assemble digest closure

- **knowledge-ops:** Guard the hydration decision-vector corpus

- **knowledge-ops:** Bind hydration guard to scenario inputs

- **knowledge-ops:** Guard the hydration corpus from rust

- **knowledge-ops:** Keep hydration guard presence-exact

- **knowledge-ops:** Route the absent hydration port to the library and freeze fault stops

- **knowledge-ops:** Pin provider-call keys, ceiling and spans presence

- **operations:** Align hydration cases with frozen vectors

- Add shared hydration vector parity harnesses

- Strengthen hydration parity harness boundaries

- Negotiate view and share the frozen observation in hydration harnesses

- Compare raw wire errors without the typed-client mapping

- Add shared hydration vector parity harnesses

- **connect:** Cover baseline-only raw hydration shape gate


### Documentation

- **connect:** State the fail-closed negotiated capability rule

- **adr:** Record group messaging over connect tools.* ops

- **adr:** Move group messaging ADR to proposed

- **adr:** Promote connect group messaging to implemented

- **adr:** Propose v0.20 cognition and knowledge evolution (#258)

- **schemas:** Keep 35 pre-existing schemas and list the narrative model separately

- **knowledge:** Refresh codegen baseline facts

- **knowledge:** Normalize touched corpus frontmatter

- **history:** Simplify read-only list and diff entries

- **history:** State exact revision bounds

- **history:** Align keep revision bound

- **recovery:** Align schema counts with 130 schemas and 135 generated files

- **recovery:** Count 28 data schemas and list SlotItem in the data wire

- **knowledge:** Capture Narrative Pack preservation and codegen rules

- **schemas:** Reconcile narrative pack inventory to 133 schemas

- **reference:** Drop data-model full-coverage claim and count

- **knowledge:** Capture narrative wire-member codegen

- **narrative:** Promote M1 specs and decision records

- **knowledge:** Qualify Rust narrative typed-path guarantee

- **narrative:** Fix round-2 reference defects

- **narrative:** Align round-3 prose with inventory

- **narrative:** Close M1 corpus promotion

- **knowledge-ops:** Add assemble exclusion contract vectors

- **knowledge-ops:** Freeze assemble and view ADR contracts

- **knowledge-ops:** Reconcile M3 spec contracts and API inventory

- **adr:** Promote assemble-exclusion ADR

- **cognition:** State lineage and cutoff contracts and promote both ADRs

- **cognition:** Promote the supersession and cutoff ADRs to implemented

- **cognition:** Tighten lineage, cutoff and served-surface claims

- **cognition:** Correct gate order, diagnostics and bound wording

- **cognition:** Separate Memory/History raw gate from Rust Scope decode order

- **cognition:** Fix lineage ADR rejection wording

- **knowledge:** Capture shared-schema codegen API stability

- **knowledge:** Include pruning regression in verify-codegen

- **knowledge-ops:** Align assemble pipeline and dispatch gate

- **knowledge-ops:** Place the assemble view conjunct in ordering

- **knowledge-ops:** Sync assemble vocabulary serving order

- **knowledge-ops:** Correct raw-node assemble conjuncts

- **knowledge-ops:** Scope assemble dispatch order by boundary

- **narrative:** Document OpenLoop lifecycle and transition helpers

- **narrative:** State Pack version baseline and separate OpenLoop predicate from helper

- **narrative:** Mark OpenLoop supersedes_item_key link as optional

- **operations:** Correct check_status_transition invariant comment

- **operations:** Correct OpenLoop transition guard comment

- **narrative:** Promote OpenLoop lifecycle specs and ADR

- **narrative:** Clarify OpenLoop helper timestamp boundary and ADR link

- **adr:** Use implemented status form for OpenLoop lifecycle

- **narrative:** Distinguish canonical and Dyadic status types

- **narrative:** Name generated Dyadic status enum correctly

- **narrative:** Align helper timestamp and resolution contract

- **adr:** Decide module_packs union, exact-version routing and fail-closed older-peer reject

- **adr:** Scope module_packs reject, filter trigger and opt-out distinctions

- **spec:** Define module_packs router selection, adapter duty and vector contract

- **spec:** Scope Participant Pack recognition to the field group and normalize single-peer composition

- **spec:** Scope unsupported_pack_version to schema-valid unserved versions

- **spec:** Qualify the module_packs integer precision disclosure

- **spec:** State the decision vector presence and composition integer domain in D18

- **spec:** Bound module_packs advertised integers to [0, 2^53-1]

- **adr:** Clarify unbounded-integer rationale for module packs

- **narrative:** Decide module_packs composition and routing vectors

- **knowledge:** Align advertised integer domains with companion guards

- **knowledge:** Capture signed-host presence rules

- **adr:** Promote module pack discovery decision

- **narrative:** Decide module_packs composition and routing vectors

- **knowledge:** Promote view spec and split hydration ADR

- **knowledge:** Refresh codegen inventory for view schema

- **knowledge:** Clarify L0 builder and codegen rules

- **connect:** Align L0 provider comments

- **adr:** Sync proposed hydration ADR with the frozen hydration contract

- **adr:** Separate hydration serving sequences and state the provider call bound

- **knowledge:** Record structural-guard lessons for the frozen hydration corpus

- **protocol:** Count KnowledgeViewEntry in the data wire row

- **knowledge-view:** Document the shipped hydration L2 surface

- **knowledge-view:** Split hydrate request and success faults

- **knowledge-view:** Scope unknown-key selection and shape ordering

- **knowledge:** Document pinned hydration contract

- **schema:** Reconcile protocol inventory to 136 schemas

- **protocol:** Except knowledge.hydrate from the oneOf response dialect

- **protocol:** Reconcile schema inventory and hydrate response dialect

- Bound hydration serve budget to the response wait

- **protocol:** Clarify hydration serve budget and admission details

- **adr:** Promote pinned hydration decision

- **adr:** Normalize three implemented ADRs to the implemented skeleton (#278)


### Fixed

- **connect:** Fail the responder handshake on an empty capability intersection

- **connect:** Bind and verify the signed negotiated capability set

- **connect:** Fail closed and bind the signed capability set in Rust

- **connect:** Close the ffi feature gap and require spoke-connect in the signed set

- **fixtures:** Authenticate member reads and resume board cursors

- **fixtures:** Harden message board reads, post ack, and startup

- **fixtures:** Wire board handlers only after all responders exist

- **operations:** Tighten slot item plain-object and duplicate diagnostics

- **operations:** Gate known-slot lookup on the mental module

- **operations:** Harden narrative Rust validation

- **operations:** Decode JSON Pointer tokens before known-slot lookup

- **schemas:** Clarify MindDelta presence semantics

- **codegen:** Keep absolute self-refs intra-document

- **codegen:** Dedupe self-referenced definitions

- **ops:** Require own enumerable SourceAnchor members

- **ops:** Enforce SourceAnchor pin shape and decoded ceiling

- **ops:** Require object-shaped SourceAnchor at wire guards

- **ops:** Gate raw SourceAnchor across every Rust boundary

- **ops:** Require object parents at every Rust SourceAnchor decode boundary

- **schemas:** Preserve history wire presence and example order

- **operations:** Preserve null patch values and make diff traversal stack-safe

- **operations:** Copy emitted patch payloads without recursion

- **connect:** Harden history list and diff validation

- **connect:** Validate history patch values safely

- **connect:** Reject non-JSON history patch values

- **connect:** Require plain history patch containers

- **connect:** Close history list and diff review findings

- **connect:** Close history list/diff plan-QC findings

- **connect:** Close history plan-QC follow-up findings

- **connect:** Bound whole history success depth and cleanup

- **connect:** Bound history reject details before publish

- **connect:** Close PR #262 review round 3 findings

- **connect:** Bind review round 3 exceptions to their owning occurrence

- **connect:** Keep the D17 patch exception inside the operations array

- **schemas:** Preserve pack extension slots on typed round-trip

- **operations:** Close narrative pack review findings

- **operations:** Read namespaces by own property

- **operations:** Close pack validation coverage findings

- **codegen:** Preserve narrative slot extensions presence

- **codegen:** Preserve empty extension bags and export contract types

- **operations:** Preserve known-slot item arrays in pack round-trip

- **operations:** Preserve opaque payload in known-slot item arrays

- **operations:** Close pack validation review findings

- **narrative:** Enforce typed wire guarantees for pack members

- **narrative:** Reject unknown declared Pack keys

- **codegen:** Reject bare narrative timestamp fields

- **narrative:** Order leap seconds and reject missing Pack keys

- **narrative:** Propagate rust-gen guard fix into close layer

- **narrative:** Propagate leap-second and Pack context fixes into close layer

- **knowledge-ops:** Clarify contract vector inputs

- **knowledge-ops:** Close ADR contract review findings

- **knowledge-ops:** Close Task 3 spec review findings

- **knowledge-ops:** Complete responder option inventory and view stage note

- **knowledge-ops:** Repair contract-freeze QC findings

- **knowledge-ops:** Close rev2 contract seams and vectors

- **knowledge-ops:** Close rev3 cognition gate and scope dispatch rule

- **knowledge-ops:** Reject null assemble entry revision

- **knowledge-ops:** Enforce assemble revision domain and authorize before exclusion

- **knowledge-ops:** Validate assemble cognition shape and full success wire shape

- **knowledge-ops:** Validate served assemble cognition projections

- **knowledge-ops:** Close Rust assemble gate review findings

- **knowledge-ops:** Close QC1/QC3 assemble-exclusion findings

- **knowledge-ops:** Close QC re-review assemble-exclusion findings

- **knowledge-ops:** Preserve baseline receiver and align direct-call guard

- **cognition:** Gate lineage relations behind module shape

- **cognition:** Keep typed cutoffs out of the raw wire grammar

- **cognition:** Prepare cutoff state once and require vector refusals

- **cognition:** Preserve cutoff spelling through Rust carriers

- **cognition:** Close plan-QC cutoff presence and lineage spelling findings

- **cognition:** Gate public predicate on exact-context cutoff

- **codegen:** Reject explicit null lineage members in cognition decode

- **codegen:** Require the presence attribute on every lineage field

- **cognition:** Use recorded_at placement in memory wire fixtures

- **narrative:** Preserve resolution presence and Participant API

- **narrative:** Preserve legacy Rust APIs and close QC wave 1

- **narrative:** Narrow open-loop array elements to the v2 branch

- **codegen:** Retain definitions referenced by inlined targets

- **knowledge-ops:** Initialize merged assemble test fields

- **knowledge-ops:** Gate assemble viewpoint on ke-ownership and fail closed on exclusion

- **spoke-operations:** Overwrite status/closed_at in transitionOpenLoopStatus result type

- **schemas:** Reject strict timestamps whose UTC year leaves the wire range

- **operations:** Reject out-of-range closed_at instead of panicking

- **spoke-operations:** Refuse non-string OpenLoop statuses without coercing or throwing

- **schemas:** Restore the shared timestamp wire accept-set

- **operations:** Bind direct set_closed callers to the one-way table

- **operations:** Guard direct OpenLoop set_closed transitions

- **spoke-operations:** Refuse malformed runtime transition targets without throwing

- **operations:** Guard non-string OpenLoop targets

- **operations:** Scope set_closed guard doc; drop fixture-shape test

- **operations:** Align OpenLoop setter doc and trim fixture-shape test

- **operations:** Refuse every disallowed set_closed pair as InvalidStatusTransition

- **operations:** Align OpenLoop refusal and transition tests

- **operations:** Clear stale resolution when set_closed targets a non-resolved status

- **operations:** Refuse a malformed closedAt in the open-loop transition helper

- **operations:** Clear stale resolution and validate closedAt

- Align module-packs review findings with shipped behavior

- **test:** Enforce closed advertisement domain in decision-vector guard

- Detect extension pack restatements by shape and complete manifest literals

- **connect:** Validate module_packs and refresh derived hello JSON

- **connect:** Verify golden hello pins and require full Pack arrays

- **connect:** Keep empty Pack arrays and check Pack claims

- **connect:** Validate advertised module packs before composing and selecting

- **connect:** Merge TypeScript router QC fix

- **connect:** Fail closed on Pack presence codegen and verify inbound hello

- **codegen:** Require exact-owner optional Pack arrays

- **operations:** Reject non-object module_packs in manifest adapter

- **narrative:** Address module packs review feedback

- **narrative:** Decode exact Pack arrays and pin raw manifests

- **connect:** Verify hello pins before classifying derived drift

- **narrative:** Decode exact Pack arrays and guard golden refresh

- **narrative:** Type invalid Pack claims and reject non-plain members

- **narrative:** Type invalid Pack claims and reject non-plain members

- **narrative:** Reject nullable module_packs on the wire

- **narrative:** Reject nullable module_packs on the wire

- **schemas:** Enforce view canonical layers and byte domains

- **operations:** Harden knowledge view section validation

- **operations:** Harden assemble view sourcing and catalog identity

- **operations:** Validate assemble view shape before every verdict

- **connect:** Bind and guard knowledge view serving

- **connect:** Fail closed on view successes and lazy accessor

- **connect:** Resolve assemble view provider honestly

- **connect:** Resolve assemble view provider before the first read

- **connect:** Fail closed on knowledge view success and accessors

- **connect:** Order view request checks before success decode

- **knowledge:** Align M4 view contracts and responder guards

- **connect:** Send named L2 view refusals on the wire

- **knowledge:** Close PR review gaps in view assembly

- **knowledge:** Make L0 assemble catalog-free

- **operations:** Reject unknown narrative Pack keys

- **knowledge-ops:** Apply task 2 review findings to hydration vectors

- **knowledge-ops:** Define hydration stub defaults and isolate client order

- **knowledge-ops:** Echo request handles in the hydration stub default

- **adr:** Hydration port receives the full handle; record Connect order and handle bound

- **schemas:** Compose hydrate handles with canonical Rust type

- **operations:** Close the hydrate request and echo shape

- **operations:** Match the echoed handle explicitly

- **operations:** Compare every own key in the echo matcher

- **operations:** Select the smallest unknown member deterministically

- **operations:** Align hydration validation with locked contract

- **operations:** Require Send and Sync on hydration ports

- **connect:** Bind hydration success to a request snapshot and map admission refusals

- **connect:** Snapshot the whole hydrate request and use an injective identity key

- **connect:** Harden hydration success validation and serve timeout

- **connect:** Align Rust hydration client and serving semantics

- **connect:** Revalidate the hydrate request snapshot before success

- **connect:** Validate saved hydration requests after success

- **connect:** Gate hydration success on the bound request shape

- **connect:** Validate saved TypeScript hydration requests

- **operations:** Own validated handles and publish closed hydration spans

- **operations:** Snapshot hydration handles and project closed spans

- **connect-ts:** Close hydration span projection and admission details

- **connect-ts:** Align hydration admission and expiry behavior

- **rust:** Pin generic admission refusal and drop dead request-key sort

- **connect:** Align Rust hydration admission details

- **codegen:** Pass rel_key to rust generator fixture

- **codegen:** Pass rel_key to rust generator fixture

- **connect:** Gate raw hydration shape before capability

- **connect:** Gate raw hydration requests before dispatch

- **codegen,connect:** Keep hoisted definitions and reject non-sha256 digest tags

- **codegen:** Protect newly inserted hoist definitions

- **codegen:** Preserve hoisted hydration definitions


### Internal

- **connect:** Refresh committed carriers from 951d9669

- **connect:** Refresh committed carriers from 1fc9158a

- **connect:** Refresh committed carriers from c1e804e3

- **connect:** Refresh committed carriers from 738c7c22

- **connect:** Refresh committed carriers from 28d8cf8d

- **codegen:** Refresh Rust generated baseline (#259)

- **docs:** Promote SourceAnchor and history revision contracts

- **merge:** Reconcile origin/main into narrative M1 PR #260

- Merge knowledge-ops m3 assemble-exclusion plan

- **cognition:** Integrate M6 implementation

- **cognition:** Reconcile main after knowledge ops merge

- **cognition:** Reconcile narrative slotitem main

- **cognition:** Reconcile rust-gen signature main

- **cognition:** Reconcile cognition ADR main

- Merge main into knowledge ops delivery

- **knowledge:** Integrate M4 view levels

- **knowledge:** Integrate L0 comment fixes

- Sync hydration contract review fixes into Plan 2

- Sync hydration operations fixes into Task 4

- Sync hydration operations fixes into Task 5

- Sync hydration Send and Sync port fix into Task 5

- Sync Rust hydration fixes into parity harness


### build

- **deps-dev:** Bump @types/node from 26.6.6 to 26.6.10

- **deps:** Bump @apidevtools/json-schema-ref-parser

- **deps-dev:** Bump vitest from 5.1.1 to 5.1.2

- **deps:** Bump typify in /tooling/codegen/rust-gen

- **deps:** Bump sha2 from 0.11.1 to 0.11.2


### merge

- **knowledge-ops:** Integrate final M1 SourceAnchor

- **knowledge-ops:** Integrate final M2 history revisions

- **knowledge-ops:** Apply PR review round 3 fixes

- **schemas:** Propagate Plan One hotfixes into Pack schemas

- **schemas:** Propagate s01 recovery into Narrative Pack branch

- **narrative:** Propagate s02 main history into Plan 3

## [0.19.1] - 2026-11-26


### Changed

- **connect:** Pin scoped filter coverage and created-space profile policy


### Fixed

- **connect:** Answer plain serve timeout for history reads

- **ci:** Compare artifact freshness against recorded provenance revisions

## [0.19.0] - 2026-11-25


### Added

- **connect:** Let knowledge, history and adoption admission see the request's scope selector

- **connect:** Accept an optional scope on knowledge get/put

- **connect:** Mirror the optional knowledge request scope in TypeScript

- **connect:** Forward memory.spaces.create and complete the MemoryPort impls

- **connect:** Dispatch and serve memory.spaces.create

- **schemas:** Admit the memory.spaces.create receipt in receipts.get

- **connect:** Accept an optional scope on knowledge get/put

- **connect:** Mirror the optional knowledge request scope in TypeScript


### Breaking

- **operations:** Add memory.spaces.create schemas and MemoryPort.create_space


### Changed

- **connect:** Execute the shared request-scope matrix on both stacks

- **connect:** Assert the create row instead of a catalogue length

- **connect:** Assert memory.spaces.create in the conformance corpus

- **connect:** Compare the whole replayed receipt, not just its id

- **connect:** Assert the created space's complete subject state

- **connect:** Execute the shared request-scope matrix on both stacks


### Documentation

- **specs:** State declared knowledge scope and protocol space creation

- Sync memory op and schema counts across entry docs

- **knowledge:** Refresh schema and generated-tree counts

- Correct scoped dialer signatures and create receipt wording


### Fixed

- **connect:** Probe the peer-only knowledge face only when the scoped face is absent

- **connect-ts:** Decode the history request before admission so malformed input keeps INVALID_INPUT

- **connect:** Run the scoped history/adoption admission on the blocking pool

- **connect:** Keep a scoped admission join error off the wire

- **connect:** Gate the scoped-knowledge marker on the raw scope member

- **connect:** Keep a malformed get/put scope ahead of the capability gates

- **connect:** Keep the knowledge payload shape ahead of the marker and face probe

- **connect:** Keep the 0.18.1 order for a knowledge payload without a scope

- **connect:** Decode the no-scope knowledge payload before the face probe

- **schemas:** Require the idempotency key echo on failed memory.spaces.create receipts

- **connect:** Own the memory.spaces.create receipt revision on both stacks

- **schemas:** Keep the subject status enum separate from the space status

- **connect:** Answer a create replay without writing state

- **connect:** Answer a create replay inside the write lock

- **connect:** Gate the scoped-knowledge marker on the raw scope member

- **connect:** Keep a malformed get/put scope ahead of the capability gates

- **connect:** Keep the knowledge payload shape ahead of the marker and face probe

- **connect:** Keep the 0.18.1 order for a knowledge payload without a scope

- **connect:** Decode the no-scope knowledge payload before the face probe

- **connect:** Refuse a non-object payload on every scope-bearing op

- **connect:** Keep probe-then-decode for a non-object knowledge payload


### Internal

- **ci:** Retrigger the inspector review

## [0.18.1] - 2026-11-24


### Changed

- **wire:** Pin the TS and AJV boundary verdicts for the closed domains


### Documentation

- **specs:** Close the SchemaVersion, Timestamp and revision integer domains

- **specs:** Resolve Timestamp offset wording and revision ownership

- **specs:** State the host representability limit for revision integers

- **specs:** Qualify the Connect revision bound by parsed value

- **knowledge:** Capture the wire scalar boundary closure pattern


### Fixed

- **schemas:** Enforce the strict Timestamp grammar and exact integer bounds

- **consumers:** Enforce SchemaVersion ceiling and leap-second parity

- **codegen:** Detect chrono DateTime newtypes independent of path spelling

- **consumers:** Strict timestamps and closed integer domains in Rust

- **wire:** Accept keep=2^53 at the prune digest and gate nested schema versions

- **wire:** Normalize the adoption 2^53 digest and scope the prune endpoint admission

- **wire:** Scope adoption 2^53 digest widening to source_revision

- **wire:** Enforce version and revision ceilings in generated Rust

- **connect:** Canonicalize the revision endpoint through signed envelopes and exact gates

- **wire:** Enable TS Connect and operations with the closed wire scalar domains

- **wire:** Follow owning shapes for wire scalars and refuse malformed relation payloads

- **schemas:** Decode revision integers by their parsed value

- **connect:** Compare revision slots exactly and gate the signed endpoint

- **operations:** Admit integral-float revisions on the promote gate

- **connect:** Canonicalize only owning revision wire paths

- **connect-ts:** Gate signed revision members and bound export chunk scalars

- **connect:** Carry only matched revision path prefixes and refuse opaque endpoint floats

- **connect-ts:** Match revision paths by prefix and own keys

- **connect:** Refuse prune digest normalization errors as INVALID_INPUT

- **connect:** Scope adoption response revision paths to their op

- **connect:** Scope response revision paths per op and gate adoption to REVISION_CONFLICT

- **connect:** Keep prune digest opaque numeric domain

- **connect:** Select response revision paths by variant

- **connect:** Admit Finding.text_position, memory record scalars and reverse-invoke revisions

- **connect:** Serve response revision paths under the reverse-invoke wrapper

- **wire:** Single ceiling source, one revision decode owner, leap-day pin

- **connect:** Refresh C++ native provenance and carriers


### Internal

- **connect:** Align xcframework producer and freshness path sets

- **connect:** Drop Package.swift from the xcframework freshness source set


### build

- **connect:** Refresh xcframework provenance from run 45297296580

## [0.18.0] - 2026-11-23


### Added

- **schemas:** Add spoke-judgment Judgment wire schema

- **judgment:** Spoke-judgment validators, manifest row, spec/ADR, conformance

- **adoption:** Spoke-knowledge-adoption wire schemas, ports, dispatch, spec/ADR, conformance


### Breaking

- **codegen:** Upgrade typify to 0.10.1 (#213)

- **history:** Add spoke-history schemas, HistoryPort, dispatch rows and helpers

- **adoption:** Success entry requires adoption_anchor at schema level; round-6 residuals


### Changed

- **judgment:** Add remaining conformance corpus vectors

- **judgment:** Round-3 refusal vectors + regen for schema_version ceiling

- **adoption:** Add retirement-chain conformance corpus

- **adoption:** Responder fmt residue

- **adoption:** Drop unreachable knowledge.adopt generic success shape

- **judgment:** Assert engine-dependent wire-projection depth consistently

- **connect:** Assert the scoped-put pre-read in the foreign ports handler sequence

- **connect:** Assert smoke behavior instead of pre-read call counts


### Documentation

- **connect:** Report C ABI revision 2 in consumer-facing docs (#189)

- **knowledge:** Declare consumer-owned seed and EnvelopeAuthError in responder recipe (#208)

- **adr:** Record spoke history design rationale

- Add normative history protocol spec

- **connect:** Gate history, adoption, and judgment capabilities

- **reference:** Add history, knowledge adoption, and judgment pages

- **specs:** Reconcile schema inventory, index, and adoption spec path

- **specs:** Relocate adoption spec to protocol/ with re-anchored links

- **llms:** Include new reference pages in the agent bundle

- **protocol:** Correct capability contract details

- **reference:** Correct history, adoption and judgment contract claims

- **inventory:** Align schema counts and capability rows

- Align judgment integer domain

- Complete history refusal tables, root inventory, and cognition carrier list

- **spoke-connect:** Correct served adopt comment to entry.entry_id

- **readme:** State data-schema totals and list the three new capability flags

- Specify judgment wire projection depth

- **adoption:** State cycle vs edge-limit retirement_chain shapes

- **adoption:** Attribute copy rules to the provider port, not this module

- **knowledge:** Close the knowledge-evolution iteration — capture the dual-run CI defect (#214)


### Fixed

- **release:** Surface breaking changes in generated changelogs (#188)

- Resolve audit follow-ups and simplify the CI/test surface (#190)

- **codegen:** Tag generated doc blocks @generated so the comment gate classifies them (#209)

- **history:** Connect serving face, prune dedup, and snapshot presence for spoke-history

- **history:** Regenerate rust schemas for presence and restored API surface

- **history:** Tighten history boundary validation and dedup semantics

- **history:** Retain prune dedup tombstones for the store lifetime

- **history:** Deep-shape validation for nested snapshot entities on TS

- **history:** Match Rust decode strictness for timestamps and maps on TS

- **history:** Match chrono RFC 3339 clock edges on TS

- **history:** Bound calendar day inside the TS RFC 3339 check

- **judgment:** Address QC wave-1 findings per settled contract

- **judgment:** Address QC round-2 findings per amended contract

- **judgment:** Round-3 QC fixes — schema_version ceiling, ASCII timestamp, enumerable+codepoint probes

- **judgment:** Round-4 QC fixes — typed-decode ceiling, enumerable wire projection, sorted probe

- **judgment:** WireCopy projection parity — proto keys, hidden indices, opaque payloads

- **judgment:** Wire projection via engine JSON emission + typed-gate spec sentence

- **adoption:** Address QC wave-1 findings per settled contract

- **adoption:** Address QC round-2 findings per amended contract

- **adoption:** Round-3 QC fixes — caller OCC restore, single-flight default, served shape

- **adoption:** Round-4 QC fixes — refusal precedence, destination admission, dedup fallback

- **adoption:** Round-5 TS residuals — span domain, refusal order, reserved prefix, destination auth

- **adoption:** Round-7 residuals — reserved-op terminal gate, nested-null refusal, bound doc, spec wording

- **adoption:** Interoperable revision domain + presence-faithful response extensions

- **adoption:** Extension-map validation on served results, failure-branch extensions, f64 decode parity

- **adoption:** Served failure-envelope parity + details revision domain

- **adoption:** Closed served-result member sets + dispute pins + validator docs

- **adoption:** Client two-branch payload gate + Reject details domain

- **adoption:** Client mixed-envelope refusal + responder reject-details boundary guard

- **adoption:** Client success gate requires anchored deep-valid entry

- **adoption:** Client success gate enforces closed response schema

- **docs:** Align conformance fixture counts and adoption ADR spec path

- **connect:** Carry op details on history INVALID_INPUT rejects

- **history,adoption,judgment:** Close review-thread defects

- **history:** Replay stored timestamps verbatim

- **history:** Derive the prune dedup identity structurally


### Internal

- **connect:** Share the host target and fold bindgen into the xcframework build (#198)

- **packages:** Classify comments into declared shapes and drop tautologies (#203)

- **workflows:** Gate heavy lanes on a conditional rebuild (#204)

- **connect:** Split carrier lanes and hand the ABI report to the rebuild (#205)

- **xcframework:** Split rebuild into host, slice and assemble jobs (#206)

- **connect:** Add recipe revision and nightly freshness check (#207)

- **adoption:** Remaining round-4 hunks + rustfmt pass on touched files

- **adoption:** Regen for anchor-required response + presence-faithful request map

- **merge:** Integrate feature/knowledge-evolution-p2-adoption

- **codegen:** Regenerate manifest carriers after capability vocabulary update

- **merge:** Integrate main into iteration branch

- Validate iteration branches through their pull request only


### build

- **deps:** Bump typify in /tooling/codegen/rust-gen (#191)

- **deps:** Bump pollster from 1.0.1 to 1.0.2 (#192)

- **deps:** Bump uuid from 1.29.2 to 1.29.3 (#193)

- **deps-dev:** Bump vitest from 5.1.0 to 5.1.1 (#194)

- **deps:** Bump rusqlite from 0.42.0 to 0.43.0 (#195)

- **deps:** Bump ws from 8.22.2 to 8.23.0 (#196)

- **deps:** Bump glob from 14.0.4 to 14.0.6 (#197)

- **codegen:** Pin typify back to 0.8 pending the normalization rewrite (#211)

- **deps:** Bump serde_jcs from 0.2.0 to 0.3.0 (#212)

## [0.17.0] - 2026-11-20


### Breaking

- **connect:** Knowledge serving is its own capability. `port.knowledge.get`, `port.knowledge.put` and `port.scope.list_knowledge_entries` now require `spoke-knowledge` explicitly in both peers' `negotiated_capabilities`; `spoke-baseline` no longer authorizes them, so a baseline-only session answers `op_unsupported` and a capability-token grant must name `spoke-knowledge` too. Migration: (1) add `spoke-knowledge` to both `HostCapabilityManifest.capabilities` lists (and to any covering token grant); (2) attach a scoped knowledge face — a `ScopedKnowledgePort` store plus per-peer admission (`RemoteKnowledgeFace` with `withKnowledge` in TypeScript, `RemoteServePortsComposite::with_knowledge` in Rust), or the knowledge-only composition (`knowledgeOnlyServePorts` / `RemoteServePortsComposite::knowledge_only`) when no baseline face is served.
- **operations:** `ScopeQueryPort` keeps `list_timeline_events` only. Knowledge listing moved to `KnowledgeQueryPort`, which composes into `BaselinePorts`; the connect serving port is the standalone `ScopedKnowledgePort`. Migration: (1) move an adapter's `listKnowledgeEntries` / `list_knowledge_entries` into a `KnowledgeQueryPort` object (the `BaselineAdapter` shape gains one member); (2) implement `ScopedKnowledgePort` (`getScopedKnowledgeEntry`, `putScopedKnowledgeEntry`, `listScopedKnowledgeEntries`) only on hosts that serve remote knowledge.
- **connect-cabi:** The carrier ABI revision is `2`. Construct the ports handler with `spoke_connect_ports_handler_new_v2(table, table_size, ...)`; `spoke_connect_ports_handler_new` reads the revision-1 table only and serves no knowledge face. Migration: (1) pass `sizeof(SpokeConnectPortsHandlerTable)` to the sized constructor; (2) fill the four appended slots (`knowledge_scope` plus the three scoped callbacks) all-or-nothing, or leave all four NULL when the host serves no knowledge face.


### Added

- **connect:** Add spoke-knowledge for scoped KnowledgeEntry storage (#180)


### Changed

- **connect-demo:** Expect the precise cognition rejection path (#181)


### Documentation

- Surface the spoke-knowledge capability flag (#184)


### Fixed

- **connect:** Enforce the demo knowledge scope and classify timed-out knowledge puts (#182)

## [0.16.1] - 2026-11-16


### Documentation

- Restructure for agent consumption and add protocol diagrams (#167)

- **harness:** Move specs, ADRs and knowledge to the .agents layout (#168)

- Align verify-codegen and carrier refresh text with current checks


### Fixed

- **ci:** Drop byte-identity gates that fail on dependency bumps

- **ci:** Verify committed codegen output instead of a regenerated worktree

- **codegen:** Resolve bundled refs under ref-parser 16


### build

- **deps:** Bump ws from 8.22.1 to 8.22.2 (#174)

- **deps:** Bump glob from 14.0.3 to 14.0.4 (#170)

- **deps:** Bump rusqlite from 0.41.1 to 0.42.0 (#169)

- **deps-dev:** Bump typescript from 5.9.3 to 7.0.2

- **deps:** Keep the TypeScript 6 compiler API for TypeScript 7

- **deps:** Bump uuid from 1.29.0 to 1.29.2 (#171)

- **deps:** Bump sha2 from 0.11.0 to 0.11.1 (#172)

- **deps:** Bump @apidevtools/json-schema-ref-parser

## [0.16.0] - 2026-11-09


### Added

- **cognition:** Add structured cognition protocol and consumers

- **cognition:** Add structured cognition protocol and consumers (#154)


### Changed

- **cognition:** Isolate projection identity mismatch vectors

- **toy-world:** Pass explicit assemble policy to adapter fixture

- **connect:** Drop the memory table size pin in the dispatch suite

- **release:** Drop the optional-dependency shape pin from the bump suite

- **memory:** Isolate conformance admission principals

- **cognition:** Extend timestamp parity fixture boundaries

- **cognition:** Pin shared timestamp parity boundaries

- **spoke-connect:** Isolate the cognition fail-closed pin arm

- **spoke-connect:** Drop incidental error wording pin

- **connect:** Compile C++ inclusion probe in both exception modes

- **connect:** Drop incidental diagnostic wording pins

- **connect:** Drop pre-existing dirty-source wording pin


### Documentation

- **cognition:** Fix Chinese data-model cognition anchor link

- **cognition:** State the frozen capability-denial split and current symbols

- **spoke-connect,memory-engine:** Align remote gating and measure test wording

- **spoke-operations:** Document distinct cognition reject helpers

- **spoke-operations:** Condense cognition reject helper rationale

- **spoke-operations:** Note shared cognition reject reason in helper comments

- **cognition:** Integrate intentional reject-shape rationale

- **cpp:** Clarify paired header LF pins

- Align release and native artifact contracts

- **knowledge:** Attribute the canonicalize pin to the library, not the demo

- Align Node runtime facts and toolchain prerequisites

- Describe Ed25519 backend selection as a runtime capability

- **release:** Integrate current runtime and prerequisite facts

- **knowledge:** Normalize connect metadata and responder scope

- **knowledge:** Attribute responder demo to the public factory

- **connect-ts:** State the probe contract instead of version-cutoff claims

- **connect:** Scope D10 enforcement wording and state exact probe and sidecar facts

- **connect:** Align enforcement and provenance descriptions


### Fixed

- **cognition:** Reject repeated carrier ids and inconsistent projections

- **cognition:** Enforce carrier and projection integrity

- **connect:** Route the host peer-manifest op and share the port capability map

- **connect:** Align remote capability routing and parity

- **cognition:** Scope projection record-id identity to carriers

- **cognition:** Preserve carrier-local identities in projections

- **tests:** Isolate conformance case principals

- **scope:** Keep explicit empty refinements through typed serving

- **scope:** Preserve optional-array presence through served requests

- **cognition:** Treat undefined content cognition as absence

- **cognition:** Accept omitted TypeScript Content members

- **cognition:** Reject grammar-invalid typed Scope cognition filters

- **cognition:** Validate typed Scope requirements at the shared boundary

- **release:** Refuse non-increasing version bumps

- **connect:** Verify C++ header provenance

- **cpp:** Preserve header provenance checkout bytes

- **cpp:** Include dependency crates in source identity

- **connect:** Integrate dependency-aware native source identity

- **schemas:** Pin mental MindDelta roots to the nine-field vocabulary

- **spoke-connect:** Fail closed on unreadable reflection pins

- **cognition:** Integrate fail-closed fixture pin coverage

- **cognition:** Integrate validation and fixture pin hardening

- **connect:** Compare non-callback C ABI record field types

- **connect:** Infer carrier field types without coercion

- **go:** Refresh Darwin native carriers

- **connect:** Refresh Swift carriers from verified CI artifact

- **connect:** Integrate guarded Swift carrier refresh

- Harden release readiness and refresh native carriers

- **kotlin:** Extend Gradle wrapper network timeout

- Stabilize Kotlin wrapper downloads

- **connect-capi:** Restore single-writer ABI report test invariant

- Preserve a single ABI report writer

- **connect:** Bind Swift artifacts to producer checkout

- **connect:** Verify delivered xcframework bytes before staging

- Verify Swift artifact producer and delivered bytes

- **release:** Align git-cliff fallback with root pin

- **packages:** **BREAKING:** Require Node >= 22 for published runtime packages

- Preflight shasum and parse gh download --dir in apply fixture

- **release:** Integrate runtime and tooling corrections

- **connect:** Refuse missing git-lfs in fail-fast preflight before any network or tree mutation

- **connect:** Integrate early prerequisites and knowledge corrections

- **release:** Complete maintenance and release readiness


### Internal

- Enforce Swift xcframework freshness

- **connect:** Integrate Swift freshness comparison

- **connect:** Integrate reviewed header provenance prerequisites

- **cpp:** Verify committed carrier provenance

- **connect:** Integrate per-carrier provenance verification

- **connect:** Integrate reviewed header-pair provenance

- **native:** Integrate ABI gates and header provenance

- **native:** Combine accepted source for carrier refresh

- Align maintenance with current dependencies

- **connect:** Refresh Go Darwin native libraries


### build

- **deps:** Bump glob from 13.0.6 to 14.0.3

- **connect:** Refresh C carriers from CI

- **connect:** Integrate refreshed C carriers

- **connect:** Integrate refreshed Go Darwin carriers

- **deps:** Bump @noble/ciphers from 2.2.0 to 2.4.0

- **deps:** Bump libp2p-identity from 0.3.0 to 0.3.1 (#155)

- **deps:** Bump futures from 0.3.33 to 0.3.34 (#160)

- **deps:** Bump sha2 from 0.10.9 to 0.11.0 (#158)

- **connect:** Refresh C carriers from CI

- **connect:** Integrate aligned C carriers

- **connect:** Refresh xcframework from CI artifact 42479247964

- **connect:** Integrate aligned Swift carrier

- **connect:** Integrate aligned Go carriers


### merge

- **release:** Integrate consumer node requirements

- **release:** Integrate artifact helper checks

- **docs:** Clarify demo ownership

## [0.15.2] - 2026-11-06


### Fixed

- **connect:** Include terminal metadata for unknown memory operations (#149)

- **ci:** Replace native artifact drift gates with smoke checks (#152)

## [0.15.1] - 2026-10-31


### Documentation

- Name the macos-15 runner in xcframework consumer docs


### Internal

- Move macOS lanes and FFI release build to macos-15 runners


### build

- **connect:** Refresh xcframework from CI artifact 41178801465

## [0.15.0] - 2026-10-30


### Added

- **schemas:** Add spoke-memory data models

- **schemas:** Add spoke-memory op wire schemas

- **schemas:** Generate spoke-memory TS/Rust types

- **operations:** Memory port trait and reject codes (rust)

- **operations:** Memory validators, grant coverage, digests (rust)

- **operations:** Memory port + validators (ts)

- **memory:** Spoke-memory crate skeleton

- **memory:** Classify and recall policy

- **memory:** Reflection basis and transfer policy

- **connect:** Memory dispatch rows and capability flags

- **connect:** Remote memory service and responder arms

- **connect:** Memory client adapters and golden vectors

- **memory:** Sqlite provider storage and low-complexity ops

- **memory:** Sqlite provider capture, candidates, records, recall

- **memory:** Sqlite provider profile and reflections

- **memory:** Sqlite provider transfer surfaces

- **memory:** Shared loopback memory host with transfer serving


### Changed

- **schemas:** Isolate the committed-with-error prohibition

- **memory:** Toy-world memory fixtures and scenarios

- **memory:** Conformance vectors and engine runner

- **schemas:** Pin chunk and polled-receipt type generation

- **memory:** Conformance interpreter and sqlite-provider run

- **memory:** Conformance directives, receipt eviction, and stage refs

- **memory:** Corpus interpreter loopback leg

- **schemas:** Poll a failed receipt through the receipts-get union

- **memory:** Count content and chunk sizes without transient buffers

- **connect:** Bind cursors fully and poll released receipts to terminal

- **connect:** Prove multi-receipt release polling through run_case

- **connect:** Pin non-BMP jcs keys and count test nonces

- **memory:** Typed fast path for recall per-record measure allocation

- **memory:** Assert fast-path wire bytes match direct typed serialization

- **memory:** Assert fast-path bytes equal the normalized path

- **memory:** Cover every measure vector with fast-path byte equality

- **memory:** Drop the self-comparison assertion from the measure test


### Documentation

- **memory:** Normative spoke-memory spec and ADR

- **memory:** Correct spec contract exceptions and registration counts

- **memory:** Scope chunk and capture limits precisely

- **memory:** Amend author-memory boundary statements

- **memory:** Public reference pages and nav

- **memory:** Fix principal import path and records-create wording

- **memory:** Reconcile staging receipts, freeze no-op, and affirmative wording

- **release:** List the three published crates

- Record the memory engine fixture placement

- Point memory provider guidance at the fixture engine

- Name @42ch/spoke-connect in pin lists and release shape

- **memory:** Correct section citations and byte count in recall comments


### Fixed

- **schemas:** Enforce content lifecycle and chunk extension round-trip

- **schemas:** Constrain memory op receipts, retry classes, and key bounds

- **schemas:** Constrain receipts-get polling to per-op receipt shapes

- **schemas:** Dedupe receipts-get per-op receipt branches via response schema refs

- **schemas:** Restore retry-class mapping enforcement and drop experiment file

- **schemas:** Allow unknown error codes with valid retry class; pin internal-error to retryable

- **schemas:** Guard codegen hoist names and require idempotency-key echo

- **schemas:** Require idempotency-key echo on pending and failed polled receipts

- **operations:** Enforce admin-only single-grant issuance and limit details (rust)

- **operations:** Bound grant issuance by earliest applicable admin expiry

- **operations:** Scope grant expiry bound to applicable admin grants

- **operations:** Accept combined record updates and fail closed on malformed grant timestamps

- **operations:** Tighten ts pagination, timestamp grammar, and expiry bounds

- **memory:** Measure recall budget over serialized content

- **memory:** Correct transfer digest, chunking, and translation semantics

- **memory:** Es6-correct number canonicalization via ryu

- **schemas:** Disambiguate candidate proposed-shape titles

- **connect:** Adapt to regenerated response types

- **memory:** Defer the ranked tail at the byte budget boundary

- **connect:** Optional memory face, typed port delegation, enforcing loopback host

- **connect:** Close fixture authorization and digest gaps

- **connect:** Enforce review space addressing and valid shared-coverage controls

- **schemas:** Make committed-receipt response types constructible

- **connect:** Per-op poll branches, adapter-exercised golden vectors, restored loopback coverage

- **connect:** Ts imports.stage adapter coverage and rust principal assertion

- **connect:** Memory deny classifications and uncertain timeout semantics

- **memory:** Correct recall overflow_record_id fixture semantics

- **memory:** Correct conformance corpus paths, drain barrier, and wire coverage

- **memory:** Make conformance barriers, staging, and replay deterministic

- **memory:** Corpus contract namespaces and deterministic classification case

- **memory:** Discriminating staleness proof, chunk idempotency, equivalent-state determinism

- **memory:** Reproducible matching basis and state-reset determinism

- **memory:** Snapshot-restore determinism and honest staleness coverage

- **memory:** Identity remap makes imported-staleness conclusive

- **memory:** Fail cooperative-provider policy violations

- **memory:** Require exact staged-report map keys

- **schemas:** Make grants-revoke revoked a boolean

- **schemas:** Make records-delete tombstoned a boolean

- **schemas:** Make imports-discard discarded a boolean

- **memory:** Emit the documented activate completion result

- **memory:** Close the sqlite conformance inconclusives

- **memory:** Provider clock and receipt identity, wire determinism repeat

- **memory:** Single receipt allocation and real recall page comparison

- **memory:** Scope foreign digest assertion to the active provider

- **toy-world:** Compare echoed computable through the Shared0 newtype

- **memory:** Normalize omitted extensions to {} before the bundle-digest check

- **connect:** Keep the admitted memory provider task alive past the serve budget

- **connect:** Apply the recall cursor offset before the page budget; keep get_receipt read-only

- **connect-ts:** Gate memory success payloads through SUCCESS_SHAPES

- **connect:** Adapt ffi manifest test to the shared ExtensionKey

- **connect:** Uncertain outcome on panic paths; runtime-derived test nonces

- **schemas:** Require idempotency_key on keyed receipt branches in TS output

- **memory:** Guard recall serialization and partition asymmetry

- **release:** Version the spoke-memory dependency for publish

- **memory:** Unify content byte measure on serialized content

- **memory:** Canonicalize explicit null in content byte measure

- **memory:** Measure recall budget over jcs canonical form

- **memory:** Canonicalize constructed null in the measure path

- **memory:** Measure partition frames per ordinal digit width

- **connect:** Bind ranking query into cursor and drive release via run_case

- **connect:** Answer non-string memory ops with a terminal invalid_input

- **memory:** Fail closed on unmeasurable content

- **memory:** Filter constructed nulls in recall measure

- **memory:** Measure the recall page budget over the emitted wire form


### Internal

- **merge:** Integrate p1-memory-wire-schemas

- **operations:** Drop residual self-counting assertion

- **merge:** Integrate p2-memory-operations

- **merge:** Integrate p3-memory-engine

- **merge:** Integrate p4-memory-connect

- **merge:** Integrate p5-memory-conformance

- **merge:** Integrate p5-memory-conformance (fixtures, vectors, sqlite provider)

- **merge:** Integrate p5-memory-conformance-b (interpreter directives, dual-provider fixes)

- **merge:** Integrate p5-loopback-leg (corpus interpreter loopback leg)

- **merge:** Integrate p5-memory-conformance-b plan QC fix wave

- **merge:** Integrate p5-memory-conformance-b QC fix round 2

- **merge:** Integrate p5-memory-conformance-b (interpreter directives, dual-provider fixes, QC fix rounds)

- **merge:** Integrate p6-memory-docs-release

- **merge:** Integrate PR #114 hotfixes (greptile findings + toy-world comparisons)

- **merge:** Integrate ffi ExtensionKey adaptation

- **merge:** Integrate Phase 5 hotfix round 2 (uncertain-on-panic, runtime nonces)

- **release:** Keep spoke-memory unpublished; the engine ships as the spoke-fixture-memory-engine fixture crate

- Test the spoke-fixture-memory-engine crate in the rust lane

- **codegen:** Format generated memory Rust with stable rustfmt and bound size

- Install rustfmt for codegen gate

- Detect Windows native artifact drift

- Harden windows drift gate against shallow clone and untracked files

- Exclude build provenance from the windows drift gate

- Gate windows native freshness on its build revision, not byte-reproducible output

- Read the committed native record for the windows freshness gate


### build

- **connect:** Refresh xcframework from CI artifact 40830800944

- **connect:** Refresh xcframework from CI artifact 40849346231

- Compile workspace consumers in verify-codegen

- **connect:** Refresh xcframework from CI artifact 40938599946

- Move the memory reference engine under fixtures/

- Reject malformed PyPI probe versions

- **connect:** Refresh win-x64 native artifacts from CI run 41014667415

- **deps:** Batch upgrade of 12 open Dependabot PRs (#133)

- **connect:** Refresh win-x64 native artifacts from CI run 41089498573

## [0.14.1] - 2026-09-22


### Documentation

- **spec:** Restore the js-libp2p evidence cell truncated by #110

- Document the LFS carriers and the unfiltered PR validation triggers

- **knowledge:** Record the unfiltered pull-request validation triggers

- **knowledge:** Drop the stale path-filter claims from the knowledge index

- **spec:** Complete connect dependency evidence


### Fixed

- **connect:** Pin the C contract header to LF and verify its provenance

- **connect:** Refresh Windows carrier provenance


### Internal

- Schedule every required check on every pull request

- **connect:** Keep the carrier refresh artifact flowing on provenance drift

- Run the connect identity proof on every pull request


### build

- **connect:** Track the C carrier dynamic libraries with git-lfs

## [0.14.0] - 2026-09-22


### Documentation

- **ops:** Document the optional ke-extraction in-process surface

- **ops:** Narrow the persistence claim and affirm ke-extraction prose

- **ops:** State entry_types and the provisional gate affirmatively

- **protocol:** Document the ke-* capability registry and ownership fields

- **protocol:** State the 21-file baseline schema subset

- **connect:** Bridge the ke-* gates and trim page-to-page restatement

- **ops:** Spell out the FullAdapter composition and end the extract sequence at the gate

- **knowledge:** Record the docs-site anchor and link discipline

- **protocol:** Identify the ten data objects and baseline data subset

- **home:** State ten data objects in the wire-dialect bullet

- Cover ke-extraction and ke-ownership across the integrator site (#109)


### Fixed

- **connect:** **BREAKING:** Upgrade libp2p to 0.57 and refresh native carriers (#110)


### Internal

- Skip matrix for docs-only changes

- **docs:** Cover all markdown changes

## [0.13.1] - 2026-09-18


### Added

- **connect-cpp:** Add the C++17 convenience value layer, core helpers and loopback

- **connect-cpp:** Add the callback bridges and the session wrappers

- **connect-cpp:** Add the multi-peer router wrapper and close out C++ coverage


### Documentation

- **connect:** Unify native-binding channel classification across SSOT and docs

- **site:** Surface the C/C++ git channel on entry surfaces

- **site:** Name the Windows import library in the quick-start C/C++ list

- **connect-cpp:** State one C++ counterpart invariant in the parity conclusion

- **connect-cpp:** Document the C++17 convenience layer with a runnable walkthrough

- **connect-cpp:** Point consumer READMEs at public destinations

- **connect-cpp:** Route walkthrough failures through the ordered close path

- **knowledge:** Record the C++ convenience-layer pattern


### Fixed

- **connect-cpp:** Pass /D_HAS_EXCEPTIONS=0 to the MSVC smoke argv

- **connect-cpp:** Require each smoke configuration's exact banner list

- **connect-cpp:** Split smoke banners on CRLF as well as LF

- **connect-cpp:** Import kFixtureLabel into the smoke's fixture-path helper


### Internal

- **connect-cpp:** Run the symbol-check self-test on the Windows lane

- **connect-cpp:** Add macOS smoke lane

- **connect-cpp:** Watch native carrier paths

## [0.13.0] - 2026-09-18


### Added

- **connect:** Remote extract op + ke-ownership gate (Rust library face)

- **spoke-connect-ts:** Remote extract op and ke-ownership gate (Task 2)

- **connect-ffi:** Expose the extract service face over FFI (T1)

- **connect-ffi:** Expose extract in all five generated bindings and refresh natives

- **demo:** Serve remote extraction and ownership fixtures from the demo host

- **demo:** Drive remote extraction and the ownership gate through the demo client

- **connect:** Expose the remote extract op and the ke-ownership gate end to end (#96)

- **connect:** Add the C/C++ native binding channel and clear the residual backlog (#100)


### Changed

- **security:** Cover PyPI probe package-name rejection

- **connect:** Pin F2 validation ordering rows

- **connect:** Pin F3 extract serving order (probe before decode)

- **spoke-connect-ts:** Pin ke remote parity rows for T3

- **spoke-connect-ts:** Pin malformed scope INVALID_INPUT without ke-ownership

- **spoke-connect-ts:** Capture response bytes in the extract canary case

- **spoke-connect-ts:** Pin extract probe-before-decode absent-service row

- **connect-ffi:** Prove the KE remote matrix in all five ports-loopback smokes

- **connect:** Raise invoke-timeout budgets above the dial handshake latency (#101)


### Documentation

- **knowledge:** Record CodeQL test-only crypto-alert dismissal pattern

- **connect:** Record the extract op and the ownership conjunct as shipped

- **connect:** Synchronize the FFI extract rows with the proved faces

- **connect:** Document remote extraction and the ownership gate

- **connect:** State the new connect surfaces affirmatively


### Fixed

- **deps:** Bump vitest to 4.1.11, fast-uri to 3.1.8, js-yaml to 4.3.2 (dependabot alerts)

- **security:** Harden release probe input, drop session id from example log; dismiss test-only crypto-value alerts

- **spoke-connect-ts:** Validate extract request before provider dispatch

- **spoke-connect-ts:** Validate declared Scope before provider dispatch

- **connect:** Decode a declared Scope once per port invoke

- **connect-ts:** Close qc2 TS parity findings for extract and scope validation

- **connect-smoke:** Widen the KE extract literal's interpolation delimiter (CS9007)

- **ts:** Align scope ownership order and tighten extract validation

- **release:** Derive the Cargo lockstep surfaces from workspace members (#103)

- **connect:** Make the xcframework bytes independent of the lockstep version (#105)


### Internal

- **docs:** Bump actions to node24 targets and pages actions to v5

- **connect:** Record the remote-face round - compound knowledge + roadmap delivery


### build

- **connect:** Refresh xcframework from CI artifact 35206197669

## [0.12.0] - 2026-09-17


### Added

- **schemas:** Add optional ke-ownership governance fields

- **operations:** Add ke-ownership helpers and viewpoint scope filtering

- **operations:** Add Rust ke-ownership helpers and viewpoint scope filtering

- **ops:** Add extract request/response wire schemas

- **operations:** Add TypeScript injected extraction surface

- **operations:** Add Rust injected extraction surface


### Changed

- **fixtures:** Add portable ke-ownership samples and viewpoint filter proof

- **fixtures:** Add portable extraction wire samples and host-local exercise


### Documentation

- **roadmap:** Record lockstep v0.11.0 + v0.11.1 releases

- **harness:** Keep only specs, knowledge, and AGENTS.md tracked (#91)

- **specs:** Add ke-ownership and ke-extraction capability ADRs

- **specs:** Calibrate data-model spec to ke-ownership ADR

- **specs:** Sync ke-ownership capability tables and helper semantics

- **specs:** Calibrate input-source vocabulary to ke-extraction ADR

- **specs:** Synchronize the optional ke-extraction capability, wire and library specs


### Fixed

- **codegen:** Keep opaque any-JSON fields opaque in generated TypeScript

- **connect:** Restore the pre-fix error path for a null tool-invoke payload

- **operations:** Treat an empty extraction method as absent in the extract response


### Internal

- **knowledge:** Compound round for the ke ownership/extraction axes

- **codegen:** Regenerate the extract closure for the merged knowledge-entry ownership fields


### build

- **connect:** Refresh xcframework from CI artifact 32123156220 (#90)

## [0.11.1] - 2026-08-18


### Fixed

- **release:** Post-v0.11.0 CI + publish follow-ups (#88)

## [0.11.0] - 2026-08-18


### Added

- **connect:** Tool FFI surfaces — reverse invoke + responder/tool-serving across five native bindings (#83)

- **connect:** ToolPort full-surface reconciliation + release/CI hardening round (#85)

- **connect:** Optional-port remote capability full-stack (library + FFI + five bindings + demo + docs) (#86)


### Internal

- Update gitignore

- Update

## [0.10.0] - 2026-08-14


### Added

- L5-mind capability (mind-axis) — MindState wire + modules dialects + validators


### Documentation

- Document l5-mind capability in READMEs (#80)

- **knowledge:** Precipitate mind-axis ops extraction gate

- **knowledge:** Align mind-axis ownership frontmatter with schema


### Fixed

- **connect:** Protocol_version_mismatch alignment + pnpm allowBuilds fix (#79)


### Internal

- Post-merge close record refinements (truthful outcome + reusable gotcha)

## [0.9.2] - 2026-08-07


### Added

- **examples:** Scaffold connect demo server with mock engine and adapter

- **examples:** Add connect responder host with spec-derived envelope auth

- **examples:** Add websocket transport, demo clis, and e2e gate

- **examples:** Merge connect integration demo (mock inference host + RemoteAdapter client)

- **connect:** Pass session-authenticated peer to invoke handler (additive InvokeHandlerV2)


### Changed

- **connect:** **BREAKING:** Remove mdns feature (explicit peering only)


### Documentation

- **roadmap:** Add connect integration demo and remote adapter tutorial slices

- **tutorials:** Add remote adapter integration tutorial

- **tutorials:** Add cn twin and sidebar entries for remote adapter tutorial

- **examples:** Fix connect-demo readme build set and link shipped tutorial

- **tutorials:** Fix cn wording, first-use glosses, and error-kind ellipsis

- **roadmap:** Mark connect demo + remote adapter tutorial delivered; add responder compound knowledge


### Fixed

- **examples:** Settle ws bind failure, add deny-path tests, and serve-loop logs

- **examples:** Close demo host connection on unparseable inbound frame

- **examples:** Latch closed on remote ws close so recv rejects promptly

- **connect:** Add missing invoke_handler_v2 field to README usage sample

## [0.9.1] - 2026-08-06


### Changed

- **connect:** Add TS-minted capability-token golden vector + drift guard

- **connect:** Verify TS-minted capability-token golden vector in Rust

- **connect:** Consolidate panic helper + cfg(test) injection split


### Documentation

- **connect:** Sync tracked specs, roadmap, and knowledge with current connect facts

- **connect:** State bidirectional capability-token golden-vector parity

- **connect:** Roadmap capability-token row to Done + knowledge SSOT model sync

- **connect:** Close binding Transport contract + feature-pair docs; polish residual doc items

- **connect:** Rework connect family for the RemoteAdapter era (EN)

- **connect:** Fix Rust adapter snippet + align version-mismatch row with shipped surface

- **connect:** CN twins for the connect family rework + glossary sync

- **connect:** Journey-ordered sidebar + anchor fixes + integrator-docs roadmap row

- **connect:** Fix QC findings — SpokeResult consumption, Dial triggers, smoke import, zh freeze, anchors

- Refresh connect publish facts and index GitNexus


### Fixed

- **connect:** Tighten golden-vector gate bounds + byte-identical drift guard

- **connect:** Contain FFI block_on panics with catch_unwind

- **connect:** Propagate smoke-host start panics as FfiError; thread-key panic injection

- **connect:** Binding artifact fixes for residual sweep task 2

- **ci:** Lockstep spoke-operations path dep for v0.9.0 release

- **connect:** Restore test fixture dev-dep; de-fixture ffi-smoke-host adapter for publish-safe smoke builds


### Internal

- **connect:** Cover capability-token family in golden-vector sync gate

- **connect:** Drop dead ffi helper and unused imports

- **docs:** Enforce fragment resolution + structural twin parity in docs gates

- Ignore local GitNexus skill install


### merge

- **main:** Sync v0.9.0 release state for task-5 CI repair

- **main:** Sync v0.9.0 release CI repairs

## [0.9.0] - 2026-08-06


### Added

- **connect:** Reject non-canonical base64url signatures

- **connect:** Add issuance-time validation to capability_token

- **connect:** Ship iOS slices in committed Swift xcframework + simulator smoke

- **connect:** Add Noise crypto primitives (X25519/HKDF/ChaCha20-Poly1305)

- **connect:** Add Noise XX handshake state machine

- **connect:** Add libp2p Noise framing + NoiseHandshakePayload

- **connect:** Expose opt-in ./noise subpath; add bundle-isolation gate

- **connect:** Add RemoteAdapter + Transport interface (TS)

- **connect:** Add RemoteAdapter + Transport (Rust parity)

- **connect:** **BREAKING:** Bind responder hello to initiator nonce (dial binding)

- **connect:** Protocol_version 2 envelope authentication + multi-peer routing design

- **connect:** Protocol v2 envelope-auth signature fields in wire schemas

- **connect:** TS envelope-auth authenticate/verify + sequence peek

- **connect:** Rust envelope-auth authenticate/verify + sequence peek

- **connect:** Envelope-auth golden vectors + sync gate

- **connect:** TS RemoteAdapter envelope-auth enforcement + loopback

- **connect:** Rust RemoteAdapter inbound envelope-auth verify + loopback host enforcement

- **connect:** TS multi-peer capability router + selection + BaselinePorts

- **connect:** Rust multi-peer capability router + selection + BaselinePorts parity

- **connect:** TS hostId empty-string default parity + surface handoff

- **connect:** Add cdylib-owned tokio runtime for FFI surface

- **connect:** Add foreign-callback Transport interface for FFI

- **connect:** Add sync RemoteAdapterFFI object over cdylib runtime

- **connect:** Complete FfiError mapping to full D7 surface

- **connect:** Regenerate Swift binding + add RemoteAdapterFFI loopback smoke

- **connect:** Regenerate Kotlin binding + add RemoteAdapterFFI loopback smoke

- **connect:** Regenerate Python binding + add RemoteAdapterFFI loopback smoke

- **connect:** Regenerate C# binding + RemoteAdapterFFI loopback smoke

- **connect:** Regenerate Go binding + RemoteAdapterFFI loopback smoke

- **connect:** Add sync MultiPeerRouterFFI over cdylib runtime

- **connect:** MultiPeerRouterFFI aggregation + lifecycle surface

- **connect:** Regenerate bindings for MultiPeerRouterFFI + multi-peer routing smoke


### Changed

- **connect:** Make non-canonical-sig mutation robust across sigs

- **connect:** Add rust-libp2p Noise XX golden-transcript interop

- **operations:** Migrate TS adapter ports + orchestrate to async

- **operations:** Migrate Rust adapter ports + orchestrate to async

- **operations:** Fmt async-trait test stubs

- **connect:** Add 5-field responder golden vector + TS↔Rust interop

- Drop dial-binding ffi.rs doc comments to restore uniffi metadata

- **connect:** Cast OpaqueJson auth inputs in envelope-auth tests

- **connect:** TS dual-peer loopback routing proof

- **connect:** QC wave-1 fixes for multi-peer router

- **connect:** Complete §6/§7 surface verification for multi-peer router


### Documentation

- **connect:** Replace Path A/B jargon with embedding vocabulary

- **connect:** Map Path A/B to consumer embedding vocabulary in SSOT

- **specs:** Refresh publish-state facts and refine TS↔Rust parity surface

- **connect:** Correct base64 0.22 strict-decode comment in verify_capability_token

- **connect:** Add canonical base64url signature rule to capability-token spec

- **tutorials:** Add install-and-first-entry and first-connect-session (EN+CN)

- **how-to:** Add implement-adapter and orchestrate-ops (EN+CN)

- **how-to:** Add connect-ts-client and connect-native-bindings (EN+CN)

- **how-to:** Add walk-toy-world reference adapter walkthrough (EN+CN)

- **reference:** Consolidate protocol, data-model, ops, connect field tables (EN+CN)

- **explanation:** Consolidate concepts and domain-profiles key statements (EN+CN)

- **nav:** Restructure sidebar and nav into Diátaxis quadrants (EN+CN)

- **index:** Rewrite hero + feature cards for Diátaxis framing; drop normative-refs section; fix README cross-links

- Remove old guide/, profiles/, connect/ trees after consolidation

- Drop spec links from kept quick-start/versioning pages; use external canonicals

- **reference:** Rename embedding-model table header on connect pages

- **connect:** Redirect stale native-bindings links to new how-to page

- **roadmap:** Drop tag/release/publish framing; keep functional points only

- **connect:** Record transport-adapter parity boundary; refresh roadmap up-next

- **connect:** Document iOS coverage of the Swift xcframework matrix

- **connect:** Record opt-in ./noise subpath in route spec + integrator how-to

- **connect:** Promote frozen Noise XX wire contract to tracked spec

- **connect:** Record connect identity proof CI gate

- **connect:** Note git-lfs tracking of the Swift xcframework static libs

- **connect:** Seed RemoteAdapter ADR + async-operations roadmap slice

- **operations:** Rewrite port-contract spec to async current-facts

- **operations:** Rewrite spec signature tables to async envelope

- Update consumer docs to async orchestrate/ports call shapes

- **connect:** Finalize RemoteAdapter ADR to current-facts

- **connect:** Finalize envelope-auth v2 normative section + checklist

- **connect:** Note envelope-auth FFI deferral in ffi.rs facade doc

- **connect:** Specs state envelope-auth enforcement as shipped fact (Task 4)

- **connect:** Multi-peer router integrator how-to EN + zh twin

- **connect:** Spec + roadmap state multi-peer surface as shipped fact

- **connect:** Roadmap shipped rows + affirmative multi-peer how-to (QC fix wave 1)

- **connect:** Record RemoteAdapterFFI binding facade surface

- **connect:** Sync specs, roadmap, integrator docs for native RemoteAdapter FFI


### Fixed

- **connect:** Cap peer_id decode length to prevent O(n²) DoS

- **connect:** Align swift build target-assert with nightly + ignore .swiftpm

- **connect:** Single-shot handshake finish; gate built dist shape

- **ci:** Fail-open connect-identity gate on path-filter error

- **deps:** Reconcile esbuild specifier in lockfile (>=0.28.1) to unbreak frozen-lockfile CI

- **deps:** Bump fast-uri/brace-expansion/postcss to clear Dependabot advisories

- **connect:** Make RemoteAdapter lifecycle methods private (encapsulation)

- **connect:** Validate RemoteAdapter success payload + error-path tests

- **connect:** Drop dead negotiated_capabilities field from Rust adapter

- **connect:** Harden RemoteAdapter state encapsulation + close-rejection handling

- **connect:** Close handler accepts thenable Transport.close() rejections

- **connect:** Reject responder hello without peer_nonce (fail-closed dial binding)

- **connect:** Catch synchronous Transport.close() throws in closeSession

- **connect:** Replace hard-coded test nonces with runtime-generated values

- **connect:** Envelope-auth v2 hardening — auth-before-advance, 86-char signatures, field-table sync

- **connect:** Invoke-request auth binding note + signature Type 86-char

- **connect:** Accept OpaqueJson auth on invoke-request verify + CoreError for bad verify key

- **connect:** Reject odd-length hex in golden sync gate

- **connect:** Sign remote-adapter outbound invoke requests

- **connect:** Verify invoke envelope auth before advancing inbound

- **connect:** Guard deferred sends against timeout + register connect-client pending before sign

- **connect:** Close session on skipped timed-out send (prevent sequence poisoning)

- **connect:** Graceful same-sequence duplicate handling + response-branch discriminator parity (P3)

- **connect:** QC wave 1 — outbound send serialization, crypto-verify kind, host gate + decode grace

- **connect:** Remove iteration-id reference from multi-peer-router doc comment

- **toy-world:** Add v2 signature to connect fixture envelopes

- **connect:** RemoteAdapterFFI close enters runtime; manifest error mapping; dedup loopback oracle

- **connect:** Correct pub(crate) and test-comment accuracy in FFI/oracle (QC S-003/S-004)

- **connect:** Gate smoke-host behind ffi-smoke-host; rebuild xcframework with remote-adapter

- **connect:** Build-connect-ffi includes remote-adapter; Kotlin README bindgen row

- **connect:** Ci.yml tests ffi,remote-adapter; binding READMEs feature-pair docs

- **connect:** Go darwin_amd64 + release dylib; fork patch SetTemplate.go; C# CI + binding docs ffi,remote-adapter

- **connect:** Roadmap pipe; framing docs; Go generator spec sync

- **connect:** How-to anchors; roadmap stale fact; Transport wording; D12 acceptance

- **connect:** Gate test_support oracle on remote-adapter (CI no-feature build)


### Internal

- **connect:** Gate connect identity proof in CI

- **iteration:** Close connect binding matrix + TS Noise + identity gate — compound round, roadmap update

- **lfs:** Track Swift xcframework static libs via git-lfs (forward-only)

- **lfs:** Convert committed Swift xcframework static libs to LFS pointers

- **connect:** Test remote-adapter feature in CI

- **iteration:** Close async-operations + RemoteAdapter bridge — compound round, roadmap update

- Build spoke-operations before spoke-connect dist smoke (remote-adapter dep)

- **iteration:** Compound — sync block-on-async FFI bridge knowledge doc

- Replace greptile submodule with npx skills add (check-pr, cli-review, greploop)

- **connect:** Add binding-regen drift check for Swift/Python generated sources


### build

- **connect:** Generalize Swift xcframework build to iOS target matrix

## [0.8.2] - 2026-08-03


### Added

- **connect:** Rename Kotlin Maven groupId to dev.42ch


### Changed

- **connect:** Consolidate golden hello vector into shared JSON SSOT


### Fixed

- **connect:** Include golden-hello fixture in C# PackageReference smoke

- **connect:** Use Link to place C# golden fixture under fixtures/ subdir

- **docs:** Derive site base from VitePress config in dead-link gate


### Internal

- **docs:** Add EN↔CN twin-parity check and dead-link gate

- **connect:** Wire golden-vector-sync gate into ci.yml

## [0.8.1] - 2026-08-03


### Fixed

- **release:** Correct Maven and PyPI action pins (#56)

## [0.8.0] - 2026-08-03


### Added

- **connect:** Publish 42ch.Spoke.Connect NuGet to GitHub Packages

- **connect:** Add vendored uniffi-bindgen-go 0.32 fork recipe

- **connect:** Add Go bindings and golden-parity smoke

- **connect:** Complete Go module layout and README

- **connect:** Merge Go spoke-connect module export

- **connect:** Add Python binding module and golden smoke

- **connect:** Add spoke-connect PyPI packaging layout

- **release:** Add publish-pypi Trusted Publishing job

- **connect:** Merge Python spoke-connect PyPI packaging

- **connect:** Add Swift SPM package with committed bindings and xcframework

- **connect:** Add Kotlin binding with post-generate patch and golden smoke

- **connect:** Add Kotlin Maven publish to GitHub Packages

- **connect:** Merge Swift SPM and Kotlin Maven packaging


### Documentation

- **readme:** Reframe for third-party integrators

- **connect:** Lock four-channel binding publish matrix

- **connect:** Align binding install prose with channel readiness

- **connect:** Update Go binding consumer docs

- **connect:** Document spoke-connect PyPI install path

- **specs:** Register Python PyPI in lockstep and publish SSOT

- **connect:** Mark Swift SPM and Kotlin Maven as landed

- **specs:** Add Kotlin Maven lockstep row and landed bindings

- **knowledge:** Compound Path B Kotlin Throwable message pattern

- **connect:** Add per-language package usage guides

- **connect:** Document Go linux/windows native staging

- **connect:** Tie Go natives to in-tree tag layout

- **connect:** Document Go linux/windows native replace staging

- **connect:** Document Go Windows DLL and NuGet native source


### Fixed

- **ci:** Pin csharp-connect actions and smoke via PackageReference

- **connect:** Align Go import path and dylib @rpath install names

- **connect:** Use manylinux wheel tag and pre-publish verify

- **connect:** Avoid duplicate JNA natives in Kotlin jar

- **ci:** Pin Gradle 9.6.1 for publish-maven

- **connect:** Align Python wheel tag with ubuntu-22.04 glibc floor


### Internal

- **connect:** Drop Python pycache from binding tree

## [0.7.1] - 2026-08-03


### Changed

- **connect:** Rename npm package @42ch/spoke-connect-ts -> @42ch/spoke-connect


### Documentation

- **connect:** Update READMEs for published @42ch/spoke-connect + spoke-connect

- **connect:** Update crate README + lib.rs — published, not workspace-private (Greptile P2)


### Fixed

- **docs:** Override vite to ^6.4.3 — clear Dependabot dev-server advisories

- **connect-ts:** Tsconfig paths for self-import — resolve src, not dist (CI typecheck)

- **connect-ts:** Vitest alias for self-import + exports->dist (CI typecheck+test pass)

- **connect-ts:** Reorder vitest alias — /node before bare name (prefix match)


### Internal

- **release:** Publish @42ch/spoke-connect + spoke-connect via release.yml (Stage 1+2)

## [0.7.0] - 2026-08-03


### Added

- **schemas:** Spoke-connect interaction wire family and Rust libp2p spike (#37)

- **connect:** Add pure session core with golden vectors

- **connect-ts:** Add workspace-private TS connect package foundation

- **connect-ts:** Add one-JSON-per-message WebSocket framing

- **connect-ts:** Port pure session-core guards from Rust core

- **connect-ts:** Add minimal WebSocket connect client and two-node interop test

- **connect-ts:** Wire package into root CI gates and lockstep versioning

- **spoke-connect:** Uniffi Swift-first sync-core binding surface

- **spoke-connect:** Export is_allowlisted through uniffi facade

- **connect:** Capability-token issue/verify core rules

- **connect:** Capability-token challenge/response and invoke auth gate

- **connect:** Mdns same-LAN discovery behind non-default feature

- **connect-ts:** Declare exports map and publish metadata (published-shape prep)

- **connect-ts:** Port capability-token auth for Rust parity

- **connect-ts:** TokenAuthorizesOp + proof-shape guard + TS/Rust parity rule

- **connect:** Land C# binding + golden smoke via vendored uniffi-bindgen-cs fork

- **docs:** Add VitePress EN root + zh CN locale infrastructure


### Changed

- **connect:** Cut transport over to the pure session core

- **connect-ts:** Source PROTOCOL_VERSION from core version module

- **connect-ts:** Use schema-conformant manifests for wire tests

- **spoke-connect:** Add Swift smoke asserting golden parity for the uniffi facade

- **spoke-connect:** Fix rustfmt drift in golden canonical bytes test

- **spoke-connect:** Rustfmt the malformed-hello test

- **connect:** Disable mdns autodial in two-node exchange tests

- **connect:** Deterministic mdns auth-interplay and helper coverage

- **connect:** Document mdns default-feature tripwire guard

- **connect-ts:** Smoke-test both package exports map subpaths


### Documentation

- **roadmap:** Remove non-repo and release-process entries; keep functional delivery history

- **roadmap:** Restore integrator docs site (GitHub Pages) as planned slice

- **knowledge:** Fix schema count in codegen-pipeline index

- **specs:** Connect embedding, identity binding, and ops dispatch contract

- **specs:** Spell multihash wire bytes for connect peer_id

- **schemas:** Document connect peer_id Ed25519 PeerId derivation

- **connect:** Record binding facade decision and target-language matrix

- **connect:** Tighten core purity docs, spec cross-refs, and golden-vector notes

- **connect:** Lock pure-TS-minimal TS route with identity proof

- **connect:** Soften informative TS-route wording for QC nits

- **knowledge:** Fix register in connect spike patterns

- **connect-ts:** Add first-slice package README

- **connect-ts:** State scope affirmatively in README

- **connect-ts:** State engine floor and affirm scope in README

- **specs:** List connect-ts package in lockstep surface table

- **spoke-connect:** Mark Swift sync-core binding skeleton as landed

- **spoke-connect:** Warn about default-build cdylib clobber in swift smoke

- **connect:** Normative capability-token auth method

- **connect:** Capability-token auth usage, spec cosmetics, CONCEPTS entry

- **connect:** Capability-token docs hygiene — usage block, session-grant lifetime, provider contract

- **agents:** Standardize local Rust toolchain on nightly

- **agents:** Honor -Zno-embed-metadata via nightly, forbid flag-clearing workarounds

- **connect:** MDNS discovery section — feature usage, autodial, bounds

- **connect:** MDNS dial scheduling and amplification boundary

- **connect:** Fix discovery spec link; affirmative mDNS wording

- **connect:** Fix spec relative links in crate README

- **connect:** Fix remaining spec relative links in crate README

- **connect:** Affirmative register pass on crate README

- **connect:** Align toolchain guidance with nightly convention

- **roadmap:** Confirm pure-TS path for TS SDK; reorder uniffi binding targets (C#, Go, Python, Swift, Kotlin)

- **roadmap:** Track libp2p transitive vulnerability revisit on ecosystem bump

- Fix stale publish and binding-matrix statements

- **connect:** Defer C# binding, record T1 version-gap verdict

- **roadmap:** Mark C# uniffi bindings deferred pending bindgen-cs uniffi 0.32

- **connect:** List TokenInvalid in Swift CoreError mapping

- **connect:** Fix broken links and clarify C# deferred state

- **connect:** Add publish strategy decision record and roadmap Stage 1 row

- **connect-ts:** Update usage to subpath imports and add publish guidance

- **connect:** Finalize evaluation evidence and Stage 1 steps in publish strategy

- **connect:** Mandate dist build and packed-tarball smokes for Stage 1

- **connect-ts:** Point publish guidance at strategy and add transition note

- **site:** Fill home and guide pages with SSOT-linked summaries

- **site:** Fill profile, connect, and package pages with SSOT-linked summaries

- **site:** Trim homepage to hero, CTAs, and SSOT links

- **readme:** Add pointer to integrator docs site

- **versioning:** Publish on every tag without -rc. prerelease segment

- **site:** Pin es2020 build target and record vite advisory disposition

- **readme:** Add local docs command and published Pages URL

- **site:** State current facts affirmatively across register

- **contributing:** Document integrator docs site workflow

- **roadmap:** Slim Now and schedule docs EN+CN i18n

- **modules:** Demote pack catalog from ModuleMap

- **knowledge:** Align companion-fixture index after pack sample removal

- **specs:** Corpus hygiene — fix anchor rot, state docs-site URL as current fact, tighten ts-route framing

- **i18n:** CN translations — guide and profiles pages

- **i18n:** CN translations — connect, packages, release pages

- **roadmap:** Reflect final TS parity + C# smoke coverage after Phase 5 hardening


### Fixed

- **connect:** Drop dead CoreError::NotAllowlisted variant and map arm

- **connect:** Gate inbound invokes on negotiated capabilities

- **connect:** Suppress CodeQL hard-coded-nonce alerts on golden fixtures

- **connect:** Dispatch product ops through configurable capability map

- **connect:** Restructure golden nonce fixtures for Rust CodeQL

- **connect:** Build golden nonce at runtime for CodeQL

- **connect-ts:** Assert Ed25519 WebCrypto probe contract directly

- **connect-ts:** Fail fast on handshake failure and keep invoke promise-only

- **connect-ts:** Close socket on dial failure and fail fast on malformed frames

- **connect-ts:** Mark OutboundSequence.setNext as test-only internal

- **spoke-connect:** Recover poisoned ffi locks and cover malformed hello verify

- **connect:** Clear pending challenge slot on auth outbound failure

- **connect:** Mdns review fixes — bounded candidates, passive example autodial

- **connect:** Auto-dial slot fairness — explicit preemption, slot-free retry

- **connect:** Run mdns behaviour construction tests in a tokio runtime

- **connect:** Bind pending connects only to the dial that originated them

- **docs:** Align guide, release, profile, and connect pages with SSOT wording

- **connect-ts:** QC tri fixes — proof-shape u64 parity, canonical sig, sign/return consistency, base58 cap, golden vector

- **connect:** C# binding review fixes — README apply path, roadmap, rename decision record

- **connect:** C# binding QC fixes — smoke coverage, locked regen, gitignore clone, roadmap

- **connect-ts:** Validate capability-token claims at issuance (Greptile P2)

- **connect-ts:** Issuance current-time check — reject already-expired/future-iat claims (Greptile)


### Internal

- **harness:** Ignore status-write lock file

- **iteration:** Close spoke-connect multi-language pre-design — compound round, roadmap update

- **connect-ts:** Align engines floor and correct WebCrypto comments

- **connect-ts:** Typecheck the package in CI

- Build and test spoke-connect ffi feature on ubuntu

- **connect:** Test spoke-connect with mdns feature in rust job

- **iteration:** Close spoke-connect multi-language SDK start — compound round, roadmap update

- Advanced CodeQL setup — rust + js/ts + actions, exclude swift smoke

- Rename CodeQL workflow to avoid default-setup name collision

- Restructure CodeQL workflow to canonical starter form

- Pin CodeQL workflow actions to immutable SHAs

- Remove custom CodeQL workflow, rely on GitHub default setup

- **docs:** Add GitHub Pages build and deploy workflow

- **docs:** Rebuild docs when lockfile changes

- **docs:** Make Pages deploy latest-wins with workflow-level concurrency

- **docs:** Ref-scope concurrency and restore main-only deploy group

- **iteration:** Close spoke-connect multi-language deepening — compound round, roadmap update

- **fixtures:** Drop redundant Knowledge Pack companion sample

- **connect:** Vendor C# bindgen fork patch retargeted to uniffi 0.32


### build

- **docs:** Scaffold VitePress site under docs/

## [0.6.1] - 2026-07-30


### Added

- **operations:** Add InternalError 500-class reject code


### Changed

- **operations:** Cover INTERNAL_ERROR in envelope round-trips

## [0.6.0] - 2026-07-30


### Added

- **schemas:** Add optional extensions to Scope (product query metadata)

- **schemas:** Add optional capability-flagged modules (ModuleMap) to KnowledgeEntry + AssemblePacket

- **operations:** Add module map merge/preserve helpers + narrative-modules capability


### Changed

- **operations:** Assert Scope.extensions preserved and ignored by matchers

- **toy-world:** Scope extensions conformance sample

- **toy-world:** Narrative Knowledge Pack companion fixture (proposed modules)

- **schemas:** Smoke-test canonical Scope::builder() + extensions round-trip


### Documentation

- **roadmap:** Plan naming triad, Scope.extensions, lore/pack handbooks

- **specs:** Add core/modules/extensions naming triad ADR

- **concepts:** Add Modules (proposed) concept + triad ADR cross-link

- **specs:** Document optional Scope.extensions (product query metadata)

- **specs:** Add lore-activation Domain Profile handbook (proposed modules.activation)

- **concepts:** Cross-link lore-activation Domain Profile handbook

- **specs:** Lore-activation handbook discoverability + robust pack forward-ref

- **specs:** Add Narrative Knowledge Pack handbook + Seed/Pool pattern

- **specs:** Fix Knowledge Pack illustrative example accuracy (schema_version, entry_type, modules placement)

- **knowledge:** Document Rust Builder as non-breaking construction path

- **knowledge:** **BREAKING:** Classify Scope.extensions as 0.x Rust-source breaking change

- **roadmap:** Schedule Phase A close — assemble recipes + capability-flagged modules

- **specs:** Add AssemblePacket module recipes (placement + activation_trace)

- **concepts:** Cross-link AssemblePacket module recipes handbook

- **specs:** Mark modules shipped (capability-flagged) across ADR/CONCEPTS/handbooks/ops

- **specs:** Align lore-activation labels to shipped capability-flagged modules


### Fixed

- **docs:** Correct Scope builder migration to try_into() + lock full chain in smoke test


### Internal

- **harness:** Ignore .mstar/references/ (process research)

## [0.5.0] - 2026-07-29


### Added

- **schemas:** Add optional revision to Relation wire

- **operations:** RelationPort OCC parity + relation error codes

- **operations:** OrchestrateRelate deep OCC integration + relate gate

- **toy-world:** Upgrade RelationPort to OCC-aware get/put with dual-language tests


### Changed

- **operations:** Assert RELATION_ALREADY_EXISTS on relate create path


### Documentation

- **specs:** Normative persisted-entity OCC parity guardrail for Relation

- **knowledge:** Relation OCC parity + generalize persisted-entity OCC note

- **knowledge:** Relation-occ-parity current facts only

- **roadmap:** Record Relation OCC parity as delivered capability

- **operations:** Document RelationPort revision assignment


### Fixed

- **operations:** Relate gate explicit mode + implicit-path errors

## [0.4.1] - 2026-07-28


### Added

- **fixtures:** Add Harbor ordered moment beat chain

- **operations:** Add timeline sequence pure helpers

- **operations:** Add Rust timeline sequence helpers


### Documentation

- **agents:** Require Conventional Commits for changelog generation

- **readme:** Document adapter ports and orchestrate* integrator path

- **specs:** Add narrative-structure Domain Profile for Beat assist


### Fixed

- **specs:** Correct Harbor fixture and ops helper claims in narrative profile

- **operations:** Align precedes linked-set and UTF-8 tie-break

- **operations:** Replace node:buffer UTF-8 compare with TextEncoder

- **operations:** Reject duplicate input ids and self-loop precedes


### Internal

- **iteration:** Close beat-assist slice — compound and roadmap

## [0.4.0] - 2026-07-27


### Added

- **toy-world:** Add HostCapabilityManifest JSON fixtures


### Changed

- **toy-world:** Cover peer manifest normalization edge cases


### Documentation

- **toy-world:** State host manifest facts affirmatively


### Fixed

- **operations:** UTF-8 byte order peer sort in orchestrate tests

- **toy-world:** Return defensive HostCapabilityManifest copies


### Internal

- **docs:** Close host-capability collaboration compound and roadmap.

## [0.3.0] - 2026-07-27


### Added

- **operations:** Add adapter port interfaces and CAPABILITY_PORT_MISSING

- **operations:** Add baseline injection orchestration with in-memory mocks

- **operations:** Add optional computable and fork orchestration

- **operations:** Add Rust adapter ports and injection orchestration


### Changed

- **operations:** Add adapter TS/Rust parity export checklist


### Documentation

- **specs:** Lock adapter interface and injection orchestration contracts

- **specs:** Add capability matrix to adapter interfaces section

- **specs:** Add injection orchestration cross-links and acceptance

- **specs:** Address QC findings for check orchestration contract

- Sync adapter interface protocol across strategy and ops READMEs

- **protocol:** Lock Adapter aliases and toy-world example path

- **roadmap:** State Adapter aliases delivery affirmatively

- **roadmap:** Drop in-repo adapters/* from scope

- Clear Up next queue and drop registry version badges


### Fixed

- **operations:** Merge check rules by rule_id; gate promote on stored state

- **operations:** Harden promote OCC with stored-based revision and adapter CAS contract

- **operations:** Require expectedBaseRevision on putKnowledgeEntry for adapter OCC

- **release:** Include spoke-fixture-toy-world in Cargo.lock bump rewrite

- **toy-world:** Echo empty computable and reject project error fixtures

- Parse README release badge URLs instead of substring match


### Internal

- **iteration:** Close adapter-interfaces slice — compound round, roadmap update

- **iteration:** Close adapter aliases and toy-world examples

## [0.2.0] - 2026-07-26


### Added

- **schema:** Close KnowledgeEntry body with BodyAttribute traits

- **spoke-operations:** Add body attribute read helpers

- **spoke-operations:** Add Rust body attribute read helpers


### Changed

- **fixtures:** Add BodyAttribute traits to Mira KB sample


### Documentation

- Lock closed L2 body and BodyAttribute trait contract

- **roadmap:** Note release bump-test harden in Now

- Align tracked results with closed L2 body wire

- **spoke-operations:** Document body attribute read helpers


### Fixed

- **release:** Make bump-version tests independent of live SemVer

- **release:** Derive refuse/drift SemVer from fixture version

## [0.1.1] - 2026-07-25


### Added

- **schema:** Add OpaqueJson ref for ComputableLogChange fields


### Changed

- **release:** Add lockstep assert and bump unit tests


### Documentation

- **protocol:** Lock CI/codegen harden contracts and consumer docs

- **readme:** Drop hardcoded lockstep version literals

- **schemas:** Refresh OpaqueJson type-test header comment

- **codegen:** Document Rust typify duplication strategy A


### Fixed

- **release:** Resolve RELEASE_TAG from inputs.tag on workflow_call

- **release:** Unblock npm OIDC by dropping setup-node registry-url

- **release:** Top-level release.yml for Trusted Publishing OIDC

- **release:** Keep verify/publish running when tag job is skipped


### Internal

- **codegen:** Regenerate OpaqueJson as unknown JSON value

- **roadmap:** Close CI/codegen harden and refresh codegen knowledge


## [0.1.0] - 2026-07-25


### Added

- **schemas:** Add v0.1 JSON Schema SSOT (17 files)

- **codegen:** Add spoke-schema TS/Rust codegen pipeline

- **operations:** Add @42ch/spoke-operations package with four helper families

- **schemas:** Add Rule and Event wire shapes with codegen

- **schemas:** Wire error-envelope on all ops responses + shared Scope

- **spoke-operations:** Add OCC, Keyblock status, uniqueness helpers

- **spoke-operations:** Add Scope, upsert/relate gates, error map; fix uniqueness R1

- **fixtures:** Add Mira at Harbor toy-world graph with AJV CI validation

- **fixtures:** Relocate toy-world AJV harness out of spoke-operations

- **schema:** Add l2-computable body fields and Moment log carrier

- **fixtures:** Add l2-computable toy-world samples

- **schemas:** Add project/compute optional op wire schemas

- **operations:** Add l2-computable validators and op fixtures

- **schemas:** Add optional l5-fork TimelineEvent and Scope fields

- **fixtures:** Add Fork-aware toy-world TimelineEvent sample

- **release:** Add git-cliff CHANGELOG and notes extractor


### Changed

- **schemas:** Rename Keyblock→KnowledgeEntry and Event→TimelineEvent

- **operations:** Rename Keyblock API to KnowledgeEntry vocabulary

- **schemas:** Rename block_type fields to entry_type

- Rename block_type to entry_type across codegen and ops

- **wire:** Rename knowledge_entry_id fields to entry_id


### Documentation

- **specs:** Require GitHub Actions CI gate for v0.1

- **roadmap:** Add durable dual-surface + nine-layer roadmap

- **specs:** Finalize v0.1 normative specs and greenfield stubs

- **adapters:** Document deferred nexus/creader mapping placeholders

- Document CI required checks for v0.1

- **readme:** Add twin consumer READMEs for integrators

- Keep READMEs human-facing; move agent boundaries to AGENTS.md

- **spec:** Fix L7 operations helpers in layers matrix

- **spec:** Clarify target wire vs committed schemas for QC

- **schemas:** Update checklist and counts to 19 files

- Ban iteration ids from git-shared records

- Extend iteration-id ban to commits and PR prose

- **protocol:** Clarify fixture harness ownership boundary

- Mark operations deepen and fixtures delivered

- **knowledge:** Fix fixture harness file names in pattern

- **roadmap:** Reshape into Now / Up next / Done project plan

- **protocol:** Lock KnowledgeEntry and TimelineEvent terminology

- **fixtures:** Align toy-world and surface docs to KnowledgeEntry vocabulary

- **roadmap:** Mark terminology delivered on main

- **knowledge:** Note entry_type rename in flight for Block* fields

- **spec:** Sync canvas coverage to entry_type vocab and ops inventory

- Keep long-term knowledge and specs fact-only

- Protocol-only CONCEPTS; facts-only rule in AGENTS

- **spec:** Lock optional Computable capability contracts

- **protocol:** Lock optional l5-fork TimelineEvent wire semantics

- Add README status badges and doc nav links

- **protocol:** Lock unified CI and tag version release policy

- **protocol:** Align release policy Related and roadmap wording

- **protocol:** Align release CI SSOT with four verify jobs

- Document SPOKE version release flow


### Fixed

- **schemas:** Enforce assemble-response packet XOR error

- **operations:** Harden malformed-input guards per QC review

- **spoke-operations:** Validate block_type and deep-copy extension merges

- **codegen:** Export titled oneOf schemas by title only in Rust

- **security:** Pin CI Actions and bump esbuild past CVE range

- **spoke-operations:** Address QC warnings on upsert, relate, error map

- **spoke-operations:** Unblock ci:typescript for fixture test harness

- **ci:** Run toy-world fixture tests before operations build

- **operations:** Guard null/undefined changes in validateComputableLogEntry

- **operations:** Align logged_at validation with date-time schema intent

- **operations:** Honor Scope.fork_id in timelineEventMatchesScope

- **ci:** Run lockstep assert via node in release workflow

- **release:** Defer annotated tag until after version bump commit

- **release:** Anchor README badge regex for CodeQL

- **ci:** Verify release tag matches package version

- **release:** Avoid hostname regex for README badge parse


### Internal

- **v0.1:** Lock iteration-start — SPOKE protocol bootstrap harness

- **harness:** Move specs under .mstar and ignore process paths

- Add CLAUDE.md pointer to AGENTS.md

- Add verify-codegen GitHub Actions workflow

- Add typescript and rust package health jobs

- **iteration:** Close v0.1 — compound codegen knowledge + roadmap

- Run spoke-operations typecheck and tests in typescript job

- Rename spoke-schema packages to spoke-schemas

- **codegen:** Assert schema file count in verify-codegen

- **iteration:** Close fixture-boundary slice — compound codegen verify note

- **codegen:** Regenerate TS/Rust types for KnowledgeEntry rename

- **iteration:** Close terminology slice — compound vocabulary note

- **iteration:** Close entry-type rename slice — compound + roadmap

- **codegen:** Regenerate after entry_type vocab description sync

- **iteration:** Close Computable slice — compound and roadmap

- Assert lockstep package versions

- Add tag-triggered GitHub Release workflow

- Use CHANGELOG section for GitHub Release body

## [0.1.0-alpha.2] - 2026-07-25

### Fixed

- **npm:** Publish dist-only package tarballs with package READMEs (omit `src/`)

## [0.1.0-alpha.1] - 2026-07-25


### Added

- **rust-ops:** Add spoke-operations crate with first-slice helpers

- **spoke-operations:** Add OCC and KnowledgeEntry lifecycle helpers

- **spoke-operations:** Add scope, upsert, and relate helpers

- **spoke-operations:** Add error envelope and computable validators


### Documentation

- **release:** Mirror npm/crates partial-failure note in README_CN

- **protocol:** Lock Rust spoke-operations crate contract

- **spec:** Record Rust deepen and computable parity

- **spec:** Realign Hard In/Out Out column

- **spec:** Clarify Rust export parity vs TS index

- Add Rust spoke-operations consumer pin surfaces

- **knowledge:** Crystallize Rust spoke-operations parity patterns


### Fixed

- **release:** Rc tag assert and registry publish hygiene

- **release:** Align Cargo repository URL with GitHub remote

- **release:** Reject lightweight tags in release verify

- **rust-ops:** Wire body snippet path and revision validation

- **rust-ops:** Assemble body validation and reject-code doc count

- **release:** Pin spoke-schemas version for ops publish

- **spoke-operations:** Address PR review parity and OCC safety

- **deps:** Bump brace-expansion to >=5.0.8 for GHSA-mh99-v99m-4gvg


### Internal

- Publish npm packages and spoke-schemas crate on release tags

- Run spoke-operations tests in rust verify jobs

- Publish spoke-operations crate after spoke-schemas


### build

- Mark consumer packages publishable to npm and crates.io


### release

- Assert spoke-operations in lockstep surfaces

