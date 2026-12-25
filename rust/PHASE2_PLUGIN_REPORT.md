# Phase 2 插件宿主验收报告（Bun + rquickjs 双引擎）

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · `BASE_UPSTREAM_SHA`：`6617cf56ad1f792d8387c8c60411f2072c29e3ae`（`v0.1.7663`）
> 结论：**双引擎插件宿主、网关 hook/router 接入、插件 CLI、22 插件隔离实测与零孤儿清理全部完成；本地门禁全绿。**

## 1. 交付范围

| 模块 | 文件 | 能力 |
|---|---|---|
| Phase 1 收口 | `magpie-gateway/src/server.rs` · `magpie-plugin-bun/src/providers.rs` · `magpie-gateway/tests/gateway.rs` | 强制有序 429→200 故障转移测试；`plugin-providers.json` 热重载重建 provider 池与 authorizer |
| `magpie-plugin-protocol` | `src/codec.rs` · `src/events.rs` · `src/lib.rs` | JSON-Lines 帧编解码（`encode_frame`/`decode_frame`）、`decode_frame_limited` 最大 32 MiB、`CreditWindow`、`PluginRpcChannel::abort_request`/`credit`、14 种 BASE 事件（含 `cliProgress`/`loading`）+ 未知事件透传、`SlotKey`（`provider`/`provider#slot`）、`RenewalLock`、`RpcEvent` |
| `magpie-plugin-bun` | `src/{discovery,scripts,host,packages,providers,error,lib}.rs` · `src/bin/mock_plugin_host.rs` · `examples/plugin_smoke.rs` | Bun 探测（`MAGPIE_BUN_BIN` → 只读 `~/.cache/magpie/bun/*/magpie-bun` → `PATH`）；`host.js`/`opens.js`/`pi.js` 内容寻址物化到 `<config_dir>/plugin-host/`；`tokio::process` 宿主进程 + 进程组；RPC 多路复用；流式 `head`/`chunk`/`credit` 背压；`abort`；事件广播；`HostMetrics`；空闲 300s 优雅退出（daemon/timer/watcher/`in_flight>0` 保护）；`Bun.gc()` 触发；RSS > 256 MiB 空闲热换；`bun add/remove/update` 限定 `<config_dir>/plugins`；`plugin-providers.json` 加载；宿主令牌 `MAGPIE_PLUGIN_HOST_TOKEN` 清理脱离进程组的插件守护进程 |
| `magpie-plugin-js` | `src/lib.rs` | `rquickjs 0.15` 加载单文件 moejs（`onRequest`/`onResponse`/`onEvent`）；`Intl`/ES/异步 Promise/Node 内建缺失自动判定 `Unsupported`；`FallbackCache` 持久化回落标记；`JsEngine::select` |
| `magpie-gateway` | `src/plugin_hooks.rs` · `src/server.rs` · `src/lib.rs` | `PluginGatewayHook`（`gatewayRequest` begin/finish/event，失败 fail-open）、`PluginGatewayRouter`、`JsMiddlewareHook`（rquickjs 专用工作线程 + 自动回落 Bun 并持久化）；`GatewayState` 改为 `RwLock<Arc<RuntimeConfig>>` + `RwLock<Arc<Authorizer>>`；配置指纹纳入 `plugin-providers.json` |
| `magpie-app` | `src/phase2.rs` · `src/phase1.rs` · `src/main.rs` | `plugins list/install/remove/status`（强制 `--config-dir` 或 `MAGPIE_CONFIG_DIR`）；`serve` 自动接入插件 hook/router 与插件 gateway 模块路径 |

## 2. Phase 1 收口项

1. **强制有序 429→200 故障转移**：
   - Rust 集成测试 `failover_on_429_and_circuit_breaker_opens_then_recovers` 断言 `bad_hits=1, good_hits=1`（先 429 后 200），并覆盖熔断打开、冷却恢复与半开探测。
   - Go 原版 vs MagpieRS 隔离差分（端口 13424/13425，上游 mock 18424，provider 顺序 `bad`(429) → `good`(200)，`retryCodes="429,500"`）：两侧上游序列均为 `/bad/v1/chat/completions fail-model` → `/good/v1/chat/completions fail-model`，客户端响应均为 200 / `hello from openai` / usage `11/7/18`。
2. **`plugin-providers.json` 热重载**：`GatewayState::reload_config()` 检测 `settings.json`/`providers.json`/`caller-keys.json`/`plugin-providers.json` 长度 + mtime 指纹变化，合并插件 provider、重建 4 类协议账号池、替换 `Authorizer` 并失效 moka 缓存；单测 `plugin_providers_json_hot_reload_rebuilds_pools_and_authorizer` 覆盖新增 provider、`/v1/models` 可见、候选池可路由、caller key 热更新。

## 3. 离线测试证据（CI 无外网 / 无真实 Bun 可全过）

| 检查 | 退出码 | 结果 |
|---|---:|---|
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo test --workspace --locked` | 0 | **27 个测试套件，149 passed / 0 failed** |
| `magpie-rs secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore` | 0 | 0 findings |
| `cargo tree -e features -p magpie-gui \| grep -ci wgpu` | 0 | 0 |
| `unsafe` 代码扫描（`rust/crates/**/*.rs` 除 `unsafe_code` 配置） | — | 0 |
| 根目录 `*.go` 改动 | — | 0 |

新增/相关测试分布：`magpie-plugin-protocol` 11；`magpie-plugin-bun` 11 单测 + 8 集成（mock host 二进制：并发 RPC、credit 背压暂停/恢复、abort、超长帧拒绝、空闲回收保护、GC/重回收、事件广播、包管理目录约束、gatewayRequest RPC、令牌孤儿清理）；`magpie-plugin-js` 6；`magpie-gateway` 45 单测 + 12 集成；`magpie-app` 9。

## 4. 本机 22 插件隔离实测

- 环境：`/tmp/phase2-plugins-test/config/plugins` 只读拷贝 `~/.config/magpie/plugins/node_modules`（36 MiB，23 个包 = 22 个 Magpie 插件 + 支持依赖 `playwright-core`；核对无 `logins.json`/`caller-keys.json`/`*.token`），未写入真实 `~/.config/magpie` 或 `~/.cache/magpie`。
- Bun 运行时：`/Users/kuse/.cache/magpie/bun/1.5.0/magpie-bun`（通过 `MAGPIE_BUN_BIN` 只读使用）。
- 结果（`cargo run -p magpie-plugin-bun --example plugin_smoke -- /tmp/phase2-plugins-test/config 8`）：
  - `installed_plugins = 22`，`started = true`，`providers_count = 28`（`providers` RPC 成功），`gateway_hooks = 1`（`magpie-trae-random-checkin` 的 `hooks` 模块被加载，`gatewayStates` RPC 成功）。
  - 事件：`loading` ×1、`log` ×5（含 `workbuddy-tasks` 自动拉起守护进程 pid 9227 并回退 JSON Schema 注册工具、`raccoon` 端口等待提示）。
  - 内存：22 插件宿主 Bun 进程 RSS **438,112,256 bytes（≈ 417.8 MiB）**；空宿主（0 插件）RSS **24,604,672 bytes（≈ 23.5 MiB）**。
  - 安全回收：`trigger_gc` 成功；`shutdown` 后宿主进程 `process_alive_after_shutdown = false`，令牌孤儿清理将脱离进程组的 `workbuddy-tasks` 守护进程一并终止；冒烟结束后 `ps eww` 中 `/tmp/phase2-plugins-test` 相关残留进程 **0**。

## 5. 合成新插件安装/移除实测（离线 tarball）

- 构造 `/tmp/phase2-plugins-test/synthetic/magpie-synthetic-demo-1.0.0.tgz`（`package.json` + `index.mjs` + `hooks.mjs`）。
- `magpie-rs plugins install --config-dir /tmp/phase2-plugins-test/config <tgz>`：退出码 0，`bun add --ignore-scripts` 在 `/tmp/phase2-plugins-test/config/plugins` 执行，`plugins list` 从 23 包变为 24 包并出现 `magpie-synthetic-demo`。
- `magpie-rs plugins remove --config-dir ... magpie-synthetic-demo`：退出码 0，恢复 23 包且 synthetic 消失。
- `magpie-rs plugins status --config-dir ... --json`：`bun.source = Env`、`installed = 23`、`idle_timeout_secs = 300`、`rss_recycle_threshold_bytes = 268435456`。
- 未传 `--config-dir` 且无 `MAGPIE_CONFIG_DIR`：退出码 1 并拒绝使用默认 `~/.config/magpie`。

## 6. rquickjs → Bun 回落验证

- `magpie-plugin-js` 单测：`intl_and_async_detect_fallback`（`new Intl.DateTimeFormat` 与返回 `Promise` 均判定 `Unsupported`）、`fallback_verdicts_persist_across_reloads`（`FallbackCache` 写入 `<config_dir>/plugin-host/js-fallback.json` 后重载仍选 `BunFallback`）。
- `magpie-gateway` 单测 `js_hook_rewrites_body_and_falls_back_on_intl`：普通脚本由 rquickjs 改写请求体；含 `Intl` 的脚本首次调用即持久化回落并切换 `JsEngine::BunFallback`，新实例读取缓存直接走 Bun 宿主 hook。

## 7. 体积与内存

| 指标 | 数值 | 门槛 | 结果 |
|---|---:|---:|---|
| release 主二进制 `magpie-rs` | 9,209,760 bytes（8.78 MiB） | ≤ 30 MiB | 通过 |
| release `magpie-rs serve` 空闲 RSS | 5,280 KB（5.16 MiB） | ≤ 25 MiB | 通过 |
| release `magpie-rs serve` 空闲 `top mem` | 1852K（1.81 MiB） | ≤ 35 MiB | 通过 |
| release `magpie-rs serve` 空闲 `footprint` | 1852 KB | — | — |
| 空 Bun 宿主 RSS | 24,604,672 bytes（23.5 MiB） | — | — |
| 22 插件 Bun 宿主 RSS | 438,112,256 bytes（417.8 MiB） | 阈值 256 MiB 触发空闲热换 | 已按策略标记可回收 |

## 8. 已知限制与 Phase 3 入口

- `rquickjs` 执行同步中间件；返回 `Promise`/异步或依赖 `Intl`/Node 内建的脚本自动回落 `magpie-plugin-bun` 并持久化标记。
- `PluginGatewayHook` 目前发送 `gatewayRequest` 的 `begin`/`finish`/`event` 操作；`close`/`signIn` 由 host.js 支持但网关暂未主动发出。
- daemon/timer/watcher 保护通过 `PluginEntry` 元数据标志与 `set_daemon`/`set_active_timers_or_watchers` 暴露；插件运行时脱离进程组拉起的守护进程通过宿主令牌环境变量 `MAGPIE_PLUGIN_HOST_TOKEN` 在 `shutdown` 时清理，未从 14 种 BASE 事件中额外推断守护进程状态。
- `internal/plugin`（59 个非测试文件）与 `internal/pluginrt`/`internal/jsmod` 的目录、认证流程、内置工具等仍为 `PARTIAL(P2)`/`TODO(P2)`，详见 `rust/PARITY_MATRIX.md`（`DONE(P2)=0`、`PARTIAL(P2)=5`、`TODO(P2)=2`）。
- CI 无真实 Bun 时由 `mock_plugin_host` 覆盖协议与生命周期；真实 Bun 22 插件冒烟为本地隔离实测（本报告第 4 节）。
