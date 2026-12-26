# Phase 6 UI 1:1 像素级复刻整改报告

> 日期：2026-12-26 · 分支：`feat/rust-rewrite` · 基线：`6afdcd6a6afc2e6e144400b72fe07a6a13722b56`
> 范围：严格对照原版 `internal/gui/assets/`（只读）在 1180×760 下的 Light/Dark 全视图，整改 `magpie-gui` 视觉层；不修改 Go 源码与原版资产，不触碰现役 App、真实配置、`3425` 与 `.breezell/`。

## 1. 参考图获取方式（方式 A）

- 方法：把 `internal/gui/assets/` 只读复制到 `/tmp/phase6-site/`，注入纯合成 `fetch` mock（`state/settings/providers/groups/plugins/usage/sessions/library/upstream` 均为合成数据；供应商模型为 `{id,on,name}`、网关含 `url`，并注入 `window.agentModelUses=()=>null` 桩以越过上游模块等待），经本地回环静态服务 `127.0.0.1:8765` 用无头 Chrome 在 `1180×760`、scale-factor 1 下逐页截图；主题由 `?theme=` + `documentElement.dataset.theme` 控制，深色页随后切至 Dark 调色板。
- 产物：`scratch/phase6_ref/` 共 **26 张**（Light/Dark × agents/sessions/library/artifacts/providers/routing/groups/gateway/usage/masking/plugins/skydive/settings），全部 `1180×760`。
- 未采用方式 B（只读观察现役 App）的原因：避免打扰用户桌面；方式 A 已覆盖侧边栏、顶栏、卡片与各页首屏结构，缺口仅为需真实后端数据的动态行内状态（见第 6 节诚实差异）。

## 2. 逐页偏差对照与整改

| 区域 | 原版事实（CSS/HTML） | 整改前 | 整改后 |
|---|---|---|---|
| 侧边栏容器 | 212px，`var(--bg)`，仅右侧 0.5px `var(--line)` | `card_2` 四边 1px 框 | `bg` + 右侧 1px 分隔条，无四边框 |
| 侧边栏顶部 | 46px（mac 50px 含 2px 顶距、96px 左距避红绿灯），`#bird` + magpie | `● magpie native` | 原版 `#bird` 路径 SVG（18px，`currentColor`）+ semibold magpie，50px 高、88px 左距 |
| 导航行 | 30px 高、gap 9px、radius 7px；静止透明无边框，hover `--pill`，选中 `--card` + `--seg-edge` 阴影 + 石墨 `--mark` 图标/字重 500 | Unicode 几何字符 + 容器缺 `height(Fill).align_y(Center)` 导致整体上移 | 12 个原版 `nav-ic` SVG（stroke `currentColor`，随主题/选中着色），`centered_row` 显式 Fill+Center，`button` 30px |
| 分组标题 | `.nav-gl` 11px/500、`14px 8px 4px`、首个组 2px 顶距（骨架首子元素除外） | 10.5px、首组 2px 误用于正文首组 | 11px/1.4，统一 14px 顶距（Agents 无标题为首子元素） |
| 分组归属 | Insights 组含 Usage/Masking，Gateway 属 My models | Insights 误插在 Gateway 前 | 移到 Usage 前；Skydive 默认隐藏（原版 `hidden`） |
| 侧边栏底部 | `.side-foot` 顶 0.5px `--line-2`；设置行（齿轮+文字，无边框）在上、`.side-gw` 网关行（7px 点+地址、26px 高）在下；设置展开时 9 个子页签在设置行上方、左 1px 竖线 | 设置为带框按钮、无网关行、无子导航 | 无边框设置行 + 绿/灰点网关行（`网关 127.0.0.1:端口` / 未运行时文字，点击跳网关页）+ 设置展开时子导航列 |
| 顶栏 | 46px 无常驻边框，底部 0.5px 线；左侧位置面包屑，右侧仅图标工具 | 四边框 + 已连接绿丸 + RSS 按钮常驻 | 仅底部 1px 线；面包屑 `组 / 页`；右侧 toggle/同步/齿轮 26px 图标钮（无药丸） |
| 页面画布 | `.view` padding `3px 12px 4px` + `--ring-room`，内容自然宽度 | 18px/24px 大留白、1200 最大宽居中 | `3px 12px 4px 12px`、`max_width 1200` 保留 |
| 页头 | 页面标题位于顶栏面包屑，正文无大标题（side-nav 下各页头工具固定到标题栏） | 22px 大标题 + 副标题 + 搜索分行 | `page_header` 仅保留搜索行（或 0 高），标题只在面包屑 |
| 卡片/KPI | 单层 `--card` + 极淡边，行间 `--line-2` 分隔；KPI 为无框统计块 | 外框套内框套按钮框三层线框，KPI 卡中卡 | `metric_card` 改为无边框统计块；列表用单层卡 + 行间分隔 |
| 供应商行 | 50px 行高（像素实测：分隔线 89/139/190/240）；品牌 Logo 优先、开关+状态点+chevron | 57px 行高、字母头像贴边、强制单色品牌图标 | 行内边距 7px → 50px 行高；DeepSeek/OpenAI/Anthropic/GitHub/Google/Meta 彩色品牌 SVG 优先且不强制单色，普通 Logo 32px 盒居中，字母头像双轴居中 |
| 工具栏（供应商页） | 搜索框与选择/添加同行，位于列表上方 | 搜索单独一行、模式药丸一行、再列表 | 单行：搜索（240px）+ 选择 + 添加供应商 |

## 3. 中英文案收口（`uilang.rs`）

- 新增 129 个 `TextKey`（总数 253），`desktop.rs` 全部硬编码英文（含 `TURNED OFF`、`Add provider`、`Edit/Disable/Enable`、`Select`、`Wire`、`configured/missing`、`Preview/Export`、来源/重试/状态类标签与各页空态说明）改为 `tr(lang, …)`；专有名词（Magpie/Skydive/Artifacts/OpenAI/Anthropic/DeepSeek/GitHub/Claude Code/Codex）保持原名。
- 清除过期文案：`Phase 4 backend pending` / `Phase 4 后端待接入` 改为中性状态词；Plugins 市场与 Skydive 说明改为正式产品文案，不再出现 `Phase 4` 开发术语。
- `magpie-rs version` 已报 `phase: 5`（Phase 5 既有；Phase 6 不改变版本号，仅视觉整改）。

## 4. 像素居中校验（两轮迭代）

脚本：`scratch/check_ui_align.py`（纯 PIL，不连 3425）；并排图：`scratch/phase6_compare/`（26 张，左原版/右新版，各半 1180×760）；报告：`scratch/phase6_align_report.txt`。

- 第 1 轮发现：导航带整体上移 13–19px（首组顶距误用 2px、分组标题行高不足），及 `Insights` 分组位置错误（band 10/11 偏差 +5.75/−3.63px）。
- 第 2 轮修正：分组顶距统一 14px、标题 11px/1.4、Insights 移至 Usage 前、页面 padding 与供应商卡片间距对齐原版后复测。
- 最终结果（Light & Dark）：**18/18 条导航墨迹带 `|Δy| ≤ 1.5px`**（最大 1.02px，底部设置/网关行同样通过）；DeepSeek 彩色 Logo 自身居中 `|Δx| ≤ 0.79px`、`|Δy| ≤ 0.67px`（质心 vs 包围盒中心）；非激活行无整宽线框（深色 0 行，浅色仅选中行卡面边缘 4 行信息性命中）；禁用文案 0 命中。报告结论：`RESULT: ALL PASS`。
- 共享实现：`magpie-gui/src/pixel_align.rs`（`measure_element_pixel_offset`、`PixelOffset`、`Rect`、`compose_side_by_side`，含单测）；`DesktopApp::capture_acceptance_shot` 复用既有巡检管线截图。

## 5. 门禁与隔离内存实测

命令口径与 Phase 5 一致（`ps RSS` / `top -stats pid,mem` / `footprint --pid` / `sysctl debug.nvrmfb_vram_mapped_bytes`），隔离配置 `/tmp/phase5-accept/config`，端口 13425/13426：

| 项 | 实测 | 门槛 |
|---|---|---|
| 托盘空闲 `top MEM` / footprint | **11M / 11 MB** | ≤ 15 MiB |
| GUI 打开 `top MEM` / footprint | **33M / 33 MB**，`ps RSS` ≈70.9 MiB | ≤ 80 MiB |
| Web idle `top MEM` | 1804K | — |
| VRAM delta | **0** | 0 |
| WebKit 子进程 | 0 | 0 |
| Release 二进制 | 14,209,232 bytes（13.55 MiB） | ≤ 30 MiB |

本地门禁：`secret-scan`（140 files / 0 findings）、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`（29 suites / **238 passed / 0 failed**）、无 `wgpu`、零自有 `unsafe`、Go 基线 0 改动、非测试 `.unwrap()` 仅 `design_tokens.rs` 两个静态正则的编译期 `expect`（CI 门禁口径与既往一致）、`DESIGN_TOKENS.md` / `PARITY_MATRIX.md` 按 CI 命令重生成无 diff。

## 6. 诚实差异（iced/纯 CPU 架构与数据口径）

- 原版供应商行右侧为「状态点+掩码密钥+开关+chevron」，Rust 版为「状态徽章+编辑/停用文字按钮」：信息等价但控件形态不同（iced 无现成开关动效组件；弹簧滑块、数字滚动、毛玻璃模糊等 Web 动画不复刻）。
- 原版各页动态数据（状态点颜色、开关、图表、骨架屏、弹窗/菜单、拖拽排序）依赖真实后端，本轮参考图为合成 mock 首屏；长尾弹窗与第二层编辑器不保证像素一致。
- 字体渲染：原版浏览器文本引擎与 iced 系统字体栈在字形边缘、连字与基线细节上存在亚像素差异（已用行高/居中约束到 ≤1.5px，但非逐像素位图一致）。
- 侧边栏宽度拖拽、面板（panel）形态、电话端底部 tab 条为原版响应式行为，本轮固定桌面 212px 侧边栏形态，不复刻。
- 像素脚本对浅色主题报告 4 行信息性「整宽边框」命中，源于选中行 `--card` 卡面边缘，非未激活行描边，深色为 0。

## 7. 交付物

- `scratch/phase6_ref/`：26 张原版参考图（1180×760）
- `scratch/phase6_shots/`：26 张新版截图（1180×760）+ `tour.log`/`tour_complete`
- `scratch/phase6_compare/`：26 张并排对比图
- `scratch/phase6_align_report.txt` + `scratch/check_ui_align.py`
- `rust/PHASE6_UI_PARITY_REPORT.md`（本文件）、`scratch/handoff_phase6.md`
- CI run [`51966911812`](https://github.com/kusesad-1122/magpie/actions/runs/51966911812)（实现提交 `a61c11141`）：**success**（16 步全绿）。
- Artifact `MagpieRS-x86_64`：13,964,875 bytes，digest `sha256:59d6b7c07ca736af7df3682abacd80ac36a2d1e16a72ee76a3f69055aa15fd9e`；tar `d6880396012687ab7f687ba98fa62ee6a56de516bd5b517ee89b8361b910bacd`；dmg `6de3db607c7add4259c2e5b0d5b4d70591be57f73248ada2c3226cac7bccc85d`；本地下载后 `shasum -c` 两项 OK、`codesign --verify --deep --strict` OK、Bundle ID `com.kusesad.magpie-rs`、`LSUIElement=true`、Mach-O x86_64、raw 14,342,672 bytes（CI 构建口径）、`phase: 5`。
- 文档回填提交 `e5731e4f7` 只改 `rust/STATUS.md`；本报告的 CI 段落随后补记，最终 HEAD 再次 CI 全绿后收尾。
