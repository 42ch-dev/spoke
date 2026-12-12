---
title: 实现 Adapter
---

# 实现 Adapter（Implement an adapter）

你的产品通过在一个 adapter 类型上实现**所声明能力对应的 port 族**、再调用操作库中匹配的 `orchestrate*` 入口来「说 SPOKE」。adapter 是产品存储与 I/O 接触协议的唯一点 —— 每次读写都流经它，而每条协议规则都在持久化之前由库执行。

<img class="diagram-light" alt="orchestratePromote 加载状态、运行门控并通过 adapter port 持久化" src="/diagrams/adapter-promote.light.svg">
<img class="diagram-dark" alt="orchestratePromote 加载状态、运行门控并通过 adapter port 持久化" src="/diagrams/adapter-promote.dark.svg">

## 1. 选择你的能力等级

adapter port 类型按能力切片。选择与你的主机所声明能力匹配的组合别名：

| 能力标志 | 需要实现的 ports | 组合别名 |
|----------|------------------|----------|
| `spoke-baseline` | `KnowledgeEntryPort`、`KnowledgeQueryPort`、`RelationPort`、`ScopeQueryPort`、`FindingPort`、`RuleQueryPort`、`HostManifestPort` | `BaselineAdapter` |
| `spoke-knowledge` | 独立的 `ScopedKnowledgePort`，外加用于 connect 服务的逐对等节点作用域准入 | 无 —— 作为响应方的知识面挂载 |
| `spoke-baseline` + `l2-computable` | 基线 + `ComputablePort` | `ComputableAdapter` |
| `spoke-baseline` + `l5-fork` | 基线 + `ForkTimelineQueryPort` | `ForkAdapter` |
| `spoke-baseline` + `ke-extraction` | 独立的 `ExtractionPort` | 无 —— 该 port 直接传给 `orchestrateExtract` |
| `spoke-baseline` + `spoke-memory` | 独立的 `MemoryPort`（外加 `MemoryPorts` 探测） | 无 —— 该 port 即你的提供方边界与 connect 服务接缝入口 |
| `spoke-baseline` + `spoke-history` | 独立的 `HistoryPort`（外加 `HistoryPorts` 探测） | 无 —— 该 port 即你的提供方边界与 connect 服务接缝入口 |
| `spoke-baseline` + `spoke-knowledge-adoption` | 独立的 `AdoptionPort`（外加 `AdoptionPorts` 探测）；connect 还要求 `spoke-knowledge` | 无 —— 由你的服务层直接调用该 port |
| `spoke-baseline` + `spoke-knowledge-view` | 独立的 `KnowledgeViewPort`（外加 `KnowledgeViewPorts` 探测）；`knowledge.hydrate` 另需 `KnowledgeHydrationPort`（外加 `KnowledgeHydrationPorts` 探测） | 无 —— 承载 L0/L1 section catalog 与 L2 固定 span |
| `spoke-baseline` + `l2-computable` + `l5-fork` | 完整组合 | `FullAdapter` |

这些别名与 `BaselinePorts` / `ComputablePorts` / `ForkPorts` / `FullPorts` 命名相同的 port 交集。从操作包导入：

```ts
import type {
  BaselineAdapter,
  ComputableAdapter,
  ForkAdapter,
  FullAdapter,
  KnowledgeEntryPort,
  KnowledgeQueryPort,
  ScopedKnowledgePort,
  RelationPort,
  ScopeQueryPort,
  FindingPort,
  RuleQueryPort,
  HostManifestPort,
  ComputablePort,
  ForkTimelineQueryPort,
  ExtractionPort,
  MemoryPort,
  MemoryPorts,
  HistoryPort,
  HistoryPorts,
  AdoptionPort,
  AdoptionPorts,
  KnowledgeViewPort,
  KnowledgeViewPorts,
  KnowledgeHydrationPort,
  KnowledgeHydrationPorts,
} from "@42ch/spoke-operations";
```

## 2. 实现各 port

port 方法在规范面上是异步的：TypeScript 方法返回 `Promise<SpokeResult<T>>`，Rust trait 声明 `async fn …(&self, …) -> SpokeResult<T>` —— 编排器会 `await` 每一次调用。

### KnowledgeEntryPort —— 条目持久化

```ts
getKnowledgeEntry(entryId: string): Promise<SpokeResult<KnowledgeEntry>>;
putKnowledgeEntry(
  entry: KnowledgeEntry,
  expectedBaseRevision: number | null,
): Promise<SpokeResult<KnowledgeEntry>>;
```

`putKnowledgeEntry` 受乐观并发控制：`expectedBaseRevision: null` 表示条目必须不存在（创建）；非 null 值表示存储中的当前修订号必须等于该值（更新）。否则以 `STORED_REVISION_STALE` 或 `REVISION_CONFLICT` 拒绝。要实现真正的并发安全，请在 adapter 中实现原子 compare-and-put（CAS）—— 库本身保持无 I/O。

### RelationPort —— 关系持久化

```ts
getRelation(relationId: string): Promise<SpokeResult<Relation>>;
putRelation(
  relation: Relation,
  expectedBaseRevision: number | null,
): Promise<SpokeResult<Relation>>;
```

修订号分配由 adapter 负责：创建时（`expectedBaseRevision: null`）初始化 `revision = 1`；接受更新时持久化 `revision = stored + 1`。返回的 Relation 携带已分配的修订号 —— 调用方无需自行设置。

### KnowledgeQueryPort —— check/assemble 的知识读取

```ts
listKnowledgeEntries(scope: Scope): Promise<SpokeResult<KnowledgeEntry[]>>;
```

### ScopeQueryPort —— check/assemble 的时间轴读取

```ts
listTimelineEvents(scope: Scope): Promise<SpokeResult<TimelineEvent[]>>;
```

编排器通过这两个 port 加载作用域数据，再应用作用域过滤辅助函数（`filterKnowledgeEntriesByScope`、`filterTimelineEventsByScope`）收窄到请求的 `entry_ids` / `entry_types` / `timeline_scale` 细化条件。

### ScopedKnowledgePort —— 经准入的 connect 知识服务

```ts
getScopedKnowledgeEntry(scope: Scope, entryId: string): Promise<SpokeResult<KnowledgeEntry>>;
putScopedKnowledgeEntry(
  scope: Scope,
  entry: KnowledgeEntry,
  expectedBaseRevision: number | null,
): Promise<SpokeResult<KnowledgeEntry>>;
listScopedKnowledgeEntries(scope: Scope): Promise<SpokeResult<KnowledgeEntry[]>>;
```

把该独立 port 挂到响应方的知识面，并配一个把已认证 peer id 映射到其允许 `Scope` 的准入回调。三个知识操作都要求 `negotiated_capabilities` 显式包含 `spoke-knowledge`；`spoke-baseline` 只授权基线操作，因此提供知识服务的基线主机还要声明 `spoke-knowledge` 并挂载该面。响应方把准入作用域供给每个方法。列表请求的 `scope_id` 与 `viewpoint` 必须等于准入值。请求的 `entry_ids` 与 `timeline_event_ids` 会与对应准入集合求交集，交集传给存储；交集为空时不返回结果。这些 id 过滤器绝不会扩大准入范围，也不会因 id 不在准入集合中而拒绝。请求的 `entry_types` 必须是准入集合的子集。对于标量约束（`source_id`、`timeline_scale`、`fork_id`），准入作用域声明了某个约束时，省略该约束的请求使用准入值，指定不同值的请求在访问存储前拒绝 `NOT_AUTHORIZED`；准入作用域省略该约束时，请求值作为通配收窄过滤器使用，不会被拒绝。

### FindingPort —— 检查器输出持久化

```ts
putFindings(findings: Finding[]): Promise<SpokeResult<Finding[]>>;
```

Finding（检查器输出）在 `orchestrateCheck` 运行完你的检查器回调后，经此 port 持久化。

### RuleQueryPort —— 规则解析

```ts
listRules(ruleRefs: string[]): Promise<SpokeResult<Rule[]>>;
```

解析 `check` 的规则引用。请求内嵌的 `rules[]` 按 `rule_id` 覆盖；解析失败的引用会使 check 被拒绝。

### HostManifestPort —— 协作元数据

```ts
getHostCapabilityManifest(): Promise<SpokeResult<HostCapabilityManifest>>;
listPeerHostCapabilityManifests(): Promise<SpokeResult<HostCapabilityManifest[]>>;
```

自身清单与产品已知的对端清单。该 port 为基线必需 —— 它是进程内协作面（主机角色、能力标志、所拥有的 namespaces）。

### ComputablePort —— 可选 `l2-computable`

```ts
project(request: ProjectRequest): Promise<SpokeResult<ProjectResponse>>;
compute(request: ComputeRequest): Promise<SpokeResult<ComputeResponse>>;
```

会话级 computable I/O。`orchestrateProject` / `orchestrateCompute` 先校验请求，再委托给这些方法；在动态边界缺失方法时返回 `CAPABILITY_PORT_MISSING`。

### ForkTimelineQueryPort —— 可选 `l5-fork`

```ts
listForkTimelineEvents(
  scope: Scope & { fork_id: ForkId },
): Promise<SpokeResult<TimelineEvent[]>>;
```

Fork 作用域的时间轴读取。同一个对象可同时满足 `ScopeQueryPort` 与该 port。

### ExtractionPort —— 可选 `ke-extraction`

```ts
loadExtractionInput(request: ExtractRequest): Promise<SpokeResult<OpaqueJson>>;
```

可选 `extract` 操作所需的宿主本地源加载：该 port 读取被引用的材料，返回留在宿主进程内的不透明值。`ExtractionPort` 是独立的可选 port 族，由 `orchestrateExtract` 直接接收，连同你自己的异步抽取器回调。动态边界缺失该 port 时以 `CAPABILITY_PORT_MISSING` 拒绝，`details.capability = "ke-extraction"`。

### MemoryPort —— 可选 `spoke-memory`

```ts
describe(principal: Principal, request: MemoryDescribeRequest): Promise<SpokeResult<MemoryDescribeResponse>>;
createSpace(principal: Principal, request: MemorySpacesCreateRequest): Promise<SpokeResult<MemorySpacesCreateResponse>>;
capture(principal: Principal, request: MemoryCaptureRequest): Promise<SpokeResult<MemoryCaptureResponse>>;
// … 34 个类型化方法，每个对应一个 memory.* 操作
```

`MemoryPort` 是按主体记忆的独立可选边界：34 个类型化方法（26 个核心、3 个反思、5 个传输），每个方法携带你的准入口径所建立的已认证 `Principal`。`createSpace` 是空间创建路径：一个事务写入空间行、其绑定与创建方的默认授权行，重复创建返回 `created: false` 且不改变空间内容。`ensureSubject` 仍是主体层面的 get-or-create。它与 `ExtractionPort` 一样与基线 port 族并列 —— 是 adapter 别名之外的可选接口。提供记忆时实现 `MemoryPort` 并暴露 `MemoryPorts` 探测（`asMemory()` / `MemoryPorts::as_memory()`）；其余情形保持探测为空实现，动态边界直接读到该缺失。

提供方职责留在 adapter 的事务层：授权覆盖与非放大校验、`revision` 比较并设置（CAS）、以 `(space_id, principal, op, idempotency_key)` 为键的持久幂等、回执与去重墓碑、空间冻结与主体/上下文围栏，以及候选审核的原子性。库提供确定性辅助：请求校验器（`validateMemory*`）、授权覆盖（`grantCovers`）、冻结白名单（`isFreezeAllowlisted`）与 JCS/SHA-256 摘要（`jcsSha256Hex`）。通过 connect 提供该族，意味着暴露 connect 自有的 `RemoteMemoryService`。RemoteAdapter 消费方通过该服务代理 memory ops；Rust `spoke-connect` crate 另提供 `MemoryPortService`，用同一准入口径把 `MemoryPort` 适配到它之上。

声明 `spoke-memory-reflection` 或 `spoke-memory-transfer` 需要同时声明 `spoke-memory`；仅声明 `spoke-memory` 的主机在任何处理器运行之前以 `capability_missing` 拒绝反思与传输操作。操作表见 [记忆参考](/zh/reference/memory)，逐操作授权、字段与错误见[族规格](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/memory/spoke-memory.md)。

### HistoryPort —— 可选 `spoke-history`

```ts
getHistorySnapshot(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  revision: number,
): Promise<SpokeResult<RevisionSnapshot>>;
pruneHistory(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  keep: number,
): Promise<SpokeResult<HistoryPruneResult>>;
listHistoryRevisions(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  limit: number,
  cursor?: string,
): Promise<SpokeResult<HistoryRevisionList>>;
diffHistoryRevisions(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  fromRevision: number,
  toRevision: number,
): Promise<SpokeResult<HistoryRevisionDiff>>;
```

`HistoryPort` 是 `spoke-history` 的独立边界，承载修订回放与显式裁剪。提供方负责检查点、重建与拒绝：不服务的实体类型返回 `HISTORY_ENTITY_UNSUPPORTED`，低于保留下限返回 `HISTORY_TRUNCATED`，高于下限但无法重建返回 `HISTORY_NOT_RETAINED`。`principal` 是已认证的准入口径，`scope` 必填；经 connect 服务时，服务面在 port 运行前解析两者，幂等键留在 connect 层。暴露 `HistoryPorts` 探测（`asHistory()` / `as_history()`）；connect 服务经 `HistoryPortService` 适配该 port。

### AdoptionPort —— 可选 `spoke-knowledge-adoption`

```ts
adoptKnowledgeEntry(
  principal: Principal,
  scope: Scope,
  request: KnowledgeAdoptRequest,
): Promise<SpokeResult<KnowledgeAdoptResponse>>;
```

`AdoptionPort` 把共享 `KnowledgeEntry` 采纳到目标作用域，并写入解析后的 `adoption_anchor`。提供方负责源可见性（缺失、越界或 owner-private 的源统一返回 `NOT_FOUND`）、退役链解析、复制规则、仅创建的 OCC、锚点重复规则，以及目标写入的原子性。声明 `spoke-knowledge-adoption` 同时声明 `spoke-knowledge`；connect 分派要求两者都存在。暴露 `AdoptionPorts` 探测（`asAdoption()` / `as_adoption()`）；connect 服务经 `AdoptionPortService` 适配该 port。

### KnowledgeViewPort —— 可选 `spoke-knowledge-view`

```ts
getKnowledgeViewSectionCatalog(
  entryId: string,
  revision: number,
): Promise<SpokeResult<KnowledgeViewSectionCatalog>>;
```

提供方拥有的 section catalog，支撑 L0 卡片与 L1 大纲。一次调用只对应一个固定的 `(entry_id, revision)`；section 标识、label、文本、字节范围、摘要、确定性大纲顺序与文档解析均由提供方负责。库只在条目通过授权、披露与作用域过滤之后读取 catalog。暴露 `KnowledgeViewPorts` 探测（`asKnowledgeView()` / `as_knowledge_view()`）。

### KnowledgeHydrationPort —— 可选 `spoke-knowledge-view` 固定 hydration

```ts
readKnowledgeHydrationSpan(
  principal: Principal,
  scope: Scope,
  handle: HydrationHandle,
): Promise<SpokeResult<KnowledgeHydrateSpan | undefined>>;
```

`knowledge.hydrate` 的 L2 交付边界。提供方在调用内针对当前披露、已准入主体与作用域，对整个 handle 做原子重授权，然后读取固定 span；无法提供时返回 `undefined` 且不读取字节。库对每个合法 handle 按请求顺序恰好调用一次；授权在提供方调用内完成。暴露 `KnowledgeHydrationPorts` 探测（`asKnowledgeHydration()` / `as_knowledge_hydration()`）。

### 编排器还是直连 port？

`orchestrate*` 入口覆盖基线族、`l2-computable`、`l5-fork` 与 `ke-extraction`。其余可选族使用以下调用路径：

- `HistoryPort`、`AdoptionPort` 与 `MemoryPort` 是类型化提供方 port。由服务层调用其方法；connect 服务经 `RemoteMemoryService` 暴露它们，并以 `HistoryPortService` / `AdoptionPortService` 适配。
- 固定 hydration 是对 `KnowledgeHydrationPort` 的纯 `hydrateKnowledge(ports, principal, scope, request)` 遍历。
- 请求携带 `knowledge_view` 时，`orchestrateAssemble` 与 fork assemble 路径会读取 `KnowledgeViewPort`；受作用域约束的 get/list 读取经各自 connect 服务面投影同一 catalog。

层、handle 与拒绝契约见[知识视图参考](/zh/reference/knowledge-view)。

## 3. 让 adapter 保持 I/O 边界

操作库相对主机 I/O 是纯函数：存储访问、LLM 调用、排序（ranking）、检索（retrieval）与传输绑定都由你的产品经这些注入 ports 提供。adapter 实现 ports；库执行门禁。参考 `ToyWorldAdapter` 位于 [`fixtures/toy-world/`](https://github.com/42ch-dev/spoke/tree/main/fixtures/toy-world)，完整讲解见[通读 ToyWorld 参考适配器](/zh/how-to/walk-toy-world)。

## 4. 集成方提示

- **事务边界由 adapter 负责。** 多条目 upsert 与其他多写序列跨越多次 `put*` 调用；原子边界由你的 adapter 决定。
- **Active 唯一性辅助函数接收调用方提供的对等集合。** 编排提供批次内对等集合；当唯一性须覆盖整个存储时，传入存储级快照。
- **动态边界缺失可选 port 时返回 `CAPABILITY_PORT_MISSING`。** `HostManifestPort` 为基线必需，从不被该码门禁。

## 下一步

- [编排操作（orchestrate ops）](/zh/how-to/orchestrate-ops) —— 你的 adapter 解锁的 `orchestrate*` 调用。
- [通读 ToyWorld 参考适配器](/zh/how-to/walk-toy-world) —— TypeScript 与 Rust 两套完整 `FullAdapter`，附一致性测试台。
- [数据模型参考](/zh/reference/data-model) —— 你的 ports 持久化的线上对象。
- [操作线上参考（Ops wire）](/zh/reference/ops) —— 请求/响应信封形状。
- [记忆参考](/zh/reference/memory) —— 可选 `spoke-memory` 族、其操作表与提供方指引。
- [知识视图参考](/zh/reference/knowledge-view) —— L0 卡片、L1 大纲与固定 L2 hydration。
