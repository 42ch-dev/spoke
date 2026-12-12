---
title: 核心概念
---

# 核心概念（Concepts）

SPOKE 以**线上术语**定义词汇 —— 下面的每个概念都是协议面上的具体 JSON 形状或开放字符串词汇。本页是关键陈述导览：九层模型是什么、能力标志声明什么、协议刻意分开哪些概念对。字段级细节见[参考](/zh/reference/protocol)页面。

<img class="diagram-light" alt="SPOKE 的九个协议层及其主要线上工件" src="/diagrams/protocol-layers.light.svg">
<img class="diagram-dark" alt="SPOKE 的九个协议层及其主要线上工件" src="/diagrams/protocol-layers.dark.svg">

## 九层模型（L0–L8）

| 层 | 承载内容 |
|----|----------|
| **L0 信封** | 所有持久对象上的身份 + `schema_version` |
| **L1 本体** | 开放 `entry_type` 字符串 + Domain Profile（领域画像） |
| **L2 正文** | 封闭 `body`：summary、tags、标量 `attributes`（`l2-computable` 下另有可选 `state` / `computable`） |
| **L3 溯源** | SourceAnchor 指针 |
| **L4 图** | 类型化有向 Relation（可选 `revision` OCC） |
| **L5 时间** | TimelineEvent when 轴 + 投影层级 `brief` / `narrative` / `moment`（`l5-fork` 下可选 Fork；`spoke-cognition` 下可选 `MindState` 心智状态记录） |
| **L6 约束** | Rule 声明式 `check` 输入 |
| **L7 Finding** | 检查器输出 + 状态生命周期 |
| **L8 上下文** | AssemblePacket 线上形状（组装本身留在产品侧） |

## 能力等级

产品按声明的能力等级主张合规。**`spoke-baseline`** 经五个 ops 线上族、`HostCapabilityManifest` + 基线 `HostManifestPort`、以及共享 `Scope` / `error-envelope` 定义覆盖 L0–L8 语义。可选标志是增量的 —— 基线合规可独立成立：

- **`l2-computable`** —— computable 知识状态及其历史，以及 `project` / `compute` ops。
- **`l5-fork`** —— 时间轴上的世界历史分支元数据。
- **`spoke-cognition`** —— 标准可归因认知的单一家族：携带必填 `q` 的 `modules.cognition` 记录（信念、epistemic 的 knowledge/ignorance/undetermined、感知）、`Scope.cognition` 过滤与归因保真投影、时间轴上的 `modules.observation`、记忆 `Content.cognition`，以及派生的 `MindState` 时间视图 —— 见 [MindState 参考](/zh/reference/mind-state)与[认知记录](/zh/reference/data-model#cognition-spoke-cognition)。
- **`narrative-modules`** —— 面向跨产品功能方言的可选 `modules` 字段袋。
- **`ke-extraction`** —— 可选 `extract` 操作：被引用的源材料进、`provisional` 候选 KnowledgeEntry 出。
- **`ke-ownership`** —— KnowledgeEntry 信封上的归属与披露，以及 `Scope.viewpoint` 读取方选择器。
- **`spoke-knowledge`** —— 三个 connect 知识 port 操作（`port.knowledge.get`、`port.knowledge.put`、`port.scope.list_knowledge_entries`），位于独立 `ScopedKnowledgePort` 与逐对等节点作用域准入之后，并在 `negotiated_capabilities` 中显式声明。`spoke-knowledge-scoped` 是配套标志：请求可在知识 get/put 上自报作用域，仅当双方都声明该标志时才会发送，响应方对未协商的声明予以拒绝，而不是在错误的作用域上服务 —— 见 [Connect 参考](/zh/reference/connect)。
- **`spoke-connect`** —— 可选跨进程交互信封族。
- **`spoke-memory`** —— 按主体记忆：十三个模型与 34 个 `memory.*` 操作，位于独立 `MemoryPort` 之后，另有可选的 `spoke-memory-reflection` 与 `spoke-memory-transfer` 子标志 —— 见 [记忆参考](/zh/reference/memory)。
- **`spoke-assemble-exclusion`** —— `assemble` 上精确 `(entry_id, revision)` 的注入条目排除，外加每个返回条目上的 `revision`。
- **`spoke-knowledge-view`** —— 渐进式检索：受作用域约束读取与 `assemble` 上的 L0 浏览卡片与由固定 `HydrationHandle` 组成的 L1 大纲，以及经 `knowledge.hydrate` 交付的 L2 section 文本 —— 见[知识视图参考](/zh/reference/knowledge-view)。
- **`spoke-history`** —— 位于独立 `HistoryPort` 之后的修订重放、有界列表、确定性 JSON Patch diff 与显式裁剪 —— 见[历史参考](/zh/reference/history)。
- **`spoke-knowledge-adoption`** —— `knowledge.adopt`：对共享条目的一次原子、只写一次复制，在已解析的终端来源上留下不可变的 `adoption_anchor`；还需 `spoke-knowledge` —— 见[知识采纳参考](/zh/reference/knowledge-adoption)。
- **`spoke-judgment`** —— `Judgment` 评估信封，含纯校验与 RFC 8785 规范比较；自身不声明操作 —— 见 [Judgment 参考](/zh/reference/judgment)。

connect 家族的会话生命周期、信封认证与能力路由在 [Connect 架构](/zh/explanation/connect) 中说明。

## 双重关注（dual-concern）对

协议刻意分开三组概念：

- KnowledgeEntry 上的本体 `entry_type: "event"` 标签与 L5 `TimelineEvent` when 轴对象 —— 一个本地概念可映射到其中一类或两类线上形状。
- 本体 `entry_type: "rule"` 标签与 L6 `Rule` 检查器输入 —— Rule 是声明式输入，Finding 是检查器输出。
- 本体 `entry_type: "character"` / 画像 `mind` 标签与 L5 `MindState` 时间记录 —— 标签对知识节点分类；`MindState` 呈现持有者心智状态的派生快照 / 增量，而持有者的 `modules.cognition` 记录与 `modules.mental` 字段承载权威值。

名称保持分离，使 `check` / `assemble` 选择器保持无歧义。

## 记忆与既定知识并列

既定知识与主观记忆是两件不同的事，因此协议把它们放在两个族里。KnowledgeEntry 是其他主机可以 check、assemble 的共享、已审核节点；保留记忆有两条准入路径：捕获的材料先成为 `MemoryCandidate`，经 `memory.candidates.review` 后才计入；`memory.records.create` 则直接写入保留记录，属于作者管理面向。读取遵循调用方的授权范围。

| 方面 | KnowledgeEntry | 记忆记录 |
|------|----------------|----------|
| 角色 | 共享面上的既定知识节点 | 主机捕获的按主体印象 |
| 主体 | 非按主体划分 | 恰好一个 `subject_id`（扁平主体） |
| 准入 | `upsert`、`promote` | 捕获：`memory.capture` → `MemoryCandidate` → `memory.candidates.review`。作者管理写入：`memory.records.create` |
| 内容信任 | 信封携带 `ke-ownership` 披露字段 | 记录与候选内容是不受信数据；画像文档是受信作者材料 |
| 忘却 | 状态生命周期（`deprecated`、`merged`、`deleted`） | 仅显式操作：drop/dismiss、墓碑删除、主体归档、导入丢弃 |
| 读取轴 | 基于共享 `Scope` 的 `check` / `assemble` | `ReadSelection` 放置模式加 `ProvenanceFilter` |
| 授权 | 基于 `Scope.viewpoint` 的 `ke-ownership` 披露谓词 | 自包含的 `MemoryGrant` |

这一划分带来三个结果。情感以 `content.structured` 内部的不透明约定承载（例如 `{"affect":{"valence":0.6}}`），因此情绪分类学保持为产品策略。作者画像（`ProfileDocument`）承载精炼的作者基准，记录承载具体经历，反思则是跨记录的派生综合 —— 三层各司其职。提供方替换是一套线上流程：带版本与摘要的导出/导入，配以操作者定时的切换，全程保持单一权威。

标准认知以明确的方式跨越两个族：持有者 KnowledgeEntry 在 `modules.cognition` 中承载当前权威，保留记录在 `Content.cognition` 中保存其记录时点视图，并经 `cognition_filter` 过滤。两种放置各自保留归因与时间。

## 开放词汇与 Domain Profile

核心对象保持封闭信封（`additionalProperties: false`），而核心词汇保持**开放**：`entry_type`、`relation_type` 与 statuses 都是带记录在案核心列表的开放字符串，而非封闭枚举。Domain Profile 在这些开放字符串之上发布本体词汇 —— beat 映射、lore 激活、知识包 —— 产品以开放字符串与 `extensions.<namespace>` 表达画像专属类型。见[领域画像（Domain Profiles）](/zh/explanation/domain-profiles)。

## 选择器与扩展点

- **Scope** —— `check` / `assemble` 的共享 ops 选择器：必填不透明 `scope_id` 加可选细化（`entry_ids`、`entry_types`、`timeline_scale`、`fork_id`、`viewpoint`、`cognition` 等）；`viewpoint` 是 `ke-ownership` 读取方选择器，`cognition` 是 `spoke-cognition` 的选择/投影载体。
- **注入条目排除** —— `assemble` 的 `exclude_injected`（`spoke-assemble-exclusion`）让调用方按精确 `(entry_id, revision)` 对丢弃已注入的条目：精确对排除，过期对不匹配任何内容，重复对等同于单一对。排除在授权与认知投影之后、`max_entries` 之前运行，因此包预算只覆盖幸存条目。在任一组合能力（`spoke-assemble-exclusion` 或 `spoke-knowledge-view`）下，每个返回条目恰好携带一次当前 `revision`，调用方无需猜测；能力门控的候选缺少 `revision` 时整个操作失败关闭。
- **知识视图** —— 受作用域约束的 get/list 读取与 `assemble` 在 `spoke-knowledge-view` 下接受 `knowledge_view: { layers }`。`l0` 是浏览卡片（身份、固定 `revision`、原样 `summary`），`l1` 增加由 `HydrationHandle` 组成的 `outline`（section id、label、精确 UTF-8 `byte_size`、可选的半开 `byte_range`（长度等于 `byte_size`）与 sha256 `digest`），`l2` 在此以 `invalid_input` / `details.reason = "unsupported_view_layer"` 拒绝。声明视图但未协商该标志时，在任何准入之前返回 `capability_missing`。未请求视图时 get/list 保持基线；在已协商组合能力下 assemble 条目只增加 `revision`，只有两个能力都未协商时 packet 字节才保持不变。
- **固定 hydration** —— `knowledge.hydrate` 在一次调用中为 1–1000 个 handle 提供 L2。每个响应 span 回显其 handle，并按请求顺序携带固定修订的 section 文本；宿主无法服务的 handle 作为单一通用缺失被省略，因此保留状态、披露状态与存在状态都不会泄漏。提供者在自己的单方法调用内重新授权每个 handle，调用方校验回显、字节长度与可选 digest。视图只指定它想要的 section：获取其他 section 需要请求其 handle，绝不展开容器。
- **Extensions** —— 每个持久对象上的 `extensions.<namespace>` 产品字段袋；adapter 原样往返未知 namespace。
- **Modules** —— KnowledgeEntry、AssemblePacket 与 TimelineEvent 上的可选 `modules.*` 字段袋（能力标志 `narrative-modules`），用于跨产品功能方言。

## 纯函数库姿态

操作库是生成线上类型之上的纯行为层：生命周期辅助、按能力切片的 adapter ports 与注入式编排 —— 自身无任何 I/O。存储访问、LLM 调用、ranking、retrieval 与传输绑定由产品经注入 ports 提供；`fixtures/toy-world/` 中的参考 adapter 演示了这一模式。

## 相关页面

- [协议参考](/zh/reference/protocol) —— schema 清单、扩展契约、能力标志。
- [数据模型参考](/zh/reference/data-model) —— 每层对应的字段表。
- [领域画像（Domain Profiles）](/zh/explanation/domain-profiles) —— 已发布的开放字符串词汇。
- [MindState 参考](/zh/reference/mind-state) —— 派生 L5 时间视图（`spoke-cognition`）。
- [认知记录](/zh/reference/data-model#cognition-spoke-cognition) —— `q`、指标、过滤语法与投影规则。
- [记忆参考](/zh/reference/memory) —— 可选 `spoke-memory` 族，以及它如何与既定知识并列。
- [知识视图参考](/zh/reference/knowledge-view) —— 分层、固定 handle、`knowledge.hydrate` 与提供者 port。
