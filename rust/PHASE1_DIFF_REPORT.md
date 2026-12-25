# Phase 1 差分与实测报告（Go 原版 vs MagpieRS）

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · `BASE_UPSTREAM_SHA`：`6617cf56ad1f792d8387c8c60411f2072c29e3ae`（`v0.1.7663`）
> 结论：**核心数据面 11 项差分中 8 项完全一致、3 项存在已记录差异；内存与二进制门槛全部通过。**

## 1. 测试环境与隔离措施

| 项目 | Go 原版 | MagpieRS |
|---|---|---|
| 二进制 | `/tmp/magpie-go`（204 MiB，由当前仓库 `go build -o /tmp/magpie-go .` 构建，退出码 0；仅有一条 macOS 26 SDK 链接部署目标警告） | `rust/target/x86_64-apple-darwin/release/magpie-rs`（8,280,080 字节 ≈ 7.90 MiB） |
| 配置目录 | `HOME=/tmp/phase1-diff/go-home` + `XDG_CONFIG_HOME=/tmp/phase1-diff/go-xdg`（实际读取 `go-xdg/magpie/`），`XDG_CACHE_HOME` / `XDG_STATE_HOME` 同样指向 `/tmp/phase1-diff/` | `MAGPIE_CONFIG_DIR=/tmp/phase1-diff/rust-config` + `--config-dir /tmp/phase1-diff/rust-config` |
| 监听端口 | `127.0.0.1:13424`（写入隔离 `settings.json` 的 `port` 字段） | `127.0.0.1:13425`（`serve --host 127.0.0.1 --port 13425`） |
| 上游 | 本地 mock upstream：`127.0.0.1:18424`（Python `ThreadingHTTPServer`，无外网、无真实 API Key） | 同左 |

- 两侧使用**完全相同的脱敏配置**：`providers.json`（`mock` / `bad` / `good` 三个 provider，key 均为 `sk-synthetic-*`，`models` 含 `gpt-test`、`claude-test`、`gemini-test`、`fail-model`）、`caller-keys.json`（`k1`，`lan: false`，`secret: synthetic-caller-secret-0001`）。
- 公共设置：`retryCount = 0`、`retryCodes = "429,500"`。
- **未读取或写入真实 `~/.config/magpie/`、未触碰 `/Applications/magpie.app`、未占用 `3425` 端口。**

## 2. 差分请求矩阵（11 项）

| # | 请求 | Go 状态 | MagpieRS 状态 | 结果 |
|---|---|---:|---:|---|
| 1 | `GET /v1/models` | 200 | 200 | **差异**：Go 返回 7 个带前缀 id（`auto/fail-model`、`mock/gpt-test`、`mock/claude-test`、`mock/gemini-test`、`mock/fail-model`、`bad/fail-model`、`good/fail-model`）；MagpieRS 返回 4 个裸 id（`gpt-test`、`claude-test`、`gemini-test`、`fail-model`） |
| 2 | `POST /v1/chat/completions` 非流式 | 200 | 200 | **一致**：`object=chat.completion`、content `hello from openai`、usage `11/7/18` |
| 3 | `POST /v1/chat/completions` 流式 | 200 | 200 | **一致**：`text/event-stream`；SSE 序列 3× `delta="hi"` → `finish_reason="stop"` + usage `11/4/15` → `[DONE]` |
| 4 | `POST /v1/messages` 非流式 | 200 | 200 | **一致**：`type=message`、text `hello from anthropic`、usage `input 12 / output 5`（上游头差异见 §3） |
| 5 | `POST /v1/messages` 流式 | 200 | 200 | **一致**：`message_start` → `content_block_start` → `content_block_delta` → `content_block_stop` → `message_delta(output 5)` → `message_stop` |
| 6 | `POST /v1beta/models/gemini-test:generateContent` | 200 | 200 | **差异**：Go 转成 OpenAI chat 上游（`/v1/chat/completions`，content `hello from openai`，usage 映射为 `11/7/18`）；MagpieRS 走原生 Gemini 上游（content `gemini hello`，usage `9/4/13`） |
| 7 | `POST /v1beta/models/gemini-test:streamGenerateContent?alt=sse` | 200 | 200 | **一致**：SSE 文本 `gem` → `ini` → 终帧 `usageMetadata 9/4/13`（上游路径见 §3） |
| 8 | `POST /v1/responses` 非流式 | 200 | 200 | **基本一致**：content `hello from openai`、usage `11/7/18`；差异：Go 多 `input_tokens_details.cache_write_tokens: 0` |
| 9 | `POST /v1/embeddings` | 200 | 200 | **一致**：原样透传 `object=list`、embedding `[0.1,0.2,0.3]`、usage `4/4` |
| 10 | `POST /v1/chat/completions`（`model=fail-model`） | 200 | 200 | **响应一致**（content `hello from openai`）；上游路由不同：Go 命中 `mock`（首个匹配 provider），MagpieRS 命中 `good` |
| 11 | `POST /v1/chat/completions`（`Authorization: Bearer wrong-secret`） | 200 | 200 | **一致**：`localKey=false` 时回环地址放行（401 / localKey / LAN 策略由 Rust 集成测试 `caller_key_auth_local_key_and_lan_policy` 覆盖） |

## 3. 已记录差异与根因

1. **`/v1/models` 命名格式**：Go 输出 `provider/model` 形式并包含 `auto/*` 虚拟组；MagpieRS 当前输出裸模型 id（`owned_by` 标注 provider）。CLI `magpie-rs models --json` 则已输出 `id + owned_by` 组合。缺口：`PARITY_MATRIX` 中 `models` 端点标为 `PARTIAL(P1)`。
2. **Gemini 上游协议选择与 base 路径**：当 provider 同时配置 `chat` 与 `gemini` 时，Go 非流式 `generateContent` 走 OpenAI chat 转换、流式走原生 Gemini；MagpieRS 两者均走原生 Gemini。另：MagpieRS 直接拼接 `provider.gemini` + `/models/...`，因此当 base 未含 `/v1beta` 时请求路径为 `/models/...`（真实 provider 的 base 含 `/v1beta` 时正确）。缺口：Gemini base 后缀归一化待补。
3. **Anthropic 上游鉴权头**：Go 对 `/v1/messages` 同时发送 `Authorization: Bearer <key>` 与 `x-api-key: <key>`；MagpieRS 仅发送 `x-api-key`（mock 上游均接受）。
4. **Responses usage 字段完整度**：Go 的 `input_tokens_details` 含 `cache_write_tokens`；MagpieRS 当前仅输出 `cached_tokens`。
5. **故障转移顺序**：`bad`/`good` 同权重同模型时 MagpieRS 直接命中 `good`，本次差分未触发 429→200 转移；429 故障转移与熔断恢复由 Rust 集成测试 `failover_on_429_and_circuit_breaker_opens_then_recovers`（`tests/gateway.rs`）与 `in_place_retry_count_and_retry_codes` 验证通过。

## 4. 内存与二进制实测（release 构建）

测量对象：`rust/target/x86_64-apple-darwin/release/magpie-rs serve --host 127.0.0.1 --port 13425 --config-dir /tmp/phase1-diff/rust-config`（PID 13438）。

| 指标 | 空闲常驻 | 20,000 chunk SSE 流式期间/之后 | 门槛 | 结果 |
|---|---:|---:|---:|---|
| `ps -o rss` | 6,444 KB（≈ 6.29 MiB） | 峰值 8,024 KB（≈ 7.84 MiB），流后 8,024 KB | ≤ 25 MiB | **通过** |
| `top -l 1 -stats mem` | 2188K（≈ 2.14 MiB） | 3764K（≈ 3.68 MiB） | ≤ 35 MiB | **通过** |
| `footprint phys_footprint` | 2188 KB（peak 2188 KB） | 3764 KB | — | — |
| 主二进制体积 | 8,280,080 字节（≈ 7.90 MiB） | — | ≤ 30 MiB | **通过** |

- 流式压测：客户端请求 `content="big"` 触发 mock 输出 **20,000 个 SSE chunk、3,560,256 字节、20,002 个事件**；采样 78 次（每 20 ms），RSS 仅从 6,464 KB 升至 8,024 KB（+1,560 KB），未随流长线性增长。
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
| `magpie-rs secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore` | 0 | `scanned 72 files`，0 findings |

## 6. 本地门禁记录

| 检查 | 退出码 | 结果 |
|---|---:|---|
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo test --workspace --locked` | 0 | 25 个测试套件全部 ok，109 passed / 0 failed |
| `cargo tree -e features -p magpie-gui \| grep -ci wgpu` | 0 | 0 行（无活跃 wgpu） |
| `cargo build --release --locked --target x86_64-apple-darwin -p magpie-app` | 0 | 7.90 MiB |

## 7. 已知缺口（留待后续 Phase）

- 插件扩展点 `GatewayHook` / `PluginRouter` 目前仅提供透明 Noop 实现，真实 bun/js 插件接入属于 Phase 2。
- 未实现 `plugin-providers.json` 动态 provider 与 WebSocket/Realtime 等非 Phase 1 端点。
- 上述 §3 四项差异（models 命名、Gemini 协议/base 归一化、Anthropic 双鉴权头、responses `cache_write_tokens`）记录为 `PARTIAL(P1)`，不影响 Phase 1 数据面核心验收。
