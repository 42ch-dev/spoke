---
title: 知识视图参考
---

# 知识视图参考（`spoke-knowledge-view`）

`spoke-knowledge-view` 是渐进式知识检索的可选能力：L0 浏览卡片、L1 提供者自定义 section 大纲，以及由 `knowledge.hydrate` 交付的 L2 固定 section 文本。该能力族定义线形状、门控顺序与交付规则；section 的发现、标识、label、文本、编码、字节范围、digest 与大纲顺序由提供者负责。

基线 get/list 响应仍为 `KnowledgeEntry` / `KnowledgeEntry[]`，且不在 `KnowledgeEntry.body` 中增加 section 目录。

## 能力

| 方面 | 契约 |
|------|------|
| 能力字符串 | `spoke-knowledge-view` —— `HostCapabilityManifest.capabilities` 的可选成员 |
| 协商 | `negotiated_capabilities` 中的精确成员关系；双方都必须声明 |
| 行能力 | `port.knowledge.get` 与 `port.scope.list_knowledge_entries` 为 `spoke-knowledge`；`assemble` 为 `spoke-baseline` |
| 基线影响 | 无。从未声明该标志的宿主与之前完全一致，`spoke-baseline` 不授权任何视图请求 |
| 组合 | 与 `spoke-assemble-exclusion` 组合：任一标志协商成功时，每个返回的 `AssembleEntry` 恰好携带一次 `revision` |
| Connect 表面 | 三个读取操作上的视图成员，以及整操作 `knowledge.hydrate` |

携带 `knowledge_view` 的请求在该操作的行李之外还需要已协商的标志。缺少该标志时，响应方在任何准入或提供者调用之前应答 `capability_missing`，且没有处理器副作用。

## 分层

| 层 | 载荷 | 包含 | 绝不包含 |
|----|------|------|----------|
| **L0 卡片** | 用于浏览的身份信息与一行描述 | `entry_id`、`entry_type`、`canonical_name`、`revision`、存在时的 `summary` | 属性映射、section 正文、来源元数据 |
| **L1 大纲** | 导航信息：条目包含什么、如何获取 | L0 的全部内容，外加每个 section 一个 hydration handle 及其 label 与字节大小 | section 文本、后代正文 |
| **L2 span** | handle 所指定 revision 的文本 | 文本、section id、`revision`、可选的字节范围与 digest | 其他 section、未请求的元数据 |

L2 仅由 `knowledge.hydrate` 提供。三个带视图的读取操作接受 `l2` 为 schema 合法层，但以接收方不支持为由拒绝。

## 请求载体

`knowledge_view?: { layers: KnowledgeViewLayer[] }` 搭载在 `port.knowledge.get` 请求载荷、`port.scope.list_knowledge_entries` 请求载荷与 `AssembleRequest` 上，刻意不作为共享 `Scope` 的成员。

| 字段 | 类型 | 契约 |
|------|------|------|
| `layers` | `("l0" \| "l1" \| "l2")[]` | 非空且唯一；输入顺序无语义 |

L1 包含 L0，因此 `layers: ["l1"]` 被规范化为 `["l0", "l1"]`。唯一的规范化是在请求 L1 时补上 L0；任何已请求的层都不会被丢弃或替换。

## `KnowledgeViewEntry`

`port.knowledge.get` 返回单个裸 `KnowledgeViewEntry`；`port.scope.list_knowledge_entries` 返回裸 `KnowledgeViewEntry[]`。请求本身已指明形状，因此不增加包装或判别字段。

| 字段 | 类型 | 契约 |
|------|------|------|
| `entry_id`、`entry_type`、`canonical_name` | string | 身份卡片 |
| `revision` | `[0, 2^53]` 内的精确整数 | 固定的具体修订；`0` 是真实修订 |
| `summary` | string，可选 | 存在时原样复制 `KnowledgeEntry.body.summary`；不裁剪、不强制转换，也不被 assemble 的 `snippet` 取代 |
| `layers` | `("l0" \| "l1")[]` | 规范值 `["l0"]` 或 `["l0", "l1"]` |
| `outline` | `HydrationHandle[]` | 当且仅当 `layers` 含 `l1` 时出现；条目无 section 时为 `[]` |

视图绝不携带 `body`、`status`、属性映射、section 文本或后代正文。请求只指定所选节点，绝不隐式遍历子节点。

## `HydrationHandle`

| 字段 | 类型 | 契约 |
|------|------|------|
| `entry_id` | string | handle 固定的条目 |
| `revision` | `[0, 2^53]` 内的精确整数 | handle 固定的修订 |
| `section_id` | 非空 string | 在一个 `(entry_id, revision)` 内不透明；不全局唯一，跨修订无含义 |
| `label` | 非空 string | 必需的导航文本，使 L1 大纲无需再次读取即可使用 |
| `byte_size` | ≥ 0 的精确整数 | 固定 section 文本的精确 UTF-8 字节长度；零合法 |
| `byte_range` | `{ start, end }`，可选 | 半开 UTF-8 范围，满足 `0 <= start <= end` 且 `end - start === byte_size`，相对于该修订的提供者规范表示 |
| `digest` | `{ algorithm: "sha256", value }`，可选 | 对精确 UTF-8 section 字节的 64 位小写十六进制；与 `byte_range` 无关，且不认证提供者 |

handle 是数据而非凭据：任何人都可构造，且它不授予任何权限。hydration 在任何字节读取之前，依据条目当前披露与调用方已准入作用域重新授权每个 handle。同一目录内的重复 `section_id` 被拒绝，格式错误的提供者目录数据使整个操作以 `INVALID_PACKET_INPUT` 失败，并由 `details.field` 指明违规成员（`section_id`、`label`、`text`、`byte_range`、`digest`、`sections`）。宿主绝不发出部分大纲，也不静默丢弃 section。

## Section 目录与提供者 port

提供者通过一个以唯一固定修订为键的方法暴露目录。投影器校验返回的目录确实命名了请求的条目与修订、且 `sections` 为数组；指向其他条目或修订的目录失败关闭。

| 技术栈 | Port |
|--------|------|
| TypeScript | `KnowledgeViewPort.getKnowledgeViewSectionCatalog(entryId, revision): Promise<SpokeResult<KnowledgeViewSectionCatalog>>`；注入面 `KnowledgeViewPorts.asKnowledgeView()` |
| Rust | `KnowledgeViewPort::get_knowledge_view_section_catalog(&self, entry_id: &str, revision: u64) -> SpokeResult<KnowledgeViewSectionCatalog>`；注入面 `KnowledgeViewPorts::as_knowledge_view` |

`KnowledgeViewSectionCatalog` 为 `{ entry_id, revision, sections }`。每个 section 携带 `section_id`、`label`、`text`，以及可选的 `byte_range` / `digest`；投影器用目录的 `(entry_id, revision)`、这些 section 字段，以及作为 `text` UTF-8 长度的 `byte_size` 组合出每个 handle。大纲顺序由提供者定义，并在同一修订内确定。

目录只在需要时读取：

- get/list：仅 L0 的请求不读取目录。单条 get 的 L1 请求读取所选条目修订的目录一次；list 的 L1 请求为每个列出的条目修订读取一个目录，且都在准入与授权读取之后。
- `assemble`：仅 L0 不读取目录。L1 请求下，宿主先校验每个已授权候选的修订、应用排除与 `max_entries`，然后只为幸存条目读取目录。
- 请求 L1 但没有可用的 `KnowledgeViewPort` 时，操作以 `CAPABILITY_PORT_MISSING` 拒绝，`details.method = "getKnowledgeViewSectionCatalog"`，不会提供缺少目录的大纲。

## 候选修订要求

`KnowledgeEntry.revision` 在数据模型中保持可选以兼容基线，但每个被适配为视图响应的已授权候选必须携带具体修订：`[0, 2^53]` 内的精确整数。缺失或格式错误的修订使整个操作以 `INVALID_PACKET_INPUT` 与 `details = { entry_id, field: "revision", capability }` 拒绝；不返回任何条目、列表或部分结果，缺失绝不是通配符。

排除激活时 `details.capability` 为 `spoke-assemble-exclusion`，否则为 `spoke-knowledge-view`。在 `assemble` 路径上，完整的已授权候选集在排除、截断或任何目录读取之前校验，因此提供者错误无法掩盖缺失修订的拒绝。

## 拒绝与优先级

视图处理在一条有序链上首次拒绝即胜出：层集合形状、能力成员关系、L2 支持、授权/准入、提供者读取。

| 条件 | 结果 |
|------|------|
| `layers` 超出 `l0` / `l1` / `l2`、为空集合或存在重复层 | `INVALID_INPUT`，无 `details.reason`，无部分结果。在所有能力判定与 port 读取之前运行 |
| 存在的 `knowledge_view` 不是对象，或携带 `layers` 之外的成员 | 原始形状门上的 `INVALID_INPUT`；成员缺省即不声明视图要求 |
| 形状合法但未协商该标志的视图请求 | 在任何准入或提供者调用之前返回 `capability_missing` |
| 已协商标志时 get/list/assemble 的层集合含 `l2` | schema 合法但接收方不支持：`invalid_input`，`details = { reason: "unsupported_view_layer", layer: "l2" }`；无条目、span 或回退正文 |

在 `assemble` 上，视图合取在请求形状、条件性的 `ke-ownership` 合取、`spoke-cognition` 合取与 `spoke-assemble-exclusion` 合取之后、准入或任何提供者调用之前运行。两个知识读取中，它在原始载荷/所有权拒绝与认知门之后运行。

## 固定 hydration（`knowledge.hydrate`）

`knowledge.hydrate` 是唯一返回 L2 的操作。它是只读、能力门控的操作，没有 idempotency key，只有一行静态分发（`spoke-knowledge-view`），也没有 scope 成员：已认证对等节点已准入的 principal 与 scope 授权每个 handle。

### 请求与响应

```ts
interface KnowledgeHydrateRequest {
  handles: HydrationHandle[];     // 1..1000，唯一 (entry_id, revision, section_id)
}

interface KnowledgeHydrateSpan {
  handle: HydrationHandle;        // 精确回显请求的 handle，逐成员一致
  text: string;                   // 固定的 UTF-8 section 文本
}

interface KnowledgeHydrateResponse {
  spans: KnowledgeHydrateSpan[];  // 仅可服务的 handle，按请求顺序
}
```

请求对象与每个 handle 对象都是封闭的。请求顺序即服务顺序，不排序也不规范化。

### 形状门

完整的 handle 集合在能力、准入或任何 port 调用之前校验；被拒的集合使整个请求以 `INVALID_INPUT` 失败且无部分结果：

- `handles` 是 1–1000 个 handle 的数组；为空、超限或非数组时以 `details.field = "handles"` 失败。
- 未知成员被拒绝：请求对象上的未知成员对应 `details.field = "handles"`，handle 上的未知成员对应 `details.field = "handles[i].<member>"`。未知键在被检查对象内按 UTF-16 代码单元顺序选取。
- `entry_id`、`section_id` 与 `label` 为字符串，且 `section_id` / `label` 非空。
- `revision`、`byte_size`、`byte_range.start` 与 `byte_range.end` 为 `[0, 2^53]` 内的精确整数；`byte_size` 满足 `>= 0`；存在的 `byte_range` 满足 `start <= end` 且 `end - start === byte_size`。
- `digest` 存在时为 `{ algorithm: "sha256", value: <64 位小写十六进制> }`。
- 两个 handle 共享 `(entry_id, revision, section_id)` 时整个请求失败。

### 服务顺序

| 路径 | 顺序 |
|------|------|
| 进程内 | 请求形状 → hydration port 可用性（`CAPABILITY_PORT_MISSING`，`details.method = "readKnowledgeHydrationSpan"`）→ 按请求顺序每个 handle 一次 port 调用 |
| Connect | 信封认证（含对 `revision`、`byte_size`、`byte_range.start`、`byte_range.end` 的精确整数守卫）→ 原始请求形状门，置于分发门**之前**，因此格式错误、为空或超限的集合即使在未协商会话上也应答 `INVALID_INPUT` → 分发门（标志未协商时 `capability_missing`）→ hydration 服务面探测（`CAPABILITY_PORT_MISSING`，绝不为 `op_unsupported`）→ 已认证对等节点准入（`NOT_AUTHORIZED`，无 `details`，零 port 调用）→ 相同的逐 handle 遍历 |

能力成员关系是分发前置条件，不是纯操作自身的属性。

### 通用缺失

宿主无法服务的 handle —— 未知条目、未知 section、已裁剪或未保留的修订、不可披露条目、超出作用域的条目 —— 通过省略其 span 应答。响应不为缺失 handle 携带任何标记、代码或计数，因此保留状态、披露状态与存在状态都不会泄漏。hydration 绝不用更新的修订、兄弟节点或完整条目替代。混合请求成功时，其可服务 span 是请求 handle 的子序列。

### 校验与提供者故障

每个返回的 span 在接纳前校验，首个故障胜出：回显的 `handle` 必须与请求 handle 逐成员相等（`details.field = "handle"`），`text` 的 UTF-8 长度必须等于 `byte_size`（`"byte_size"`），携带的 `digest` 必须按 SHA-256 重新计算（`"digest"`）。校验故障使整个请求以 `INVALID_PACKET_INPUT` 与 `details = { entry_id, section_id, field, capability: "spoke-knowledge-view" }` 拒绝。

提供者拒绝原样传递 —— 其代码与 details 即请求的失败 —— 并停止遍历。两类故障都不是成功、通用缺失或更新的修订，后续 handle 不再获得调用。

### 每个 handle 一次调用

库对每个有效 handle 恰好调用提供者一次，按请求顺序，携带已准入的 principal、scope 与完整 handle；遍历在首个故障处停止。提供者在该调用内原子地重新授权该 handle，然后读取固定 span，或在未读取任何字节的情况下返回 `undefined` / `None`。库不代提供者授权、批处理或缓存，port 不携带请求 id 或批上下文。

Connect 服务预算（`invoke_timeout_ms` / `invokeTimeoutMs`）约束签名响应的等待，而非遍历：超时返回一个 `INTERNAL_ERROR`，`details.kind = "timeout"`，而已为 N 个 handle 发起的遍历会继续最多 N 次串行提供者调用，其结果被丢弃。宿主应按其服务的最大 handle 集合设定预算，因为 `handles × 提供者延迟` 可能超出预算。

### 无隐式遍历

hydration 只返回请求指定的 span。它不展开容器、不列出兄弟 section、不获取后代；调用方要获取其他 section 需请求其 handle。

## 提供者 port

hydration 是与 `KnowledgeViewPort` 并列的单方法 port，不是其成员，也绝不是 `HistoryPort`：

| 技术栈 | Port |
|--------|------|
| TypeScript | `KnowledgeHydrationPort.readKnowledgeHydrationSpan(principal, scope, handle): Promise<SpokeResult<KnowledgeHydrateSpan \| undefined>>`；注入面 `KnowledgeHydrationPorts.asKnowledgeHydration()` |
| Rust | `KnowledgeHydrationPort::read_knowledge_hydration_span(&Principal, &Scope, &HydrationHandle) -> SpokeResult<Option<KnowledgeHydrateSpan>>`；注入面 `KnowledgeHydrationPorts::as_knowledge_hydration` |

## Connect 与 RemoteAdapter 表面

Connect 在原始载荷上声明要求：三个读取操作上只有对象值的 `knowledge_view` 才是声明的视图请求；成员缺省不声明任何内容，存在的非对象在形状门上为 `INVALID_INPUT`。签名 `ErrorEnvelope` 携带与进程内 `SpokeResult` 相同的代码与 details。

`RemoteAdapter` 在不变的基线方法旁新增两个视图方法：

| TypeScript | Rust | `op` | 发送 | 返回 |
|------------|------|------|------|------|
| `getKnowledgeEntryView(entryId, knowledgeView, scope = null)` | `get_knowledge_entry_view(entry_id, knowledge_view, scope)` | `port.knowledge.get` | `{ entry_id, knowledge_view }` | 裸 `KnowledgeViewEntry` |
| `listKnowledgeEntriesView(scope, knowledgeView)` | `list_knowledge_entries_view(scope, knowledge_view)` | `port.scope.list_knowledge_entries` | `{ scope, knowledge_view }` | 裸 `KnowledgeViewEntry[]` |

get 视图方法遵循基线带作用域 get 的可选作用域标记规则；list 方法始终发送其必需作用域。成功必须绑定到它应答的请求：条目 id 不匹配、层列表不同于请求的规范层、L1 缺失或多余 `outline`、格式错误的 handle，或会话未协商的成功，都是传输故障（`INTERNAL_ERROR`，`details.kind = "transport"`），绝不是成功。

hydration 是一行整操作，不是 `port.*` 方法：

| TypeScript | Rust | `op` | 请求 `payload` | 成功 `payload` | 所需能力 |
|------------|------|------|----------------|----------------|----------|
| `hydrateKnowledge(request)` | `hydrate_knowledge(&request)` | `knowledge.hydrate` | `KnowledgeHydrateRequest` 本身 | `KnowledgeHydrateResponse`（`{ spans }`） | `spoke-knowledge-view` |

两个方法都直接发送未包装的请求对象，且不接受 principal、scope 或方法名参数：会话的已认证对等节点是唯一身份，由宿主准入。TypeScript 方法在发送前对调用方整个请求做快照，因此已发送载荷与成功绑定不会观察到后续修改。

客户端将该成功绑定到该快照：会话已协商该标志；载荷是封闭的 `{spans}` 对象；绑定的请求没有重复 `(entry_id, revision, section_id)` 身份；每个 span 是封闭的 `{handle, text}`，其 handle 与某个请求 handle 深度相等、至多一次、按请求顺序（子序列）；每个 `text` 的 UTF-8 长度等于 `byte_size`；携带的 `digest` 对文本字节重新计算。任何违规都是 `INTERNAL_ERROR`，`details.kind = "transport"`。

### 服务面

| 能力族 | TypeScript | Rust | 服务规则 |
|--------|------------|------|----------|
| 视图投影 | `connectResponder` 内联 | `ConnectResponder` 内联 | 搭载在三个读取操作上；没有独立服务 trait |
| Hydration | `RemoteHydrationService`，由 `HydrationPortService` 基于提供者 `KnowledgeHydrationPort` 实现 | `RemoteHydrationService`，由 `HydrationPortService` 实现 | 非本族 op 以 `CAPABILITY_PORT_MISSING` 拒绝，`details.method = "readKnowledgeHydrationSpan"`；原始形状门再次运行，已认证对等节点经 `HydrationAdmission`（`= HistoryAdmission`）准入，随后调用委托给共享的 `hydrateKnowledge` 遍历 |

TypeScript 以 `KNOWLEDGE_OP_HYDRATE` 常量命名该 op；Rust 匹配字面量 `"knowledge.hydrate"`。该服务只读：没有 idempotency key、去重或结果不确定信封。

原生绑定（`RemoteAdapterFFI`、`MultiPeerRouterFFI`）不暴露视图或 hydration 方法：视图读取与 hydration 通过 TypeScript 客户端和 Rust 参考实现提供，绑定使用者通过其嵌入的客户端表面访问。

## 相关

- [Ops 线上参考](/zh/reference/ops#知识视图-spoke-knowledge-view) —— 信封、层集合与响应事实。
- [数据模型参考](/zh/reference/data-model#知识视图-spoke-knowledge-view) —— `KnowledgeViewEntry` 与 `HydrationHandle` 字段。
- [Connect 参考](/zh/reference/connect#知识视图门控-spoke-knowledge-view) —— 分发门、服务顺序与拒绝映射。
- [协议参考](/zh/reference/protocol) —— 能力标志与 schema 清单。
- [概念](/zh/explanation/concepts) —— 渐进式检索与装配的关系。
