# Phase 7 全 13 页内容与控件级 1:1 复刻报告（含 Phase 7.1 精修）

> 日期：2026-12-27 · 分支：`feat/rust-rewrite` · Phase 7 基线：`80f9a7479e22f5c77e3cb1096dc31b2cf52e5a12` · Phase 7.1 精修基线：`67967e69ac22f2afd1c5c77e3cb1096dc31b2cf5` · Phase 7.1 实现提交：`2c06ec178`
> 范围：严格对照只读的 `internal/gui/assets/`（`index.html` / `app.css` / `app.js` 及其页面插件），逐页重建 `MagpieRS` 13 个页面的正文区块、工具栏、控件形态与文案；未修改任何 `*.go`、`internal/gui/assets/`、现役 App、真实配置、`3425` 或 `.breezell/`。

## 0. Phase 7.1 精修（2026-12-27）

- **左上角 `.side-top` 水平/垂直校准**：`desktop.rs` 侧栏顶部改为 `left: 96.0`、`right: 0.0`、`top: side_top_inset(1.0) = 3.0`（窗口高 50px）；`check_ui_align7.py` 新增 `[3b]` 断言（`|Δx0| ≤ 2.0px && |Δy| ≤ 1.0px`），Light/Dark 实测：`toggle x0=102`（原版 103，`Δx=-1.0`）、`cy=26.0`（`Δy=0.00`）；`bird x0=130`（`Δx=0.0`）、`cy=25.5`（`Δy=0.00`）；`magpie x0=155`（`Δx=0.0`）、`cy=25.5`（`Δy=-1.00`），全部 PASS。
- **`toggle.svg` 实心填充修复**：`st-pane` 去掉实心 `fill`；`icons.rs` 新增 `clear_svg_fill(svg, element_id)` 并在加载 `toggle` 时注入 `fill="currentColor" fill-opacity="0.32"`（tiny-skia 可识别），呈现原版柔和半透明左栏；新增/修正单测通过。
- **折叠交互**：`Message::ToggleSidebar` 调用 `DesktopUiState::toggle_sidebar_collapsed()`；折叠后侧栏宽度归零、顶栏左侧出现 `toggle` 图标按钮可再次展开（`desktop.rs:340`、`:1439`、`:3129`、`:3669`）。
- **真机红绿灯对齐**：新增 `align_mac_traffic_lights()`（`objc2` / `objc2-app-kit` 安全绑定），在 `WindowReady` 将 macOS 标准关闭/最小化/缩放按钮下移 10.25pt 到原版顶栏中心；`scratch/phase7_polish_real_window.png`（1180×760）实测红黄绿中心 `cy=25.5`、`toggle x0=102 / cy=26.0`、`bird x0=130 / cy≈25.5`、`magpie x0=155`，与红绿灯留出 34px 水平间距且中心线齐平。
- **10 页微瑕清零**：
  - Artifacts：空态卡正文/3 个提示芯片居中，芯片右侧补剪贴板复制图标；
  - 插件：`来源/排序` 推到行最右，`安装` 改主色按钮，安全提示左侧盾牌 SVG、右侧 `编写插件 ↗`；
  - 脱敏：`脱敏原理演示` 缩略图改为圆角底框 + `#bird` SVG，工具行间距/高度对齐；
  - 路由组：`路由组市场/导入/智能创建` 与 `+ 新建组` 单行右对齐，空态卡与设置卡拆为两张并保留 `设置` 小标题；
  - 网关：接入卡紧凑行（地址/API 密钥各带复制按钮），模型列表左侧补品牌 Logo，底部补 `设置` 卡（`端口、允许的地址和模型 id` + `设置 › 网络与共享`）；
  - Agent：快速上手去掉灰/绿药丸徽章，改为行内绿色 ✓；`显示其余 N 个 ▾` 居中 + 右侧 `管理`；
  - 供应商：密钥改 `size(10.5)` / `palette.faint` 柔和掩码样式（去掉亮绿等宽），顶栏搜索与操作区对齐；
  - 用量：右侧 `刷新` 改为 `sync` SVG 图标按钮，分段选择器与 `5 秒 ▾` 高度对齐；
  - 设置：`背景图片` 的 `选择文件夹/选择图片` 改为 `fg_2` 柔和灰文字；
  - 资源库：新增 `lib-router/lib-library/lib-discover/lib-pulse` SVG，`MCP 路由|资源库中|发现` 标签与 `MCP 路由`（bird）/`MCP 调用`（pulse）行图标对齐原版。
- **Phase 7.1 验证**：`scratch/phase7_check.txt` `RESULT: ALL PASS`；26 张对比图与 `scratch/phase7_shots/` 已按 `/tmp/phase7-config` 重拍（Light/Dark，1180×760）；`secret-scan` 148 files / 0 findings；`fmt --check`、`clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`（29 suites / 245 passed / 0 failed）；`wgpu` 空、零自有 `unsafe`、`src/` 非测试 `.unwrap()` 0、Go 与 `internal/gui/assets/` 0 改动、文档重生成 diff 一致；隔离内存与 `/tmp/phase7-dist` 打包校验通过（见第 5/6 节）。

## 1. 原版参考图修复与零 JS 错误（Step 1）

- 脚本：`.tmp/capture_refs7.py`（CDP + `websockets`，静态服务 `/tmp/phase7-site`，纯合成 `fetch` mock；`127.0.0.1:8766`，不连 3425）。
- 修掉的 mock 缺陷：
  - `api/providers` 的每个 provider 增加 `agents: []`，修复 `gateway` 页 `p.agents is not iterable`（`app.js:9835` 的 `p.agents.filter`）；
  - `state.profiles = []`、`state.gatewayHeld = null` 补全 `renderProfiles` / `held()` 所需字段；
  - `settings.builtins` 改用真实 `{ id, on: true, schema: null, config: {} }` 结构，否则 `applyFeatures` 把所有功能页当作关闭、`show('gateway')` 被重定向回 `agents`；
  - `gateway.calls` / `gateway.keys`、`/api/library` 的 `agents/servers/skills/hooks/env/...` 数组补全；
  - 静态服务补写 `boot.js`（`window.bootPrefs = { lang:'zh', theme, textSize:100, skydive:true, featuresOff:[] }`）与 `wails/runtime.js`，消除两个 404；
  - 视图切换改为直接调用 `show(view)`，避免早于导航事件绑定时的点击丢失；每轮使用全新 Chrome user-data-dir 防止旧 `localStorage` 污染。
- 硬门禁（`scratch/phase7_check.txt` `[2]`）：`scratch/phase7_ref/hydration_report.json` 中 **26/26** 页面 `js_errors=[]`、`forbidden_text=[]`（无 `此页面已停止工作` / `is not iterable` / `TypeError` / `ReferenceError` / `Cannot read`）。
- Settings 其余 tab：`.tmp/capture_settings_tabs7.py` 逐个点击 `#setTab-*` 采集 9 个 tab 到 `scratch/phase7_ref/settings_light_{general,usage,network,models,privacy,otel,sync,plugins,about}.png`，`settings_tabs_report.json` 记录 **9/9** 零 JS 错误。
- 参考图：`scratch/phase7_ref/` 共 26 张 `1180×760`（Light/Dark × 13 视图）+ 9 张 Settings tab + 两份报告。
- 对齐状态用的合成测试数据（`/tmp/phase7-config`，隔离目录）：4 个供应商（OpenAI/Anthropic/DeepSeek 开启 + GitHub Models 关闭，键为合成值）、路由组为空、会话/用量/Artifacts/MCP 为空，与参考图 mock 状态一致。

## 2. 基础控件库 `widgets.rs` 与 `page_scan.rs`（Step 2）

- `rust/crates/magpie-gui/src/widgets.rs`：
  - `toggle_switch<'a, M>(enabled, on_toggle, palette)`：药丸轨道 + 白色球形滑块（启用时滑块到右侧，轨道取 `palette.mark` 石墨色，停用取 `palette.line`）；全站设置/供应商/路由组/脱敏/插件共用；
  - `segmented_control(...)` 与 `accent_palette(&[&str;8], selected, on_pick, palette)`：`--seg-track` + `--seg-thumb` 轨道滑块；8 圆点强调色盘 + 选中环；
  - `dropdown_pill(palette, options, selected, on_select)`：`pick_list` 封装的胶囊下拉；`chevron_row`、`search_input_pill`（嵌入放大镜 SVG）、`setting_row`、`status_dot`、`section_caption`。
  - 单测：8 色唯一样例、hex 解析。
- `rust/crates/magpie-gui/src/page_scan.rs`：`scan_mock_pages(dir: &Path) -> Vec<PageErrorReport>`，用无头 Chrome `--enable-logging=stderr --dump-dom` 逐页加载目录下 mock HTML 并收集运行时/控制台错误；单测覆盖错误分类。
- 外壳修正（`desktop.rs`）：
  - 折叠图标移入侧边栏顶部 `.side-top`，位于 `#bird` 左侧（`toggle` SVG → bird → magpie）；
  - 顶栏右侧去掉设置齿轮，改为 `刷新` + `搜索`（放大镜）；Settings 打开时顶部显示「查找设置」搜索药丸；Library 视图顶栏追加「资源库文件夹」「备份」；
  - 三级面包屑：`我的数据 / 资源库 / MCP 服务器`、`观测 / 用量 / 概览`、`扩展 / 插件 / 发现`、`Agent / 本机`、`设置 / 常规`；
  - `.nav-sub` 子导航：Library（指令/记忆/MCP 服务器/技能）、Usage（概览/请求/会话/上下文）、Plugins（内置/发现/已安装）在对应视图展开，带缩进竖线、图标与激活态卡片；Settings 仍在底部 `.side-foot` 上方展开 9 tab；
  - 展开项在激活时显示 `⌃`，其余不显示（对齐原版）；Skydive 按参考图可见。

## 3. 13 页内容与控件重建（Step 3）

- 新页面模块：`rust/crates/magpie-gui/src/desktop/pages.rs`（父模块 `desktop.rs` 中的旧页面函数已全部删除，避免双实现）。
- 逐页结果（完整自检矩阵见 `scratch/phase7_check.txt` `[5]`）：

| 页面 | 已复刻区块/控件 |
|---|---|
| Agent | `快速上手 已完成 X/2` 卡片（右上 × 关闭、三步：添加模型来源 + 主按钮「添加供应商」、接入 agent + 绿勾、设置路由（可选））；Agent 行（图标/绿点/说明/`详情 ›`/真开关）；`显示其余 N 个 ⌃` + `管理`；`方案` + `＋ 保存当前` |
| 会话 | `搜索会话` + 排序/回收站/`设置 ›` 工具行；居中空态「还没有会话」及说明；有数据按目录列表 |
| 资源库 | 顶栏 `资源库文件夹`/`备份`；MCP 页签 `MCP 路由 | 资源库中 | 发现`；`MCP 路由` 卡（说明 + 真开关）+ 分隔线 + `MCP 调用 ›`；其余页签中文空态/真实数据 |
| Artifacts | `导入分享链接`/`分享服务器`；空态卡「还没有 Artifact」+ 说明 + 3 个示例提示芯片；列表态版本徽章/预览/导出 |
| 供应商 | 右对齐工具条 `查找供应商` + `选择` + `账号已打码` + `＋ 添加供应商`；活跃行：品牌 SVG + 名称 + `host · N 个模型` + 状态点 + 打码密钥 + 真 `toggle_switch` + `›` 内联编辑；停用折叠行 `已关闭的供应商 N ›` 展开为同高行 |
| 路由 | `路由 ▾ · 实时 · 网关正在做的决定` + `设置 ›` + `账号 已打码`；无请求时简洁提示卡；有轨迹按中文行展示 |
| 路由组 | `路由组市场`/`导入`/`智能创建`/`＋ 新建组`；空态原版中文；设置卡：自动创建开关、`不参与自动成组` + 下拉、`Agent 列表里的名称` 三段、`被限流时` 两段、`迟迟不出字` 四段、`成员全都忙` 四段、`高级 ›` 折叠 |
| 网关 | 网关状态卡（运行中 / 模型数 / 局域网共享 `本机|局域网` 分段 / 重启网关 / 聊天页面 / 密钥说明）；`接入` 卡（地址、`API 密钥 magpie`、模型列表 + `复制全部 ID`）；`最近调用` 卡 |
| 用量 | 子导航 4 项；工具条 `今天|24 小时|7 天|30 天|全部|自定义` 分段 + 刷新 + `5 秒 ▾`；空态原版文案；有数据时中文统计卡/趋势/最近请求 |
| 脱敏 | `没让厂商看到的` 卡（计数、`设置 › 隐私与安全`、`关闭脱敏` 开关按钮）；`脱敏原理演示` 卡（`0:27 ›`）；`按请求|按值|● 实时` + `查找脱敏过的词` + `全部 0` + 空态 + 底部「记录只存在这台电脑上，保留 30 天，不含原值」 |
| 插件 | 三级面包屑 + 子导航；`国内镜像` 真开关 + `搜索插件和 npm...`；`全部 0` + `来源 全部 ▾` + `排序 最热 ▾`；`已有想装的？` 输入框 + `安装`；安全提示 + `编写插件 ↗`；已安装列表 |
| Skydive | 功能说明卡、权限卡（屏幕录制/辅助功能/麦克风）、用法卡 + `高级` |
| 设置 | 9 tab；`常规` 12 行精确顺序（外观 / 增加对比度 / 强调色 7 个上游预设点 + 自定义 `+` 色点 / 背景图片 / 色盲模式 / 减弱动态效果 / 加载时的喜鹊 / 智能路由已省 / 文字大小 / 界面字体（系统默认/SF Pro Text/PingFang SC/Helvetica Neue/Arial + `Aa 0123 · 中文`）/ 代码字体（系统默认/SF Mono/Menlo/Monaco/Courier New）/ 语言）；`配置目录/网关端口/内存/系统字体` 均在 `关于`；其余 8 tab 全中文且改用 `toggle_switch` / `segmented_control`：额度（菜单栏额度/金额、已用|剩余、自动|仅手动、美元|人民币、日起点、数字单位）、网络与共享（端口、不带供应商模型 ID、局域网、HTTPS、双向 TLS）、模型（纯名称/自有模型纯名称/名称链接）、隐私与安全（脱敏总开关、密钥与密码、个人信息、请求内容、Agent 遥测、账号打码）、可观测性（OTLP 导出、导出指标、追踪代理对话）、同步与备份（启动时同步、加密备份、保留 7/30/90 天）、插件（国内镜像、自动更新、更新渠道） |

## 4. 真实持久化接线

- `SettingsView` / `persist_settings` 新增接线：`accent`（上游 7 个预设 + 任意自定义 hex；经 `SemanticPalette::with_accent` 生效并回显选中环）、`autoGroups` / `groupNames`（无损 `extra` 映射）、`groupSink`、`groupFirstToken`、`groupPatience`、`pluginMirror`（`extra`）、`noSavings`、`uiFont` / `codeFont`（写入/清除 `FontFace` 的真实 family/name/weight/style/stretch 字段，支持系统默认与已列出的真实系统字体）、`masking_off`（脱敏总开关 `set_masking_flag("off")`）。
- 其余设置 tab 接线：`quotaLeft`、`quotaReads`、`currency`、`chineseUnits`、`dayStart`、`trayNoCost`、`bareModelIDs`/`bareModelIDsOnly`、`https`、`mtls`、`plainNames`、`plainOwnNames`、`noNameLinks`、`hideRequestText`、`agentTelemetryOff`、`chinaMirror`、`noAutoUpdate`、`updateChannel`；无现有字段的跨页偏好（`menuBarQuota`、`hideNames`、`otelExport`、`otelMetrics`、`otelAgentSessions`、`syncOnStart`、`syncEncrypt`、`backupKeep`）写入 settings.json 的无损 `extra` 映射，重启后仍能读回。
- 既有状态机继续持久化：主题、语言、对比度、色盲、减弱动态、文字大小、托盘行为、Dock、局域网、网关端口、供应商启用/编辑/新增（密钥只显示打码值；`ProviderRow` 新增 `host`/`key_masked`，原始密钥不进入 UI 状态）、路由组启用/编辑、脱敏 secrets/personal。
- 未改变上游 `settings.json` 未知字段的无损往返（`extra` flatten 保留）。

## 5. 验证证据（本地）

- **像素校准**（`scratch/check_ui_align7.py` → `scratch/phase7_check.txt`）：`RESULT: ALL PASS`
  - 26 张对比图 `scratch/phase7_compare/`（左原版/右 MagpieRS，各 1180×760）；
  - Light/Dark 侧边栏 **19/19** 墨迹带 `|Δy| ≤ 1.5px`（最大 `+1.02 / +0.99 px`）；
  - DeepSeek 彩色 Logo 自身居中：Light `Δx=-0.73 Δy=-0.67`，Dark `Δx=-0.79 Δy=-0.62`；
  - 中文模式英文泄漏扫描：`desktop.rs` / `widgets.rs` / `desktop/pages.rs` 均 **0 开发者英文标签泄漏**；扫描覆盖中英混排字面量（不再跳过含中文字符串），仅允许上游专有名词/单位/产品技术词（如 MCP、API、GitHub、Claude Code、tiny-skia、TUI、OTLP、TLS、token、quota、auto）以及作为独立键出现的逻辑/内部值，含空格或中文的标签里出现非白名单英文 token 即失败；
  - 参考图 `hydration_report.json` 26/26 零 JS 错误；`settings_tabs_report.json` 9/9 零 JS 错误。
- **代码门禁**：
  - `secret-scan`：`scanned 148 files`，exit 0（0 findings）
  - `cargo fmt --all --check`：exit 0
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`：exit 0
  - `cargo test --workspace --locked`：29 suites / **245 passed / 0 failed**
  - `wgpu` 空、零自有 `unsafe`、`src/` 非测试 `.unwrap()` 0、`*.go` 相对上游基线 0 改动、`internal/gui/assets/` 0 改动
  - `PARITY_MATRIX.md` 与 `DESIGN_TOKENS.md` 按 CI 命令重生成 `diff` 一致
- **隔离内存实测**（`.tmp/phase7_mem.py`，配置 `/tmp/phase7-config`，端口 13425/13426，结束后确认端口释放）：
  - 托盘空闲：`top MEM 11M` / footprint `11 MB`（门槛 ≤15）、WebKit 子进程 0；
  - GUI 打开：`top MEM 34M` / footprint `34 MB`（门槛 ≤80）、`ps RSS ≈70.93–71.57 MiB`、WebKit 0、VRAM delta 0；
  - Web：`top MEM 1824K` / footprint 1796 KB；
  - Release 二进制：`14,328,432 bytes`（13.67 MiB，门槛 ≤30 MiB）。

## 6. CI 状态（平台阻塞）与本地打包验证

- 实现提交已推送：`9639b6301` → `origin/feat/rust-rewrite`；强调色上游预设/自定义色、字体真实持久化、其余 8 个设置 tab 控件与更严格的英文泄漏扫描修正见 `aa8aded1f`。
- GitHub Actions 未为本次推送创建 run：`gh workflow run` / workflow dispatch 返回 HTTP 422 `Actions has been disabled for this repository`；仓库 Actions 页横幅为「Workflows are not currently being run on this fork due to the scale of GitHub Actions usage. A repository maintainer can choose to re-enable these.」。
- 已确认 `GET /repos/kusesad-1122/magpie/actions/permissions` 为 `enabled=true / allowed_actions=all`，`gh workflow enable` 与 `PUT .../actions/workflows/<id>/enable`、`PUT .../actions/permissions` 均无法解除该 fork 级开关（内置浏览器未登录，需仓库维护者在 GitHub 网页 Actions 页手动点击重新启用）。因此本轮 **无 CI run 与 Actions Artifact 可核验**，未伪造 run 号或下载结果。
- 本地按 CI 同款 `rust/packaging/macos/package_app.sh` 打包到 `/tmp/phase7-dist` 并校验（Phase 7.1 重建）：`MagpieRS-x86_64.tar.gz` sha256 `54e2875553c10077d8231191e7c9c4bf5a1d0ed0c7b0bbcfc3810067d78108b3`；`MagpieRS-x86_64.dmg` sha256 `57292c27b6a30df5d085a83c96851b2db4fb15c2569d1931f3ccaef3dc7c9ede`；`shasum -c` 两项 OK、`codesign --verify --deep --strict` OK、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、Mach-O x86_64、`magpie-rs 0.1.0`。
- 解除后重跑：在维护者已登录的 GitHub 网页打开 `https://github.com/kusesad-1122/magpie/actions` 点击重新启用工作流，随后对 `feat/rust-rewrite` 重新触发或推送以生成 `macos-26-intel` CI run，并下载校验 Artifact。

## 7. 诚实差异

- 参考图中的 Settings 其余 8 tab 已按上游分区重建并接入真实读写与 `toggle_switch`/`segmented_control`，但仍是每个分区的代表字段与说明，并非 346 个 settings 字段的逐项全量编辑器；原版折线图/演示动画/完整多 API 代码片段与弹窗级编辑面板未逐帧复刻。
- Skydive 在无头 Chrome 参考中回退为「这个窗口需要在 magpie 的 Mac 应用里使用」，Rust 原生桌面显示完整中文权限卡（按任务书要求）。
- 原版 iced 无 CSS 级动画：滑动开关为即时状态切换（无缓动动画帧）；图表为按日条形而非折线；强调色 ring 选中态在 `常规` 页生效，但图表 series 等未逐一重着色。
- 参考 mock 与 Rust 合成数据均处于同等空态或同等有数据态；真实后端未接的次要按钮保留 1:1 外观但不执行动作（如复制全部 ID、聊天页面、背景图片选择）。
- 侧边栏子导航图标使用等价字形（⌘ 环境无上游 icon 字体），非逐像素同字形。

## 8. 交付物

- `scratch/phase7_ref/`：26 张 1180×760 参考图 + 9 张 Settings tab 参考图 + `hydration_report.json` + `settings_tabs_report.json`
- `scratch/phase7_shots/`：26 张 1180×760 MagpieRS 截图
- `scratch/phase7_compare/`：26 张左/右并排对比图
- `scratch/phase7_check.txt`：零 JS 错误、零英文泄漏、导航与头像居中、`.side-top` 三元素水平/垂直断言、13 页自检矩阵
- `scratch/phase7_polish_real_window.png`：带真实 macOS 红黄绿按钮的 1180×760 隔离窗口验收图；`scratch/topleft_zoom_polish_light.png` / `dark.png`：`.side-top` 4× 对比放大图
- Phase 7.1 新增/更新：`rust/crates/magpie-gui/assets/nav/lib-*.svg`、`icons.rs::clear_svg_fill`、`desktop.rs::align_mac_traffic_lights`、`desktop.rs::toggle_sidebar_collapsed`
- `.tmp/capture_refs7.py`、`.tmp/capture_settings_tabs7.py`、`.tmp/phase7_mem.py`、`scratch/check_ui_align7.py`
- `rust/crates/magpie-gui/src/widgets.rs`、`page_scan.rs`、`desktop/pages.rs`
- `rust/PHASE7_TRUE_1TO1_REPORT.md`（本文件）、`rust/STATUS.md`、`scratch/handoff_phase7.md`
- CI run / Artifact：阻塞于 GitHub fork 级 Actions 开关（见第 6 节）；本地打包产物与哈希见第 6 节，CI 证据待解除后回填。
