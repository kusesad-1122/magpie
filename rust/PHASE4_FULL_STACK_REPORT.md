# Phase 4 全栈验收报告

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · 施工基线：`70ad72b42375d0d73a88c14bd10762e8178fc20b`（Phase 3 最终 HEAD，CI run `51899877920` success，12m29s）
> 范围：TUI、Web UI/API、Agent/Sessions/Masking/Library/Artifacts、WebDAV/S3/GitHub 同步、macOS 生命周期、网关脱敏与 SQLite 落盘、GUI 六视图真实数据接线与 Phase 3 收尾。
> 实现 commit：`24725ae8d`；CI run [`51922774726`](https://github.com/kusesad-1122/magpie/actions/runs/51922774726)：**completed / success**（16 步全绿）；Artifact `MagpieRS-x86_64` digest `sha256:3ebcd52689970134083595f8bae93298fae478f36821fcfcbf3048edf254efcf`。
> 隔离红线：仅使用 `/tmp/phase4-test/config`、`/tmp/phase4-test/home-bun-cache` 与端口 `13425` / `13426`；未触碰 Go 源码、`/Applications/magpie.app`、真实配置目录、真实云凭据与现役端口 `3425`。

## 1. 交付概览

| 模块 | 实现 | 验证 |
|---|---|---|
| `magpie-tui` | `ratatui 0.30` + `crossterm 0.29`；5 屏（Overview/Providers/Groups/Usage/Logs）、`Tab/←→` 切换、`↑↓` 选择、`/` 搜索、`r` 刷新、`g` 切换 Provider/Group、`q` 退出；非 TTY 拒绝且不破坏终端状态；`termsafe` 净化 ANSI/CSI/OSC/C0/C1 后再渲染 | 单元 + `TestBackend` 渲染测试 12 项全过；release 二进制非 TTY 实测退出码 1 并输出 `tui requires an interactive terminal (stdin is not a TTY)` |
| `magpie-web` | `axum` + `rust-embed`（仅嵌入 `index.html`/`app.css`/`app.js`，约 2 MiB）；`/api/settings` 无损合并 346+ 字段与字段级 422、`/api/providers` 脱敏列出与编辑保留密钥、`/api/groups`、`/api/plugins`、`/api/usage?range=24h\|7d\|30d\|all&format=json\|csv`、`/api/artifacts` 列表/预览/导出/分享/外链检测、`/signin`、`/share/{token}`、`/api/browserext/ping`；Local key (`web.key` 0600) 或启用中的 caller-key Bearer 鉴权；Host 回环白名单 + Origin/`Sec-Fetch-Site` 跨站拒绝 + CSP/no-referrer/nosniff | `tower::ServiceExt` 集成测试 8 项全过（含鉴权 401/200、跨站 403、Host 400、CSV 公式前缀中和、artifact 沙箱 CSP、share capability、零出站外链检测）；实机 `healthz=200`、`settings_auth=200`、`settings_noauth=401` |
| `magpie-agent` | `masking` 确定性占位符脱敏/无损还原（密钥、邮箱、手机号、用户词、自定义正则）、`agents` 三客户端发现/隔离接线 dry-run + `.bak` 备份（真实 HOME 拒绝）、`sessions` 隔离扫描/过滤/详情与路径穿越拦截、`library` `library.json` 计数 + `SKILL.md` 扫描 + MCP 清单（env/URL 凭据不落 UI）、`artifacts` SQLite `docs`/`totals` 列表/预览/导出/路径校验 | 19 项单元测试全过；网关脱敏端到端测试验证上游看不到 `sk-...`、邮箱和用户词，响应恢复原文 |
| `magpie-sync` | 手写 AWS SigV4（官方 SigV4 测试套件 + S3 文档示例 + Bedrock 向量共 18 例）；`WebDavStore`（GET/PUT/MKCOL/PROPFIND）、`S3Store`（SigV4 GET/PUT/LIST）、`GitHubStore`（contents API + sha 更新）；`engine` 哈希清单两向同步与 `local-first`/`remote-first`/`keep-both` 冲突策略、本地原子写 | `sigv4` 18 向量 + 3 个 axum mock backend 端到端测试全过（WebDAV push/pull/3 冲突策略、S3 签名与 round-trip、GitHub sha 更新与 base64） |
| `magpie-app` | `lifecycle` launchd plist 生成与 `plutil -lint`（只写临时目录）、`AwakeGuard` 零 unsafe `caffeinate -i -w`、备份/SHA-256 校验/差异对比/原子换目录与并发读一致性、更新契约与卸载干跑、`magpie://` URL scheme 校验；`phase4` `tui`/`web`/`sync` 子命令；CLI 红acted 摘要 | 23 项单元测试全过；`version` 显示 `phase: 4 (iced tiny-skia desktop, ratatui TUI, embedded web API, sync)` |
| `magpie-gateway` | 新增有界路由追踪环形缓冲（200 条，不含 body/密钥）、`MaskingEngine` 按 settings 热加载与请求脱敏/响应还原、SQLite `usage_records` 非流与流式结算持久化 | 49 单元 + 14 集成测试全过（含脱敏→上游隔离→响应还原→SQLite 落盘 50 tokens、40 请求 trace/usage 压测） |
| `magpie-gui` | `DataSnapshot` 扩展真实数据（Agents/Sessions/Skills/MCP/Artifacts/Usage 聚合/Masking 摘要/路由追踪）；6 视图接线（Agents「Wire」写隔离 root 并生成 `.bak`、Sessions 真实列表、Library 计数与 MCP/Skills、Artifacts 文档行与 CSV 导出、Usage 日期条形与请求表、Masking 开关）；Phase 3 收尾：顶栏重复「设置」去重、SVG `svg::Style{color}` 主题着色、Connect 补 `http://` 前缀、`text_size` 通过 `scale_factor` 真正缩放、`uilang` 中文化补全 | 30 项单元测试全过；`cargo fmt --check` 与 `cargo clippy --workspace --all-targets --locked -- -D warnings` 全绿 |

## 2. 本地门禁与测试

```bash
cd /Users/kuse/Projects/magpie-rs
cargo run --manifest-path rust/Cargo.toml --locked --quiet -p magpie-app -- \
  secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore
cargo fmt --manifest-path rust/Cargo.toml --all --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --locked
cargo tree -e features -p magpie-gui --manifest-path rust/Cargo.toml --locked | grep -i wgpu
```

- `secret-scan`：**scanned 118 files，0 findings**（合成测试向量与 AWS S3 官方向量在测试中编译期拼接，不以完整字面量出现在源码中）。
- `TEST_EXIT=0`、**29 suites / 235 passed / 0 failed**；`CLIPPY_EXIT=0`；`FMT_EXIT=0`。
- `cargo tree -e features -p magpie-gui` 无 `wgpu`；`rust/crates/` 零自有 `unsafe` / `allow(unsafe_code)`。
- `git diff --name-only 6617cf56ad1f792d8387c8c60411f2072c29e3ae HEAD -- '*.go'` 为空。
- `DESIGN_TOKENS.md` 与 `PARITY_MATRIX.md` 按 CI 命令重新生成后 diff 一致。
- Release 二进制 `target/x86_64-apple-darwin/release/magpie-rs`：**14,172,232 bytes（13.52 MiB）**，低于 20 MiB 上限（Phase 3 为 11,210,360 bytes / 10.69 MiB）。
- `PARITY_MATRIX.md` 由 `magpie-rs parity-matrix --repo .. --out PARITY_MATRIX.md` 重新生成：143/143 顶层包已映射；`DONE(P4)` 13、`PARTIAL(P4)` 21、`TODO(P4)` 31、`N/A (non-macOS)` 7，未映射 0。

## 3. 隔离运行验收（`/tmp/phase4-test/config`，端口 13425/13426）

| 项 | 结果 |
|---|---|
| 托盘 daemon（无窗口） | `ps RSS` 40.20 MiB；`top MEM` **11M**；`footprint --pid <pid> --noCategories`：**Footprint 11 MB**（`phys_footprint: 11 MB`、`phys_footprint_peak: 11 MB`）；窗口数 0；WebKit 子进程 0；SIGTERM 退出码 0，13425 端口释放 |
| 托盘 `vmmap -summary` 拆解 | `TOTAL 2.2G virtual / 670.6M resident / 11.4M dirty / 0K swapped`；`mapped file 230.5M virtual / 5448K resident / 0K dirty`（clean file-backed）；`MALLOC_ZONE Total 136.8M virtual / 4840K resident / 4840K dirty`。可见 `ps RSS` 约 40 MiB 主要来自 AppKit/dyld clean file-backed 映射，进程 private dirty 仅约 11.4M，与 `top MEM 11M` 一致；原始拆解见 `/tmp/phase4-test/logs/tray_vmmap_summary.txt`，零 `unsafe`、零外力 purge |
| 桌面 GUI 窗口 | `top MEM` **35M**（稳定 6 次采样）；`ps RSS` 峰值 76.82 MiB；WebKit 子进程 0；`vram_before == vram_after == 430,440,448`（**VRAM delta 0**） |
| 10 轮开关窗 + 10s 停留 | `closing` 标记 30、`dwell_complete` 出现、进程退出码 0；无窗口泄漏 |
| Web 服务 idle（未开浏览器） | `top MEM` **1808K**（1.77 MiB）；`ps RSS` 4.44 MiB；`healthz=200`、鉴权 `settings=200`、无 key `settings=401`；`/api/usage?range=7d` 返回 21 条 47,880 tokens 聚合（符合 `usage.db` 种子数据） |
| TUI 非 TTY | 退出码 1，输出明确提示；真 PTY 运行时进入交互界面并等待按键 |
| 截图巡检 | `tour.log` 全部 `1180x760`，`tour_complete` 落盘，10 张 PNG 全部尺寸正确 |

### 截图清单（`scratch/phase4_shots/`）

`light_providers.png`、`light_gateway.png`、`light_usage.png`、`light_masking.png`、`light_settings.png`、`dark_providers.png`、`dark_gateway.png`、`dark_usage.png`、`dark_masking.png`、`dark_settings.png`（均 `1180x760`；`tour.log` 记录每张像素尺寸）。

## 4. CI 与 Artifact 核验

- Run [`51922774726`](https://github.com/kusesad-1122/magpie/actions/runs/51922774726)（commit `24725ae8d`）：`gate + package (macos-26-intel x86_64)` **success**，16 步全绿（Secret scan / Format / Clippy / Safety lints / Tests / Go baseline / Docs / Verify repo / Build release / Package / Verify artifacts / Upload）。
- Artifact `MagpieRS-x86_64`：**13,931,780 bytes**，GitHub digest `sha256:3ebcd52689970134083595f8bae93298fae478f36821fcfcbf3048edf254efcf`。
- 下载至 `/tmp/phase4-final-artifact-51922774726/` 复核：
  - `shasum -a 256 -c SHA256SUMS`：两项 OK
  - `MagpieRS-x86_64.tar.gz`：`2fbda190a668bdd378d9df6057eb2b7a016bb18b6a930d768b292112ef6fb068`
  - `MagpieRS-x86_64.dmg`：`138263b5bba834b12b033559c965363aa1e062f27891c62af80860bb8db47b27`
  - `codesign --verify --deep --strict MagpieRS.app/Contents/MacOS/magpie-rs`：OK
  - `CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、`Mach-O 64-bit executable x86_64`
  - 原始二进制 **14,305,392 bytes（13.64 MiB）**；`magpie-rs version` 报 `phase: 4 (iced tiny-skia desktop, ratatui TUI, embedded web API, sync)`

## 5. 已知边界与后续

- 长尾客户端（agy/air/aionui 等）、坚果云/Google Drive/OneDrive 厂商特例、Bubble Tea 全部二级弹窗、在线自更新与卸载执行、图片打码与本地语义分类模型按 `PARITY_MATRIX.md` 保持 `PARTIAL(P4)` / `TODO(P4)`，不触碰现役 App 与真实凭据。
- 实现已提交并推送 `24725ae8d`，CI 与 Artifact 核验完成；文档回填另起一个 docs commit。
