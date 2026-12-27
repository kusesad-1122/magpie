# Phase 8：收起态修复 + 官方在线源接入 + 全页面/全弹窗 1:1 复刻报告

> 日期：2026-12-27 · 分支：`feat/rust-rewrite` · 施工基线：`3dda7b1e1` · 实现提交：`e70822f70` · 范围：严格只读对照 `internal/gui/assets/`，未修改 `*.go`、`internal/gui/assets/`、现役 App、真实配置、`3425` 或 `.breezell/`。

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
