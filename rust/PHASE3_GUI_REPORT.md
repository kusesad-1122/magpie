# Phase 3 原生桌面与托盘验收报告

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · 基线：`82f2b733c6b8b7e4a46b07326d29dfbff2c63524`（Phase 2 CI `51845512767` success）
> Phase 3 实现：`28a7932b57f7f6aeb958fefc3a54a315ff2fc7e7`；CI 浅克隆修复：`44a1711dbecc3854c3c876043d4e5312a0031799`
> 范围：纯 Rust `iced 0.14`（`tiny-skia`）桌面窗口、菜单栏托盘、共享 Gateway 生命周期、Window Drop 清理与 P3 包。

## 1. 架构与实现

- 渲染：`iced` 仅启用 `tiny-skia`、`image-without-codecs`、`svg`、`advanced`、`tokio`，PNG 仅由本地 `image`（`png`）提供；`cargo tree -e features -p magpie-gui | grep -i wgpu` 为 0 命中。未引入 WebKit/WKWebView/Tauri/Electron。
- 窗口：`iced::daemon` 启动，GUI 模式 1180×760、最小 920×620、`exit_on_close_request = false`；托盘模式零窗口。macOS 启用 hidden title/transparent/fullsize content。
- 代码落点：
  - `rust/crates/magpie-gui/src/desktop.rs`：状态机、12 视图、9 Settings tab、主题/语言、托盘、窗口生命周期、真实数据操作、自动巡检/开关窗验收钩子、SIGINT/SIGTERM。
  - `rust/crates/magpie-gui/src/desktop_backend.rs`：脱敏 DTO、`settings.json`/`providers.json` 无损读写、Gateway 后台线程控制、插件移除任务。
  - `rust/crates/magpie-gui/src/design_tokens.rs`：Light/Dark 精确语义色、Colorblind 色板、Increased Contrast、圆角/间距/字号常量。
  - `icons.rs`：216 个编译期嵌入 SVG，仅按需构造 `Handle`，32 项 LRU；窗口关闭先显式清空再由 UI Drop。
  - `fonts.rs` / `uilang.rs` / `ramuse.rs` / `omarchy.rs`：系统字体规则、语言解析与 zh/en 文案、安全内存采样与 Omarchy 配置解析。
  - `rust/crates/magpie-gateway/src/lifecycle.rs`：`GatewayRuntime` 统一 `serve`/`gui`/`tray` 的绑定、公告、关闭与插件宿主清理。
  - `rust/crates/magpie-app/src/phase3.rs` + `main.rs`：`gui`、`tray` 与无子命令默认托盘入口；强制隔离目录；拒绝 `<1024` 与真实 App 的 `3425`。
- `rust-version` 提升至 `1.92` 以匹配 `tray-icon 0.29`；workspace `unsafe_code = "forbid"` 未改动；项目源码自有 `unsafe` 为 0。
- Release profile：`opt-level = "z"`、`lto = "fat"`、`codegen-units = 1`、`strip = true`、`panic = "abort"`；同时关闭 `iced` 默认图片多格式 codecs，主二进制降至 10.69 MiB。

## 2. 页面、数据接线与操作

| 区域 | Phase 3 交付 | 真实后端 / 状态 |
|---|---|---|
| Providers | 搜索、启用/关闭分组、Add/Edit 内联编辑、启用/停用 | 读取 `providers.json` + `plugin-providers.json`；新增/编辑经 `save_providers` 原子 0600 写回，保留未知字段/原密钥；空 key 编辑不覆盖已存密钥；插件 provider 独立只读展示 |
| Routing | 请求源 → Hub → 候选账号、models/in-flight/requests、LAN/retry 摘要 | 真实 active providers、模型、内存 ledger；逐请求 trace 明确为 Phase 4 |
| Routing groups | 搜索、启停、New/Edit、members/routing 编辑 | 真实 `providers.json.groups` 原子写回并保留未知字段；Plans/Import 等复杂模板仍为后续工作 |
| Gateway | 状态/错误、Start/Stop/Restart、地址、模型、Connect 示例、LAN 开关 | 真实 `GatewayRuntime`；热重启、端口变更、公告与插件宿主 shutdown；端口占用在 Settings 字段下显示错误 |
| Plugins | 搜索、Installed 列表、动态 provider 数、Remove | 真实 `list_installed`/`load_plugin_providers`；Remove 走 `PackageManager::remove`；宿主运行中先阻止移除；Discover 市场未伪造 |
| Usage | Overview/Requests/Sessions/Context 与周期 tab、真实 ledger KPI、SQLite row 计数 | 当前进程 ledger + `usage.db` 只读计数；无历史时不绘制伪柱状图，仅展示语义色/色盲模式图例；历史聚合/CSV 属 Phase 4 |
| Agents / Sessions / Library / Artifacts / Masking / Skydive | 完整页面结构、搜索/筛选/空状态/权限卡/操作骨架与 “Phase 4 后端待接入” 提示 | 不伪造后端；Artifacts 读取 SQLite `docs`/`totals`，Library 读取 `library.json` 计数；其余按 `PARTIAL(P3)` 记账 |
| Settings | 9 个 tab：General、Allowances、Network and sharing、Models、Privacy & Security、Observability、Sync and backup、Plugins、About | 隔离目录、端口/URL/占用错误、LAN、主题、Colorblind、Reduce motion、Text size 持久化、Contrast、语言 7 选项、Tray 行为、Memory、版本/渲染器/字体载荷信息 |

设置写入均先重新加载完整 `settings.json` 再更新目标字段，保留 346 个已知字段、未知字段与秘密。Providers 编辑草稿与快捷键消息的 `Debug` 对密钥脱敏；测试用合成秘密未进入 `DataSnapshot`/UI 文本。

### 已知简化（不冒充 1:1）

- `gui` 标为 `PARTIAL(P3)`：复杂 provider/group 全字段编辑器尚未逐项展开；Text size 仅持久化、iced 文本缩放尚未接线；Loading bird/Dock 偏好保存但 native shell 未执行对应系统效果；`accent` 自定义色与更多布局像素细节未完成；非 `zh/en` 语言当前回退英文文案。
- 托盘 `Quick panel` 以菜单近似；`Main window` 模式下物理左键直接打开主窗口。没有单独的多卡片原生 panel。
- `fonts`：校验/系统栈/零字体载荷完成；CoreText 已安装字体枚举未接，`PARTIAL(P3)`。
- `omarchy`：解析/检测与单测完成；Linux Hyprland/Niri 面板集成未接，`PARTIAL(P3)`。
- `ramuse`：`ps`/`top`/`footprint` 解析、实时 RSS/About 已完成；Go 运行时按包 heap breakdown 无安全等价接口，`PARTIAL(P3)`。
- `h264`：纠正为“截图序列 Constrained Baseline H.264/MP4 编码器”，Phase 3 未移植，标 `TODO(P3)`。
- `uilang`：`Pick`、环境变量优先级、AppleLanguages 与 zh/en 文案单测完成，标 `DONE(P3)`。

## 3. 生命周期与真实托盘验收

- `CloseRequested`：先 `ui.take()`，读取缓存计数后 `icons.clear()`、`drop(ui)`，再由 `DropSignal` 验证；随后 `window::close(id)`。
- `Quit` 与 SIGINT/SIGTERM：关闭 UI、移除托盘、`RuntimeController::shutdown()` 发出 stop 并等待网关任务/插件宿主清理；唯一删除本进程、本地址的 `gateway.json`。
- 自动化证据：`MAGPIE_PHASE3_SHOT_DIR` 完成 5 轮 12 视图 + Settings 9 tab 巡检；`MAGPIE_PHASE3_TOUR_EXIT=1` 跑完自动退出；`MAGPIE_PHASE3_CLOSE_ROUNDS=10` 驱动真实窗口打开/关闭并写 marker log；`MAGPIE_PHASE3_AUTO_EXIT_MS` 用于托盘定时精致退出。
- 本机真实 UI（AppleScript + `cliclick` 物理点击）验证：
  1. 左键菜单栏图标显示五项：`打开主窗口 / 停止网关 / 切换主题 · 浅色 / 查看实时 RSS / 退出`。
  2. 停止网关后 `lsof` 无 13425，菜单变成“启动网关”；启动后重新监听并写公告。
  3. 点主题后临时 `settings.json.theme` 从 `system` 变 `dark`，菜单标签同步；点 RSS 后显示 `RSS · 49.6 MiB`。
  4. 点“打开主窗口”得到 1 个 1180×760 窗口；AX close button 可关闭且窗口数回 0，进程/网关继续存活。
  5. 设 `tray=window` 后用物理坐标点击菜单栏图标，窗口数变为 1。
  6. 点“退出”后进程消失、`gateway.json` 删除、13425 释放；独立 SIGTERM 试验同样 exit 0 且清理完成。
- 测试等待期未触碰真实 `~/.config/magpie`、`~/.cache/magpie` 或 `3425`；测试配置与日志均在 `/tmp/phase3-gui-test/`。

## 4. 实测数据（本机 Intel macOS 26 / x86_64）

| 项目 | 实测 | 门槛/结论 |
|---|---|---|
| Release 主二进制（未签名构建产物） | **11,210,360 bytes = 10.69 MiB** | ≤30 MiB ✅ |
| Workspace 测试 | **179 passed / 0 failed**，27 suites | 全部通过 ✅ |
| 托盘空闲 `top MEM` | **11M** | ≤35 MiB MEM ✅ |
| 托盘空闲 footprint | **11 MB** | ≤35 MiB ✅ |
| 托盘空闲 `ps -o rss` | **39,404 KiB = 38.48 MiB** | 字面 ≤25 MiB **未达 / UNRESOLVED**，见下 |
| GUI 5 轮峰值 `top MEM` | **34M**（采样 34/30/32/32/33/34） | ≤80 MiB ✅ |
| GUI 5 轮 peak footprint | **33 MB** | ≤80 MiB ✅ |
| GUI 5 轮 peak `ps RSS` | **87,248 KiB = 85.20 MiB** | 记录值；任务门槛指标为 MEM |
| WebKit/Embedded 子进程 | **0** | ✅ |
| VRAM `debug.nvrmfb_vram_mapped_bytes` | before=end=`2,586,574,848`，**delta = 0 bytes** | 0 MiB 额外 VRAM ✅ |
| 10 轮开关窗后 10 秒 | `top MEM 26M` / footprint 26 MB / 窗口数 0；marker `final_closed`→10s `dwell_complete` | ≤35 MiB ✅ |
| 10 轮后 `ps RSS` | 75,996 KiB = 74.21 MiB | 仅记录；对应“回落”门槛为 MEM |
| 截图 | 10 张 PNG，均 1180×760；`tour.log` 逐张记录尺寸并 `complete` | ✅ |
| CI 签名包 | 包内主二进制 `11,316,224 bytes = 10.79 MiB`（含 ad-hoc 签名）；tar 5.4 MiB / dmg 5.9 MiB；`codesign --verify --deep --strict` OK；Bundle ID `com.kusesad.magpie-rs`；`LSUIElement=true` | ✅ |

### RSS 口径与未达项

`ps -o rss` 的托盘 38.48 MiB 包含 AppKit/CoreGraphics/NVMTL 等系统共享库的大量 clean file-backed resident pages；同进程 `top MEM` 与 `footprint` 均为 11 MB，`vmmap` 显示 private dirty 约 11 MB。开启窗口后 shared/read-only regions 还会随 AppKit 字体/图形资源变化。该 25 MiB 字面 RSS 门槛没有达到；考虑到“严格可信、不得通过 unsafe/外力 purge 伪造指标”，如实记为 **UNRESOLVED（literal RSS）**，不把 footprint 当作 ps RSS 覆盖。若验收口径按 macOS Activity Monitor / `footprint` 的物理占用，则 11 MiB / 33 MiB / 26 MiB 分别满足三档门槛。

## 5. 本地门禁

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --locked`：179 passed
- `cargo tree -e features -p magpie-gui | grep -i wgpu`：空
- 项目源码 `unsafe`/`allow(unsafe_code)`：0
- `git diff --name-only 6617cf56ad1f792d8387c8c60411f2072c29e3ae...HEAD -- '*.go'`：空
- secret-scan、PARITY_MATRIX / DESIGN_TOKENS 再生成 diff、workflow 的 wgpu/unsafe/Go 基线/二进制体积/SHA256 新门禁均已落地
- 本地 `package_app.sh` + `shasum -a 256 -c SHA256SUMS` + `codesign --verify --deep --strict` 通过

## 6. CI 与 Artifact

- 首次 Phase 3 CI `51896449009`（commit `28a7932b57f7f6aeb958fefc3a54a315ff2fc7e7`）在前 8 项门禁（含 179 tests、clippy、安全 lint）通过后，于新增 Go 基线步骤失败：浅克隆 fetch 基线后 `git diff A...B` 需要 merge-base，而 CI runner 无该历史（exit 128）。
- 修复 commit `44a1711dbecc3854c3c876043d4e5312a0031799` 将校验改为直接比较两个提交树：`git diff --name-only "$base" HEAD -- '*.go'`，不依赖 merge-base。
- 绿灯：GitHub Actions run [`51897333215`](https://github.com/kusesad-1122/magpie/actions/runs/51897333215)，commit `44a1711dbecc3854c3c876043d4e5312a0031799`，**success**（23m18s；全部步骤含上传与缓存后处理通过）。
- Artifact `MagpieRS-x86_64`：11,735,192 bytes；GitHub digest `sha256:001d09293bb123b68c38e75d55cb9e19b49924c3f95c00eab9605d189dfe2e42`。
- 本地下载后 `shasum -a 256 -c SHA256SUMS` 两项 OK：
  - `MagpieRS-x86_64.tar.gz`：`84ed61d9a2b8a880906d19c0fe8aa3ecbfe2f12c7d426ca3c934fa8c95970820`
  - `MagpieRS-x86_64.dmg`：`8be20a966d0fe4ea081d591e0a1d62060e7f89dd0701ce989719f57ee746c6b9`
- Artifact `codesign --verify --deep --strict`、`file`（Mach-O 64-bit x86_64）、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、`magpie-rs version`（`renderer: iced/tiny-skia` / `phase: 3`）全部通过。

### Phase 3 最终 HEAD CI（Phase 4 施工前回填）

- 绿灯：GitHub Actions run [`51899877920`](https://github.com/kusesad-1122/magpie/actions/runs/51899877920)，commit `70ad72b42375d0d73a88c14bd10762e8178fc20b`，**success**（12m29s，`gate + package (macos-26-intel x86_64)` 全部步骤通过）。
- Artifact `MagpieRS-x86_64`：11,733,066 bytes；GitHub digest `sha256:68cdd683d619c89935a8d4e2b7f75734a24ba5faccd91c7cb252f4d4dee67cab`。
- 下载目录 `/tmp/phase3-final-artifact-51899877920/` 本地复核 `shasum -a 256 -c SHA256SUMS` 两项 OK：
  - `MagpieRS-x86_64.tar.gz`：`ad171ba6ed576f8175705d222ec7a98ec07e81612a72a19414618eeecfb32b39`
  - `MagpieRS-x86_64.dmg`：`3b3db1a2b2875f21cab14035a0c5ab9a3d73398795e39d058e0313436cfef903`
- Artifact 校验：`codesign --verify --deep --strict` OK、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、原始二进制 `11,210,360` bytes（`10.69 MiB`）、签名版 `11,316,224` bytes（`10.79 MiB`）、`magpie-rs version` 报 `renderer: iced/tiny-skia` / `phase: 3`。
