---
title: MindState
---

# MindState

第一类时间心智状态记录（L5，可选 `spoke-cognition`）—— when 轴上的独立线上对象，记录持有者心智状态随时间如何变迁。必填：`schema_version`、`mind_state_id`、`holder_entry_id`、`extensions`。

## 何时使用

当心智状态的时间轨迹本身就是要交换的事实（错误信念结构、戏剧反讽结构，或任何「谁在时刻 t 知道、相信、感知、想要或感受什么」的记录）时使用 `MindState`。`MindState` 严格**派生** —— 持有者 KnowledgeEntry 的 `modules.cognition`（标准认知记录）与 `modules.mental`（九字段心智词汇：`identity`、`beliefs`、`attention`、`goals`、`intentions`、`emotions`、`dispositions`、`norms`、`constraints`）承载权威值，本记录把它们在时间上呈现出来。`modules.mental.beliefs` 承载派生摘要、计数或引用数据。

## 最小示例

```json
{
  "schema_version": 1,
  "mind_state_id": "ms_01HXYZ",
  "holder_entry_id": "kb_mira",
  "canonical_name": "Mira — relieved after the Treaty of Ashford",
  "occurred_at": "1421-06-03T12:00:00Z",
  "snapshot": {
    "emotions": [{ "emotion": "relief", "intensity": 0.7 }],
    "goals": [{ "goal": "secure the harbor charter", "status": "active" }]
  },
  "deltas": [
    {
      "path": "/modules/mental/emotions",
      "previous": [{ "emotion": "anxious", "intensity": 0.8 }],
      "next": [{ "emotion": "relief", "intensity": 0.7 }]
    }
  ],
  "extensions": {}
}
```

## 字段表

| 字段 | 类型 | 说明 |
|------|------|------|
| `schema_version` | SchemaVersion | 必填 |
| `mind_state_id` | 字符串 ≥ 1 字符 | 稳定 id，对协议不透明 |
| `holder_entry_id` | 字符串 ≥ 1 字符 | 心智角色的 KnowledgeEntry `entry_id`；派生来源 |
| `canonical_name` | 字符串 ≥ 1 字符，可选 | 人类稳定标签 |
| `occurred_at` | Timestamp，可选 | 该心智状态成立的时间 |
| `sort_key` | 字符串，可选 | 心智状态时间轴内的不透明排序提示 |
| `snapshot` | MentalFieldMap，可选 | 持有者心智状态在该时点的派生全字段快照 |
| `deltas` | MindDelta[]，可选 | 相对前一心智状态的派生字段级变更记录 |
| `cognition` | CognitionProjection，可选 | 所选持有者侧认知权威的派生投影，保留全部匹配评估与当前视图轨迹 |
| `source_anchor` | SourceAnchor，可选 | 手稿或场景锚点 |
| `created_at` / `updated_at` | Timestamp，可选 | |
| `extensions` | ExtensionMap | 必填 |

每个 `MindDelta.path` 都是 RFC 6901 JSON Pointer，根为 `/modules/mental/<field>`（九个字段之一）、`/modules/cognition/records/...` 或 `/modules/cognition/world_facts/...`。增量仅用于呈现。

## 关系与共享载体

持有者条目上的 `modules.relational` 承载该持有者对一个具名对手方（`counterparty_entry_id`，非空且不同于持有者）的关系半边；另一方各自保有自己的半边，协议从不合并、取平均或要求一致。群组或世界条目上的 `modules.shared` 承载该群组或世界共同持有的状态：Dyadic Pack 在第一个载体上定义 10 个槽位，Shared Pack 在第二个载体上定义 5 个。两者都是 `narrative-modules` 方言；未声明相应 Pack 的主机原样保留。持有者条目仍是权威，`MindState` 仍为派生。槽位拓扑见[参考包（Reference Bundle）](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/narrative-pack-reference-bundle.md)。

## 槽位条目与 Pack 校验

已知 Pack 槽位下的结构化值是一个封闭槽位条目：`item_key`（不透明，在持有者/模块/槽位内唯一），以及 `provenance` 或 `origin` 至少其一；另含命名空间化的 `extensions` 载荷袋、Dyadic 条目上必填且其他条目上禁止的 `counterparty_entry_id`，以及可选的 `supersedes_item_key` / `valid_from` / `valid_until`。Pack 容器由属于该 Pack（Participant 容器则为该字段槽位组）的至少一个已知槽位键识别；`pack_version` 为保留元数据，Participant 容器还可携带保留的 `psychometric_profile` / `velocity_tier`。声明该 Pack 的主机校验存储版本并报告已知 / 保留 / 扩展分区；lineage 限定在同一 `(holder entry, module, slot)` 内，且协议不选择当前视图。原始 `ModuleMap` 合并是值等价的，已知槽位的条目数组在 `item_key` 序列一致时逐项合并，生成类型中显式 `extensions: {}` 与缺失袋保持可区分。校验契约见 [Pack 校验画像](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-narrative-pack-validation.md)。

## 开放循环（OpenLoop）

当前 Pack 基线为 Participant version 1、Dyadic version 2、Shared version 2。自 Pack version 2 起，Dyadic Pack 槽位 `relationship.open_loop` 与 Shared Pack 槽位 `storyworld.open_loop` 接受一种封闭生命周期记录：dyadic 槽位承载 `DyadicOpenLoop`（OpenLoop 的成员加上必填的 `counterparty_entry_id`），shared 槽位承载 `OpenLoop`。每条记录携带 `status`（`open`，或终态 `resolved` / `cancelled` / `invalidated`）、必填的命名空间化 `scope_kind`（`{ ns, id }` 开放词汇 kind，拷贝自 Memory `Subject.kind`，永不作为授权输入）以及 `statement`；`closed_at` 在每个终态上必填、在 `open` 上缺席，`resolution` 仅允许出现在 `resolved` 上——与记录 provenance 一致的 `CognitionReference`，或仅供 origin-only 循环使用的内联文本。

生命周期单向：仅 `open → resolved`、`open → cancelled`、`open → invalidated` 三条边有效。已关闭的循环永不重开，终态到终态的迁移被拒绝，续期承诺是新条目而非迁移，适用时可通过 `supersedes_item_key` 链接其前驱。布尔谓词 `isOpenLoopStatusTransition`（TypeScript）与 `is_open_loop_status_transition`（Rust）对 status 字符串是全函数：仅对三条允许的边返回 `true`，对未知 status 或任何其他组合返回 `false`。纯函数、非变更的迁移 helper `transitionOpenLoopStatus`（TypeScript）与 `transition_open_loop_status`（Rust，基于公开的 `OpenLoopRecord` trait）接受字符串 status 输入并返回结果：未知字符串以 `INVALID_STATUS`（`{ status }`）拒绝，每条被拒绝的边以 `INVALID_STATUS_TRANSITION`（`{ from, to }`）拒绝；在允许的边上得到一条新记录，仅改变 `status` 与 `closed_at`，并保留具体变体。Rust `OpenLoopRecord::set_closed` 返回 `SpokeResult<()>`，并以 `INVALID_INPUT`（`{ field: "closed_at", reason: "out_of_range" }`）拒绝调用方构造的、UTC 年份超出四位数范围的 `Timestamp`；TypeScript 逐字拷贝传入的 `closedAt` 字符串。两类 helper 都不决定循环是否应当关闭、不设置 `resolution`，也不执行召回、排序或自动关闭。

## `spoke-cognition` 能力

`spoke-cognition` 是单一可选能力标志，无子标志。在该表面上，主机实现 `MindState` 时间记录、持有者 KnowledgeEntry 上的 `modules.cognition`、`TimelineEvent.modules` 上的 `modules.observation`，以及带归因保真投影的 `Scope.cognition` 选择。同时提供记忆的主机还实现记录时点 `Content.cognition` 校验与 `cognition_filter` 读取。声明只覆盖主机实际提供的表面，manifest 字符串本身不是合规证据；协商复用签名握手的交集，不受支持的要求会以 `details.reason: "unsupported_cognition_requirement"` 拒绝整个请求。心智引擎（信念修订、ToM 推理、观察渲染）归产品所有。见 [协议参考 —— 认知协商与拒绝](/zh/reference/protocol#cognition-negotiation-and-rejection)。

## 派生认知投影

`MindState.cognition` 携带所选持有者侧记录的 `CognitionProjection`。`current` 投影对每个已评估条目携带已标识的选择策略与输入/所选记录 id 轨迹；`recorded_at` 投影携带历史记录且没有当前选择。每个条目保留自己的 `assessment_context`，全部保留的匹配评估仍在 `assessments` 中，分歧被保留而非取平均。`assessed` 条目仅对过滤匹配到的记录出现。`no_record` 条目不是匹配记录：仅当过滤精确地址持有者、完整目标身份、`assessment_context.context_id` 与显式 fork 谓词，且授权来源在所选 `view` 下、该复合键上、可选谓词之前没有任何记录时才出现——省略 fork 即通配，普通空结果为 `items: []`（[数据模型 §选择与投影](/zh/reference/data-model#选择与投影)）。事件 `modules.observation` 说明谁可能感知；`PerceptionRecord` 说明持有者实际捕获了什么。

## 字段表与手册

字段级细节位于参考与 spec 表面：

- [数据模型参考 —— 认知](/zh/reference/data-model#cognition-spoke-cognition) —— 记录形状、`q` 与可选指标、过滤语法与投影规则。
- [数据模型字段表 —— §MindState](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/protocol/spoke-data-model.md) —— 必填 / 可选字段与共享 `MentalFieldMap` / `MindDelta` 定义。
- [心智状态领域画像](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-mental-state.md) —— `modules.mental` 九字段词汇、`modules.observation`、MindState 记录草图。
- [槽位条目画像](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-narrative-slot-item.md) —— 封闭条目信封、`item_key` 作用域、provenance-or-origin 与 `MindDelta.item_key`。
- [叙事 Pack 参考包](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/narrative-pack-reference-bundle.md) —— 载体、25/10/5 槽位清单、schema 契约与版本化。
- [叙事 Pack 校验画像](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-narrative-pack-validation.md) —— 识别、版本选择、分区、lineage 与诊断。
- [OpenLoop 线上定义](https://github.com/42ch-dev/spoke/blob/main/schemas/data/narrative-slot-item.schema.json) —— `OpenLoop`、`OpenLoopStatus`、`OpenLoopScopeKind`、`OpenLoopResolution`；所属槽位见 [Dyadic](https://github.com/42ch-dev/spoke/blob/main/schemas/data/narrative-dyadic-pack.schema.json) 与 [Shared](https://github.com/42ch-dev/spoke/blob/main/schemas/data/narrative-shared-pack.schema.json) Pack schema。
- OpenLoop 迁移 helper —— [`open-loop.ts`](https://github.com/42ch-dev/spoke/blob/main/packages/spoke-operations/src/narrative/open-loop.ts)（TypeScript）与 [`open_loop.rs`](https://github.com/42ch-dev/spoke/blob/main/crates/spoke-operations/src/narrative/open_loop.rs)（Rust `OpenLoopRecord`）。
- [MindState schema](https://github.com/42ch-dev/spoke/blob/main/schemas/data/mind-state.schema.json) —— 已提交的线上 schema。

## 相关页面

- [数据模型参考](/zh/reference/data-model) —— 持久对象，含 TimelineEvent（when 轴）、CognitionRecord 与 MindState / 本体标签之分。
- [协议参考](/zh/reference/protocol) —— 能力标志、协商与拒绝。
- [核心概念](/zh/explanation/concepts) —— 层与双重关注对。
