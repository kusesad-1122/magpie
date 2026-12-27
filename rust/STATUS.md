# MagpieRS 进度账本（STATUS）

> 最后更新：2026-12-27 · 当前阶段：**Phase 8.1 收尾完成（5 个 Cross-Check 文件 + 7 处弹窗实锤缺陷清零；像素/官方源实测/本地门禁/隔离内存/打包全绿；CI 仍受 GitHub fork 级 Actions 开关阻塞）**
> 分支：`feat/rust-rewrite` · `BASE_UPSTREAM_SHA`：`6617cf56ad1f792d8387c8c60411f2072c29e3ae`

## Phase 8.1 收尾清单（2026-12-27，基线 `f4716a7d8`，实现提交 `3b5ccece7` 已推送）

- [x] **Cross-Check 5 文件**：`catalog.rs` / `live_catalog.rs` / `catalogs.rs` / `desktop.rs` / `desktop/modals.rs` 补齐插件真实 README、npm `/latest`、downloads、advisories（缓存 + 离线回退）与 `PluginExtras` 按需加载；`CatalogState::default` 初始化内置预置和 bundled models.dev
- [x] **P0 `add_provider` 空白**：`TourState` 截图前 3 个 settle tick 等首帧文本/弹窗；`add_provider_modal` 重建为 5 列网格 `#addSheet`（返回已添加/搜索/自定义/导入/官方 partners + 预置/models.dev 补全/地址与密钥）
- [x] **P0 `gateway_connect` curl 行序**：`build_curl_command` 固定 URL → `-H` → `-d`；逐行固定 18px 容器 + 禁用换行 + ASCII 样例；新增回归单测
- [x] **P1 弹窗修复**：API 密钥读真实 `caller-keys.json`（空态）；`settings_features` 开关右侧留白；分享服务器读 `share_site.json`（未配置显示 `未配置`）；`agent_detail` 状态翻译为 `已配置`、移除硬编码模型映射；`group_market` 文案改为 `内置常用路由组模板`
- [x] **验收复用设施**：`pixel_align.rs` 整图空白检测并接入巡览日志；`magpie-app/src/quality_gate.rs::run_local_gate`（CLI `local-gate`）；`magpie-core/src/package_verify.rs::verify_package_and_memory`（CLI `verify-package`）
- [x] **截图/像素**：`scratch/phase8_check.txt` `RESULT: ALL PASS`；主视图 26/26、收起态 6/6、弹窗 16/16；40 张弹窗巡览 `blank=false`；`add_provider dark=13595 colors=2329`、`gateway_connect dark=18923 colors=1727` 非空白 PASS；英文泄漏 0
- [x] **官方源实测（全新缓存）**：`scratch/phase8_live_smoke.log`：plugins/raw 1229 条（13,270,938 B，200 非缓存）、models.dev 330/10868（7,512,759 B）、partners 9（6,142 B）、npm `/latest` 200（`2026.12.26-9026.g2b7d0f2`）、downloads 34,559、advisories 0、README 6,667 B
- [x] **本地门禁**：`local-gate --workspace .` fmt/clippy/tests 全 PASS（tests **30 suites / 263 passed / 0 failed**、failures 0）；`secret-scan` **157 files / 0 findings**；`cargo tree -p magpie-gui` 无 `wgpu`；自有 `unsafe {` 0；`src/` 非测试 `.unwrap()` 0；Go/assets 0 改动；`PARITY_MATRIX.md` / `DESIGN_TOKENS.md` diff 0；`verify-repo` 通过
- [x] **隔离内存**：托盘 `12M/12 MB`；GUI 基线 `42M/42 MB`；弹窗 tour 峰值 `top MEM 65M`（≤80M）；VRAM 0、WebKit 0、Web `2056K`/`2028 KB`；端口释放
- [x] **打包 `/tmp/phase8-dist`**：`verify-package` 全 PASS（identity 0.1.0 / LSUIElement true / x86_64 / codesign / SHA256SUMS / binary 16,225,808 B / tray 12≤15 / GUI 65≤80 / Web 2.01≤32 / VRAM 0 / WebKit 0 / ports free）；tar `b1e3fd3af6ff8373ff5a785ff2e47f673da81ddbb2de0a3cf7e19578eebfe7bc`、dmg `d9467ba80e197edcd8d6aa4acc05c737609d20b85f060c13fb1138b48ab8854f`
- [ ] CI run / Artifact：fork 级 Actions 仍停用，待维护者网页启用后重跑回填

## Phase 8 交付清单（2026-12-27，基线 `3dda7b1e1`，实现提交 `e70822f70` 已推送）

- [x] **M1 收起态红绿灯避让**：`topbar` 收起态 `left:96.0 / top:2.0 / height:50.0`，新增空心 `toggle-empty.svg`，布局为 toggle + `#bird` + magpie + 面包屑；展开态 `left:20.0`；真机双态截图 `scratch/phase8_real_expanded.png` / `phase8_real_collapsed.png`（含真实 macOS 红绿灯，零遮挡）；`check_ui_align8.py` `[3c]` 断言 toggle x0=102 / bird 130 / magpie 155 / crumb 208 均 ≥92px，Δcy -1.00/0.00/-0.50 均 ≤1.0px
- [x] **M2 官方在线源**：`magpie-storage/src/cache.rs` + `magpie-core/src/catalog.rs`（`fetch_catalog` / `CatalogClient` / 白名单 / TTL+ETag / 离线回退 / 24MiB / 图标代理 `fetch_icon`）；`config::resolve_cache_dir`；`plugin-bun` 重导出 `CatalogClient`；GUI `catalogs.rs` 接入插件目录/Partners/models.dev+bundled/资源库 4 市场
- [x] **M2 实测**：`/tmp/phase8-live-smoke/live.log`：usemagpie plugins 1229 条（13,270,938 B）、raw github dist 1229 条（13,270,938 B）、models.dev 330 供应商 / 10,859 模型（7,506,553 B）、partners 9 个（6,142 B）；二次读取 partners `from_cache=true`；常规单测全部 `127.0.0.1:0` 本地 mock
- [x] **M3 弹窗**：`widgets::modal_overlay` + `ModalSpec`；`desktop/modals.rs` 20 个 `ModalKind` 覆盖 14 类；`phase8_ref/modals/` 17 张（0 JS 错误）、`phase8_modals_shots/` 40 张（20×Light/Dark）、`phase8_compare/modals/` **16 对**并排对比图
- [x] **视觉矩阵**：`scratch/phase8_check.txt` `RESULT: ALL PASS`；主视图 26/26、收起态 6/6、弹窗 16/16；26/26 参考图零 JS 错误 + 9/9 设置 tab 零 JS 错误；英文泄漏 0；3 处 Phase 7 微瑕复核通过
- [x] **门禁**：`secret-scan` 154 files / 0 findings、`fmt --check`、`clippy -D warnings`、tests **30 suites / 256 passed / 0 failed**、无 `wgpu`、零自有 `unsafe`、`src/` 非测试 unwrap 0、Go/assets 0 改动、文档 diff 0、`verify-repo` 通过
- [x] **隔离内存**：托盘 `11M/11 MB`；GUI 基线 `40M/40 MB`；弹窗 tour 峰值 `top MEM 57M`（≤80M）；VRAM delta 0、WebKit 0、Web `1804K`、release 二进制 `16,036,688 bytes`、端口释放
- [x] **打包**（`/tmp/phase8-dist`）：codesign OK、`shasum -c` OK、Bundle ID/LSUIElement/x86_64/`magpie-rs 0.1.0`；tar `63294c70b38607da3aa9a197d5bdd4e0a3a2d1b81fcf713b1d80fbdca48a34c8`、dmg `5f851002740c21a6474ea449fa7f57c1a81f5c7a7e7e63e7f57a1b6c58248b48`
- [ ] CI run / Artifact：fork 级 Actions 仍停用，待维护者网页启用后重跑回填

## Phase 7.1 精修清单（2026-12-27，基线 `67967e69ac22f2afd1c5c77e3cb1096dc31b2cf5`，实现提交 `2c06ec178` 已推送）

- [x] `.side-top` 水平/垂直校准：`desktop.rs` 改为 `left:96.0` / `right:0.0` / `top:3.0`（50px 高）；`check_ui_align7.py` 新增 `[3b]` 断言 `|Δx0|≤2.0px && |Δy|≤1.0px`，Light/Dark：toggle `x0=102`（Δx=-1.0）/`cy=26.0`（Δy=0.00）、bird `x0=130`（Δx=0）/`cy=25.5`（Δy=0.00）、magpie `x0=155`（Δx=0）/`cy=25.5`（Δy=-1.00）全部 PASS
- [x] `toggle.svg` 的 `st-pane` 去实心 `fill`；`icons.rs::clear_svg_fill` + `fill="currentColor" fill-opacity="0.32"` 注入；单测 `clear_svg_fill_strips_only_the_named_element` 通过
- [x] 折叠交互：`ToggleSidebar` → `toggle_sidebar_collapsed`；折叠隐藏侧栏、顶栏左侧出现 toggle 按钮可展开
- [x] 真机红绿灯对齐：`align_mac_traffic_lights()`（objc2-app-kit 安全绑定）将红黄绿按钮中心校准到 `cy=25.5`，与 `toggle cy=26.0` 齐平；`scratch/phase7_polish_real_window.png` 为隔离端口 13425 + `/tmp/phase7-config` 实机截图（1180×760，含真实 macOS 三色按钮）
- [x] 10 页微瑕清零：Artifacts 空态居中+剪贴板图标；插件来源/排序右对齐+主色安装钮+盾牌+外链图标；脱敏 `#bird` 缩略图；路由组双卡+工具右对齐；网关紧凑接入行/复制按钮/品牌 Logo/底部设置卡；Agent 去药丸徽章+行内绿勾+居中折叠行；供应商柔和掩码密钥；用量刷新 SVG 图标；设置背景图片灰字；资源库标签/ MCP 行 SVG 图标（新增 `lib-router/lib-library/lib-discover/lib-pulse`）
- [x] 像素校准（`scratch/check_ui_align7.py` → `scratch/phase7_check.txt`）：`RESULT: ALL PASS`；26 张 `phase7_shots`/`phase7_compare` 已按 `/tmp/phase7-config` 重拍；Light/Dark 19/19 导航带 `|Δy|≤1.02px`；DeepSeek logo 居中 ≤0.79px；英文泄漏 0
- [x] 本地门禁：`secret-scan` 148 files / 0 findings、`fmt --check`、`clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`（29 suites / 245 passed / 0 failed）、无 `wgpu`、零自有 `unsafe`、`src/` 非测试 `.unwrap()` 0、Go/上游 assets 0 改动、文档重生成 diff 一致
- [x] 隔离内存（`.tmp/phase7_mem.py`，`/tmp/phase7-config`，端口 13425/13426）：托盘 `top MEM 11M` / footprint `11 MB`；GUI `top MEM 34M` / footprint `34 MB` / `ps RSS ≈70.93–71.57 MiB`；Web `1824K` / `1796 KB`；VRAM delta 0、WebKit 0、端口释放；release 二进制 14,328,432 bytes
- [x] `/tmp/phase7-dist` 打包校验：`shasum -c` 两项 OK、`codesign --verify --deep --strict` OK、Bundle ID `com.kusesad.magpie-rs`、`LSUIElement=true`、`magpie-rs 0.1.0`；tar sha256 `54e2875553c10077d8231191e7c9c4bf5a1d0ed0c7b0bbcfc3810067d78108b3`、dmg sha256 `57292c27b6a30df5d085a83c96851b2db4fb15c2569d1931f3ccaef3dc7c9ede`
- [ ] CI run / Artifact：仍受 fork 级 Actions 停用阻塞（同 Phase 7 说明），待维护者网页启用后重跑回填

## Phase 7 交付清单（实现 `9639b6301` + 修正 `aa8aded1f` 已推送；本地门禁全绿，CI 受 fork 级 Actions 停用阻塞）

- [x] 原版参考图（零 JS 错误）：`.tmp/capture_refs7.py` 修复 `gateway` 的 `p.agents is not iterable`（每 provider 补 `agents:[]`）、`state.profiles/gatewayHeld`、`settings.builtins.on`、`gateway.calls/keys`、`/api/library` 数组、`boot.js`/`wails/runtime.js` stub；`scratch/phase7_ref/` 26 张 1180×760；`hydration_report.json` 26/26 零 JS 错误；Settings 9 tab 参考图 + `settings_tabs_report.json` 9/9 零 JS 错误
- [x] 基础控件库 `widgets.rs`：真 `toggle_switch`、`segmented_control`、8 圆点 `accent_palette`、`dropdown_pill`、`chevron_row`、带放大镜 `search_input_pill`；`page_scan.rs`（`scan_mock_pages` 无头扫描）；`setting_choices` 改造为分段控件并被各页复用
- [x] 外壳修正：折叠图标移至 `#bird` 左侧；顶栏右侧改为刷新+搜索（Settings 显示查找设置、Library 显示资源库文件夹/备份）；三级面包屑；Library/Usage/Plugins `.nav-sub` 图标子导航 + Settings 展开
- [x] 13 页正文重建（`desktop/pages.rs`，旧页面函数已删）：Agents / Sessions / Library / Artifacts / Providers / Routing / Groups / Gateway / Usage / Masking / Plugins / Skydive / Settings 9 tab
- [x] 真实持久化接线：accent（with_accent 生效）、autoGroups/groupNames(extra)、groupSink/groupFirstToken/groupPatience、pluginMirror(extra)、noSavings、uiFont/codeFont、masking_off；ProviderRow host/key_masked 不泄露原密钥
- [x] 像素校准（`scratch/check_ui_align7.py` → `scratch/phase7_check.txt`）：`RESULT: ALL PASS`；26 张对比图 `scratch/phase7_compare/`；Light/Dark 19/19 导航带 ≤1.02px；DeepSeek logo 自身居中 ≤0.79px；中文模式英文泄漏扫描 0；13 页自检矩阵
- [x] 本地门禁：`secret-scan` 143 files / 0 findings、`fmt`、`clippy -D warnings`、`cargo test --workspace --locked`（29 suites / 244 passed / 0 failed）、无 `wgpu`、零自有 `unsafe`、非测试 `.unwrap()` 0、Go 基线 0 改动、文档重生成一致
- [x] 隔离内存：托盘 `top MEM 11M` / footprint `11 MB`、GUI `top MEM 33M` / footprint `33 MB` / `ps RSS ≈71.3 MiB`、Web 1984K / 1956 KB、VRAM delta 0、WebKit 0、release 二进制 14,320,216 bytes（13.66 MiB），端口 13425/13426 释放
- [ ] CI run 与 Artifact 校验（**平台阻塞**：推送 `9639b6301` 后 GitHub Actions 返回 HTTP 422 `Actions has been disabled for this repository`；Actions 页显示 fork 因 GitHub Actions 用量被停用，需维护者登录网页 Actions 页点击重新启用；本地同款打包校验通过，tar/dmg sha256 与 codesign 见报告第 6 节）

## Phase 6 交付清单（CI run `51966911812` success，commit `a61c11141`）

- [x] 原版参考图：方式 A 无头 Chrome + 合成 mock（不连 3425/真实配置），`scratch/phase6_ref/` 26 张 1180×760（Light/Dark × 12 视图 + settings）
- [x] 侧边栏 Quiet Surface：212px `var(--bg)` + 右侧 1px 线、无四边框；顶部 `#bird` SVG；12 个 `nav-ic` SVG 替换 Unicode 符号；30px 无框导航行（hover `--pill`、选中 `--card`+石墨 `--mark`）；分组 11px/1.4、统一 14px 顶距，Insights 移至 Usage 前，Skydive 默认隐藏；底部 `.side-foot` 设置行（齿轮）+ `.side-gw` 网关行（7px 点）+ 设置展开子导航
- [x] 顶栏/页头：46px 仅底部细线，面包屑取代大标题，右侧仅 toggle/同步/齿轮图标钮；正文 padding 对齐 `.view`（3px 12px 4px）；供应商页搜索与操作同行；KPI 改无框统计块
- [x] 头像与品牌图标：加载优先品牌 SVG（DeepSeek 彩色不强制单色），32px 盒双轴居中，字母头像居中修复
- [x] 文案收口：`uilang.rs` 新增 129 键（总数 253），清除 `Phase 4 backend pending` 等过期文案与全部硬编码英文（专有名词保留）
- [x] 像素校准：`pixel_align.rs` + `scratch/check_ui_align.py` 两轮迭代，18/18 导航墨迹带 `|Δy| ≤ 1.02px`、DeepSeek 自身居中 `|Δx| ≤ 0.79px`/`|Δy| ≤ 0.67px`，报告 `scratch/phase6_align_report.txt` 为 ALL PASS；并排对比 26 张 `scratch/phase6_compare/`
- [x] 隔离内存回归：托盘 `top MEM 11M` / footprint `11 MB`、GUI `top MEM 33M` / footprint `33 MB`、VRAM delta 0、WebKit 0、release 二进制 13.55 MiB
- [x] 本地门禁：`secret-scan` 140 files / 0 findings、`fmt`、`clippy -D warnings`、`cargo test --workspace --locked`（29 suites / 238 passed / 0 failed）、`wgpu` 空、零自有 `unsafe`、Go 基线 0 改动、文档重生成无 diff
- [x] CI run [`51966911812`](https://github.com/kusesad-1122/magpie/actions/runs/51966911812)（commit `a61c11141`）：**success**（16 步全绿）
- [x] Artifact `MagpieRS-x86_64`：13,964,875 bytes，digest `sha256:59d6b7c07ca736af7df3682abacd80ac36a2d1e16a72ee76a3f69055aa15fd9e`；tar `d6880396012687ab7f687ba98fa62ee6a56de516bd5b517ee89b8361b910bacd`；dmg `6de3db607c7add4259c2e5b0d5b4d70591be57f73248ada2c3226cac7bccc85d`；`shasum -c` 两项 OK、`codesign` OK、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、x86_64、raw 13.68 MiB、`phase: 5`

## Phase 5 交付清单（CI run `51935275623` success，commit `680bccea6`）

- [x] 截图微瑕修复：`usage` 去重标题 + `usage_bar_pct` 上限 100%、`masking` 全中文化、`version` phase 5、PTY 按键读取修复（`LeaveAlternateScreen` 成对）
- [x] 复用约束落地：`magpie-storage::text::read_text_file`、`magpie-core::git_state::verify_base_commit`、`resolve_cli_config_dir` 红线扩展、`rehearse_steady_swap`、`DesktopApp::capture_acceptance_shot`
- [x] 切换/回滚脚本：`cutover_to_magpie_rs.sh` / `rollback_to_go_magpie.sh` 默认 dry-run，`/tmp/phase5-cutover-sandbox/` 六步演练全过（现役未执行）
- [x] 隔离 A/B：托盘 `top MEM 11M` / `footprint 11 MB`（Go 现役 183M）、GUI 峰值 `top MEM 38M`、10 轮关窗稳定 `39M`、VRAM delta 0、`serve` 20,000 chunk SSE 3200K→3612K、Web idle 1800K
- [x] 插件/双引擎/子系统：23 包隔离元数据发现、合成包安装移除闭环、25 项双引擎单测、0 Phase 5 孤儿 `magpie-bun`、TUI PTY 正常退出、Web API 与网关 6 协议差分 200/429→200/脱敏/SQLite 全过
- [x] 最终门禁：`secret-scan` 121 files / 0 findings、`fmt`、`clippy -D warnings`、`cargo test --workspace --locked`（29 suites / 237 passed / 0 failed）、`wgpu` 空、零自有 `unsafe`、Go 基线 0 改动、文档重生成一致
- [x] 最终截图包 `scratch/phase5_shots/`：26 张 1180×760
- [x] CI run [`51935275623`](https://github.com/kusesad-1122/magpie/actions/runs/51935275623)（commit `680bccea6`）：**success**（13m30s，16 步全绿）
- [x] Artifact `MagpieRS-x86_64`：13,936,478 bytes，digest `sha256:9dd8e21bc0162683fdf5e5f86d234744e75bea969c7da848a4a59ff1d2aca83c`；tar `58a837330bfdf5d115cd08398a915b5dbc8eab985617f377eb33cb1fb8584451`；dmg `3c70f260f22e56a6adea7dc04b9a97efd60c609b7e08c9c6fd6e0936bc7de58e`；`shasum -c` 两项 OK、`codesign` OK、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、x86_64、raw 13.65 MiB、`phase: 5`

## Phase 4 交付清单（CI run `51922774726` success，commit `24725ae8d`）

- [x] `magpie-tui`：`ratatui 0.30` + `crossterm 0.29`、5 屏状态机、快捷键、搜索、`termsafe` 净化、非 TTY 拒绝
- [x] `magpie-web`：`axum` + `rust-embed` 入口资产、settings/providers/groups/plugins/usage/artifacts API、local key 与 caller key 鉴权、Origin/Host 防护、signin/share/browserext 静态页
- [x] `magpie-agent`：`masking` 脱敏/无损还原、`agents` 隔离接线与 `.bak`、`sessions` 扫描/详情、`library` 计数/SKILL.md/MCP、`artifacts` 列表/预览/导出与路径穿越防护
- [x] `magpie-sync`：手写 AWS SigV4（18 官方向量）、WebDAV/S3/GitHub 后端、哈希清单两向同步与冲突策略
- [x] `magpie-app`：`lifecycle` launchd plist/`caffeinate`/备份与原子换目录/更新与卸载干跑/URL scheme；`tui`/`web`/`sync`/`lifecycle` CLI
- [x] `magpie-gateway`：200 条有界路由 trace、请求脱敏与响应还原、SQLite `usage_records` 非流/流式结算持久化
- [x] `magpie-gui`：6 视图真实数据接线 + Phase 3 收尾（顶栏设置去重、SVG 图标着色、Connect `http://` 前缀、`text_size` 缩放、`uilang` 中文化）
- [x] 本地门禁：`cargo fmt --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`（29 suites / 235 passed / 0 failed）
- [x] 隔离运行验收：release 二进制 13.52 MiB；tray `top MEM` 11M、GUI 35M、Web idle 1808K；零 WebKit；VRAM delta 0；10 张 1180x760 截图
- [x] CI run [`51922774726`](https://github.com/kusesad-1122/magpie/actions/runs/51922774726)（commit `24725ae8d`）：**success**（`gate + package (macos-26-intel x86_64)` 16 步全绿）
- [x] Artifact `MagpieRS-x86_64`：13,931,780 bytes，digest `sha256:3ebcd52689970134083595f8bae93298fae478f36821fcfcbf3048edf254efcf`；`shasum -a 256 -c SHA256SUMS` 两项 OK：
  - `MagpieRS-x86_64.tar.gz`：`2fbda190a668bdd378d9df6057eb2b7a016bb18b6a930d768b292112ef6fb068`
  - `MagpieRS-x86_64.dmg`：`138263b5bba834b12b033559c965363aa1e062f27891c62af80860bb8db47b27`
- [x] Artifact 校验：`codesign --verify --deep --strict` OK、`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、Mach-O 64-bit x86_64、原始二进制 `14,305,392` bytes（`13.64 MiB`）、`magpie-rs version` 报 `phase: 4`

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

## Phase 1 交付清单（2026-12-26）

- [x] `magpie-core`：`Settings` 346 个 JSON tag + `#[serde(flatten)] extra` 无损往返；`providers.json`（173 字段 Provider + 54 字段 Group + `groups`/`pluginLeft`/`searches`/`searchesSet`）、`plugins.json`、`library.json`、`logins.json`、`caller-keys.json`、`gateway.json` 完整结构；脱敏 fixtures 覆盖 v0.1.5447 46-key、全量 346-key、未知扩展字段；`MAGPIE_CONFIG_DIR` 隔离解析。
- [x] `magpie-storage`：`rusqlite` bundled + WAL（`journal_mode=WAL` / `synchronous=NORMAL` / `busy_timeout=5000`）单测验证；`filelock` 并发冲突；`write_atomic_private` 0600 权限与 fsync+rename；SQLite 账本与幂等迁移。
- [x] `magpie-gateway`：OpenAI（`/v1/models`、`/v1/chat/completions`、`/v1/responses`、`/v1/embeddings`）、Anthropic（`/v1/messages` 原生 + 与 OpenAI 双向转换流式/非流式）、Gemini（`:generateContent` / `:streamGenerateContent`）端点；SSE 零缓冲流式转发 + usage 结算；`Drop` 守卫释放预扣额度；优先级/权重账号池 + 指数退避熔断 + `retryCodes`/`retryCount`；caller-key/localKey/LAN 鉴权 + moka 热缓存；`GatewayHook`/`PluginRouter` trait（Phase 1 提供 Noop 透明实现）。
- [x] `magpie-app`：新增 `serve`（`--host/--port/--config-dir/--log-level` + SIGINT/SIGTERM 优雅关闭 + `gateway.json` 公告）、`status`、`models`、`config validate`、`config diff`（凭据掩码）、`caller-key list`（secret 掩码）；Phase 1 命令只接受 `--config-dir` 或 `MAGPIE_CONFIG_DIR`，拒绝回落到真实 `~/.config/magpie/`。
- [x] Go 原版 vs MagpieRS 隔离差分（`rust/PHASE1_DIFF_REPORT.md`）：端口 13424 vs 13425 + 本地 mock upstream 18424，11 项请求中 8 项完全一致、3 项记录差异。
- [x] `rust/PARITY_MATRIX.md` 更新：`DONE(P1)` 2 / `PARTIAL(P1)` 9 / `TODO(P1)` 51 / `TODO(P2–P4)` 78 / `P0` 3（生成器已支持 Phase 1 状态统计）。

### Phase 1 测试与实测数据（2026-12-26）

| 检查 | 退出码 | 结果 |
|---|---:|---|
| `cargo test --workspace --locked` | 0 | 25 个测试套件 ok，**111 passed / 0 failed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo tree -e features -p magpie-gui \| grep -ci wgpu` | 0 | 0（无活跃 wgpu） |
| `magpie-rs secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore` | 0 | scanned 72 files，0 findings |
| release `magpie-rs serve` 空闲 | — | RSS 6,864 KB（6.70 MiB）/ top MEM 2516K / footprint 2516 KB |
| release `magpie-rs serve` 20,000-chunk SSE（3.56 MB） | — | 峰值 RSS 7,984 KB（7.80 MiB）/ top MEM 3620K / footprint 3620 KB |
| 主二进制体积 | — | 8,473,904 字节（8.08 MiB ≤ 30 MiB） |
| Go 原版空闲对照 | — | RSS 113,940 KB（111.3 MiB）/ footprint 56 MB |

对齐与修复（详见 `rust/PHASE1_DIFF_REPORT.md`）：Go 原版 vs MagpieRS **11/11 差分请求全部一致**；SQLite artifact 表结构对齐 `internal/artifact/db.go` 的 `docs`/`totals` 与索引并 `chmod 0600`；moka 鉴权/定价/活跃渠道缓存 + 配置指纹变更失效已实现并测试。剩余缺口：插件钩子为 Noop（Phase 2 接入真实 bun/js 插件）；`plugin-providers.json` 与 WebSocket/Realtime 未实现；配置变更仅失效缓存、未热重建 provider 池；63 个 P1 包中 2 个 `DONE(P1)`、9 个 `PARTIAL(P1)`、51 个 `TODO(P1)`。

## Phase 2 交付清单（2026-12-26）

- [x] **Phase 1 收口**：强制有序 429→200 故障转移（Rust 集成测试 + Go vs Rust 隔离差分两侧上游序列均为 `bad` → `good`）；`GatewayState::reload_config` 随 `plugin-providers.json` 热重载重建 provider 池/authorizer/缓存。
- [x] `magpie-plugin-protocol`：JSON-Lines 帧编解码、`decode_frame_limited` 长度上限、`CreditWindow` 背压、`PluginRpcChannel::abort_request`/`credit`、14 种 BASE 事件（含 `cliProgress`/`loading`）+ 未知事件透传、`SlotKey` 多账号槽位、`RenewalLock`、`RpcEvent`。
- [x] `magpie-plugin-bun`：Bun 探测（`MAGPIE_BUN_BIN`/只读 cache/`PATH`）、`host.js`/`opens.js`/`pi.js` 内容寻址物化、`tokio::process` 宿主与进程组、RPC 多路复用、流式 `head`/`chunk`/`credit` 背压、`abort`、事件广播、`HostMetrics`、空闲 300s 回收（daemon/timer/watcher/`in_flight>0` 保护）、`Bun.gc()` 触发、RSS 256 MiB 空闲热换、`bun add/remove/update` 限定 `<config_dir>/plugins`、`plugin-providers.json` 加载、令牌孤儿清理。
- [x] `magpie-plugin-js`：`rquickjs 0.15` 单文件 moejs（`onRequest`/`onResponse`/`onEvent`）；`Intl`/async/Node 内建缺失自动判定并回落 `magpie-plugin-bun`；`FallbackCache` 持久化回落标记。
- [x] `magpie-gateway`：`PluginGatewayHook` / `PluginGatewayRouter` / `JsMiddlewareHook` 替换 Noop 实现并接入 `serve`；`JsMiddlewareHook` 使用专用工作线程承载非 `Send` 的 QuickJS 运行时；配置指纹纳入 `plugin-providers.json`。
- [x] `magpie-app`：新增 `plugins list` / `install` / `remove` / `status`（强制 `--config-dir` 或 `MAGPIE_CONFIG_DIR`）；`version` 更新为 Phase 2。
- [x] 隔离实测（`rust/PHASE2_PLUGIN_REPORT.md`）：本机 22 插件只读拷贝到 `/tmp/phase2-plugins-test/config`，真实 Bun 1.5.0 加载 22 插件（`providers` RPC 28 个 provider、`gatewayStates` 1 个 hook），空宿主 23.5 MiB vs 22 插件宿主 417.8 MiB；合成插件 tarball 安装/移除通过；`rquickjs→bun` 回落持久化通过；shutdown 后残留进程 0。
- [x] `rust/PARITY_MATRIX.md` 更新：`P0` 2 / `DONE(P1)` 2 / `PARTIAL(P1)` 9 / `TODO(P1)` 51 / `DONE(P2)` 0 / `PARTIAL(P2)` 5 / `TODO(P2)` 2 / `TODO(P3–P4)` 72。

### Phase 2 测试与实测数据（2026-12-26）

| 检查 | 退出码 | 结果 |
|---|---:|---|
| `cargo test --workspace --locked` | 0 | 27 个测试套件 ok，**149 passed / 0 failed** |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo tree -e features -p magpie-gui \| grep -ci wgpu` | 0 | 0 |
| `magpie-rs secret-scan ...` | 0 | 0 findings |
| `unsafe` / 根目录 `*.go` 改动 | — | 0 / 0 |
| release `magpie-rs serve` 空闲 | — | RSS 5,280 KB（5.16 MiB）/ top MEM 1852K / footprint 1852 KB |
| 主二进制体积 | — | 9,209,760 bytes（8.78 MiB ≤ 30 MiB） |
| 空 Bun 宿主 RSS | — | 24,604,672 bytes（23.5 MiB） |
| 22 插件 Bun 宿主 RSS | — | 438,112,256 bytes（417.8 MiB），`trigger_gc` 成功，shutdown 后残留 0 |

已知限制：`rquickjs` 仅同步中间件（`Promise` 自动回落）；`PluginGatewayHook` 暂未发出 `close`/`signIn` 操作；daemon/timer/watcher 保护基于元数据标志与令牌孤儿清理；`internal/plugin` 等 59 文件包仍未完全 1:1 迁移（`PARTIAL(P2)`/`TODO(P2)`）。详见 `rust/PHASE2_PLUGIN_REPORT.md` 第 8 节。

## Phase 3 交付清单（2026-12-26）

- [x] `magpie-gui`：`iced 0.14`（`tiny-skia`）+ `tray-icon 0.29`，禁用 `wgpu`/Metal/Vulkan/WebKit/Tauri/Electron；`workspace.unsafe_code = "forbid"` 保持。
- [x] Design tokens：Light/Dark 精确语义色、Okabe–Ito Colorblind 色板、Increased Contrast 语义增强、7 组圆角 / 7 档间距 / 9 档字号；零打包字体，只使用 SF Pro Text / PingFang SC / SF Mono / Menlo 系统栈；216 个 SVG 通过 `rust-embed` 按需加载，32 项 LRU。
- [x] 原生桌面：`iced::daemon` GUI 窗口与零窗口托盘；12 个主视图按上游顺序导航，Settings 9 个 tab；搜索/筛选、Providers 新增/编辑/启停、Groups 新增/编辑/启停、Gateway 启停/重启/LAN/端口冲突字段错误、Plugins 移除、真实 ledger 与 SQLite 计数、About 实时内存。
- [x] 生命周期：窗口关闭先 `Option<DesktopUiState>::take()` + `icons.clear()` 再 `window::close`，整个草稿/搜索/缓存随 UI Drop；退出及 SIGINT/SIGTERM 优雅关闭网关、插件宿主、删除自有 `gateway.json` 并释放端口。
- [x] 托盘：真实系统点击已验证打开主窗口 / 启停网关 / 循环主题 / 实时 RSS / Quit；`tray=window` 时物理左键直接打开主窗口，`tray=panel` 时左键打开菜单。
- [x] P3 包：`uilang` 完成 `Pick`/环境变量/AppleLanguages；`fonts` 字体校验与系统栈；`ramuse` 安全 `ps`/`top`/`footprint` 解析；`omarchy` 简单 TOML 解析与 Linux 检测；`skydive` 页面/权限骨架；`h264` 如实保留 `TODO(P3)` 并纠正为截图序列编码器而非“解码辅助”。
- [x] 诚实状态：Phase 4 后端页面为 `PARTIAL(P3)`；`gui/fonts/omarchy/ramuse/skydive` 为 `PARTIAL(P3)`，`uilang` 为 `DONE(P3)`，`h264` 为 `TODO(P3)`；P3 统计 `1 DONE / 10 PARTIAL / 1 TODO`。
- [x] 文档与报告：`rust/PHASE3_GUI_REPORT.md`、本文件、`rust/PARITY_MATRIX.md`、仓外截图与 `handoff_phase3.md`。

### Phase 3 实测摘要

| 检查 | 结果 |
|---|---|
| `cargo test --workspace --locked` | 27 suites，**179 passed / 0 failed** |
| clippy / fmt / secret-scan | 0 warning / fmt 通过 / 0 findings |
| 活跃 `wgpu` / 自有 `unsafe` / `.go` 改动 | 0 / 0 / 0 |
| release 二进制 | 11,210,360 bytes（**10.69 MiB** ≤ 30 MiB） |
| 托盘空闲 | `top MEM 11M` / footprint 11 MB；`ps RSS 39,404 KiB`（38.5 MiB，见报告中的口径说明与未达项） |
| GUI 5 轮全部视图+Settings | peak `top MEM 34M` ≤ 80、footprint 33 MB、`ps RSS 85.20 MiB`、WebKit 子进程 0 |
| 10 轮真实/自动开关窗后 10 秒 | `top MEM 26M` / footprint 26 MB ≤ 35；窗口数 0；无持续线性增长 |
| VRAM `debug.nvrmfb_vram_mapped_bytes` | 同进程 before/open/closed 与 10 轮前后均 `delta = 0` |
| 真实托盘交互 | 五菜单项点击全部生效；`tray=window` 物理左键打开窗口 1 个；Quit/SIGTERM 后公告删除、端口释放 |
| 截图 | 仓外 10 张 PNG，均 `1180×760`（Light/Dark 各 providers/gateway/plugins/usage/settings），5 轮巡检日志 `complete` |
| CI / Artifact | run `51897333215` success；Artifact 11,735,192 bytes；`shasum -c` 两项 OK；`codesign --verify --deep --strict` OK |

**未达/口径说明**：托盘 `ps RSS` 38.5 MiB 超过字面 25 MiB 门槛；该值包含 AppKit/NVMTL 等系统共享库 clean resident pages（`top MEM` 与 `footprint` 均 11 MB，进程 private dirty 约 11 MB）。未使用 `unsafe` 或外力强制清理共享页来伪造 RSS。新增记录见 `rust/PHASE3_GUI_REPORT.md`。

## Phase 3 本地验证记录（2026-12-26）

| 命令 | 退出码 | 结果 |
|---|---:|---|
| `cargo fmt --all --check` | 0 | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 0 error / 0 warning |
| `cargo test --workspace --locked` | 0 | **179 passed, 0 failed**（27 suites） |
| `magpie-rs inventory --root internal` | 0 | 168 packages（143 顶层 + 25 嵌套） |
| `magpie-rs parity-matrix --repo . --out rust/PARITY_MATRIX.md` | 0 | 143/143 已映射，0 未映射；P3 `1 DONE / 10 PARTIAL / 1 TODO` |
| `magpie-rs design-tokens --assets internal/gui/assets` | 0 | 533 资产 / 78 Light / 46 Dark / 216 SVG |
| `magpie-rs secret-scan --root . --path rust --path .github/workflows/rust-macos-x86_64.yml --path .gitignore` | 0 | 0 findings |
| `cargo tree -e features -p magpie-gui \| grep -i wgpu` | 1（无匹配） | 0 活跃 wgpu |
| 自有 `unsafe` / 基线以来 `*.go` 改动 | — | 0 / 0 |
| `cargo build --release --locked --target x86_64-apple-darwin -p magpie-app` | 0 | **11,210,360 bytes = 10.69 MiB** |
| `rust/packaging/macos/package_app.sh`（最终 release 本地试跑） | 0 | tar 5.4 MiB、dmg 5.9 MiB；`SHA256SUMS` 校验与 `codesign --verify --deep --strict` 通过 |

## Rust Crate 状态

| Crate | 目标阶段 | 当前状态 | Phase 0 交付 |
|---|---|---|---|
| `magpie-core` | P0 / P1 / P3 | Phase 1 配置兼容 + P3 原子写 | 346-tag `Settings` + `extra` 无损往返、providers/plugins/library/logins/caller-keys/gateway schema、`save_providers` 0600 原子写、`MAGPIE_CONFIG_DIR`、`verify_repo_state`/`scan_secrets`/`list_go_packages` |
| `magpie-storage` | P0 / P1 | Phase 1 已交付 | `filelock`、`rusqlite` WAL 账本与迁移、artifact `docs`/`totals` 对齐 Go、`write_atomic_private`（0600）、`write_safe_gitignore` |
| `magpie-gui` | P0 / P3 | Phase 3 桌面/托盘已交付（`gui` 为 `PARTIAL(P3)`） | `iced` daemon + `tiny-skia`、12 视图、9 Settings tab、托盘、SVG LRU、Window Drop、自动截图与开关窗验收钩子、系统字体/uilang/ramuse/omarchy 模块 |
| `magpie-app` | P0 / P1 / P2 / P3 | Phase 3 CLI/入口已交付 | Phase 0–2 子命令 + `gui`/`tray` + 无子命令默认托盘；隔离目录与 3425/低端口拒绝 |
| `magpie-gateway` | P1 / P2 / P3 | Phase 2 插件 hook/router + Phase 3 共享生命周期（PARTIAL） | 多协议/SSE/账号池/熔断/账本/moka 缓存/热重载；`GatewayRuntime` 统一 serve/gui/tray 启停、公告原子写、插件宿主 shutdown；Go 11/11 差分一致 |
| `magpie-plugin-protocol` | P2 | Phase 2 已交付（PARTIAL(P2)） | JSON-Lines 帧编解码、长度上限、`CreditWindow`、`abort`/`credit`、14 事件 + 未知透传、`SlotKey`、`RenewalLock`、`RpcEvent`；11 单测 |
| `magpie-plugin-bun` | P2 | Phase 2 已交付（PARTIAL(P2)） | Bun 探测、脚本物化、`tokio::process` 宿主、RPC 多路复用、credit 背压、abort、事件、空闲回收/GC/RSS 热换、`bun add/remove/update`、`plugin-providers.json`、令牌孤儿清理；11 单测 + 8 集成 + 22 插件真实冒烟 |
| `magpie-plugin-js` | P2 | Phase 2 已交付（PARTIAL(P2)） | `rquickjs 0.15` 单文件 `onRequest`/`onResponse`/`onEvent`、`Intl`/async 回落判定、`FallbackCache` 持久化、`JsEngine`；6 单测 |
| `magpie-agent` | P4 | 骨架 | `AgentKind`（Claude Code / Codex / Claude Desktop） |
| `magpie-sync` | P4 | 骨架 | `SyncBackend`（WebDAV / S3 / GitHub） |
| `magpie-web` | P4 | 骨架 | 内嵌上游 `index.html`，资产目录常量 |
| `magpie-tui` | P4 | 骨架 | `Screen` 页面枚举 |

## 已锁定架构决策

- **GUI**：iced 0.14，`default-features = false`，仅启用 `tiny-skia` / `image-without-codecs` / `svg` / `advanced` / `tokio`，PNG 由本地 `image` 的 `png` feature 提供；不启用 `wgpu`/Metal/Vulkan/WebKit。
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
| Phase 1 绿灯 | `ee8f098e3fdaae956816f7a93274dfaba9b57c1e` | ✅ success | https://github.com/kusesad-1122/magpie/actions/runs/51833137687 | `MagpieRS-x86_64`：`MagpieRS-x86_64.tar.gz` `da612a88ff053bd042724f3690a854daf54fcdc8330a14eb45415a414870067e`；`MagpieRS-x86_64.dmg` `44a7c8df876f88f2b3d9fd39fb4c1ecbb7fbba01470a14afbdd533331f992661` |
| Phase 1 收尾绿灯 | `47d864b03ca2820783487765c5c9bb70418a1dfb` | ✅ success | https://github.com/kusesad-1122/magpie/actions/runs/51839038251 | `MagpieRS-x86_64`：`MagpieRS-x86_64.tar.gz` `491ec8cf3d0da78be87a2f3dbdbb104c95c1b0c6774b99f3d18abc43ffaedf8b`；`MagpieRS-x86_64.dmg` `9be5a5c7a9b58ea5787c3fdf32fe3ecfd0edd2461caa85661b37bd4534deb490` |
| Phase 2 绿灯 | `82f2b733c6b8b7e4a46b07326d29dfbff2c63524` | ✅ success（14 步通过） | https://github.com/kusesad-1122/magpie/actions/runs/51845512767 | `MagpieRS-x86_64` artifact 7,982,672 bytes；GitHub digest `sha256:30bf3775df46b6ef4cbeef802513491a578a3a626f1fae609a7ce9e61b3e4870` |
| Phase 3 首推（门禁修复前） | `28a7932b57f7f6aeb958fefc3a54a315ff2fc7e7` | ❌ 失败：浅克隆 `git diff ...HEAD` 无 merge-base；前 8 步通过 | https://github.com/kusesad-1122/magpie/actions/runs/51896449009 | 未上传 Artifact |
| Phase 3 绿灯 | `44a1711dbecc3854c3c876043d4e5312a0031799` | ✅ success（23m18s） | https://github.com/kusesad-1122/magpie/actions/runs/51897333215 | Artifact 11,735,192 bytes，digest `sha256:001d09293bb123b68c38e75d55cb9e19b49924c3f95c00eab9605d189dfe2e42`；tar `84ed61d9a2b8a880906d19c0fe8aa3ecbfe2f12c7d426ca3c934fa8c95970820`；dmg `8be20a966d0fe4ea081d591e0a1d62060e7f89dd0701ce989719f57ee746c6b9` |
| Phase 3 最终 HEAD 绿灯 | `70ad72b42375d0d73a88c14bd10762e8178fc20b` | ✅ success（12m29s） | https://github.com/kusesad-1122/magpie/actions/runs/51899877920 | Artifact 11,733,066 bytes，digest `sha256:68cdd683d619c89935a8d4e2b7f75734a24ba5faccd91c7cb252f4d4dee67cab`；tar `ad171ba6ed576f8175705d222ec7a98ec07e81612a72a19414618eeecfb32b39`；dmg `3b3db1a2b2875f21cab14035a0c5ab9a3d73398795e39d058e0313436cfef903`（`shasum -c` 两项 OK、`codesign --verify --deep --strict` OK） |
| Phase 4 全栈绿灯 | `24725ae8d` | ✅ success（21m28s） | https://github.com/kusesad-1122/magpie/actions/runs/51922774726 | Artifact 13,931,780 bytes，digest `sha256:3ebcd52689970134083595f8bae93298fae478f36821fcfcbf3048edf254efcf`；tar `2fbda190a668bdd378d9df6057eb2b7a016bb18b6a930d768b292112ef6fb068`；dmg `138263b5bba834b12b033559c965363aa1e062f27891c62af80860bb8db47b27`（`shasum -c` 两项 OK、`codesign` OK、`phase: 4`） |
| Phase 5 最终绿灯 | `680bccea6` | ✅ success（13m30s） | https://github.com/kusesad-1122/magpie/actions/runs/51935275623 | Artifact 13,936,478 bytes，digest `sha256:9dd8e21bc0162683fdf5e5f86d234744e75bea969c7da848a4a59ff1d2aca83c`；tar `58a837330bfdf5d115cd08398a915b5dbc8eab985617f377eb33cb1fb8584451`；dmg `3c70f260f22e56a6adea7dc04b9a97efd60c609b7e08c9c6fd6e0936bc7de58e`（`shasum -c` 两项 OK、`codesign` OK、`phase: 5`） |
| Phase 6 UI 复刻绿灯 | `a61c11141` | ✅ success | https://github.com/kusesad-1122/magpie/actions/runs/51966911812 | Artifact 13,964,875 bytes，digest `sha256:59d6b7c07ca736af7df3682abacd80ac36a2d1e16a72ee76a3f69055aa15fd9e`；tar `d6880396012687ab7f687ba98fa62ee6a56de516bd5b517ee89b8361b910bacd`；dmg `6de3db607c7add4259c2e5b0d5b4d70591be57f73248ada2c3226cac7bccc85d`（`shasum -c` 两项 OK、`codesign` OK、`phase: 5`） |

> 首次 CI 实测：`macos-15-intel` 排队 12 分钟未分配 runner、`macos-latest`（macOS 26 Arm64）排队 11 分钟未分配 runner；同仓库 `ubuntu-latest` 探针即时完成，排除工作流本身问题。切换 `macos-26-intel`（GitHub 标准 x86_64 runner）后即时调度；runner 预装 Rust/Cargo 1.100.1、Clippy 0.1.100、Rustfmt，已移除 `dtolnay/rust-toolchain` 下载步骤。Artifact 校验：`shasum -a 256 -c SHA256SUMS` 通过、`codesign --verify --deep --strict` 通过、Bundle ID `com.kusesad.magpie-rs`、`LSUIElement = true`、Mach-O 64-bit x86_64、二进制 `2.2 MiB`。



> Phase 1 Artifact 校验（本地下载后）：`shasum -a 256 -c SHA256SUMS` 两项 OK、`codesign --verify --deep --strict` 通过、Bundle ID `com.kusesad.magpie-rs`、`LSUIElement = true`、`magpie-rs version` 输出 `magpie-rs 0.1.0` / `renderer: iced/tiny-skia` / `phase: 1`；`MagpieRS-x86_64.tar.gz` 3.3 MiB、`MagpieRS-x86_64.dmg` 3.8 MiB。

## 下一步（等待主脑确认后进入 Phase 4）

1. 补齐 Phase 4 后端：Agents、Sessions、Library 同步/MCP/Skills、Masking、Artifacts 预览/共享、Skydive engine/WebRTC。
2. 消化 Phase 3 `PARTIAL`：provider/group 全字段编辑、Text size 原生缩放、其余四语文案、CoreText 字体枚举、Omarchy Linux 面板、完整 ramuse 分组；实现 `h264` 截图序列编码器。
3. 处理托盘 `ps RSS` 38.5 MiB 字面门槛（当前 top MEM/footprint 11 MB）；在不用 unsafe 强清共享页的前提下给出平台可接受口径或结构性方案。
