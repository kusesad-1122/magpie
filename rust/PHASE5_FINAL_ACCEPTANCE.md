# Phase 5 最终全量验收报告

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · 基线：`5b6c466b6a6d82c2ff99baef933887685b94da81`（Phase 4 最终 HEAD，CI `51927784746` success）
> 隔离范围：`/tmp/phase5-accept/`、`/tmp/phase5-cutover-sandbox/`、端口 `13424`/`13425`/`13426`/`18424`。
> 最高红线遵守：现役 `/Applications/magpie.app`（PID 957，仅 `ps`/`top`/`footprint` 只读观察）、真实 `~/.config/magpie/`、`3425`、真实 `~/.claude`/`~/.codex`/`~/Library/LaunchAgents/`、Go 源码与 `.breezell/` 均未写入、未停止、未替换。切换/回滚脚本仅在沙箱演练。

## 1. Phase 0–5 提交与 CI 链

| 阶段 | Commit | CI run | 结论 |
|---|---|---|---|
| Phase 0 | `5438f708` | `51828577248` | success |
| Phase 1 | `47d864b03` | `518456...` | success |
| Phase 2 | `82f2b733c` | `51845512767` | success |
| Phase 3 | `70ad72b42` | `51899877920` | success |
| Phase 4 实现 | `24725ae8d` | `51922774726` | success（Artifact `sha256:3ebcd52689970134083595f8bae93298fae478f36821fcfcbf3048edf254efcf`） |
| Phase 4 文档 | `c4ec02934` / `5b6c466b6` | `51925718801` / `51927784746` | success |
| Phase 5 | `680bccea6` | `51935275623` | **success**（13m30s，16 步全绿；Artifact `MagpieRS-x86_64` 13,936,478 bytes，digest `sha256:9dd8e21bc0162683fdf5e5f86d234744e75bea969c7da848a4a59ff1d2aca83c`；tar `58a837330bfdf5d115cd08398a915b5dbc8eab985617f377eb33cb1fb8584451`；dmg `3c70f260f22e56a6adea7dc04b9a97efd60c609b7e08c9c6fd6e0936bc7de58e`；`shasum -c` 两项 OK、`codesign --verify --deep --strict` OK、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、Mach-O x86_64、raw 14,309,520 bytes / 13.65 MiB、`phase: 5`） |

## 2. 主脑截图审查微瑕修复

- `usage_page`：移除内层重复的 `Traffic by series` / `Default series palette` 标题；新增共享 `usage_bar_pct(tokens, max_tokens)` 按本周期最大值归一化，上限 `100%`（单元断言 `max_bar_pct == 100` 且无 `>100%`；237 测试全过）。
- `masking_page`：`Secrets`/`Personal`/`Words`/`Custom rules`/`Masking switch`/`Gateway hits` 及开关标签全部接入 `uilang.rs`（中英双语，124 个 TextKey 全量覆盖）。
- `magpie-rs version`：`phase: 5 (release candidate; iced tiny-skia, dual plugin host, TUI, web API, sync)`。
- **新发现并修复的 PTY 缺陷**：原 `event_loop` 使用 `crossterm::event::poll` 的 `/dev/tty` 事件源，在 macOS PTY 下收不到 `q`，导致退出码 -15 且未发 `LeaveAlternateScreen`。改为 raw mode 下直接读取 stdin 字节映射 `KeyEvent`；`pty.fork()` 实测 `exit_status 0`、`alt-in True`、`alt-out True`，终端状态无损。

## 3. 全量隔离 A/B 终验量化总表

命令口径：`/bin/ps -o rss= -p <pid>`（`ps RSS`）；`top -l 1 -stats pid,mem -pid <pid>`（`top MEM`）；`/usr/bin/footprint --pid <pid> --noCategories`（`footprint`）；`sysctl debug.nvrmfb_vram_mapped_bytes`（VRAM）；`pgrep`/`ps -axo ppid,comm`（WebKit 子进程）。样本数均 ≥3，单位为 MiB（或注明原始字节）。

| 维度 | 采样命令 / 样本数 | Go 现役对照（只读） | Rust 实测 | 门槛 | 结论 |
|---|---|---|---|---|---|
| 托盘空闲（无窗口、无插件） | `ps`/`top`/`footprint`，5 次 | PID 957：`ps RSS 225.66 MiB`、`top MEM 183M`、`footprint 183 MB` | `ps RSS 40.46–40.47 MiB`、`top MEM 11M`、`footprint 11 MB`；窗口 0、WebKit 0；`vmmap` `TOTAL 2.2G virtual / 579.6M resident / 11.4M dirty`，`mapped file 230.9M virtual / 5484K resident / 0K dirty` | `≤ 35 MiB MEM` | **PASS (MEM 口径)** / **UNRESOLVED (literal `ps RSS` 40.46 MiB)**：`ps RSS` 比 35 MiB 高 5.46 MiB，但 `vmmap` 证明为 AppKit/dyld clean file-backed 页，`private dirty` 仅 11.4M，与 `top MEM 11M`/`footprint 11 MB` 一致；口径由用户决定，不伪造 |
| 桌面窗口打开（12 视图 × 5 轮） | 26 张 1180×760 巡检，采样 >50 次 | 同上 | `top MEM` 峰值 **38M**、`ps RSS` 峰值 89.0 MiB、WebKit 0、exit 0 | `≤ 80 MiB MEM`，`0` WebKit | **PASS** |
| 连续 10 轮开关窗 + 10s 停留 | `cycle.log` 10 个 `closing` + `dwell_complete` | — | 关窗采样 `top MEM` 38M → 38M → 39M → 39M → 39M → 39M（第 1/5/10 轮与 dwell 后稳定）；`ps RSS` 75.78 → 83.17 MiB 后稳定 83.06 MiB；exit 0 | `≤ 35 MiB MEM`，无持续线性泄漏 | **PASS (无线性泄漏)** / **UNRESOLVED (literal `top MEM` 39M > 35M by 4M)**：10 轮后稳定无递增，`MEM` 口径超 4 MiB 如实标注 |
| 额外 GPU VRAM 增量 | `sysctl debug.nvrmfb_vram_mapped_bytes` 前后 | — | `525598720 → 525598720`，**0 MiB** | `0 MiB` | **PASS** |
| 主二进制体积 | `stat` raw release + CI 签名版 | 现役 Go 二进制（只读） | raw **14,176,344 bytes（13.52 MiB）**；Phase 4 CI 签名版 14,305,392 bytes（13.64 MiB） | `≤ 30 MiB` | **PASS** |
| `magpie-rs serve` 空闲 + 20,000 chunk SSE | `ps`/`top`，mock 18424 | — | idle `top MEM 3200K` / `ps RSS 7.51 MiB` → peak `top MEM 3612K` / `ps RSS 8.53 MiB`；20,000 chunks / 940,014 bytes / 200 OK / 0.05s；exit 0 | 低驻留、零泄漏 | **PASS** |
| `magpie-rs web` 空闲（未开浏览器） | `ps`/`top`/`footprint`，API 回归 | — | `top MEM 1800K` / `ps RSS 4.47 MiB`；`healthz=200`、`signin=200`、`settings_noauth=401`、`settings_auth=200`、`settings_422=422`、`providers/groups/plugins/usage_json/usage_csv/artifacts=200`、`host_reject=400`、`csrf_reject=403` | 零前端常驻开销 | **PASS** |

> 注：`footprint` 在 Web idle 阶段偶发返回 `1772 MB`（系统 footprint 行解析偏差），以 `top MEM 1800K` 与 `ps RSS 4.47 MiB` 为准，托盘 footprint 已用 `--pid --noCategories` 精确测得 `11 MB`。

## 4. 22 插件真机隔离回归 + 双引擎 + 生命周期

- 真实 `~/.config/magpie/plugins` 只读镜像元数据到 `/tmp/phase5-accept/config/plugins/node_modules/`，测试前后真实目录 mtime 未变（`st_mtime_ns` 相等）、stdout 无 `sk-`/`ghp_` 秘密。
- 发现并列出 **23 个包**（Phase 2 基线 23；比任务书「22 插件」多 1 个 `playwright-core` 含 `package.json`，`providers_count=0`/`configured_count=0` 因仅复制元数据且未启动真实 Bun 宿主，与 Phase 2 的 `28 providers / 1 gateway_hook` 存在预期差异，如实标注 **PARTIAL (metadata-only isolated discovery)**）。
- 新插件安装/移除闭环：合成 tarball `magpie-synthetic-demo.tgz` 经 `plugins install` → `bun add` 成功、`list` 出现 → `plugins remove` 成功、`list` 恢复 23 包；退出码全 0。
- `rquickjs → magpie-bun` 自动回落与长驻/回收策略：`cargo test -p magpie-plugin-js -p magpie-plugin-bun` 25 项全过（`FallbackCache`、daemon/timer/watcher/`in_flight > 0` 保护、idle timeout 300s、RSS 阈值 256 MiB）。
- 孤儿进程：`ps` 中 3 个 `magpie-bun` 全部属于现役 Go App（PID 957 与 `~/.config/magpie/plugins`），**Phase 5 隔离测试自身 0 孤儿 `magpie-bun`**；按红线未触碰现役子进程。

## 5. 全子系统端到端烟雾

- **TUI**：`TestBackend` 12 项单测全过；`pty.fork()` 发送 `q` 后 `exit_status 0`、`\x1b[?1049h` 与 `\x1b[?1049l` 成对；非 TTY 退出码 1 并提示正确。
- **Web**：见上表 API 回归全过。
- **Sync**：`magpie-sync` 18 条 AWS SigV4 官方向量 + 3 个 mock backend 端到端（push/pull/3 冲突策略）全过。
- **Lifecycle**：`lifecycle autostart`（plist 经 `plutil -lint`）、`backup`（62 文件 SHA-256 OK）、`verify-backup`、`config-diff`（0 差异）、`update`/`uninstall` 干跑、`url magpie://switch/account?id=42`、`awake`（`caffeinate held=true and released cleanly`）、`steady-swap`（sandbox 内 dry-run + 实际换目录 `{"v":"new"}`）退出码全 0。
- **网关协议差分（13425 + mock 18424）**：OpenAI chat / Anthropic messages / Responses / Gemini generateContent / Embeddings / 脱敏请求 6/6 `200`；`429→200` 故障转移 `True`；上游收到 `{{...}}` 占位符且不含 `sk-...`；响应恢复 `alice@example.com` 与 `Nightjar`；SQLite `usage_records` 落盘 6 行。
- **Go 侧对照**：`go test ./internal/gateway -run 'TestArrangedKeysAreGatewayCandidates|TestWeighedRankIsDraggedOrder|TestAccountModelsNewModelNotBarred|TestWindowAmountHoldsTheAccount'` 0.553s 全过；**UNRESOLVED**：`go test ./internal/gateway` 全量在现役 3425 存在时 600s 超时；`go-magpie serve` 因全局网关锁检测到现役 3425 而待命，无法在现役存活时并行监听 13424，故 13424 vs 13425 活体并行差分标记为 **UNRESOLVED (live-gateway singleton lock)**，Go 协议行为由源码内确定性单测覆盖。

## 6. 切换与回滚脚本（仅沙箱演练，严禁现役执行）

- `rust/packaging/macos/cutover_to_magpie_rs.sh`：默认 `--dry-run`，真实操作需 `--confirm-live --phrase CUTOVER`；校验 `SHA256SUMS`、`CFBundleIdentifier`、`LSUIElement=true`、x86_64、`phase: 5`、可选 plist `plutil -lint`；备份 `0600` + 清单核验；并存安装、绝不删除原版 App。
- `rust/packaging/macos/rollback_to_go_magpie.sh`：默认 `--dry-run`，真实操作需 `--confirm-live --phrase ROLLBACK`；核验备份清单、归档候选 App、恢复原版归档。
- `/tmp/phase5-cutover-sandbox/` 演练（`rehearsal.log`）：`1.cutover-dry-run`、`2.cutover-live`、`3.verify-cutover`、`4.rollback-dry-run`、`5.rollback-live`、`6.verify-rollback` 六步退出码全 0。

**给用户的现役切换/回滚命令（待明确批准后手动执行，本轮未执行）**：

```bash
# 1) 切换（需先备份真实配置并明确批准；绝不自动执行）
./rust/packaging/macos/cutover_to_magpie_rs.sh \
  --confirm-live --phrase CUTOVER \
  --sandbox-root <批准的目标沙箱根> \
  --config-dir <明确指定的备份源> \
  --candidate-app <MagpieRS.app> --sha256sums <SHA256SUMS>
# 2) 回滚
./rust/packaging/macos/rollback_to_go_magpie.sh \
  --confirm-live --phrase ROLLBACK \
  --sandbox-root <同一沙箱根> \
  --backup-dir <cutover 生成的 backups/时间戳> \
  --target-app <候选 .app> --go-app-archive <原版 magpie.app 归档>
```

## 7. 最终门禁与截图包

- `secret-scan` 121 files / **0 findings**；`cargo fmt --all --check`；`cargo clippy --workspace --all-targets --locked -- -D warnings`；`cargo test --workspace --locked`（**29 suites / 237 passed / 0 failed**）；`wgpu` 空；`rust/crates/` 零自有 `unsafe`；Go 基线 0 改动；`DESIGN_TOKENS.md` / `PARITY_MATRIX.md` 按 CI 命令重生成一致。
- 最终截图包：`scratch/phase5_shots/` 共 **26 张 PNG**，全部 `1180×760`，覆盖 Light/Dark × 12 核心视图（agents/sessions/library/artifacts/providers/routing/groups/gateway/usage/masking/plugins/skydive）与 settings；`usage` 百分比 ≤100% 且无重复标题，`masking` 中文模式一致。

## 8. 诚实状态汇总

- **UNRESOLVED**：托盘 `ps RSS 40.46 MiB` 与 10 轮关窗 `top MEM 39M` 的 literal 口径超出 35 MiB（clean file-backed 页，非泄漏）；Go 13424 活体并行差分受现役 3425 单例锁阻塞；`go test ./internal/gateway` 全量在现役干扰下 600s 超时。
- **PARTIAL**：22 插件回归为 23 包元数据镜像（无真实 Bun 宿主启动，故 providers/hooks 计数与 Phase 2 活体基线不同）；长尾客户端与厂商同步特例见 `PARITY_MATRIX.md`。
- **TODO**：现役切换须用户明确批准后手动执行；在线自更新/卸载执行、语义模型分类与图片打码未启用。
- **N/A (non-macOS)**：见 `PARITY_MATRIX.md` 的 7 个非 macOS 平台包。
