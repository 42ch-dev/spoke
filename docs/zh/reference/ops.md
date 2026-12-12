---
title: 操作线上参考（Ops wire）
---

# 操作线上参考（Ops wire reference）

操作层为核心 KnowledgeEntry 操作定义传输无关的请求/响应信封。产品可经任意传输承载这些 JSON 载荷 —— 进程内调用、消息队列或 adapter 内的 HTTP 映射 —— 线上保持传输无关。以下字段表溯源到 [`schemas/ops/`](https://github.com/42ch-dev/spoke/tree/main/schemas/ops) 中的已提交 schema。

<img class="diagram-light" alt="KnowledgeEntry 状态迁移与终态" src="/diagrams/knowledge-entry-status.light.svg">
<img class="diagram-dark" alt="KnowledgeEntry 状态迁移与终态" src="/diagrams/knowledge-entry-status.dark.svg">

## 基线操作

| Op | 请求 | 响应 | 语义 |
|----|------|------|------|
| `upsert` | `UpsertRequest` | `UpsertResponse` | 按稳定 id 创建或更新 KnowledgeEntry（1..n 条；可选幂等键） |
| `extract→promote` | `PromoteRequest` | `PromoteResponse` | 把提取的候选提升为持久 KnowledgeEntry（可选合并目标） |
| `relate` | `RelateRequest` | `RelateResponse` | 创建或更新 Relation |
| `check` | `CheckRequest` | `CheckResponse` | 在一个 `Scope` 上运行检查器；返回 `Finding[]`（规则经 `rule_refs` 和/或内嵌 `rules[]`） |
| `assemble` | `AssembleRequest` | `AssembleResponse` | 为 `Scope` 返回 `AssemblePacket`（仅结构） |

每个操作都有配对的请求与响应 schema。可选族各自增加配对：`l2-computable` 下的 `project` / `compute`、`ke-extraction` 下的 `extract`、`spoke-history` 下的四个 `history.revisions.*`、`spoke-knowledge-adoption` 下的 `knowledge.adopt`、`spoke-knowledge-view` 下的 `knowledge.hydrate`，以及 34 个操作的 `spoke-memory` 族。

## 单一失败方言

基线族与多数可选族把每个响应声明为成功载荷或 `{ "error": ErrorEnvelope }` 的 `oneOf`，成功与错误分支互斥。`knowledge.hydrate` 是例外：其声明的成功体是不带错误分支的封闭 `{ spans }` 对象，拒绝经签名 connect 错误信封或进程内 `SpokeResult` 拒绝路径传递，详见[知识视图参考的固定 hydration 一节](/zh/reference/knowledge-view)。

| ErrorEnvelope 字段 | 类型 | 说明 |
|---------------------|------|------|
| `code` | 字符串，必填 | 机器可读错误码（开放词汇） |
| `message` | 字符串，必填 | 人类可读错误消息 |
| `details` | 开放对象，可选 | 结构化错误上下文 |
| `extensions` | ExtensionMap，必填 | 产品 namespace 袋 |

操作库的预期拒绝以 `SpokeResult` 返回，携带 TypeScript 与 Rust 共享的稳定 `SpokeRejectCode` 字符串（`REVISION_CONFLICT`、`STORED_REVISION_STALE`、`CANDIDATE_NOT_PROVISIONAL`、`CANDIDATE_TERMINAL_STATUS`、`EMPTY_CANONICAL_NAME`、`RELATION_SELF_EDGE`、`RELATION_MISSING_ENDPOINT`、`CAPABILITY_PORT_MISSING`、`INTERNAL_ERROR` 等）。

## Scope 选择器

`check` 与 `assemble` 共享 `Scope` 选择器。`scope_id` 必填；其余细化全部可选：

| 字段 | 类型 | 说明 |
|------|------|------|
| `scope_id` | 字符串，必填 | 协议中立的不透明选择器。产品经 adapter 或 op extensions 映射 World / Book / 章节 / 手稿 id |
| `entry_ids` | 字符串数组 | 收窄到显式 KnowledgeEntry |
| `entry_types` | 字符串数组 | 按开放 `entry_type` 词汇过滤 |
| `timeline_event_ids` | 字符串数组 | 收窄到显式 L5 TimelineEvent id |
| `source_id` | 字符串 | 溯源或手稿定位符作用域 |
| `timeline_scale` | TimelineScale | L5 层级过滤（`brief`、`narrative`、`moment`） |
| `fork_id` | ForkId | L5 分支过滤 —— 对 `TimelineEvent.fork_id` 严格相等（`l5-fork`） |
| `viewpoint` | 字符串 | 读者上下文（`ke-ownership`）—— 读者的 holder KnowledgeEntry `entry_id`；缺省时不指名主体，也不授予私有可见性 |
| `cognition` | CognitionSelection | 认知细化（`spoke-cognition`）—— 要求已协商的标志，且只提供 `current` 视图；见[认知选择](#cognition-selection-spoke-cognition) |
| `extensions` | ExtensionMap | 产品作用域查询元数据；协议匹配器忽略它，adapter 原样往返 |

列表细化（`entry_ids`、`entry_types`、`timeline_event_ids`）按存在性匹配：省略的列表视为缺失并匹配全部；显式给出的列表——包括 `[]`——会收窄结果，因此 `[]` 不匹配任何条目。

## 认知选择（`spoke-cognition`） {#cognition-selection-spoke-cognition}

`Scope.cognition` 在 `check`、`assemble` 与按作用域读取 KnowledgeEntry / TimelineEvent 的端口调用上携带 `CognitionSelection`。该载体只提供 `current` 视图：`{ view: "current", filter, selection_policy }`。`recorded_at` 形式属于 Memory 来源视图；在此提供会被整体拒绝，而不是返回空投影。

选择在授权之后、投影或任何检查器副作用之前应用：仅当至少一条携带记录满足完整的单记录过滤合取时才保留该 KnowledgeEntry，不携带任何匹配记录的条目被排除。`filter` 是[数据模型参考 §认知](/zh/reference/data-model#cognition-spoke-cognition)所述的封闭语法 —— 每个提供的谓词都在同一条记录上做 AND，谓词绝不跨记录或跨目标连接。

`current` 形式必须提供 `selection_policy`，以 `{ policy_id, policy_version }` 命名产品策略。算法由产品提供；库只校验 `selected_record_id` 属于被追踪的 `input_record_ids`。结果保留归因：每个 item 保留自己的 `holder`、`target` 与 `assessment_context`，保留的分歧绝不取平均或被替换。

未知谓词、未实现的维度或不可用的视图会拒绝整个请求 —— 不静默剥离、不返回部分响应、不回退到未过滤输出：

```json
{
  "error": {
    "code": "invalid_input",
    "message": "Unsupported cognition requirement",
    "details": { "reason": "unsupported_cognition_requirement", "field": "scope.cognition.filter.q" }
  }
}
```

携带 `Scope.cognition` 的请求要求已协商的 `spoke-cognition` 标志；协商结果缺少该族时，请求走既有 `capability_missing` 分支，处理器无副作用。参见[协议参考 §认知协商与拒绝](/zh/reference/protocol#cognition-negotiation-and-rejection)。

## 信封字段表

### UpsertRequest / UpsertResponse

`UpsertRequest` 必填：`knowledge_entries`。响应：`{ knowledge_entries: [...], rejected? }` **或** `{ error }`。`rejected[]` 在成功分支携带逐条 `{ entry_id, code, message }`。

| 字段 | 说明 |
|------|------|
| `knowledge_entries` | 要创建或更新的 KnowledgeEntry |
| `idempotency_key` | 不透明幂等提示（协议 v0.1 无服务端语义） |
| `extensions` | 可选传输元数据 |

### PromoteRequest / PromoteResponse

`PromoteRequest` 必填：`candidate`。响应：`{ knowledge_entry, superseded_id? }` **或** `{ error }`。

| 字段 | 说明 |
|------|------|
| `candidate` | 候选 KnowledgeEntry（通常 `status` 为 `provisional`） |
| `target_entry_id` | 可选合并目标 KnowledgeEntry id；响应随之携带 `superseded_id` |

### RelateRequest / RelateResponse

`RelateRequest` 必填：`relation`。响应：`{ relation }` **或** `{ error }`。

| 字段 | 说明 |
|------|------|
| `relation` | 要创建或更新的 Relation（经 `revision` 做 OCC） |

### CheckRequest / CheckResponse

`CheckRequest` 必填：`scope`。响应：`{ findings: [...] }` **或** `{ error }`。

| 字段 | 说明 |
|------|------|
| `scope` | 检查器作用域选择器 |
| `rule_refs` | 不透明规则 id 或 URI；未被 `rules[]` 覆盖时由接收方解析 |
| `rules` | 可选内嵌 Rule 对象，用于可移植交换（按 `rule_id` 覆盖） |
| `checker_kinds` | 可选检查器种类过滤 |
| `extensions` | 可选传输元数据 |

### AssembleRequest / AssembleResponse

`AssembleRequest` 必填：`scope`。响应：`{ packet }` **或** `{ error }`。

| 字段 | 说明 |
|------|------|
| `scope` | 组装作用域选择器 |
| `max_entries` | 可选条目数量提示，取值 `[1, 2^53-1]`（协议不强制） |
| `exclude_injected` | 可选的精确 `(entry_id, revision)` 排除对（`spoke-assemble-exclusion`）；缺省或为空不增加载荷相关的分派要求 |
| `knowledge_view` | 可选 `KnowledgeViewRequest`（`spoke-knowledge-view`）；为每个 packet 条目增加 `summary`、`layers` 与 `outline` |
| `extensions` | 可选传输元数据 |

在协商出任一组合能力 —— `spoke-assemble-exclusion` 或 `spoke-knowledge-view` —— 时，每个返回条目恰好携带一次候选的当前 `revision`，即使排除列表缺省或为空也如此；两者都不具备时保持基线条目形状，不发出 `revision`。能力门控的候选若缺少具体 `revision`，整个操作以 `INVALID_PACKET_INPUT` 失败关闭，并携带 `details = { entry_id, field: "revision", capability }`（排除激活时 `capability` 为 `spoke-assemble-exclusion`，否则为 `spoke-knowledge-view`）；缺省绝不是通配符，候选也绝不被静默省略。授权、披露与作用域过滤最先运行，认知投影其次，精确对排除再次，`max_entries` 截断最后：精确 `(entry_id, revision)` 对移除候选，过期对不匹配任何内容，重复对等同于单一对，被排除的条目不消耗包预算。截断边界是参考 builder/responder 的保证 —— 线上成员保持建议性。认知投影在有无排除时完全一致。

当 `scope.cognition` 存在时，`packet.cognition` 是在已授权来源集上选出的 `CognitionProjection` `{ view, items[], extensions }`。每个 item 携带自己的 `holder`、`target`、`assessment_context`、`presence`（`assessed` 或 `no_record`）与 `assessments[]`；`current` 的已评估 item 还携带 `selection: { policy, input_record_ids[], selected_record_id }`。投影在 `max_entries` 截断之前计算 —— 限额只收窄精简的包条目，绝不改变请求了哪些已授权认知 —— 请求不带认知选择时该字段缺省。参见[数据模型参考 §认知](/zh/reference/data-model#cognition-spoke-cognition)。

## 知识视图（`spoke-knowledge-view`）

`spoke-knowledge-view` 为三个知识读取 —— `port.knowledge.get`、`port.scope.list_knowledge_entries` 与 `assemble` —— 增加能力门控的视图投影。两个读取操作用可选 `knowledge_view` 请求以 `KnowledgeViewEntry`（list 操作为 `KnowledgeViewEntry[]`）取代完整条目；`assemble` 保持 `{ packet }` 响应，并为每个 `AssembleEntry` 装饰 `summary`、`layers` 与 `outline`，基线 `snippet` 保持不变。

| 字段 | 类型 | 说明 |
|------|------|------|
| `layers` | `("l0" \| "l1" \| "l2")[]` | 非空且唯一。`l1` 包含 `l0`；输入顺序无意义。`l2` 仅对独立的 hydration 表面模式合法，在此被拒绝 |

响应事实：规范 `layers` 恰为 `["l0"]` 或 `["l0", "l1"]`，`revision` 是固定的具体修订，`summary` 在该成员存在时原样复制 `KnowledgeEntry.body.summary`（与 `assemble` 的 `snippet` 相互独立），`outline` 仅在提供 `l1` 时出现，L0-only 请求不携带 —— 无 section 的条目在 L1 下携带显式的 `[]`。视图绝不携带 `body`、`status`、属性映射、section 文本或后代正文。

每个 outline 项都是 `HydrationHandle`：`entry_id` 加精确 `revision`、仅在该修订内稳定的提供方定义**非空** `section_id`、必填非空 `label`、精确 UTF-8 字节长度 `byte_size`（零合法）、可选的半开 `byte_range`（长度（`end - start`）等于 `byte_size`，偏移相对于提供方该修订的规范表示），以及可选的 `digest`（`{ algorithm: "sha256", value }`，对精确字节的 64 个小写十六进制字符）。handle 是数据而非凭据。

组合：视图字段仅在已协商能力下请求 `knowledge_view` 时出现。独立于此，在任一组合能力（`spoke-assemble-exclusion` 或 `spoke-knowledge-view`）下，每个返回的 assemble 条目恰好携带一次当前 `revision`，即使没有视图请求；只有两个能力都未协商时，基线 packet 字节才保持不变。

拒绝保持能力与形状优先：声明 `knowledge_view` 但未协商该标志时，在任何准入或提供方读取之前返回 `capability_missing`；载体格式错误或层集合为空、重复、未知时返回不带 `details.reason` 的 `invalid_input`；已协商的 `l2` 返回 `invalid_input` 与 `details = { reason: "unsupported_view_layer", layer: "l2" }`，无回退或部分结果；能力门控候选缺少具体修订时整个操作以 `INVALID_PACKET_INPUT` 失败，`details = { entry_id, field: "revision", capability }`，归因以排除优先 —— 排除激活时 `capability` 为 `spoke-assemble-exclusion`，否则为 `spoke-knowledge-view`。

基线与组合：两个组合能力都未协商时，get/list 返回完整 `KnowledgeEntry`，assemble packet 字节保持不变。在已协商视图能力但未请求视图时，get/list 仍返回完整条目，assemble 条目只增加 `revision`；`summary`、`layers` 与 `outline` 需要视图请求。服务顺序见连接参考中的知识视图门控一节。

### Hydration（`knowledge.hydrate`）

`knowledge.hydrate` 提供 L2：输入是携带 1–1000 个唯一 `HydrationHandle` 的封闭 `KnowledgeHydrateRequest`，成功体为 `{ spans }`，其中每个 span 是按请求顺序排列的一个可服务 handle 的 `{ handle, text }`。

| 请求成员 | 类型 | 说明 |
|----------|------|------|
| `handles` | `HydrationHandle[]` | 1–1000 个 handle，按 `(entry_id, revision, section_id)` 唯一；请求顺序即服务顺序 |

宿主无法服务的 handle 从 `spans` 中省略 —— 这是唯一的通用缺失，不带标记、代码或计数。拒绝保持首次拒绝即胜出的顺序：请求形状（`INVALID_INPUT`）、能力（`capability_missing`）、hydration 服务面（`CAPABILITY_PORT_MISSING`，`details.method = "readKnowledgeHydrationSpan"`）、准入（`NOT_AUTHORIZED`），然后每个 handle 一次提供方调用。回显 handle、UTF-8 长度或 digest 不匹配时，整个请求以 `INVALID_PACKET_INPUT` 与 `details = { entry_id, section_id, field, capability: "spoke-knowledge-view" }` 拒绝。参见[知识视图参考的固定 hydration 一节](/zh/reference/knowledge-view)。

## 可选操作（`ke-extraction`）

`extract` 是 `ke-extraction` 能力标志下的可选操作族，由既有 `input-source` 角色的主机提供；五个基线操作族保持不变。它从被引用的源材料提议 `provisional` 候选 KnowledgeEntry。

| Op | 意图 | 请求 | 响应 |
|----|------|------|------|
| `extract` | 从被引用的源材料提议 `provisional` 候选 KnowledgeEntry | `ExtractRequest` | `ExtractResponse` |

### ExtractRequest / ExtractResponse

`ExtractRequest` 必填：`run_id`、`sources`。输入仅含引用：请求携带溯源指针与各自的可选 span。

| 字段 | 说明 |
|------|------|
| `run_id` | 非空不透明关联标识；经 `run.run_id` 原样回显 |
| `sources` | 非空 `SourceAnchor[]`（溯源指针）；抽取范围是该列表加上每个锚点的可选 span（span 缺省表示整个被引用制品） |
| `entry_types` | 可选的咨询性提示，说明调用方期望的候选类型；服务方主机可采用或忽略它们 |
| `extensions` | 可选传输元数据 |

`ExtractResponse` 携带单一分支：成功 `{ candidates, run }` —— **或** 失败 `{ error }`。

| 成功字段 | 说明 |
|----------|------|
| `candidates` | `KnowledgeEntry[]` —— 每个返回的候选都携带 `status: "provisional"`；空数组是合法的零结果运行 |
| `run` | `ExtractionRunMetadata` —— 必填 `run_id`（请求的精确回显）、可选非空 `method`、可选不透明 `coverage_hint` |
| `extensions` | 可选传输元数据 |

| 失败字段 | 说明 |
|----------|------|
| `error` | `ErrorEnvelope` —— 该响应的失败分支 |
| `extensions` | 可选传输元数据 |

**`provisional` 不变量。** 库只准入 `status` 为 `provisional` 的候选。当任一候选携带其他状态时，整个集合被拒绝并返回错误分支 —— `merged` / `deleted` 条目给出 `CANDIDATE_TERMINAL_STATUS`，其他状态给出 `CANDIDATE_NOT_PROVISIONAL`；被准入的候选保持抽取器产出的状态，成功响应并原样回显请求的 `run_id`。

**`extract` 与 `extract→promote` 的区别。** 基线 `extract→promote` 行覆盖准入：`promote` 把单个 `provisional` 候选准入持久存储。可选 `extract` 操作覆盖产出：它从被引用的源材料提议 `provisional` 候选。抽取产物经 promote 到达持久存储。

## 可选族（`spoke-memory`）

面向按主体记忆的 34 个操作，分属三个能力标志。每个操作都有配对的请求/响应 schema，命名为 `memory-<segments>-{request,response}.schema.json` —— `memory.records.promote` 对应 `memory-records-promote-request.schema.json` / `memory-records-promote-response.schema.json`。

| 能力 | 操作 |
|------|------|
| `spoke-memory` | 26 个核心操作：`memory.describe`、`memory.spaces.create` / `.list` / `.freeze` / `.unfreeze`、`memory.subjects.ensure` / `.get` / `.fence`、`memory.grants.list` / `.grant` / `.revoke`、`memory.capture`、`memory.candidates.list` / `.get` / `.dismiss` / `.review`、`memory.records.create` / `.get` / `.update` / `.delete` / `.list` / `.promote`、`memory.recall`、`memory.profile.get` / `.update`、`memory.receipts.get` |
| `spoke-memory-reflection` | `memory.reflections.state`、`.list`、`.generate` |
| `spoke-memory-transfer` | `memory.exports.create`、`.get`，`memory.imports.stage`、`.activate`、`.discard` |

**族规则。** 读操作返回其载荷；每个变更操作返回 `MemoryReceipt`（`committed` / `pending` / `failed`），其 `result` 只携带 ID、revision、计数、结果枚举、摘要与成本事实。失败分支为 `{ error }` —— 共享信封形状，且 `details.retry_class` 必填（`retryable` / `terminal` / `uncertain`）。除 `memory.subjects.ensure` 外，每个变更操作都要求 `idempotency_key`，条件写入要求 `expected_revision`。逐操作的授权能力、请求字段与错误码见 [记忆参考](/zh/reference/memory) 与[族规格](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/memory/spoke-memory.md)。

## 共享规则

- **Check ≠ Assemble** —— `check` 只返回 findings；`assemble` 只返回包。
- **`$ref` 组合** —— ops schema 以 `$ref` 引用数据层类型，每个类型只定义一次。
- **纯度** —— 操作库相对主机 I/O 是纯函数：存储访问、LLM 调用、ranking、retrieval 与传输绑定由产品经注入的 adapter ports 提供。库运行协议门禁；adapter 拥有持久化。

## 相关页面

- [协议参考](/zh/reference/protocol) —— 三列模型与能力标志。
- [编排操作（orchestrate ops）](/zh/how-to/orchestrate-ops) —— 用真实签名调用每个编排器。
- [数据模型参考](/zh/reference/data-model) —— 这些信封携带的对象。
- [认知记录](/zh/reference/data-model#cognition-spoke-cognition) —— 记录形状、`q`、封闭过滤语法与投影。
- [connect 参考](/zh/reference/connect) —— ops 信封作为不透明 invoke 载荷被包装。
- [知识视图参考](/zh/reference/knowledge-view) —— 分层、section handle、`knowledge.hydrate` 与视图 port 表面。
- [历史参考](/zh/reference/history) —— 四个 `history.revisions.*` 操作及其提供方 port。
- [知识采纳参考](/zh/reference/knowledge-adoption) —— `knowledge.adopt` 与不可变的 `adoption_anchor`。
- [记忆参考](/zh/reference/memory) —— 可选 `spoke-memory` 族的 34 个操作、能力划分与提供方指引。
