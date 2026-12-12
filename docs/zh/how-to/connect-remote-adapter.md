---
title: 通过 Transport 使用 RemoteAdapter
---

# 通过 Transport 使用 RemoteAdapter（RemoteAdapter over a Transport）

**RemoteAdapter（远程适配器）**把远端 SPOKE connect 对等节点变成一个可即插即用的异步 `BaselinePorts` 面：你提供一个消息导向的 `Transport`（传输接口），adapter 经它拨号并完成签名握手交换，然后你调用同样的 port 方法 —— `getKnowledgeEntry`、`putRelation`、`listTimelineEvents` 等 —— 就像对等节点在本地一样。`orchestrateUpsert(adapter, req)` 与其它 `orchestrate*` 调用在调用方侧原样运行。

adapter 随两个软件包发布：**TypeScript** 的 `@42ch/spoke-connect/remote` 子路径，以及 `spoke-connect` 的 **Rust** `remote-adapter` cargo feature。两者都在内部强制 protocol version 2 信封认证（见 [Connect 架构](/zh/explanation/connect)中的[信封认证](/zh/explanation/connect#信封认证)）。

## 1. `Transport` 接缝

`Transport` 是由消费方实现的接缝（seam）：在 adapter 与远端对等节点之间搬运 connect 信封。它是**消息导向**的 —— 一次调用恰好搬运一个 connect 信封。

| 方法 | 契约 |
|------|------|
| `send(envelope)` | 接受恰好一个 connect 信封的字节 |
| `recv()` | 返回下一个入站信封；阻塞直到一个信封到达或连接关闭 |
| `close()` | 释放资源；幂等 |

每次调用一个信封 —— 字节流载体在把信封交给 adapter 之前应用长度前缀（或等价方式）定界。软件包附带一个内存回环对（loopback，测试用途）供测试：`loopbackTransportPair()`（TypeScript）/ `loopback_transport_pair()`（Rust）返回一条连接的两端（客户端与服务端），关闭任一端都会让对端挂起的 `recv` 失败，与真实连接断开完全一致。回环对**仅供测试**；WebSocket 与其它载体是同样的三个方法的消费方侧实现。

## 2. TypeScript —— `@42ch/spoke-connect/remote`

```bash
pnpm add @42ch/spoke-connect@X.Y.Z
```

`connectRemoteAdapter` 经你的 transport 拨号 —— 签名握手交换、allowlist 检查、会话快照校验 —— 并解析为已建立的 adapter：

```ts
import { derivePeerIdFromEd25519Pubkey, getPublicKeyEd25519 } from "@42ch/spoke-connect";
import { connectRemoteAdapter } from "@42ch/spoke-connect/remote";

const adapter = await connectRemoteAdapter({
  transport,           // your Transport implementation
  localIdentity: { seed }, // 32-byte Ed25519 seed
  localManifest,       // your HostCapabilityManifest
  remotePubkey,        // the remote peer's 32-byte Ed25519 public key
  allowlist: [derivePeerIdFromEd25519Pubkey(remotePubkey)],
  invokeTimeoutMs: 5000, // optional; bounds the handshake and each invoke
});
```

| 选项 | 含义 |
|------|------|
| `transport` | 你的 `Transport` 实现；adapter 经它收发信封 |
| `localIdentity.seed` | 本地 connect 身份的 32 字节 Ed25519 种子 |
| `localManifest` | 你的 `HostCapabilityManifest`，在签名握手中通告 |
| `remotePubkey` | 远端对等节点的 32 字节 Ed25519 公钥；远端 `peer_id` 由它推导，且必须在 allowlist 上（fail-closed） |
| `allowlist` | 该 adapter 接受的对等节点标识；远端 `peer_id` 必须列入 |
| `invokeTimeoutMs` | 可选的每次调用超时；超时只让该调用失败，会话保持可用（默认 5000） |

已建立的 adapter 暴露只读会话信息 —— `state`、`sessionId`、`remotePeerId`、`remoteManifest` —— 以及 `close()`：

```ts
adapter.state;          // "Established"
adapter.sessionId;      // the remote-assigned session id
adapter.remotePeerId;   // the authenticated remote peer_id
adapter.remoteManifest; // the remote peer's HostCapabilityManifest

adapter.close();        // releases the session; idempotent
```

拨号失败 —— 配置错误、握手拒绝或拨号超时 —— 会让 `connectRemoteAdapter` promise 拒绝；不存在 adapter 实例。

## 3. Rust —— `remote-adapter` feature

```bash
cargo add spoke-connect --features remote-adapter
cargo add async-trait
```

`Transport` trait 与 TypeScript 接口一一对应（`async fn` 方法，`Send + Sync`；`close` 默认为 no-op）：

```rust
use async_trait::async_trait;
use spoke_connect::remote::{Transport, TransportError};

#[async_trait]
impl Transport for MyTransport {
    async fn send(&self, envelope: &[u8]) -> Result<(), TransportError> {
        // deliver exactly one envelope's bytes to the peer
        Ok(())
    }

    async fn recv(&self) -> Result<Vec<u8>, TransportError> {
        // return the next inbound envelope, or Err(TransportError::Closed)
        // when the connection closes
        Ok(Vec::new())
    }

    async fn close(&self) -> Result<(), TransportError> {
        // release resources; idempotent
        Ok(())
    }
}
```

`connect_remote_adapter` 执行拨号并返回 `Arc<RemoteAdapter>`：

```rust
use std::sync::Arc;
use spoke_connect::remote::{
    connect_remote_adapter, RemoteAdapterOptions, RemoteIdentity,
};

let adapter = connect_remote_adapter(RemoteAdapterOptions {
    transport: Arc::new(my_transport),
    local_identity: RemoteIdentity { seed: client_seed }, // 32-byte Ed25519 seed
    local_manifest: client_manifest,                      // your HostCapabilityManifest
    remote_pubkey: host_pubkey,                           // remote peer's 32-byte Ed25519 public key
    allowlist: vec![peer_id_host.into()],
    invoke_timeout_ms: None,  // None uses the default (5000 ms)
    capability_token: None,   // optional capability-token proof attached as `auth`
}).await?;
```

会话信息以 `Option` 形式返回（会话建立后填充）；`close()` 是同步的：

```rust
adapter.state();           // RemoteAdapterState::Established
adapter.session_id();      // Option<String>
adapter.remote_peer_id();  // Option<String>
adapter.remote_manifest(); // Option<HostCapabilityManifest>

adapter.close();
```

## 4. 调用 `BaselinePorts` 方法

adapter 实现与本地 adapter 相同的异步 `BaselinePorts` 面 —— 知识条目 get/put、关系、时间轴查询、findings、rules 与主机清单视图 —— 因此 `orchestrate*` 调用在调用方侧原样运行。三个知识操作（`getKnowledgeEntry`、`putKnowledgeEntry`、`listKnowledgeEntries`）要求 `spoke-knowledge`；其余基线行要求 `spoke-baseline`。

```ts
import { orchestrateUpsert } from "@42ch/spoke-operations";

const response = await orchestrateUpsert(adapter, upsertRequest);
```

```rust
use spoke_operations::{orchestrate_upsert, SpokeResult};

// SpokeResult 是普通 Ok/Reject 枚举（无 `?` 支持）—— 显式 match，与 crate 自身测试一致。
let response = match orchestrate_upsert(adapter.as_ref(), upsert_request).await {
    SpokeResult::Ok(response) => response,
    SpokeResult::Reject(reject) => return Err(reject), // 你的错误路径
};
```

你也可以直接调用 port 方法：

```ts
const put = await adapter.putKnowledgeEntry(entry, null);
const got = await adapter.getKnowledgeEntry(entry.entry_id);
```

每个 port 方法映射到一个保留的 `port.*` 产品 op（`port.knowledge.put`、`port.relation.get`、……），作为 invoke 的 `op` 携带；该映射在 adapter 内部。见线上参考中的 [Port-method ops（RemoteAdapter）](/zh/reference/connect#port-method-ops-remoteadapter)。

### 可选 port 族

在基线行之外，adapter 还交付可选的 `l2-computable`（`project` / `compute`）与 `l5-fork`（`listForkTimelineEvents`）面。它们就是同一已建立会话上的普通 port 方法 —— demo 客户端在真实 WebSocket 上驱动全部三个往返（`examples/connect-demo/client/src/main.ts`）：

```ts
    const projectedResult = requireOk(
      await adapter.project({
        session_id: COMPUTABLE_SESSION_ID,
        entry_id: COMPUTABLE_ENTRY_ID,
        state: { ...PROJECT_STATE },
      }),
    );

    const computedResult = requireOk(
      await adapter.compute({
        session_id: COMPUTABLE_SESSION_ID,
        entry_id: COMPUTABLE_ENTRY_ID,
        computable: { ...COMPUTE_DELTA },
        settle: true,
      }),
    );

    forkEvents = requireOk(
      await adapter.listForkTimelineEvents({
        scope_id: DEMO_SCOPE_ID,
        fork_id: DEMO_STORM_FORK_ID,
      }),
    );
```

片段中展开的 `PROJECT_STATE` 与 `COMPUTE_DELTA` 常量定义在 demo 客户端源码中（`examples/connect-demo/client/src/main.ts`）：即会话投影的静态状态与 `compute` 合并的增量。

该族必须**已协商**：双方 manifest 都在 `capabilities[]` 中声明它，于是会话的 `negotiated_capabilities` 包含它。demo 以自身 manifest 的声明来门控可选步骤 —— 协商集是交集，因此未声明该族的服务器会响亮地拒绝，而不是被静默跳过。拒绝经共享的分派拒绝行映射：线上码 `op_unsupported` / `capability_missing` → 带 `details.wire_code` 的 `CAPABILITY_PORT_MISSING` 拒绝（见下节 6）。

Rust adapter 以 `project` / `compute` / `list_fork_timeline_events` 暴露同样的面；FFI 上同样的方法位于 `RemoteAdapterFFI`（各语言的命名风格见[符号对照表](/zh/how-to/remote-adapter-native-binding#各绑定符号对照表)）。在响应方侧服务这些族 —— 库的 `ports` 选项、Rust `RemoteServePorts` 接缝、以及带外回调 `PortsHandler` —— 见[可选 port 族](/zh/reference/connect#可选-port-族)。

### 知识视图、hydration、history、adoption 与 memory

这些可选族作为普通 adapter 方法搭载在同一已建立会话上。响应方必须注入匹配的提供方，且双方都协商该能力后，invoke 才会得到服务。

| 面 | TypeScript | Rust | `op` | 能力 |
|----|------------|------|------|------|
| L0/L1 读取 | `getKnowledgeEntryView(entryId, knowledgeView, scope?)` | `get_knowledge_entry_view(entry_id, knowledge_view, scope)` | `port.knowledge.get` | `spoke-knowledge` + `spoke-knowledge-view` |
| L0/L1 列表 | `listKnowledgeEntriesView(scope, knowledgeView)` | `list_knowledge_entries_view(scope, knowledge_view)` | `port.scope.list_knowledge_entries` | `spoke-knowledge` + `spoke-knowledge-view` |
| L2 hydration | `hydrateKnowledge(request)` | `hydrate_knowledge(&request)` | `knowledge.hydrate` | `spoke-knowledge-view` |
| History | `getHistorySnapshot`、`pruneHistory`、`listHistoryRevisions`、`diffHistoryRevisions` | `get_history_snapshot`、`prune_history`、`list_history_revisions`、`diff_history_revisions` | `history.revisions.get` / `.prune` / `.list` / `.diff` | `spoke-history` |
| Adoption | `adoptKnowledgeEntry(principal, scope, request)` | `adopt_knowledge_entry(&principal, &scope, request)` | `knowledge.adopt` | `spoke-knowledge-adoption` + `spoke-knowledge` |
| Memory | 34 个 `MemoryPort` 方法（`describe`、`capture`、`recall`、`createSpace` 等） | 同名 snake_case 方法 | `memory.*` | `spoke-memory`；反思与传输操作另需 `spoke-memory-reflection` / `spoke-memory-transfer` |

`getKnowledgeEntryView` 遵循可选作用域标记规则：非 null 的 `scope` 还要求已协商 `spoke-knowledge-scoped`。两个视图方法都把 `knowledge_view: { layers }` 附加到普通知识读取上。`l2` 在该载体中通过 schema 校验，但这些读取会以 `invalid_input` 与 `details.reason = "unsupported_view_layer"` 拒绝它；L2 的获取路径是 `hydrateKnowledge`，它发送带 `{ handles }` 的 `knowledge.hydrate` 请求并返回 `{ spans }`。客户端把 hydrate 成功绑定到请求的独立快照：未协商的会话、未知、乱序或重复的 handle、字节长度不匹配或携带摘要不匹配都结算为 `details.kind = "transport"` 的传输故障。

History 与 adoption 方法实现独立的 `HistoryPort` 与 `AdoptionPort` 接口。`principal` 与 `scope` 是本地准入口径：线上携带已认证的对等节点身份，两者由服务方主机提供，`pruneHistory` 自行附加线上要求的 `idempotency_key`。memory 面是每个 `memory.*` 操作一个方法（26 个核心、3 个反思、5 个传输）；服务方主机拥有提供方与族门禁。

FFI 门面 `RemoteAdapterFFI` 承载基线 port 方法、`project` / `compute`、`list_fork_timeline_events`、`extract` 与工具方法。视图、hydration、history、adoption 与 memory 方法随 TypeScript 与 Rust adapter 面发布；层、handle 与拒绝契约见[知识视图参考](/zh/reference/knowledge-view)。

## 5. 远程抽取与归属门禁

另有两个面搭载在同一已建立会话上，各自处于自己的能力标志之后：`extract` 核心 op 把整个抽取委派给对等节点；归属门禁则把 Scope 承载操作附加在读者视角之上。请在**双方**对等节点的 `HostCapabilityManifest.capabilities[]` 中声明每个标志 —— `negotiated_capabilities` 是双方握手的交集，因此双方都声明的标志即进入协商集并得到服务，仅一侧声明的标志则由响应方应答其拒绝分支。

### 远程抽取（`ke-extraction`）

`extract` 是一个整体操作服务面：adapter 委派整个抽取，并解码对等节点的线上 `ExtractResponse`。请求携带源引用，服务方主机拥有源加载与抽取，loader 值保留在其主机本地：

```ts
const result = await adapter.extract(request); // request: ExtractRequest
```

`request` 为 `{ run_id, sources, entry_types?, extensions? }`：非空关联 id，加上非空 `SourceAnchor`（溯源指针）列表，每个锚点的可选 span 收窄所引用的制品。成功分支为 `{ candidates, run }` —— `candidates` 为空数组是成功的零结果运行，每个返回的候选都携带 `status: "provisional"`，且 `run.run_id` 原样回显请求。Rust 参考实现以 `adapter.extract(request).await` 驱动同一 op；FFI 上的方法是 `RemoteAdapterFFI.extract(extract_request_json)`。

服务抽取是一个 connect 拥有的服务面：TypeScript `ports` provider 增加 `RemoteExtractService.extract(request)`；Rust 参考实现注入 `RemoteExtractService`（混合主机经 `RemoteServePortsComposite::with_extract` 组合）；FFI 响应方经 `PortsHandler.extract(extract_request_json)` 服务它。manifest 独立声明能力与角色：提供抽取的主机把 `input-source` 角色通告为描述该主机的元数据，而门禁该 op 分派的是 `ke-extraction` 能力标志。

### 归属门禁（`ke-ownership`）

三个 Scope 承载 port 操作 —— `port.scope.list_knowledge_entries`、`port.scope.list_timeline_events` 与 `port.fork.list_timeline_events` —— 在请求的 Scope 携带非空 `viewpoint` 字符串时，额外要求 `ke-ownership`。门禁按原样读取 `payload.scope.viewpoint`，并把任何非空字符串视为承载归属，因此 `viewpoint` 为空或未设置的 Scope 仍仅按该 op 的行能力放行。方法调用不变 —— 既有的作用域查询承载该门禁。Rust 参考实现以 `adapter.list_knowledge_entries(&scope).await` 驱动同一见证；FFI 上则是 `RemoteAdapterFFI.list_knowledge_entries(scope_json)`：

```ts
const listed = await adapter.listKnowledgeEntries({
  scope_id: DEMO_SCOPE_ID,
  viewpoint: holderId,
});
```

两个标志彼此独立：主机可以只服务抽取、只服务归属门禁、两者都服务，或都不服务，且各自在握手交换中由双方声明。拒绝都留在既有错误词汇内 —— 分派拒绝、服务面缺失、服务方回调自身的拒绝，以及路由器的终结拒绝，均见[拒绝面](/zh/reference/connect#拒绝面-refusal-surfaces)。

demo 在 `examples/connect-demo/client/src/main.ts` 端到端驱动这两个面，对手方主机在 `examples/connect-demo/server/src/adapter/mock-adapter.ts` 中声明两个标志。

## 6. 并发与错误

同一已建立会话上的并发 port 调用被允许：出站 `sequence` 在发送时分配，响应按 `request_id` 解复用，完成可能乱序到达。每个挂起 invoke 携带 adapter 拥有的超时；超时只让该调用失败，会话保持可用。

port 调用结算为 `SpokeResult`；invoke 路径的失败以拒绝呈现：

| 失败 | 呈现 |
|------|------|
| 传输 I/O | `INTERNAL_ERROR` 拒绝，`details.kind = "transport"` |
| 会话关闭 / 连接丢失 | `INTERNAL_ERROR` 拒绝，`details.kind = "session_closed"`；adapter 转入 `Closed`，所有挂起 invoke 失败 |
| invoke 超时 | `INTERNAL_ERROR` 拒绝，`details.kind = "timeout"`（仅该等待者） |
| 关联不匹配 | `INTERNAL_ERROR` 拒绝，`details.kind = "correlation_mismatch"` |
| 序列耗尽 | `INTERNAL_ERROR` 拒绝，`details.kind = "sequence_exhausted"`；会话关闭 —— 开启新会话 |
| 信封认证拒绝 | `INTERNAL_ERROR` 拒绝，`details.kind` ∈ {`envelope_auth_missing`、`envelope_auth_invalid`、`envelope_auth_session_unbound`}（仅该等待者；会话保持可用） |
| 分派拒绝（`op_unsupported` / `capability_missing` 线上码） | `CAPABILITY_PORT_MISSING` 拒绝，带 `details.wire_code` |
| 未知线上码 | `INVALID_INPUT` 拒绝，带 `details.wire_code` |

拨号 / 握手 / allowlist / nonce 失败发生在 adapter 存在之前：`connectRemoteAdapter` 拒绝（TypeScript），或返回带 `Config` / `Handshake` / `ProtocolVersionMismatch` / `Timeout` 变体的 `Err(RemoteAdapterError)`（Rust）。

## 7. 信封认证

adapter 在每条 post-hello 信封上内部强制 **protocol version 2** 逐信封认证，无需任何配置。[Connect 架构](/zh/explanation/connect#信封认证)解释该属性；[线上参考](/zh/reference/connect#信封认证-protocol-version-2)给出算法 id、已签名字段集、校验规则与逐信封强制细节。

## 8. 回环冒烟测试

仓库内回环对让你无需网络即可跑通完整流程：服务端由仓库的测试回环主机提供服务（[`tests/remote/loopback-host.ts`](https://github.com/42ch-dev/spoke/blob/main/packages/spoke-connect-ts/tests/remote/loopback-host.ts) —— 仅测试用），客户端由 `connectRemoteAdapter` 拨号：

```ts
import { derivePeerIdFromEd25519Pubkey, getPublicKeyEd25519 } from "@42ch/spoke-connect";
import { connectRemoteAdapter, loopbackTransportPair } from "@42ch/spoke-connect/remote";
// startLoopbackHost is an in-repo test fixture, NOT a package export —
// consumers write their own host (or copy this one from the linked file).
import { startLoopbackHost } from "<repo>/packages/spoke-connect-ts/tests/remote/loopback-host.ts";

const clientSeed = /* your 32-byte Ed25519 seed */;
const hostSeed = /* the remote peer's 32-byte Ed25519 seed */;

const pair = loopbackTransportPair();

// Server end (test-only): the repository's loopback host serves a local
// async BaselinePorts adapter over the server end of the pair.
const host = await startLoopbackHost({
  transport: pair.server,
  seed: hostSeed,
  clientPubkey: getPublicKeyEd25519(clientSeed),
  allowlist: [derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(clientSeed))],
  adapter: toyWorldAdapter,
  hostManifest,
});

// Client end — the shipped consumer surface.
const adapter = await connectRemoteAdapter({
  transport: pair.client,
  localIdentity: { seed: clientSeed },
  localManifest,
  remotePubkey: getPublicKeyEd25519(hostSeed),
  allowlist: [derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(hostSeed))],
});

const put = await adapter.putKnowledgeEntry(entry, null);
const got = await adapter.getKnowledgeEntry(entry.entry_id);

adapter.close();
host.close();
```

同样的流程是旅程的终点步骤：[从原生绑定使用 RemoteAdapter](/zh/how-to/remote-adapter-native-binding) 以带外回调 `Transport` 在 FFI 上驱动相同的握手。

## 下一步

- [集成 RemoteAdapter 连接推理主机](/zh/tutorials/integrate-remote-adapter) —— 以 demo 模拟推理主机逐步走通同一契约的学习路径。
- [暴露并调用远程工具](/zh/how-to/connect-remote-tools) —— 在清单中通告工具、在拨号时注册处理器，并让主机发现与反向调用它们。
- [跨多个对等节点路由](/zh/how-to/multi-peer-routing) —— 多对等节点路由器在同一个 `BaselinePorts` 面之后组合 N 个已注册 adapter。
- [从原生绑定使用 RemoteAdapter](/zh/how-to/remote-adapter-native-binding) —— 从 C#、Go、Kotlin、Python 或 Swift 以同步 FFI 面使用相同的 adapter 生命周期。
- [从 TypeScript 客户端连接](/zh/how-to/connect-ts-client) —— 语言原生客户端面，包括 `./remote` 入口。
- [connect 线上参考](/zh/reference/connect) —— 信封字段表、信封认证与 port-method ops 目录。
- [Connect 架构](/zh/explanation/connect) —— 会话生命周期、信封认证与能力路由。
