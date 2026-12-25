# Phase 1 差分与实测报告（Go 原版 vs MagpieRS）

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · `BASE_UPSTREAM_SHA`：`6617cf56ad1f792d8387c8c60411f2072c29e3ae`（`v0.1.7663`）
> 结论：**核心数据面 11 项差分请求全部一致（11/11 MATCH）**；SQLite artifact 表结构已对齐 Go `internal/artifact/db.go`；moka 鉴权/定价/活跃渠道缓存与配置变更失效已实现并有测试覆盖；内存与二进制门槛全部通过。

## 1. 测试环境与隔离措施

| 项目 | Go 原版 | MagpieRS |
|---|---|---|
| 二进制 | `/tmp/magpie-go`（204 MiB，由当前仓库 `go build -o /tmp/magpie-go .` 构建，退出码 0；仅一条 macOS 26 SDK 链接部署目标警告） | `rust/target/x86_64-apple-darwin/release/magpie-rs`（8,473,904 字节 ≈ 8.08 MiB） |
| 配置目录 | `HOME=/tmp/phase1-diff/go-home` + `XDG_CONFIG_HOME=/tmp/phase1-diff/go-xdg`（实际读取 `go-xdg/magpie/`），`XDG_CACHE_HOME` / `XDG_STATE_HOME` 同样隔离 | `MAGPIE_CONFIG_DIR=/tmp/phase1-diff/rust-config` + `--config-dir /tmp/phase1-diff/rust-config` |
| 监听端口 | `127.0.0.1:13424`（写入隔离 `settings.json` 的 `port` 字段） | `127.0.0.1:13425`（`serve --host 127.0.0.1 --port 13425`） |
| 上游 | 本地 mock upstream：`127.0.0.1:18424`（Python `ThreadingHTTPServer`，无外网、无真实 API Key） | 同左 |

- 两侧使用**完全相同的脱敏配置**：`providers.json`（`mock` / `bad` / `good` 三个 provider，key 均为 `sk-synthetic-*`，`models` 含 `gpt-test`、`claude-test`、`gemini-test`、`fail-model`）、`caller-keys.json`（`k1`，`lan: false`，`secret: synthetic-caller-secret-0001`）。
- 公共设置：`retryCount = 0`、`retryCodes = "429,500"`。
- **未读取或写入真实 `~/.config/magpie/`、未触碰 `/Applications/magpie.app`、未占用 `3425` 端口。**

## 2. 差分请求矩阵（11 项，全部一致）

| # | 请求 | Go 状态 | MagpieRS 状态 | 结果 |
|---|---|---:|---:|---|
| 1 | `GET /v1/models` | 200 | 200 | **一致**：两侧均返回 7 个 id（`auto/fail-model`、`mock/gpt-test`、`mock/claude-test`、`mock/gemini-test`、`mock/fail-model`、`bad/fail-model`、`good/fail-model`） |
| 2 | `POST /v1/chat/completions` 非流式 | 200 | 200 | **一致**：`object=chat.completion`、content `hello from openai`、usage `11/7/18` |
| 3 | `POST /v1/chat/completions` 流式 | 200 | 200 | **一致**：`text/event-stream`；SSE 序列 3× `delta="hi"` → `finish_reason="stop"` + usage `11/4/15` → `[DONE]` |
| 4 | `POST /v1/messages` 非流式 | 200 | 200 | **一致**：`type=message`、text `hello from anthropic`、usage `input 12 / output 5`；上游均同时发送 `x-api-key` 与 `Authorization: Bearer` |
| 5 | `POST /v1/messages` 流式 | 200 | 200 | **一致**：`message_start` → `content_block_start` → `content_block_delta` → `content_block_stop` → `message_delta(output 5)` → `message_stop` |
| 6 | `POST /v1beta/models/gemini-test:generateContent` | 200 | 200 | **一致**：两侧均在 provider 具备 chat 基址时走 OpenAI chat 上游转换（content `hello from openai`，usageMetadata 映射为 `11/7/18`） |
| 7 | `POST /v1beta/models/gemini-test:streamGenerateContent?alt=sse` | 200 | 200 | **一致**：SSE 文本 `gem` → `ini` → 终帧 `usageMetadata 9/4/13`；上游路径均归一化为 `/v1beta/models/...:streamGenerateContent` |
| 8 | `POST /v1/responses` 非流式 | 200 | 200 | **一致**：content `hello from openai`、usage `11/7/18`，`input_tokens_details` 含 `cached_tokens: 0` 与 `cache_write_tokens: 0` |
| 9 | `POST /v1/embeddings` | 200 | 200 | **一致**：原样透传 `object=list`、embedding `[0.1,0.2,0.3]`、usage `4/4` |
| 10 | `POST /v1/chat/completions`（`model=fail-model`） | 200 | 200 | **一致**：content `hello from openai`、usage `11/7/18`（429→200 故障转移与熔断恢复另由 Rust 集成测试覆盖） |
| 11 | `POST /v1/chat/completions`（`Authorization: Bearer wrong-secret`） | 200 | 200 | **一致**：`localKey=false` 时回环地址放行（401 / localKey / LAN 策略由 Rust 集成测试 `caller_key_auth_local_key_and_lan_policy` 覆盖） |

## 3. 本轮对齐修复记录

1. **SQLite artifact 表结构对齐**（`rust/crates/magpie-storage/src/sqlite.rs`）：按 `internal/artifact/db.go` 建立 `docs(path, coll, body, version, updated, lease_holder, lease_until)`、索引 `docs_coll` / `docs_coll_path` 与 `totals(k=0, docs, bytes)` 汇总行；`put_artifact_doc` 自动计算 `coll`、递增 `version` 并原子更新 `totals`；数据库文件打开后 `chmod 0600`。账本/亲和缓存等附加表继续镜像 JSONL 记录形状。
2. **`/v1/models` 命名对齐**：`GatewayState::models()` 现输出 Go 风格的 `auto/<model>`（多 provider 共享模型）+ `<provider>/<model>` 行，顺序与 Go 一致。
3. **Gemini 协议路由与 base 归一化**：`ClientEndpoint::Gemini` 非流式优先 OpenAI chat 上游（与 Go 一致），`GeminiStream` 优先原生 Gemini；`upstream_url` 对缺少 `/v1beta` 的 base 自动补齐。
4. **Anthropic 上游双鉴权头**：同时发送 `x-api-key` 与 `Authorization: Bearer <key>`（外加 `anthropic-version`）。
5. **Responses usage 完整度**：`input_tokens_details` 补齐 `cache_write_tokens`。
6. **moka 热路径缓存与失效**：`Authorizer`（鉴权决策）、`pricing_cache`（`provider:model` → `priceRate` 倍率，用于 `QuotaGuard::record_cost`）、`active_cache`（`endpoint:model` → 活跃渠道候选列表）均使用 moka；提供 `invalidate_caches()`，并通过配置目录指纹（`settings.json` / `providers.json` / `caller-keys.json` 长度 + mtime）在变更时自动失效。

## 4. 内存与二进制实测（release 构建）

测量对象：`rust/target/x86_64-apple-darwin/release/magpie-rs serve --host 127.0.0.1 --port 13425 --config-dir /tmp/phase1-diff/rust-config`。

| 指标 | 空闲常驻 | 20,000 chunk SSE 流式期间/之后 | 门槛 | 结果 |
|---|---:|---:|---:|---|
| `ps -o rss` | 6,864 KB（≈ 6.70 MiB） | 峰值 7,984 KB（≈ 7.80 MiB），流后 7,984 KB | ≤ 25 MiB | **通过** |
| `top -l 1 -stats mem` | 2516K（≈ 2.46 MiB） | 3620K（≈ 3.54 MiB） | ≤ 35 MiB | **通过** |
| `footprint phys_footprint` | 2516 KB（peak 2516 KB） | 3620 KB | — | — |
| 主二进制体积 | 8,473,904 字节（≈ 8.08 MiB） | — | ≤ 30 MiB | **通过** |

- 流式压测：客户端请求 `content="big"` 触发 mock 输出 **20,000 个 SSE chunk、3,560,256 字节、20,002 个事件**；采样 76 次（每 20 ms），RSS 从 6,864 KB 升至 7,984 KB（+1,120 KB），未随流长线性增长。
- 对照 Go 原版空闲：`ps rss` 113,940 KB（≈ 111.3 MiB）、`top mem` 56M、`footprint phys_footprint` 56 MB（peak 78 MB）。

## 5. CLI 冒烟（隔离配置）

| 命令 | 退出码 | 输出摘要 |
|---|---:|---|
| `magpie-rs config validate --config-dir /tmp/phase1-diff/rust-config` | 0 | `ok settings.json / providers.json / caller-keys.json / gateway.json`；缺失的 `plugins.json`、`library.json`、`logins.json` 标为 `missing (ok)` |
| `magpie-rs models --config-dir ... --json` | 0 | 6 个 `id + owned_by` 条目 |
| `magpie-rs status --config-dir ... --port 13425 --json` | 0 | `gateway_reachable: true`、`providers: 3`、`caller_keys: 1`、`settings_known_fields: 346` |
| `magpie-rs caller-key list --config-dir ...` | 0 | `k1 Synthetic local lan=false enabled=true syn…0001`（secret 掩码，无明文） |
| `env -u MAGPIE_CONFIG_DIR magpie-rs models` | 1 | 拒绝回落到默认 `~/.config/magpie` |
| `magpie-rs config diff --a go-xdg/magpie --b rust-config` | 0 | 仅报告 `port` 与 `gateway.json` 差异；凭据字段掩码 |
| `magpie-rs secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore` | 0 | `scanned 73 files`，0 findings |

## 6. 本地门禁记录

| 检查 | 退出码 | 结果 |
|---|---:|---|
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo test --workspace --locked` | 0 | 25 个测试套件全部 ok，**111 passed / 0 failed**（`magpie-gateway` 42 单测 + 12 集成；`magpie-app` 6；`magpie-core` 15 + 8；`magpie-storage` 15） |
| `cargo tree -e features -p magpie-gui \| grep -ci wgpu` | 0 | 0 行（无活跃 wgpu） |
| `cargo build --release --locked --target x86_64-apple-darwin -p magpie-app` | 0 | 8.08 MiB |

## 7. 已知缺口（留待后续 Phase）

- 插件扩展点 `GatewayHook` / `PluginRouter` 目前仅提供透明 Noop 实现，真实 bun/js 插件接入属于 Phase 2。
- 未实现 `plugin-providers.json` 动态 provider 与 WebSocket/Realtime 等非 Phase 1 端点。
- 配置变更目前会失效鉴权/定价/活跃渠道缓存，但尚未在运行中热重建 provider 池（需重启或后续 Phase 的配置重载器）。
- `PARITY_MATRIX.md` 中多数 P1 顶层包仍为 `PARTIAL(P1)` / `TODO(P1)`（63 个 P1 包中仅 2 个 `DONE(P1)`、9 个 `PARTIAL(P1)`），完整 1:1 迁移按计划分阶段推进。
