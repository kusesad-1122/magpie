# Phase 8：收起态修复 + 官方在线源接入 + 全页面/全弹窗 1:1 复刻报告

> 日期：2026-12-27 · 分支：`feat/rust-rewrite` · 施工基线：`3dda7b1e1` · 实现提交：`e70822f70` · **Phase 8.1 收尾基线：`f4716a7d8`** · 范围：严格只读对照 `internal/gui/assets/`，未修改 `*.go`、`internal/gui/assets/`、现役 App、真实配置、`3425` 或 `.breezell/`。

## 一、M1（P0）：侧边栏收起态顶栏红绿灯避让

- 根因：`desktop.rs::topbar()` 的 `top_row.padding.left` 写死 `14.0`，收起态侧栏宽度归零后 `toggle` 与面包屑直接落在 macOS 红/黄/绿按钮下方。
- 修复：
  - `sidebar_collapsed == true` 时顶栏高度 `50.0`、`padding.top = 2.0`、`padding.left = 96.0`；内容依次为空心 `toggle-empty` 按钮（点击展开）、`#bird`（18px）、`magpie` 品牌字与面包屑，右侧保留刷新 + 搜索；
  - 展开态顶栏保持 `padding.left = 20.0`，与 `app.css:783` 对齐；
  - 新增 `assets/nav/toggle-empty.svg`（无 `st-pane` 实心填充，空心双栏框），展开态继续使用半透明左栏 `toggle.svg`（`fill-opacity=0.32`）；
  - `MAGPIE_START_COLLAPSED=1` 隔离启动钩子用于双态真机截图，不影响默认行为。
- 真机截图（隔离端口 `13425` + `/tmp/phase8-config`，保留真实 macOS 红黄绿按钮）：
  - `scratch/phase8_real_expanded.png`（1180×760）：红绿灯中心 `cy≈26.0/25.5`，侧栏 `.side-top` `toggle x0=102 / cy=26.0`、`bird x0=130`、`magpie x0=155`。
  - `scratch/phase8_real_collapsed.png`（1180×760）：红绿灯中心 `cy≈25.5–26.0`，顶栏 `toggle x0=102 / cy=25.0`、`bird x0=130`、`magpie x0=155`、面包屑 `x0=208`；全部 `x0 ≥ 92px`，与红绿灯保持 34px 以上水平间距、无重叠。
- 无头像素断言（`check_ui_align8.py` `[3c]`，Light/Dark）：收起态 `toggle x0=102 / bird x0=130 / magpie x0=155 / crumb x0=208` 全部 `≥ 92px`；`Δcy` 分别为 `-1.00 / 0.00 / -0.50 px`（均 `≤ 1.0px`）。

## 二、M2：官方在线源接入（异步 + 隔离缓存 + 离线回退）

- 统一客户端（复用约束落位）：
  - `magpie-storage/src/cache.rs`：`read_fresh_cache(cache_dir, key, ttl)`、`read_stale_cache`、`write_cache`、ETag sidecar、路径键校验；
  - `magpie-core/src/catalog.rs`：`fetch_catalog(url, cache_dir, ttl) -> Result<Catalog, FetchError>`、`CatalogClient`（超时/连接超时、TTL/ETag/304、离线回退、24 MiB 上限、紧凑字节存储避免多 MB `Value` 树）、严格主机白名单（仅官方域名 + 测试回环 `127.0.0.1`）、`fetch_bytes`、`fetch_icon`、`icon_proxy_url`、`plugin_readme_urls`；
  - `magpie-core/src/config.rs`：新增 `resolve_cache_dir` / `cache_dir`（`$MAGPIE_CONFIG_DIR/cache/`）；
  - `magpie-plugin-bun/src/lib.rs` 重导出 `CatalogClient`；`magpie-agent/src/masking.rs` 增加 `MaskingEngine::redact_for_log` / `redact_secrets` 供日志脱敏复用。
- 官方源清单（全部取自上游源码，零自造列表）：
  - 插件目录：`https://usemagpie.ai/api/plugins/tagged` → `https://raw.githubusercontent.com/magpie-community/plugins/dist/tagged.json` → `.../main/registry.json`；
  - README：`https://usemagpie.ai/api/plugins/readme?name=…` → `raw.githubusercontent.com/.../dist/readmes/%s.md`；
  - npm：`registry.npmjs.org` / 国内镜像 `registry.npmmirror.com`、`api.npmjs.org`、npm advisories bulk、`raw.githubusercontent.com/magpie-community/plugins/dist`；
  - 模型：`https://models.dev/api.json` + 本地离线回退 `internal/catalog/bundled/api.json.gz`；
  - 官方合作伙伴：`https://usemagpie.ai/api/partners` + 9 个内置预置（OpenAI/Anthropic/DeepSeek/Gemini/Kimi/Qwen/GLM/Ollama/LM Studio）；
  - 图标代理：`https://usemagpie.ai/api/icon?url=…`（仅按需懒加载，512 KiB 上限，校验 SVG/PNG/JPEG/WebP/GIF 魔数，落盘 `cache/`，不阻塞 UI）；
  - 资源库市场：内嵌只读 `internal/library/market_{servers,skills,claude,pi}.json`。
- 官方源实测（`/tmp/phase8-live-smoke/live.log`，独立 ignored 测试 `magpie-core/tests/live_catalog.rs`，缓存 `/tmp/phase8-live-smoke/cache/`）：

| 源 | HTTP | 大小 | 实测条目 | 缓存文件 |
|---|---|---|---|---|
| `usemagpie.ai/api/plugins/tagged` | 200 | 13,270,938 B | 1,229 个插件 | 13 MB |
| `raw.githubusercontent.com/magpie-community/plugins/dist/tagged.json` | 200 | 13,270,938 B | 1,229 个插件 | 13 MB |
| `models.dev/api.json` | 200 | 7,506,553 B | 330 个供应商 / 10,859 个模型 | 7.2 MB |
| `usemagpie.ai/api/partners` | 200 | 6,142 B | 9 个官方合作伙伴 | 6.0 KB |
| 二次读取 `partners`（TTL 缓存） | — | 6,142 B | `from_cache=true`，无外网请求 | — |

- GUI 接线：
  - `catalogs.rs`：紧凑类型反序列化（兼容 `summary` 本地化对象）、`CatalogState`、`filtered_plugins` / `filtered_partners`、`models_for` 模糊匹配（支持官方名称带地区后缀）、图标代理懒加载、后台 `load_catalogs`（`tokio::join!` 并发，不阻塞 UI 线程）；
  - 插件页 `发现`：真实渲染官方目录卡片（SVG 图标/首字母兜底、名称、描述、作者、版本、标签/热度/安全提示、安装、详情），`来源`/`排序`/搜索覆盖全部 1,229 条（显示前 40 条），`国内镜像` 切换强制重拉并持久化 `pluginMirror`；
  - `+ 添加供应商` 弹窗：官方合作伙伴 + 9 个内置预置 + 搜索 + 协议分段 + 地址/API Key + models.dev 自动补全模型 + 保存（真实写入 `providers.json`，密钥不打印）；
  - 资源库 `MCP 发现` 弹窗：读取 4 个内嵌官方市场（MCP 服务器/技能/Claude/Pi），支持搜索与添加；
  - 所有在线源单测使用 `127.0.0.1:0` 本地 mock HTTP，常规 `cargo test` 零外网访问。

## 三、M3：全弹窗/小窗/抽屉/浮层 1:1 复刻

- 新增 `widgets::modal_overlay`（复用约束签名）+ `ModalSpec`：遮罩 `rgba(0,0,0,.28)`、圆角 14px、`1px` 边框 + `0 24px 60px rgba(0,0,0,.32)` 与 `0 2px 8px rgba(0,0,0,.12)` 双层投影、macOS 顶栏 50px 避让；标准宽 600px、roomy 宽 660.8px（`min(max(600px,56vw),880px)`）。
- `desktop/modals.rs` 实现 20 个 `ModalKind`，覆盖任务书 14 类：全局搜索/跳转（顶栏搜索或 `⌘K`，Esc 关闭）、添加供应商、供应商详情/编辑、Agent 详情/管理/方案、新建路由组/路由组市场/导入/智能创建/排除供应商、插件详情/卸载确认、网关多协议接入（7 种格式）/API 密钥管理/最近调用、MCP 路由与发现、资源库备份/编辑、Artifacts 导入分享链接/分享服务器/预览、会话详情/回收站、脱敏原理演示/规则、用量自定义范围、设置自定义强调色/显示哪些功能、Skydive 高级、托盘快捷面板。
- 参考图与对比：
  - `scratch/phase8_ref/`：26 张主视图 + 9 张设置 tab 参考图（`hydration_report.json` 26/26 零 JS 错误、`settings_tabs_report.json` 9/9 零 JS 错误）；`phase8_ref/collapsed/` 6 张收起态参考；`phase8_ref/modals/` 17 张弹窗/面板参考（`report.json` 触发 JS 错误 0）；
  - `scratch/phase8_shots/` 26 张、`scratch/phase8_shots_collapsed/` 26 张、`scratch/phase8_modals_shots/` 40 张（20 弹窗 × Light/Dark）；
  - `scratch/phase8_compare/` 26 张主视图、`phase8_compare/collapsed/` 6 张、`phase8_compare/modals/` **16 对**并排对比图（add_provider、command_palette、new_group、group_market、agent_detail、agents_manage、masking_demo、accent_custom、mcp_discover、mcp_calls、import_artifact、share_server、backup、gateway_connect、api_keys、settings_features）。
- 3 处 Phase 7 遗留微瑕复核：Artifacts 空态居中 + 剪贴板图标、插件 `来源/排序` 右对齐、脱敏 `#bird` 缩略图均保留并通过新截图复核。

## 四、验证与交付

- 像素/截图：`scratch/phase8_check.txt` → **RESULT: ALL PASS**；主视图 26/26、收起态 6/6、弹窗 16/16；主视图导航 19/19 带 `|Δy|≤1.02px`；`.side-top` 与收起态 `x0/Δy` 断言全部 PASS；英文泄漏扫描 0。
- 门禁：`secret-scan` 154 files / 0 findings；`cargo fmt --all --check`；`cargo clippy --workspace --all-targets --locked -- -D warnings`；`cargo test --workspace --locked` **30 suites / 256 passed / 0 failed**（live 测试默认 ignored）；无 `wgpu`；零自有 `unsafe`；`src/` 非测试 `.unwrap()` 0；Go 与 `internal/gui/assets/` 0 改动；`PARITY_MATRIX.md` / `DESIGN_TOKENS.md` 重生成 diff 一致；`verify-repo --expect-branch feat/rust-rewrite` 通过。
- 隔离内存（`.tmp/phase8_mem.py`，`/tmp/phase8-config`，端口 13425/13426）：托盘 `top MEM 11M` / footprint `11 MB`；GUI 基线 `top MEM 40M` / footprint `40 MB`；弹窗 tour 峰值 `top MEM 57M`（≤80M）、VRAM delta 0、WebKit 0；Web `1804K` / footprint `1872 KB`；release 二进制 `16,036,688 bytes`（15.29 MiB ≤30 MiB）；端口已释放。
- 打包校验（`/tmp/phase8-dist`，CI 同款 `package_app.sh`）：`codesign --verify --deep --strict` OK；`shasum -c` 两项 OK；`CFBundleIdentifier=com.kusesad.magpie-rs`、`LSUIElement=true`、Mach-O x86_64、`magpie-rs 0.1.0`；tar sha256 `63294c70b38607da3aa9a197d5bdd4e0a3a2d1b81fcf713b1d80fbdca48a34c8`，dmg sha256 `5f851002740c21a6474ea449fa7f57c1a81f5c7a7e7e63e7f57a1b6c58248b48`。
- 交付物：`rust/PHASE8_OFFICIAL_SOURCES_AND_MODALS_REPORT.md`、`rust/STATUS.md`、`scratch/handoff_phase8.md`、`scratch/phase8_live_smoke.log`、`scratch/phase8_check.txt`、`scratch/phase8_real_expanded.png`、`scratch/phase8_real_collapsed.png`。

## 五、诚实差异

- 纯 CPU `iced/tiny-skia` 无 `backdrop-filter` 高斯模糊与 View Transition 动画；遮罩使用同透明度纯色并保留双层投影层次。
- 官方插件目录 1,229 条：UI 卡片渲染前 40 条，搜索/来源/排序过滤覆盖全部条目；远程 PNG/非 SVG 图标以首字母兜底，远程 SVG 图标经代理懒加载。
- 插件 `安装` 按钮当前填入安装目标并提示，未在 UI 内直接执行 Bun 包安装；上游部分内联面板（如新建路由组、脱敏演示）在 MagpieRS 中统一以模态浮层呈现；聊天页面为说明/跳转入口；托盘快捷面板提供模态预览。
- 设置其余 8 个 tab 以代表字段与说明覆盖主要分区，非 346 字段逐项编辑器。
- GitHub Actions 仍受 fork 级停用阻塞（与 Phase 7 相同）；本次推送后未生成 CI run/Artifact，本地已按 CI 同款脚本完成打包与校验。

## 六、Phase 8.1：Cross-Check 自修与 7 处弹窗实锤缺陷清零

- **实现提交**：`3b5ccece7`（已推送 `origin/feat/rust-rewrite`）。
- **5 个 Cross-Check 文件**：`magpie-core/src/catalog.rs`、`magpie-core/tests/live_catalog.rs`、`magpie-gui/src/catalogs.rs`、`magpie-gui/src/desktop.rs`、`magpie-gui/src/desktop/modals.rs`。插件详情真实调用链补齐：npm `/{package}/latest`、npm downloads、npm advisories bulk（4 MiB 上限 + 缓存/离线回退）与官方 README；`CatalogState::default` 预置内置 partners / bundled models.dev，避免异步加载前弹窗无内容。
- **P0 `add_provider.png` 空白**：根因是巡览首张弹窗截图早于首个文本/modal 渲染帧，叠加初始 `CatalogState` 未带预置列表。修复：`TourState` 增加 3 个 160ms settle tick 后才截图；`CatalogState` 默认种子化；`add_provider_modal` 按原版 `#addSheet` 重建 `< 返回已添加` + 搜索框（`查找供应商，或粘贴地址和密钥…`）+ `+ 自定义供应商` + `导入…` + **5 列网格**（官方 partners + 内置预置）+ `models.dev` 模型补全 + 接口地址/API 密钥/协议分段。
- **P0 `gateway_connect.png` curl 顺序**：提取 `build_curl_command(url, headers, body)`，固定 URL → `-H` → `-d` 顺序；代码框改为每行固定 18px 高度的容器并禁用自动换行，样例改用 ASCII 文本，杜绝行序错乱/重叠；新增顺序回归单测 `curl_helper_keeps_url_headers_payload_order`。
- **P1 弹窗修复**：`api_keys_modal` 改读真实 `caller-keys.json`（空时中文空态）；`settings_features_modal` 给开关行补 12px 右边距避免滑块被滚动条裁切；`share_server_modal` 读取真实 `share_site.json`，未配置显示 `未配置`；`agent_detail_modal` 状态翻译为 `已配置` 并移除硬编码 5 行模型映射（简洁空态）；`group_market_modal` 文案改为 `内置常用路由组模板`。
- **复用/验收设施**：`pixel_align.rs` 抽取 `region_ink_metrics` 并暴露 `image_ink_ratio` / `image_is_blank` / `screenshot_is_blank`，巡览日志记录 `blank=false/true`；新增 `magpie-app/src/quality_gate.rs::run_local_gate`（CLI `local-gate`）；新增 `magpie-core/src/package_verify.rs::verify_package_and_memory`（CLI `verify-package`）。
- **最新验证证据**：
  - `scratch/phase8_check.txt` → **RESULT: ALL PASS**；主视图 26/26、收起态 6/6、弹窗 16/16；弹窗非空白断言全部 PASS（`add_provider dark=13595 colors=2329`、`gateway_connect dark=18923 colors=1727`）；英文泄漏 0；参考图/弹窗 JS 错误 0。
  - 弹窗巡览 40 张（20 弹窗 × Light/Dark）日志全部 `blank=false`。
  - 全新缓存官方源实测 `scratch/phase8_live_smoke.log`：plugins 1229 条 / 13,270,938 B（200，非缓存）、raw dist 1229 条 / 13,270,938 B（200，非缓存）、models.dev 330 供应商 / 10,868 模型 / 7,512,759 B（200，非缓存）、partners 9 个 / 6,142 B（200，非缓存）；npm registry `/rsshub/latest` 200（`2026.12.26-9026.g2b7d0f2`，8,379 B）、npm downloads 200（34,559）、npm advisories 0、官方 README 200（6,667 B）；二次 partners `from_cache=true`。
  - 本地门禁（`local-gate --workspace .`）：`fmt` PASS、`clippy --workspace --all-targets --locked -- -D warnings` PASS、`cargo test --workspace --locked` **30 suites / 263 passed / 0 failed**、`failures: 0`；`secret-scan` **157 files / 0 findings**；`cargo tree -p magpie-gui` 无 `wgpu`；自有 `unsafe {` 0；`src/` 非测试 `.unwrap()` 0；Go 与 `internal/gui/assets/` 0 改动；`PARITY_MATRIX.md` / `DESIGN_TOKENS.md` 重生成 diff 一致；`verify-repo` 分支通过。
  - 隔离内存（`scratch/phase8_mem_out.json`，`/tmp/phase8-config`，端口 13425/13426）：托盘 `top MEM 12M` / footprint `12 MB`；GUI 基线 `top MEM 42M` / footprint `42 MB`；弹窗 tour 峰值 `top MEM 65M`（≤80M）、footprint 59 MB；VRAM delta 0、WebKit 0；Web `2056K` / footprint `2028 KB`；端口已释放。
  - `/tmp/phase8-dist` 打包校验（`verify-package --metrics /tmp/phase8_mem_out.json` 全 PASS）：identity `0.1.0` / `LSUIElement=true`、`file` = Mach-O x86_64、`codesign --verify --deep --strict` OK、`SHA256SUMS` 两项 OK、binary `16,225,808 bytes` ≤30 MiB、tray 12 MiB ≤15、GUI 65 MiB ≤80、Web 2.01 MiB ≤32、VRAM 0、WebKit 0、端口释放；tar `b1e3fd3af6ff8373ff5a785ff2e47f673da81ddbb2de0a3cf7e19578eebfe7bc`，dmg `d9467ba80e197edcd8d6aa4acc05c737609d20b85f060c13fb1138b48ab8854f`。
  - 收起态复核：Light/Dark 全部 `x0 ≥ 92px`、`Δcy ≤ 1.0px`，`toggle-empty.svg` 为空心双栏框；当前收起态为干净的 toggle + `#bird` + `magpie` + 面包屑，未额外伪造横排导航。
