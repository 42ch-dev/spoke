---
title: connect 参考
---

# connect 参考（Connect reference）

connect 是面向跨进程 SPOKE 主机的可选**交互信封族**（`spoke-connect` 能力标志）：签名清单交换、会话上下文、远程 op 调用与可扩展鉴权。该族是增量的 —— 基线合规与基线 schema 保持不变。以下字段表溯源到 [`schemas/connect/`](https://github.com/42ch-dev/spoke/tree/main/schemas/connect) 中的已提交 schema。

## 六个信封

### ConnectHello —— 签名清单交换

必填：`protocol_version`、`peer_id`、`nonce`、`host`、`signature`、`extensions`。

| 字段 | 说明 |
|------|------|
| `protocol_version` | 消费方在 `ConnectHello` 中设置的 `protocol_version` 值是 **1**（hello 交换未升版；hello 签名字段集与 `spoke-connect-hello-jcs-v1` 算法不变）。协议版本 **2 是当前的**规范性 connect 协议版本：它在 **post-hello** 线上增加必填的逐信封签名，由 RemoteAdapter 内部强制执行，消费方从不把它作为字段值设置（见[信封认证（protocol_version 2）](#信封认证-protocol-version-2)）。绑定的 `protocolVersion()` 报告的是 hello 版本（1）。 |
| `peer_id` | 发送方网络身份 —— 协议 v1：Ed25519 的 libp2p identity-spec PeerId 字符串（protobuf `PublicKey` 的 base58btc 身份 multihash）。对协议逻辑不透明；`noise-peerid` allowlist 的信任根 |
| `nonce` | 单次使用重放 nonce，绑定进签名对象 |
| `peer_nonce` | 仅响应方使用的拨号绑定：发起方的 nonce，由响应方回显并绑定进其签名对象。发起方 hello 中缺省；发起方拒绝 `peer_nonce` 与其自身 nonce 不一致的响应方 hello |
| `host` | 完整内嵌 `HostCapabilityManifest`（含 `host.extensions`）；属于签名对象的一部分 |
| `signature` | 对 JCS 规范化签名对象的原始签名字节，base64url（无填充）编码 |
| `extensions` | 产品字段袋；不在签名覆盖范围内 |

### ConnectSession —— 已建立的会话上下文

必填：`session_id`、`initiator_peer_id`、`responder_peer_id`、`opened_at`、`negotiated_capabilities`、`initial_sequence`、`extensions`。已提交的 schema 同样把 `signature` 列为必填，因为它描述 protocol_version 2 的线形状；protocol_version 1 的对端早于该字段。

| 字段 | 说明 |
|------|------|
| `session_id` | 不透明会话 id（建议 UUID；schema 不强制） |
| `initiator_peer_id` / `responder_peer_id` | 拨号的对端 / 接受的对端 |
| `opened_at` | 会话开启时间（UTC） |
| `negotiated_capabilities` | 双方 `capabilities[]` 的交集（或协商子集）；双方都声明时包含 `spoke-connect` |
| `initial_sequence` | 首次 invoke 请求使用的序列 —— 协议版本 1 与 2 均为常量 0 |
| `signature` | 仅 v2、必填、minLength 86 maxLength 86 —— 对 JCS 规范化签名对象的 64 字节 Ed25519 签名的 base64url（无填充）编码（`spoke-connect-session-jcs-v1`）；见[信封认证（protocol_version 2）](#信封认证-protocol-version-2) |
| `extensions` | 产品 namespace 袋 |

### ConnectInvokeRequest / ConnectInvokeResponse —— 远程 op 调用

`ConnectInvokeRequest` 必填：`session_id`、`sequence`、`request_id`、`op`、`payload`、`extensions`。已提交的 schema 同样把 `signature` 列为必填，因为它描述 protocol_version 2 的线形状。

| 字段 | 说明 |
|------|------|
| `session_id` | 不透明会话 id |
| `sequence` | 本发送方按会话单调递增的出站序列；逻辑 u64，上限 2^53−1（JSON 安全） |
| `request_id` | 调用方生成的关联 id（建议 UUID） |
| `op` | 开放词汇。核心列表（记录在案，不强制）：`upsert`、`promote`、`relate`、`check`、`assemble`、`extract`、`project`、`compute`；保留 `port.*` 前缀用于 RemoteAdapter port 方法（见 [Port-method ops（RemoteAdapter）](#port-method-ops-remoteadapter)；`extract` 核心 op 见[知识抽取与归属（RemoteAdapter）](#知识抽取与归属-remoteadapter)） |
| `payload` | 不透明 JSON —— 面向 SPOKE ops 时，必须是所命名 op 的完整既有 ops 请求信封 |
| `auth` | 可选会话中证明块；主要鉴权是握手。使用时形状按方法决定。在 protocol_version 2 线上存在时，`auth` 包含在 JCS 签名对象中 |
| `signature` | 仅 v2、必填、minLength 86 maxLength 86 —— 对 JCS 规范化签名对象的 64 字节 Ed25519 签名的 base64url（无填充）编码（`spoke-connect-invoke-request-jcs-v1`）；见[信封认证（protocol_version 2）](#信封认证-protocol-version-2) |
| `extensions` | 产品 namespace 袋 |

`ConnectInvokeResponse` 是成功 `{ payload }` **或** `{ error }` —— 与 ops 线上相同的单一失败方言；失败复用共享 `ErrorEnvelope`。两个分支在 protocol_version 2 下都增加必填 `signature`：

| 分支 | v2 `signature` |
|------|----------------|
| 成功 `{ session_id, sequence, request_id, payload, extensions }` | 必填，minLength 86 maxLength 86 —— 对 `{session_id, sequence, request_id, payload}` 的 `spoke-connect-invoke-response-jcs-v1` |
| 错误 `{ session_id, sequence, request_id, error, extensions }` | 必填，minLength 86 maxLength 86 —— 对 `{session_id, sequence, request_id, error}` 的 `spoke-connect-invoke-response-jcs-v1` |

### ConnectAuthChallenge / ConnectAuthResponse —— 可扩展鉴权

`ConnectAuthChallenge` 必填：`challenge_id`、`method`、`challenge`、`extensions`。`ConnectAuthResponse` 必填：`challenge_id`、`method`、`proof`、`extensions`。

| 字段 | 说明 |
|------|------|
| `challenge_id` | 关联 id，由响应回显 |
| `method` | 开放词汇。核心列表（记录在案，不强制）：`noise-peerid`、`capability-token`；保留名：`did` |
| `challenge` / `proof` | 不透明、按方法区分的材料；对 `capability-token`，`proof` 为 `{ v, claims, sig }`，`sig` 只覆盖 JCS(`claims`) |

## 身份

`peer_id` 是网络信任根：libp2p identity-spec PeerId（Ed25519，base58btc 身份 multihash）。`host_id` 是内嵌 `HostCapabilityManifest` 中的咨询性应用标签。两者保持独立 —— 一个主机可随时间呈现多个 peer id，而一个 peer id 恰好由一个 Ed25519 公钥推导。

## 签名握手（`spoke-connect-hello-jcs-v1`）

1. 连接双方交换已签名的 `ConnectHello`。
2. **发起方** hello 的签名对象为 `{protocol_version, peer_id, nonce, host}`（4 个字段，`peer_nonce` 缺省）；**响应方** hello 的签名对象为 `{protocol_version, peer_id, nonce, host, peer_nonce}`（5 个字段，`peer_nonce` = 发起方的 nonce，即拨号绑定）。顶层 `extensions` 与 `signature` 排除在外。
3. 对象经 RFC 8785 JCS 规范化（[RFC 8785](https://www.rfc-editor.org/rfc/rfc8785)）。
4. 字节用 Ed25519 密钥对签名；原始签名以无填充 base64url 编码（[RFC 4648 §5](https://www.rfc-editor.org/rfc/rfc4648)）。
5. 接收方仅在以下全部满足时接受：协议版本为 1、声称的 `peer_id` 等于已认证的远端对等节点、密钥能推导出该 peer id、对等节点在已配置 allowlist 中（空 allowlist 拒绝全部 —— fail-closed）、签名按角色感知的字段集校验通过、且 `(peer_id, nonce)` 对是新的（单次使用，进程生命周期）。
6. 拨号绑定：发起方额外要求响应方签名的 `peer_nonce` 等于其自身 nonce —— 捕获的响应方 hello 无法重放进新的拨号（例如客户端重启导致内存 nonce 存储重置之后）。

## 信封认证（protocol_version 2）

协议版本 **2** 在协议层对每条 post-hello 影响信任的信封 —— `ConnectSession`、`ConnectInvokeRequest`、`ConnectInvokeResponse` —— 做认证，使用逐信封 JCS + Ed25519 签名字段集，构造与 `spoke-connect-hello-jcs-v1` 相同，扩展为三个新算法 id。接收方在协议层校验信封真实性，独立于传输层的 TLS 或 Noise；传输层提供的已认证对等节点身份不会放宽规则。

### 算法 id

| 算法 id | 信封 |
|---------|------|
| `spoke-connect-hello-jcs-v1` | `ConnectHello`（不变） |
| `spoke-connect-session-jcs-v1` | `ConnectSession` |
| `spoke-connect-invoke-request-jcs-v1` | `ConnectInvokeRequest` |
| `spoke-connect-invoke-response-jcs-v1` | `ConnectInvokeResponse` |

四个算法共享同一构造：RFC 8785 JCS → UTF-8 字节 → Ed25519 签名/校验 → 无填充 base64url。签名密钥是发送方的对等节点身份 Ed25519 私钥；校验使用推导出已认证握手 `peer_id` 的公钥。

### 已签名字段集

每个签名对象都是线上信封的严格子集（精确键，无其它）。`extensions` 与 `signature` 排除在外 —— `extensions` 不在签名覆盖范围内，不参与信任决策：

- **`ConnectSession`**：`{session_id, initiator_peer_id, responder_peer_id, opened_at, negotiated_capabilities, initial_sequence}`
- **`ConnectInvokeRequest`**：`{session_id, sequence, request_id, op, payload}`，且当 `auth` 在线上存在时**另加** `auth`
- **`ConnectInvokeResponse`** 成功分支：`{session_id, sequence, request_id, payload}`
- **`ConnectInvokeResponse`** 错误分支：`{session_id, sequence, request_id, error}`

两个响应分支分别对其字段集签名；`signature` 字段必须是 64 个原始签名字节的规范 base64url（无填充）编码。

### 校验规则

对每条 v2 post-hello 信封，接收方：（1）检查 `signature` 存在；（2）执行规范编码往返检查；（3）按锁定的字段集构造签名对象；（4）用 RFC 8785 JCS 规范化；（5）用对等节点的握手 Ed25519 公钥校验；（6）断言会话绑定（`session_id` 绑定到已建立会话，对等节点标识与已认证握手一致）。任一失败都拒绝该信封。签名绑定到会话：未绑定到已建立会话的 `session_id` 被拒绝，从一个会话捕获的信封重放进另一个会话会在另一个会话的握手密钥下校验失败。

### 版本策略

| 方向 | 行为 |
|------|------|
| v2 对等节点 ↔ v1 对等节点 | v2 侧在已校验握手中看到 `protocol_version: 1` 并拒绝建立 —— v1 侧无法产生带签名的会话/invoke 信封。拨号 fail-closed |
| 双方 v2 | 会话在 v2 规则下建立；所有 post-hello 信封携带必填 `signature` |
| 双方 v1 | 仅传统 v1 互操作 |
| 未知版本（> 2） | 通告未知版本的握手在版本门禁 fail-closed（版本检查是握手校验第 1 步，先于签名校验），按混合版本拨号处理 |

hello 签名字段集（4 字段发起方 / 5 字段响应方）不变；拨号绑定 `peer_nonce` 规则保留。

### 错误映射

信封认证失败使用共享 `ErrorEnvelope` 词汇：`auth_failed` 覆盖缺失、无效、非规范或字段集漂移的签名与会话绑定不匹配。在 RemoteAdapter 面上，这些以 `SpokeResult` 拒绝呈现 —— `INTERNAL_ERROR`，`details.kind` ∈ {`envelope_auth_missing`、`envelope_auth_invalid`、`envelope_auth_session_unbound`} —— 而混合或未知版本 hello 以专用种类使拨号失败：`RemoteAdapterError::ProtocolVersionMismatch`（Rust）/ `CoreError`（`code: "protocol_version_mismatch"`，TS），经 FFI 以 `FfiError.Dial`（`kind: "protocol_version_mismatch"`）呈现；无 adapter 实例。版本门禁是握手校验第 1 步 —— 先于签名校验 —— 因此任何版本不匹配的 hello（无论签名是否有效）都以该专用种类失败。

### 强制

RemoteAdapter（TypeScript `./remote` 子路径、Rust `remote-adapter` feature）与 connect 客户端在它们发射或接受的每条 post-hello 信封上内部强制 v2 逐信封认证，无需任何配置：拨号在建立时校验签名的 `ConnectSession` 快照，每个出站 invoke 请求都签名，每条关联响应在关联回显检查后校验。hello 交换保持在协议版本 1。`ConnectAuthChallenge` / `ConnectAuthResponse` 携带方法特定的证明，本身已绑定签名；它们不在 v2 逐信封签名范围内。

## 排序与关联

每个会话、每个方向的单调 `sequence` 计数器从 0 开始；序列溢出会关闭会话并开启新会话。invoke 响应回显 `session_id` / `sequence` / `request_id` —— 任何不匹配都会使关联校验失败。接收方强制入站序列单调性，并以 `invalid_sequence` 线上信封应答重放或乱序序列。

## 会话核心状态机

会话核心为每个本地节点、每个会话跟踪一个逻辑状态：

| 状态 | 含义 |
|------|------|
| `Disconnected` | 无传输会话；本会话无出站序列 |
| `Handshaking` | 传输已建立；hello 在途；invoke 尚未被授权 |
| `Established` | 双方 hello 均被接受；`session_id` 已分配；出站计数器 = 0；入站期望 = 0 |
| `Closed` | 会话不可用（序列耗尽、传输丢失、认证失败、本地关闭）；开启新会话 —— 序列不回绕 |

| 转换 | 触发 | 守卫 / 效果 |
|------|------|-------------|
| `Disconnected` → `Handshaking` | 传输连接 / 接受 | —— |
| `Handshaking` → `Established` | 本地接受远端 hello 且远端接受本地 hello | allowlist + 签名 + nonce 单次使用；拨号绑定（响应方签名的 `peer_nonce` = 发起方 nonce）；会话对等节点标识绑定到已认证 hello 的 `peer_id`；`negotiated_capabilities` = 协商子集；出站计数器 = 0 且入站期望 = 0 |
| `Handshaking` → `Closed` | 任一 hello 门禁失败 | 被拒绝 hello 的 nonce 不记录 |
| `Established` → `Established` | 出站 invoke | 原子分配 `sequence = last + 1`（从 0 开始）；附加新 `request_id`；发送 |
| `Established` → `Established` | 入站 invoke | 仅当 `sequence == next_expected_inbound`（从 0 开始）时接受，然后前进；否则以线上错误拒绝且无处理方副作用 |
| `Established` → `Established` | 入站响应 | 仅当回显某挂起请求的 `session_id`、`sequence` 与 `request_id` 时接受；否则关联失败 |
| `Established` → `Closed` | 下一个出站序列将超过 2^53−1、传输丢失或本地关闭 | 不回绕 |

在 v2 线上，序列/关联检查先运行，但在信封认证校验通过前不推进会话状态（见[信封认证（protocol_version 2）](#信封认证-protocol-version-2)）。

## 鉴权方法

| 方法 | 工作原理 |
|------|----------|
| `noise-peerid` | 握手默认：allowlist 准入加签名握手，远端对等节点由传输层（noise）认证 |
| `capability-token` | 提权 / 会话中授权：受信任签发方以 Ed25519 对一组短声明（`iss` / `sub` / `aud` / `capabilities` / `exp`，可选 `iat` / `jti`）做 JCS 签名；证明经挑战/响应交换或逐 invoke 的 `auth` 携带。校验强制签发方信任、主体/受众绑定、过期与时钟偏差。受信任签发方列表为空时该方法被禁用（fail-closed） |

## 能力词汇（Capability vocabulary）

每个操作映射到会话 `negotiated_capabilities` 上它所需的能力（dispatch gate 评估协商集，而非仅远端 manifest）：

| 操作 | 所需能力 |
|------|----------|
| `upsert`、`promote`、`relate`、`check`、`assemble`（以及其余 `port.*` 基线操作） | `spoke-baseline` |
| `port.knowledge.get`、`port.knowledge.put`、`port.scope.list_knowledge_entries` | 显式要求 `spoke-knowledge`；`spoke-baseline` 不满足该要求 |
| `extract` | `ke-extraction` |
| `project`、`compute`（以及 `port.computable.*`） | `l2-computable` |
| `listForkTimelineEvents`（以及 `port.fork.*`） | `l5-fork` |
| 携带非空 `scope.viewpoint` 的 `port.scope.list_knowledge_entries`、`port.scope.list_timeline_events`、`port.fork.list_timeline_events` | 该行能力**外加** `ke-ownership` |
| 声明 `scope` 的 `port.knowledge.get`、`port.knowledge.put` | 该行能力**外加** `spoke-knowledge-scoped` |
| 携带非空 `exclude_injected` 的 `assemble` | 该行能力**外加** `spoke-assemble-exclusion` |
| 声明 `knowledge_view` 的 `port.knowledge.get`、`port.scope.list_knowledge_entries`、`assemble` | 该行能力**外加** `spoke-knowledge-view` |
| `knowledge.hydrate` | `spoke-knowledge-view` |
| `knowledge.adopt` | `spoke-knowledge-adoption` **外加** `spoke-knowledge`；任一标志单独都不满足门禁 |
| `history.revisions.get`、`.list`、`.diff`、`.prune` | `spoke-history`；Scope 携带 `scope.cognition` 的请求还需 `spoke-cognition` |
| `memory.*` —— 26 个核心 op | `spoke-memory` |
| `memory.reflections.state`、`.list`、`.generate` | `spoke-memory` **外加** `spoke-memory-reflection` |
| `memory.exports.create`、`.get`、`memory.imports.stage`、`.activate`、`.discard` | `spoke-memory` **外加** `spoke-memory-transfer` |
| 携带其声明认知载体的 `assemble`（或任何已列出 op） | 该行能力**外加** `spoke-cognition` |
| 产品自定义操作 | 产品文档化的能力 |

`assemble` 保持其静态 `spoke-baseline` 行，响应方在 TypeScript 与 Rust 中经知识准入面提供该 op：先进行完整原始请求形状校验，然后是认知合取、排除合取、视图能力合取与其已协商 L2 拒绝、准入与准入作用域相等/收窄检查，最后才是编排。在这些准入前步骤上的形状或能力拒绝不产生任何提供者或原始处理器调用：形状合法的非空 `exclude_injected` 在未协商 `spoke-assemble-exclusion` 时以 `capability_missing` 拒绝；畸形请求以 `INVALID_INPUT` 拒绝。准入拒绝或声明作用域不等于准入作用域时，在准入面执行之后以 `NOT_AUTHORIZED` 拒绝，因此不产生任何端口读取（准入调用本身不是端口读取）；匹配的选择器在任何端口读取之前收窄到准入作用域。零服务预算在任何准入之前返回已签名的超时，因此不产生任何准入、提供者或原始处理器调用；正预算下准入与读取共享同一个 deadline。能力门控的候选缺少 `revision` 时失败发生得更晚，在候选读取之后：响应方回答签名的 `INVALID_PACKET_INPUT` ErrorEnvelope，携带 `details = { entry_id, field, capability }` 且不含包，adapter 将其映射回 `INVALID_PACKET_INPUT`。`RemoteAdapter.assemble(request)` 原样发送该 op 并校验签名成功：当任一组合能力（`spoke-assemble-exclusion` 或 `spoke-knowledge-view`）协商成功时，每个返回条目恰好携带一次 `revision`；能力门控的成功缺少 `revision` 时映射为 `INTERNAL_ERROR`，`details.kind = "transport"`。Rust 原始节点在其配置的处理器之前应用相同的 形状 → 认知 → 排除 顺序。

能力令牌授权为其 `capabilities[]` 覆盖的 ops 授权会话成员资格，但并不取代 `negotiated_capabilities` —— 令牌门禁生效时，令牌授权与协商集都必须允许该 op。令牌匹配必须精确命名所需标志：覆盖三个知识操作的授权须包含 `spoke-knowledge`。会话分派与路由同样采用精确成员规则；`spoke-baseline` 只授权基线操作，绝不能替代 `spoke-knowledge`。提供知识服务的基线主机必须声明 `spoke-knowledge` 并挂载作用域知识面。

## Port-method ops（RemoteAdapter）

RemoteAdapter 把每个 `BaselinePorts` 方法代理为一个 connect invoke，携带保留的 `port.*` 产品 op 与不透明的 snake_case 载荷：

| 方法 | `op` | 请求 `payload` | 成功 `payload` |
|------|------|----------------|----------------|
| `getKnowledgeEntry` | `port.knowledge.get` | `{ "entry_id": string, "scope"?: Scope }` | `KnowledgeEntry` |
| `putKnowledgeEntry` | `port.knowledge.put` | `{ "entry": KnowledgeEntry, "expected_base_revision": number \| null, "scope"?: Scope }` | `KnowledgeEntry` |
| `getRelation` | `port.relation.get` | `{ "relation_id": string }` | `Relation` |
| `putRelation` | `port.relation.put` | `{ "relation": Relation, "expected_base_revision": number \| null }` | `Relation` |
| `listKnowledgeEntries` | `port.scope.list_knowledge_entries` | `{ "scope": Scope }` | `KnowledgeEntry[]` |
| `listTimelineEvents` | `port.scope.list_timeline_events` | `{ "scope": Scope }` | `TimelineEvent[]` |
| `putFindings` | `port.finding.put` | `{ "findings": Finding[] }` | `Finding[]` |
| `listRules` | `port.rule.list` | `{ "rule_refs": string[] }` | `Rule[]` |
| `listPeerHostCapabilityManifests` | `port.host.list_peer_manifests` | `{}` | `HostCapabilityManifest[]` |
| `project` | `port.computable.project` | `{ "session_id": string, "entry_id": string, "state": ComputableFieldMap }` | `ProjectResponse` |
| `compute` | `port.computable.compute` | `{ "session_id": string, "entry_id": string, "computable": ComputableFieldMap, "settle": boolean }` | `ComputeResponse` |
| `listForkTimelineEvents` | `port.fork.list_timeline_events` | `{ "scope": { "scope_id": string, "fork_id": string } }` | `TimelineEvent[]` |
| `getKnowledgeEntryView` | `port.knowledge.get` | `{ "entry_id": string, "knowledge_view": KnowledgeViewRequest }` | `KnowledgeViewEntry` |
| `listKnowledgeEntriesView` | `port.scope.list_knowledge_entries` | `{ "scope": Scope, "knowledge_view": KnowledgeViewRequest }` | `KnowledgeViewEntry[]` |
| `getHostCapabilityManifest` | *（无 —— 会话缓存）* | —— | 建立时缓存的远端握手 `host`；无往返 |

可选 `l2-computable`（`project` / `compute`）与 `l5-fork`（`listForkTimelineEvents`）族随同目录交付，与基线行一样按能力门控 —— 库与原生绑定两侧的声明 / 服务 / 驱动 / 拒绝契约见[可选 port 族](#可选-port-族)。两个视图行复用基线知识操作，只在请求载体与被替换的响应形状上不同；其契约见[知识视图参考](/zh/reference/knowledge-view)。

### 整操作服务面（RemoteAdapter）

四个可选族是整操作而非 `port.*` 方法。每个都直接发送未包装的类型化请求对象，不接受方法名参数，并按各自协商出的能力门控：

| 族 | `op` | TypeScript 方法 | Rust 方法 |
|----|------|-----------------|-----------|
| 采纳 | `knowledge.adopt` | `adoptKnowledgeEntry(principal, scope, request)` | `adopt_knowledge_entry(&Principal, &Scope, &KnowledgeAdoptRequest)` |
| Hydration | `knowledge.hydrate` | `hydrateKnowledge(request)` | `hydrate_knowledge(&KnowledgeHydrateRequest)` |
| 历史 | `history.revisions.get` / `.list` / `.diff` / `.prune` | `getHistorySnapshot` / `listHistoryRevisions` / `diffHistoryRevisions` / `pruneHistory`，均为 `(principal, scope, …)` | `get_history_snapshot` / `list_history_revisions` / `diff_history_revisions` / `prune_history`，均为 `(&Principal, &Scope, …)` |
| 记忆 | 34 个 `memory.*` op | 每个 op 一个 camelCase 方法 —— `describe(principal, request)`、`capture(principal, request)`、`recall(principal, request)`、`stageImport(principal, request)`、`generateReflection(principal, request)` 等 | 每个 op 一个 snake_case 方法 —— `describe(principal, request)`、`capture(principal, request)`、`recall(principal, request)`、`stage_import(principal, request)`、`generate_reflection(principal, request)` 等 |

历史方法接受 `(principal, scope, …)`；采纳与记忆方法接受 `(principal, …)`。远端 adapter 使用 principal 参数保持与本地 provider 的兼容性，线上载荷携带请求，身份由已认证对等节点提供。hydration 方法只接受请求对象，不接受 principal、scope 或方法名。

## 可选 port 族

可选族把 port 目录扩展到 `spoke-baseline` 之外。它们遵循与基线行相同的 port 模式 —— manifest 声明的能力、由响应方服务的 provider 面、以及 RemoteAdapter 代理或服务方法 —— 外加一条规则：**该族必须被协商**。双方 manifest 都必须在 `capabilities[]` 中声明它，于是会话的 `negotiated_capabilities`（双方握手交集）包含它；响应方的 dispatch gate 评估协商集，只有一侧声明的族与未知 op 一样被拒绝。

### 声明

| 族 | 能力 | Ops / 表面 | Provider 面 | TypeScript 客户端 | Rust 客户端 | FFI |
|----|------|------------|-------------|-------------------|-------------|-----|
| 可计算会话 | `l2-computable` | `project` / `compute` | `ComputablePort` | `project` / `compute` | `project` / `compute` | `project` / `compute` 回调 |
| 分支时间线 | `l5-fork` | `listForkTimelineEvents` | `ForkTimelineQueryPort` | `listForkTimelineEvents` | `list_fork_timeline_events` | `list_fork_timeline_events` 回调 |
| 声明式请求作用域 | `spoke-knowledge-scoped` | `port.knowledge.get` / `port.knowledge.put` 上的可选 `scope` | `ScopedKnowledgePort` | `getKnowledgeEntryInScope` / `putKnowledgeEntryInScope` | `get_knowledge_entry_in_scope` / `put_knowledge_entry_in_scope` | `get_scoped_knowledge_entry` / `put_scoped_knowledge_entry` 回调 |
| 抽取 | `ke-extraction` | `extract` | `ExtractionPort` | `extract` | `extract` | `extract` 回调 |
| 归属门禁 | `ke-ownership` | 三个带 Scope 读取上的 viewpoint 合取 | 内联于知识面 | 无额外方法 | 无额外方法 | 内联 |
| 历史 | `spoke-history` | 四个 `history.revisions.*` op | `HistoryPort` | `getHistorySnapshot` / `listHistoryRevisions` / `diffHistoryRevisions` / `pruneHistory` | `get_history_snapshot` / `list_history_revisions` / `diff_history_revisions` / `prune_history` | 无 |
| 采纳 | `spoke-knowledge-adoption`（外加 `spoke-knowledge`） | `knowledge.adopt` | `AdoptionPort` | `adoptKnowledgeEntry` | `adopt_knowledge_entry` | 无 |
| 知识视图 | `spoke-knowledge-view` | 三个读取上的视图成员；`knowledge.hydrate` | `KnowledgeViewPort` / `KnowledgeHydrationPort` | `getKnowledgeEntryView` / `listKnowledgeEntriesView` / `hydrateKnowledge` | `get_knowledge_entry_view` / `list_knowledge_entries_view` / `hydrate_knowledge` | 无 |
| 记忆 | `spoke-memory`（外加 `spoke-memory-reflection` / `spoke-memory-transfer`） | 34 个 `memory.*` op | `MemoryPort` | 每个 op 一个方法 | 每个 op 一个方法 | 无 |

Provider 面是 operations crate 的契约（`@42ch/spoke-operations`）；组合类型 `FullPorts` 即 `BaselinePorts & ComputablePort & ForkTimelineQueryPort`。

**FFI 边界。** 原生绑定暴露下方列出的基线、带作用域知识、可计算、分支、抽取与工具回调。它们不暴露历史、采纳、知识视图或 hydration、记忆，以及反思或传输回调，因此这些族只能经 TypeScript 客户端与 Rust 参考实现使用；绑定使用者通过嵌入其中一个客户端来访问。

### 服务（响应方）

响应方经其注入的 `ports` provider 服务 `port.*` 调用。可选族走同一条接缝，分派前做结构性探测 —— gate → probe → serve/deny：

| 面 | 形状 |
|----|------|
| TypeScript —— `connectResponder({ ports })` | `RemoteServePorts`，含 `baseline?: BaselinePorts`、`knowledge?: RemoteKnowledgeFace` 与可选服务面；`withKnowledge(ports, face)` 组合混合主机，`knowledgeOnlyServePorts(face)` 单独服务知识 |
| Rust —— `ConnectResponderOptions.ports` | `Arc<dyn RemoteServePorts>`，带 `as_baseline()` / `as_knowledge()` 探测；`RemoteServePortsComposite::with_knowledge` 组合混合主机，`knowledge_only` 单独服务知识 |
| FFI —— `connect_responder_ffi` 的 `ports` 参数 | 可选的带外回调 `PortsHandler`，实现下方 port 目录外加 `extract` 服务面；见下方回调表 |

TypeScript 的 `RemoteServePorts` 暴露 `asHistory`、`asAdoption`、`asHydration` 与 `asKnowledgeView`；响应方选项还加入 `Partial<RemoteExtractService>` 与 `Partial<RemoteMemoryService>`。`HistoryPortService`、`AdoptionPortService`、`HydrationPortService` 与 `MemoryPortService` 将对应的 provider port 适配到这些服务面。Rust 响应方提供相应的 `as_*` 探测与服务实现。FFI 响应方没有历史、采纳、hydration、视图或记忆面的对应物。

| FFI `PortsHandler` 方法 | 族 | 服务的 op |
|-------------------------|----|-----------|
| `get_knowledge_entry(entry_id)` | knowledge（基线面） | 无 —— 仅本地 `BaselinePorts` 方法 |
| `put_knowledge_entry(entry_json, expected_base_revision)` | knowledge（基线面） | 无 —— 仅本地 `BaselinePorts` 方法 |
| `get_relation(relation_id)` / `put_relation(relation_json, expected_base_revision)` | 基线 | `port.relation.get` / `port.relation.put` |
| `list_knowledge_entries(scope_json)` | knowledge（基线面） | 无 —— 仅本地 `BaselinePorts` 方法 |
| `list_timeline_events(scope_json)` | 基线 | `port.scope.list_timeline_events` |
| `knowledge_scope(peer_id)` | knowledge 准入 | 已认证对等节点 → 准入的 `Scope` |
| `get_scoped_knowledge_entry(scope_json, entry_id)` / `put_scoped_knowledge_entry(scope_json, entry_json, expected_base_revision)` / `list_scoped_knowledge_entries(scope_json)` | knowledge | `port.knowledge.get` / `port.knowledge.put` / `port.scope.list_knowledge_entries` |
| `put_findings(findings_json)` | 基线 | `port.finding.put` |
| `list_rules(rule_refs)` | 基线 | `port.rule.list` |
| `list_peer_host_capability_manifests()` | 基线 | `port.host.list_peer_manifests` |
| `project(project_request_json)` | `l2-computable` | `port.computable.project` |
| `compute(compute_request_json)` | `l2-computable` | `port.computable.compute` |
| `list_fork_timeline_events(scope_json)` | `l5-fork` | `port.fork.list_timeline_events` |
| `extract(extract_request_json)` | `ke-extraction` | `extract` |

三个远程知识操作仅经 `knowledge_scope` 准入与作用域知识回调服务。未作用域的 `get_knowledge_entry`、`put_knowledge_entry` 与 `list_knowledge_entries` 回调保持为本地 `BaselinePorts` 方法；它们不是远程服务路径。

每个 `PortsHandler` 方法以 JSON 字符串接收请求载荷，以 JSON 字符串返回成功载荷。`get_host_capability_manifest` 不在目录中 —— 它是会话缓存，绝不经过 ports handler 服务。不服务某 op 的方法抛出 `FfiError.Rejected`，原样穿透给调用方作为应用拒绝；缺席的 `ports` handler（构造参数 `ports = None`）对每条 `port.*` 调用保留文档化的拒绝分支。C ABI 为修订版 2（`SPOKE_CONNECT_ABI_VERSION = 2`），知识准入回调与作用域回调追加到 ports 表。

### 作用域知识服务（Scoped knowledge serving）

`RemoteKnowledgeFace` 由 `ScopedKnowledgePort` 存储与 `admission(peerId)`（Rust：`KnowledgeAdmission`）组成。响应方依次检查分派能力、Scope 归属/认知要求与声明，解码请求，探测知识面，然后准入已认证对等节点。准入拒绝与列表作用域不匹配返回 `NOT_AUTHORIZED`，且不透露条目是否存在。

知识列表时，请求的 `scope_id` 与 `viewpoint` 等于准入值。请求的 `entry_ids` 与 `timeline_event_ids` 会与对应准入集合求交集，交集传给存储；交集为空时不返回结果。这些 id 过滤器绝不会扩大准入范围，也不会因 id 不在准入集合中而拒绝。请求的 `entry_types` 可以是准入集合的子集；标量约束（`source_id`、`timeline_scale`、`fork_id`）存在时必须等于准入值。只有这些约束中出现准入集合外的值时，才在访问存储前拒绝 `NOT_AUTHORIZED`。知识 get 与 put 在请求未声明作用域时直接使用准入的 Scope：可选的 `scope` 成员必须等于准入作用域，因此对等节点无法通过已准入的知识面读写另一个 Mind 的集合。提供这些操作的基线主机必须显式声明 `spoke-knowledge` 并挂载知识面；仅知识主机只声明其实际服务的能力，并只挂载该面。

#### 可选请求作用域（`spoke-knowledge-scoped`）

`getKnowledgeEntry` 与 `putKnowledgeEntry` 接受可选的 `scope: Scope`，与查询操作使用同一载体。声明的作用域必须得到双方支持：主机声明 `spoke-knowledge-scoped`，会话的 `negotiated_capabilities` 必须包含它，而未协商该标志的对等节点在任何存储调用之前得到分派拒绝 `op_unsupported`。声明的作用域绝不会被静默丢弃 —— 响应方要么服务它，要么拒绝它。

两个操作在声明作用域时的服务顺序：作用域形状（畸形，包括 JSON `null`，返回 `INVALID_INPUT`）→ 标志（未协商返回 `op_unsupported`）→ 带 `viewpoint` 作用域的 `ke-ownership` 合取 → 带认知选择时的 `spoke-cognition` 合取 → 载荷解码 → 知识面探测 → 以声明选择器为准的准入 → 声明值与准入值相等性校验（不相等返回 `NOT_AUTHORIZED`，消息 `knowledge scope not authorized`，不透露条目是否存在）→ 存储。省略 `scope` 的请求保持准入作用域与既有顺序。

adapter 显式命名作用域，且该参数为必填：`getKnowledgeEntryInScope(entryId: string, scope: Scope | null)` / `putKnowledgeEntryInScope(entry, expectedBaseRevision: number | null, scope: Scope | null)`（Rust `get_knowledge_entry_in_scope(entry_id, scope: Option<&Scope>)` / `put_knowledge_entry_in_scope(entry, expected_base_revision, scope: Option<&Scope>)`）。`scope` 为 `null`（Rust `None`）即不带作用域的请求，发送普通 get/put 载荷。仅在标志已协商时附带该成员，否则在本地以 `CAPABILITY_PORT_MISSING` 与 `details.wire_code = "op_unsupported"` 拒绝且不发送，因此任何一侧都无法静默地在错误的 Mind 上服务。

### 驱动（adapter）

RemoteAdapter 在已建立的会话上像任何基线方法一样代理这三个可选 op：

| 面 | 方法 |
|----|------|
| TypeScript `RemoteAdapter` | `project(request)` / `compute(request)` / `listForkTimelineEvents(scope)` —— 类型化请求，`SpokeResult` 结算 |
| Rust `RemoteAdapter` | `project(request)` / `compute(request)` / `list_fork_timeline_events(scope)` —— 同一契约 |
| FFI `RemoteAdapterFFI` | `project(project_request_json)` / `compute(compute_request_json)` / `list_fork_timeline_events(scope_json)` —— JSON 进 / JSON 出 |

### 拒绝映射

可选 port 的拒绝与其它任何分派拒绝走同一行：响应方 gate 以线上码 `op_unsupported` 应答（族未协商 —— 任一侧都未声明，或只有一侧声明），RemoteAdapter 将其映射为带 `details.wire_code = "op_unsupported"` 的 `CAPABILITY_PORT_MISSING` 拒绝；FFI 上同一行是 `code: "CAPABILITY_PORT_MISSING"` 且保留 `wire_code` 的 `FfiError.Rejected`。声明了某族但不为其提供任何 provider 面的主机 —— `ports` 缺席，或探测缺失方法 —— 应答同一拒绝分支，因此调用方总能观察到拒绝，而非静默成功。

## 知识抽取与归属（RemoteAdapter）

两个能力把 adapter 扩展到 port 目录之外：用于 `extract` 核心 op 的 `ke-extraction`，以及用于携带读者视角的 Scope 承载操作的 `ke-ownership`。两者都是普通能力字符串，声明在**双方**对等节点的 `HostCapabilityManifest.capabilities[]` 中，因此会话的 `negotiated_capabilities`（双方握手交集）必须包含该标志，操作才会被服务。manifest 独立声明能力与角色：提供抽取的主机通告 `input-source` 角色，它是描述该主机的元数据，而 `ke-extraction` 与 `ke-ownership` 是门禁分派的能力标志。

### 远程抽取（Remote extraction，`ke-extraction`）

`extract` 是一个整体操作服务面 —— adapter 委派整个抽取，并解码对等节点的线上 `ExtractResponse`：

| 面 | 方法 |
|----|------|
| TypeScript `RemoteAdapter` | `extract(request)` —— 类型化 `ExtractRequest` 进，`SpokeResult<ExtractResponse>` 出 |
| Rust `RemoteAdapter` | `extract(request)` —— 同一契约 |
| FFI `RemoteAdapterFFI` | `extract(extract_request_json)` —— `ExtractRequest` JSON 进，`ExtractResponse` 成功分支 JSON 出 |

| 线上位置 | 形状 |
|----------|------|
| `op` | `extract` |
| 请求 `payload` | `ExtractRequest` 本身 —— `{ run_id, sources, entry_types?, extensions? }` 原样。`run_id` 是非空关联 id，`sources` 是非空 `SourceAnchor`（溯源指针）列表，每个锚点的可选 span 收窄所引用的制品；载荷携带这些引用，源内容保留在服务方主机本地 |
| 成功 `payload` | `ExtractResponse` 成功分支 —— `{ candidates, run }`。`candidates` 为空数组是成功的零结果运行；每个返回的候选都携带 `status: "provisional"`；`run.run_id` 原样回显请求，`run.method` / `run.coverage_hint` 是产品的咨询性运行元数据 |
| 错误 | `ExtractResponse` 错误分支复用共享 `ErrorEnvelope`，走应用拒绝路径 |

服务方主机拥有源加载与抽取：loader 值保留在其 port 本地，请求方只需协商后的标志。服务是一个 connect 拥有的服务面 —— TypeScript 响应方的 `ports` 类型为 `RemoteServePorts & Partial<RemoteExtractService> & Partial<RemoteMemoryService>`（`RemoteServePorts` 本身只有 `baseline?` 与 `knowledge?`）；Rust `RemoteExtractService` 经 `RemoteServePorts::as_extract` 探测，并以 `RemoteServePortsComposite::with_extract` 接入混合主机；FFI 上则是经 `into_remote_serve_ports` 桥接的 `PortsHandler.extract(extract_request_json)` 回调。服务顺序是 gate → probe → serve/deny，因此声明了 `ke-extraction` 且不服务抽取的主机，应答与不服务 `ports` 面的主机相同的拒绝分支。

### 归属门禁（The ownership gate，`ke-ownership`）

三个 Scope 承载操作 —— `port.scope.list_knowledge_entries`、`port.scope.list_timeline_events`、`port.fork.list_timeline_events` —— 在 `payload.scope.viewpoint` 为非空字符串时，要求在其行能力之外**另加** `ke-ownership`。门禁按原样读取 `payload.scope.viewpoint`，并把任何非空字符串视为承载归属，因此其它任何 Scope 形状都仅按其行能力放行。畸形 Scope 仍是既有的 `INVALID_INPUT` 拒绝。`viewpoint` 是请求载荷中携带的读者上下文；查询返回的条目与治理字段保持不变。

该要求是能力：它在远程分派边界依据请求载荷求值，分派表把它施加于上述三个 Scope 承载行。响应方在行能力门禁之后、探测或调用 provider 之前，把它作为补充门禁施加；路由器在选对等节点时把它作为硬能力过滤器，因此通告为过滤器提供输入，而被选中的对等节点仍施加自身门禁并可拒绝。拨号方 adapter 直接把请求发给对等节点，并呈现对等节点的拒绝。

### 知识视图门控（`spoke-knowledge-view`）

两个受作用域约束的知识读取与 `assemble` 仅在会话协商出 `spoke-knowledge-view` 时接受可选的 `knowledge_view: { layers }`。RemoteAdapter 以 `getKnowledgeEntryView` / `listKnowledgeEntriesView` 暴露读取；响应以 `KnowledgeViewEntry` 取代完整条目，其 `layers` 为规范值（`["l0"]` 或 `["l0", "l1"]`），`summary` 原样复制 `body.summary`，`outline` 恰在提供 L1 时出现 —— 无 section 的条目为 `[]`。在 `assemble` 上，响应仍为 `{ packet }`，packet 保留基线 `snippet`，且仅当请求视图时每个条目才增加 `summary`、`layers` 与 `outline`。层为 `l0`（卡片）与 `l1`（固定 hydration handle 的大纲）；`outline` 仅在 L1 时出现，`l2` 仅对独立的 hydration 表面模式合法。在任一组合能力下，每个 assemble 条目即使没有视图请求也携带 `revision`；只有两个能力都未协商时基线 packet 字节才保持不变，缺少修订时按排除优先归因拒绝。

服务顺序为形状优先、能力其次、准入再次、投影最后：先校验完整原始请求（含视图载体与条目选择器），再进行归属与认知合取；声明视图但未协商该标志时，在 ports 探测、准入或任何提供方调用之前返回 `capability_missing`；只有已协商请求才到达 L2 命名拒绝，即 `invalid_input` 与 `details = { reason: "unsupported_view_layer", layer: "l2" }`。准入与声明对已准入作用域的检查先于提供方 section catalog 读取，因此早期的形状、能力或准入拒绝不产生任何提供方读取，也不返回部分结果；缺少具体修订只会在已授权条目读取之后被发现并仍拒绝整个操作，因此该较晚拒绝不承诺零读取。畸形层集合为不带 reason 细节的 `invalid_input`，已授权候选缺少具体修订时整个读取以 `INVALID_PACKET_INPUT` 失败。未请求视图时 get/list 响应保持基线；只有两个组合能力都未协商时 assemble packet 字节才保持不变，因为任一能力都会发出 `revision`，即使没有视图请求。

### 拒绝面（Refusal surfaces）

每个拒绝都经既有错误词汇结算：

| 拒绝来源 | 观察到的拒绝 |
|----------|--------------|
| 所需能力位于协商集之外（`ke-extraction`，或视角承载 Scope 上的 `ke-ownership`） | 分派拒绝：线上码 `op_unsupported` 映射为带 `details.wire_code = "op_unsupported"` 的 `CAPABILITY_PORT_MISSING` |
| 标志已协商，而主机不服务该 op 的服务面（针对不服务抽取的主机的 `extract` 请求，或 provider 方法未设置的可选族） | 同一分派拒绝分支 |
| 服务方回调自行拒绝该调用 | 回调的应用拒绝原样穿透 —— 拒绝抽取的回调给出 `CAPABILITY_PORT_MISSING`，`wire_code` 保持未设置，因此被拒绝的抽取与缺失的能力可区分 |
| 该能力在路由器的候选对等节点中处于未通告状态 —— 视角承载 Scope 请求 | 既有本地终结拒绝：`CAPABILITY_PORT_MISSING`，`wire_code` = `kind` = `no_capable_peer` |

## 工具（反向调用）

清单的 `tools[]`（内嵌于握手 `host`）声明对等节点可以从会话提供服务的工具 ABI。`tools.*` invoke 是反方向的一条普通签名 `ConnectInvokeRequest` —— op 字符串就是能力字符串 —— 且该面是对称的：已建立会话的任一侧为自身声明的工具注册处理器，并可以用同一个 `invokeTool` 面调用对端声明的工具。demo 与参考提供方（`fixtures/toy-world/`）为 `tools.toy_world.roll_dice` 与 `tools.toy_world.lore_lookup` 交付逐字节一致的描述符。

### 清单 `tools[]` 字段表

`HostCapabilityManifest.tools` 中的每一项是一个 `ToolDescriptor`（[`schemas/data/tool-descriptor.schema.json`](https://github.com/42ch-dev/spoke/blob/main/schemas/data/tool-descriptor.schema.json)）：

| 字段 | 类型 | 说明 |
|------|------|------|
| `schema_version` | number | 共享的 `SchemaVersion` |
| `capability_id` | string | 工具能力字符串 `tools.<ns>.<tool_id>`，匹配 `^tools\.[a-z][a-z0-9_-]*\.[a-z0-9][a-z0-9_-]*$`；namespace 必须由声明清单拥有（`namespaces[]` 成员） |
| `op` | string | 该工具的线上 op；必须等于 `capability_id`（draft-07 无法表达跨字段相等，由辅助函数强制） |
| `description` | string | 人类可读的工具描述 |
| `input` | object | 描述工具参数的不透明 JSON Schema draft-07 子 schema；空对象 `{}` 声明无约束 |
| `output` | object | 描述成功结果的不透明 JSON Schema draft-07 子 schema；空对象 `{}` 声明无约束 |
| `idempotent` | boolean | 咨询性幂等元数据（默认 `false`）；协议不定义幂等键机制 |

`validateManifestTools`（spoke-operations）对照清单自身检查其 `tools[]`：每个描述符有效、其 `capability_id` 出现在 `capabilities[]` 中、其 namespace 在 `namespaces[]` 中被拥有、且工具 id 唯一。`listTools` 按声明顺序返回描述符。两个辅助函数都是纯函数 —— 库不会自动调用它们；demo 主机在发现时对拨号方的清单运行它们，集成方应在任何以清单为门禁之处自行调用。

### 工具调用辅助函数

`@42ch/spoke-operations` 为调用路径提供三个辅助函数（Rust 对应物为 `spoke-operations` crate 中的 `validate_tool_arguments` / `ToolInvokePort` / `orchestrate_invoke_tool`）：

- **`validateToolArguments(descriptor, args)`** —— 结构参数门禁（粒度冻结）：`args` 必须是 JSON 对象；当 `descriptor.input` 声明顶层 `"type": "object"` 且带有 `"required": [...]` 列表时，每个列出的键必须存在于 `args` 中。它以 `INVALID_INPUT` 拒绝，并携带 `details.field`（非对象载荷为 `"arguments"`，畸形子 schema 为 `"input"`）以及缺失键的 `details.missing`；`input: {}` 是空转通过（无约束）。不做更深的 JSON-Schema 检查 —— 完整校验留在消费方或 fixture 侧。
- **`ToolInvokePort`** —— 可选的远程工具调用注入缝：`invokeTool(request)`，入参 `ToolInvokeRequest { capability_id, arguments }`，结算为 `SpokeResult<ToolInvokeResponse { result }>`。该族独立存在 —— 不并入 `BaselinePorts`，能力门禁按工具（即能力字符串本身）进行。端口**不**重新校验请求参数：调用方应在调用前运行 `validateToolArguments`。
- **`orchestrateInvokeTool(port, request)`** —— 冻结的编排序列：(1) 能力 id 语法门禁（`parseToolCapabilityId`）→ `INVALID_INPUT`；(2) 运行时端口守卫（`null`/`undefined` 端口或结构上缺失的 `invokeTool`）→ 携带 `details.capability = request.capability_id` 的 `CAPABILITY_PORT_MISSING`；(3) 原样返回 `port.invokeTool(request)`。此处不重跑参数校验 —— 只校验请求语法。

### `tools.*` 分派规则

当两个条件都成立时，`tools.*` invoke 才被分派：

1. **已协商** —— op 字符串本身在会话的 `negotiated_capabilities`（协商能力）中；双方都声明了该工具的能力 id，因此双方协商了它。工具族是自描述的：它不依赖 `spoke-baseline`。
2. **已注册** —— 服务侧为精确的能力 id 注册了处理器（RemoteAdapter 或响应方上的 `registerToolHandler`）。

两个门禁都 fail-closed：未协商的工具以分派拒绝码 `op_unsupported` 应答；已协商但无注册处理器的工具以 `op_unsupported` 应答（处理器或拒绝式服务）。抛异常的处理器经 `toErrorEnvelope` 应答错误分支；服务循环从不崩溃。

请求载荷以 `{ "arguments": <opaque JSON> }` 携带工具参数；成功载荷为 `{ "result": <opaque JSON> }` —— `invokeTool` 提取 `result`，并拒绝缺少 `result` 的成功载荷。

### 反向调用语义

`invokeTool(capabilityId, args)` 向对端发出以 `op = capabilityId` 的签名 `ConnectInvokeRequest`，并以工具的 `result` 结算。拒绝应答经共享错误行映射：`op_unsupported` / `capability_missing` → 带 `details.wire_code` 的 `CAPABILITY_PORT_MISSING` 拒绝 —— 调用方观察到拒绝，而非静默成功。该面同时存在于 RemoteAdapter 与响应方（`connectResponder`）：主机以响应方的面在编排中途调用拨号方的工具；拨号方以 adapter 的面调用主机声明的工具。非 `tools.` id 快速失败（语法错误，`INVALID_INPUT`）。处理器注册表不修改清单 —— 用于发现的描述符真源保持在 `tools[]`。已声明但未注册的工具能通过 `validateManifestTools` —— 注册不属于清单内容 —— 并在调用时以 `CAPABILITY_PORT_MISSING` 被拒绝。

## 发现与显式对等连接

**显式对等连接（explicit peering）是生产路径**：主机配置监听地址，并经带外方式互相拨号（配置的地址或直接拨号）。connect 线上不携带任何发现字段 —— 发现属传输侧职责，会话准入仍完全由 allowlist 与签名握手门禁把关。

## 传输

每条消息一个 JSON connect 信封，承载于有序、可靠、双向的字节流（TCP、WebSocket、yamux、libp2p request-response）。组帧分隔符、重试与载荷上限由传输 adapter 负责。

## 嵌入模型

| 嵌入方式 | 交付物 |
|----------|--------|
| **语言原生客户端（language-native client）** | 在宿主语言中实现的线上契约与会话核心规则（TypeScript `@42ch/spoke-connect` 客户端，WebSocket 传输） |
| **原生绑定（native bindings）** | 经 FFI 导出到宿主语言的共享会话核心（C# NuGet、Kotlin Maven、Swift SPM、Go modules、Python PyPI、[C/C++ git](/zh/how-to/connect-cpp-binding)） |
| **Rust 参考实现（Rust reference）** | 已发布的 `spoke-connect` crate：会话核心参考、uniffi 绑定来源，以及 rust-libp2p 传输栈（[crate README](https://github.com/42ch-dev/spoke/blob/main/crates/spoke-connect/README.md)） |

会话核心规则 —— allowlist、`peer_id` 推导与反推、握手密码学、nonce、请求关联、sequence、capability-token 鉴权与 dispatch gate —— 在所有语言间共享，并由 golden vectors 锁定。薄客户端便利（`Session`、`negotiatedCapabilities`、`generateNonce`）在宿主运行时受益处提供。

## 错误词汇

| 条目 | 出现位置 | 含义 |
|------|----------|------|
| `auth_failed` | `ErrorEnvelope.code` | 令牌认证失败（需要时缺失或无效令牌；签名 / 签发方 / 受众 / 主体 / 过期 / 畸形证明）以及全部信封认证失败（缺失、无效或非规范签名；字段集漂移；会话绑定不匹配） |
| `invalid_sequence` | `ErrorEnvelope.code` | 重放或乱序的入站序列 |
| `op_unsupported` | `ErrorEnvelope.code` | 未知 `op`，或令牌有效但缺乏所请求 op 的能力 |
| `capability_missing` | `ErrorEnvelope.code` | op 的必需能力不在有效授权中 |
| `no_capable_peer` | 路由器拒绝 `details.wire_code` / `details.kind` | 没有已注册对等节点通过硬选择门禁时的终结路由器拒绝（`CAPABILITY_PORT_MISSING`）；注册满足条件的对等节点并重新调用 |
| `envelope_auth_missing` / `envelope_auth_invalid` / `envelope_auth_session_unbound` | RemoteAdapter 拒绝 `details.kind` | `INTERNAL_ERROR` 拒绝上的信封认证拒绝种类（仅该等待者；会话状态不变） |
| `handshake` | 拨号失败 `details.kind`（`FfiError.Dial`） | 握手签名 / 身份 / nonce 校验失败（版本不匹配以 `protocol_version_mismatch` 呈现）；拨号面为 {`config`、`handshake`、`timeout`、`protocol_version_mismatch`}，无 adapter 实例 |
| `protocol_version_mismatch` | 拨号失败 `details.kind`（`FfiError.Dial`） | 通告混合或未知协议版本的 hello 以专用种类使拨号失败 —— `RemoteAdapterError::ProtocolVersionMismatch` / `CoreError("protocol_version_mismatch")`；无 adapter 实例 |
| `transport` / `session_closed` / `timeout` / `panic` / `correlation_mismatch` / `sequence_exhausted` | RemoteAdapter 拒绝 `details.kind` | 传输 I/O、会话丢失、invoke 超时、panic 遏制、关联不匹配与序列耗尽的 `INTERNAL_ERROR` 拒绝种类 |

## 相关页面

- [开启你的首个 connect 会话](/zh/tutorials/first-connect-session) —— 端到端流程。
- [从 TypeScript 客户端连接](/zh/how-to/connect-ts-client) —— 语言原生客户端面。
- [通过 Transport 使用 RemoteAdapter](/zh/how-to/connect-remote-adapter) —— 经消费方 `Transport` 拨号远端对等节点并调用其 `BaselinePorts` 面。
- [知识视图参考](/zh/reference/knowledge-view) —— L0/L1 视图、固定 handle 与 `knowledge.hydrate`。
- [历史参考](/zh/reference/history) —— 四个 `history.revisions.*` op 及其 port。
- [知识采纳参考](/zh/reference/knowledge-adoption) —— `knowledge.adopt`、重复结果与幂等性。
- [跨多个对等节点路由](/zh/how-to/multi-peer-routing) —— 管理 N 个已注册 adapter 的路由器配方。
- [暴露并调用远程工具](/zh/how-to/connect-remote-tools) —— 在会话上通告、注册、发现并反向调用工具。
- [从原生绑定连接](/zh/how-to/connect-native-bindings) —— 带安装固定的 FFI 绑定。
- [Connect 架构](/zh/explanation/connect) —— 会话生命周期、信封认证与能力路由。
- [协议参考](/zh/reference/protocol) —— `spoke-connect` 能力标志。
