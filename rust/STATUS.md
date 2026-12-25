# MagpieRS 进度账本（STATUS）

> 最后更新：2026-12-26 · 当前阶段：**Phase 0（基线锚定、清单与 CI 骨架）**
> 分支：`feat/rust-rewrite` · `BASE_UPSTREAM_SHA`：`6617cf56ad1f792d8387c8c60411f2072c29e3ae`

## Phase 0 交付清单

- [x] 现场核验：`feat/rust-rewrite` @ `6617cf56ad1f792d8387c8c60411f2072c29e3ae`；`origin = kusesad-1122/magpie`；`upstream = yetone/magpie`
- [x] 根 `.gitignore` 安全基线：由 `magpie-storage::write_safe_gitignore` 写入托管块（凭据 / config / cookies / logins / backups / `gemini-signatures` / 私钥 / `target/`）
- [x] `rust/UPSTREAM_BASELINE.md`：`BASE_UPSTREAM_SHA` 与本机现役 `v0.1.5447` 的配置 schema（+79 字段 / 0 删除）及 `plugin-host` 协议 diff
- [x] `rust/PARITY_MATRIX.md`：143/143 顶层子包、168 个包目录逐一映射到 Rust crate 与阶段，0 未映射（由 `list_go_packages` 自动生成）
- [x] `rust/DESIGN_TOKENS.md`：533 个资产、78 Light / 46 Dark 变量、46 圆角值、135 阴影值、30 字号值、216 个 SVG 图标（由 `extract_design_tokens` 自动生成）
- [x] `rust/` Cargo Workspace：11 个库 crate + `magpie-app`（共 12 个成员；二进制 `magpie-rs`），edition 2024，`unsafe_code = "forbid"`，release `opt-level = "s"` / `lto = "thin"` / `codegen-units = 1` / `strip = true` / `panic = "unwind"`
- [x] `rust/packaging/macos/Info.plist.template`（Bundle ID `com.kusesad.magpie-rs`、`LSUIElement = true`）与 `package_app.sh`（ad-hoc codesign + `.tar.gz` + `.dmg` + `SHA256SUMS`）
- [x] `.github/workflows/rust-macos-x86_64.yml`：`macos-26-intel`（原生 x86_64；`macos-15-intel` / `macos-latest` 在该仓库排队无 runner，实测 `macos-26-intel` 即时调度；直接使用 runner 预装 Rust 1.100.1），秘密扫描 → fmt → clippy `-D warnings` → test → 文档一致性 → release 构建 → 打包 → Artifact 上传
- [x] 推送 `feat/rust-rewrite` 并取得首个 CI 绿灯 Artifact（commit `809f5e74ce4dc6c1f4f6d34558d9958fc92566e4`，run `51824500011`，详见「CI 记录」）

## 本地验证记录（2026-12-26）

| 命令 | 退出码 | 结果 |
|---|---:|---|
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo test --workspace` | 0 | 34 passed, 0 failed（12 个 crate） |
| `magpie-rs inventory --root internal` | 0 | 168 packages（143 顶层 + 25 嵌套） |
| `magpie-rs parity-matrix --repo . --out rust/PARITY_MATRIX.md` | 0 | 143/143 已映射，0 未映射 |
| `magpie-rs design-tokens --assets internal/gui/assets` | 0 | 533 资产 / 78 Light / 46 Dark / 216 SVG |
| `magpie-rs secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore` | 0 | 0 findings |
| `magpie-rs verify-repo --repo . --expect-branch feat/rust-rewrite --expect-head 6617cf56ad1f792d8387c8c60411f2072c29e3ae` | 0 | 分支 / HEAD / remotes 一致 |
| `cargo build --release --locked --target x86_64-apple-darwin -p magpie-app` | 0 | release 二进制 `2.2 MiB`（远低于 30 MiB 门槛） |
| `rust/packaging/macos/package_app.sh`（release 本地试跑） | 0 | `MagpieRS-x86_64.tar.gz` 914 KiB、`MagpieRS-x86_64.dmg` 1.3 MiB、codesign verify 通过 |

## Rust Crate 状态

| Crate | 目标阶段 | 当前状态 | Phase 0 交付 |
|---|---|---|---|
| `magpie-core` | P0 / P1 | 基线模块已交付 | `verify_repo_state`、`scan_secrets`、`list_go_packages`、`config_dir` |
| `magpie-storage` | P0 / P1 | 基线模块已交付 | `write_atomic`、`write_safe_gitignore` |
| `magpie-gui` | P0 / P3 | 设计 token + iced 依赖已接入 | `extract_design_tokens`、`render_markdown`、iced 0.14（`tiny-skia`，无 `wgpu`） |
| `magpie-app` | P0 / P1 | CLI 基线已交付 | `version` / `verify-repo` / `gitignore` / `secret-scan` / `inventory` / `design-tokens` / `parity-matrix` |
| `magpie-gateway` | P1 | 骨架 | `WireProtocol` 枚举 |
| `magpie-plugin-protocol` | P2 | 骨架 | `RpcRequest` / `RpcOutcome` / `abort` / `credit` / `head` / `chunk` 类型 |
| `magpie-plugin-bun` | P2 | 骨架 + 脚本内嵌 | BASE `host.js` / `opens.js` / `pi.js` 编译期内嵌；空闲/回收阈值常量 |
| `magpie-plugin-js` | P2 | 骨架 | `JsEngine::{QuickJs, BunFallback}` |
| `magpie-agent` | P4 | 骨架 | `AgentKind`（Claude Code / Codex / Claude Desktop） |
| `magpie-sync` | P4 | 骨架 | `SyncBackend`（WebDAV / S3 / GitHub） |
| `magpie-web` | P4 | 骨架 | 内嵌上游 `index.html`，资产目录常量 |
| `magpie-tui` | P4 | 骨架 | `Screen` 页面枚举 |

## 已锁定架构决策

- **GUI**：iced 0.14，`default-features = false`，仅启用 `tiny-skia` / `image` / `svg` / `advanced` / `tokio`；不启用 `wgpu`/Metal/Vulkan。
- **插件双引擎**：`magpie-plugin-js`（rquickjs）优先，遇到 `Intl`/ES/内建 API 不支持时自动回落 `magpie-plugin-bun` 并缓存标记；Bun 宿主脚本内嵌 BASE 版本，`credit` 背压与 `abort` 协议 1:1 复刻。
- **插件内存策略**：持有 daemon / 活跃定时器 / watcher / 长连接 / `in_flight > 0` 的插件严禁强杀；仅无常驻任务的轻量请求型插件空闲 300s 优雅退出；RSS > 256 MiB 且 `in_flight == 0` 时先落盘快照再平滑热换。
- **隔离红线**：开发与验收使用 `MAGPIE_CONFIG_DIR` 隔离副本 + 端口 `13425` + Bundle ID `com.kusesad.magpie-rs`；不修改 `/Applications/magpie.app`、真实 `~/.config/magpie/`，不占用 `3425` 端口。
- **秘密扫描范围**：CI 扫描 `rust/**`、`.github/workflows/rust-macos-x86_64.yml`、`.gitignore`；全仓上游 Go 测试夹具中的占位 token 不纳入门禁。

## Phase 5 硬性验收门槛（待验收）

| 指标 | 原版 `v0.1.5447` 基线 | MagpieRS 门槛 |
|---|---:|---:|
| 主进程 + 网关（关窗空闲，不含插件） | 175.5 MiB RSS / 239 MiB MEM | ≤ 25 MiB RSS / ≤ 35 MiB MEM |
| 主进程 + iced 窗口打开（切换全部页面 5 轮） | ~971 MiB MEM（含 WebKit） | ≤ 80 MiB MEM（零 WebKit 进程） |
| 关窗 10 秒后回落（连续开关窗 10 轮） | WebKit 仍驻留 | ≤ 35 MiB MEM（无残留/泄漏） |
| 额外 GPU VRAM 增量 | WKWebView 占显存 | 0 MiB |
| 主二进制体积 | 104 MiB | ≤ 30 MiB |
| 22 个已装插件 + 新插件 + rquickjs→bun 回落 | 全可用 | 22/22 零功能退化 + 回落实测通过 |
| CI 与代码质量 | — | fmt / clippy -D warnings / test / 秘密扫描 / .app 全绿 |

## CI 记录

| Run | Commit | 状态 | Run URL | Artifacts / SHA256 |
|---|---|---|---|---|
| Phase 0 首次绿灯 | `809f5e74ce4dc6c1f4f6d34558d9958fc92566e4` | ✅ success（全部 14 步通过） | https://github.com/kusesad-1122/magpie/actions/runs/51824500011 | `MagpieRS-x86_64`（2,275,773 bytes zip）：`MagpieRS-x86_64.tar.gz` `1730c640c00a1e673518523a72e8f3c8bf4c92a4806d9a0375a9caa09e7c3d69`；`MagpieRS-x86_64.dmg` `dcf91c40b0b6727c2fdb17c4baccdd4cc82a79203c9ace036d2705b2ceef285f` |

> 首次 CI 实测：`macos-15-intel` 排队 12 分钟未分配 runner、`macos-latest`（macOS 26 Arm64）排队 11 分钟未分配 runner；同仓库 `ubuntu-latest` 探针即时完成，排除工作流本身问题。切换 `macos-26-intel`（GitHub 标准 x86_64 runner）后即时调度；runner 预装 Rust/Cargo 1.100.1、Clippy 0.1.100、Rustfmt，已移除 `dtolnay/rust-toolchain` 下载步骤。Artifact 校验：`shasum -a 256 -c SHA256SUMS` 通过、`codesign --verify --deep --strict` 通过、Bundle ID `com.kusesad.magpie-rs`、`LSUIElement = true`、Mach-O 64-bit x86_64、二进制 `2.2 MiB`。

## 下一步（等待确认后进入 Phase 1）

1. `magpie-core`：完整 `Settings` schema（覆盖 346 个字段与 v0.1.5447 兼容）、脱敏 fixtures、黄金测试先行。
2. `magpie-storage`：`rusqlite` WAL、文件锁、原子配置写入。
3. `magpie-gateway`：axum 网关、OpenAI/Anthropic/Gemini/Responses 协议转换、SSE 零缓冲转发、账号池/额度/故障转移/熔断/计费/caller keys。
4. `magpie-app`：`serve` 子命令；隔离目录 + 端口 `13424`（Go 原版）vs `13425`（MagpieRS）差分验证。
