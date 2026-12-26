# MagpieRS Parity Matrix

> 自动生成：`magpie-rs parity-matrix --repo . --out rust/PARITY_MATRIX.md`。
> 事实源：`internal/` 下全部 Go 包（只读；Go 原版保留为 1:1 对照）。

## 1. 盘点摘要

| 指标 | 数值 |
|---|---:|
| `internal/` 顶层子目录（子包） | 143 |
| 含非测试 `.go` 文件的包目录 | 168 |
| 非测试 `.go` 文件 | 3256 |
| 测试 `.go` 文件 | 7932 |
| 已映射顶层包 | 143 / 143 |
| 未映射顶层包 | 0 |
| 状态 `P0`（Phase 0 基线已采集） | 1 |
| 状态 `DONE(P1)`（Phase 1 已实现且有测试覆盖） | 2 |
| 状态 `PARTIAL(P1)`（Phase 1 部分实现，缺口见备注） | 9 |
| 状态 `TODO(P1)`（Phase 1 待实现） | 46 |
| 状态 `DONE(P2)`（Phase 2 已实现且有测试覆盖） | 0 |
| 状态 `PARTIAL(P2)`（Phase 2 部分实现，缺口见备注） | 5 |
| 状态 `TODO(P2)`（Phase 2 待实现） | 2 |
| 状态 `DONE(P3)`（Phase 3 已实现且有测试覆盖） | 1 |
| 状态 `PARTIAL(P3)`（Phase 3 已交付 UI/部分实现，缺口见备注） | 4 |
| 状态 `TODO(P3)`（Phase 3 待实现） | 1 |
| 状态 `DONE(P4)`（Phase 4 已实现且有测试覆盖） | 13 |
| 状态 `PARTIAL(P4)`（Phase 4 部分实现，缺口见备注） | 21 |
| 状态 `TODO(P4)`（Phase 4 待实现） | 31 |
| 状态 `N/A (non-macOS)`（非 macOS 专属平台裁剪） | 7 |
| 未归入上述桶的剩余包 | 0 |

### 状态图例

- `P0`：Phase 0 已采集基线事实或交付基础模块（详见备注），完整功能仍待对应 Phase。
- `DONE(P1)`：Phase 1 已按 1:1 实现并有单元/集成测试覆盖。
- `PARTIAL(P1)`：Phase 1 核心已实现并有测试覆盖，缺口见备注。
- `DONE(P2)` / `PARTIAL(P2)`：Phase 2 插件宿主与中间件已实现/部分实现，见备注。
- `DONE(P3)` / `PARTIAL(P3)` / `TODO(P3)`：Phase 3 原生桌面、托盘与 P3 包已实现/部分实现/待实现，见备注。
- `DONE(P4)` / `PARTIAL(P4)` / `TODO(P4)`：Phase 4 TUI / Web / Agent / 脱敏 / 同步 / macOS 生命周期状态，见备注。

- `N/A (non-macOS)`：非 macOS 平台专属包（Windows/WSL/Android/UNC/WebView2 等），按裁剪原则明确不引入。
- `TODO(P1)` / `TODO(P2)` / `TODO(P3)`：规划在早期 Phase 完成但仍有剩余缺口的项。

## 2. 阶段总览

| 阶段 | 顶层包数 | 主要 Rust crate |
|---|---:|---|
| P0 | 0 | magpie-core / magpie-storage / magpie-gui（基线工具与文档） |
| P1 | 58 | magpie-core / magpie-storage / magpie-gateway / magpie-app |
| P2 | 7 | magpie-plugin-protocol / magpie-plugin-bun / magpie-plugin-js / magpie-gateway |
| P3 | 6 | magpie-gui（iced + tiny-skia）/ magpie-app |
| P4 | 72 | magpie-agent / magpie-sync / magpie-web / magpie-tui / magpie-app |

## 3. 全量包映射（168 个包目录）

| Go 包目录 | 层级 | Import Path | `.go`（非测试/测试） | Rust crate | 阶段 | 状态 | 备注 |
|---|---|---|---:|---|---|---|---|
| `internal/access` | 顶层 | `github.com/yetone/magpie/internal/access` | 14/39 | `magpie-gateway` | P1 | PARTIAL(P1) | caller-key 鉴权 / localKey / LAN 策略与 moka 缓存已测；命名 API key 签发未移植 |
| `internal/agent` | 顶层 | `github.com/yetone/magpie/internal/agent` | 273/764 | `magpie-agent` | P4 | PARTIAL(P4) | P4: 核心 Agent 发现/隔离接线 dry-run+.bak 回滚（Claude Code/Codex/Claude Desktop）与脱敏已交付；agy/air 等长尾客户端未覆盖 |
| `internal/agentenv` | 顶层 | `github.com/yetone/magpie/internal/agentenv` | 1/2 | `magpie-agent` | P4 | PARTIAL(P4) | P4: env 变量存在性发现（env_var/env_set）已接入 Agents 页 |
| `internal/agentplug` | 顶层 | `github.com/yetone/magpie/internal/agentplug` | 1/5 | `magpie-agent` | P4 | TODO(P4) | 插件声明的 Agent 模块运行 |
| `internal/androiddns` | 顶层 | `github.com/yetone/magpie/internal/androiddns` | 4/2 | `magpie-core` | P4 | N/A (non-macOS) | 非 macOS：Android 无 /etc/resolv.conf 的解析器适配 |
| `internal/appdir` | 顶层 | `github.com/yetone/magpie/internal/appdir` | 32/22 | `magpie-core` | P1 | PARTIAL(P1) | 配置目录解析 + MAGPIE_CONFIG_DIR 隔离已测；portable/平台分支未全量移植 |
| `internal/applog` | 顶层 | `github.com/yetone/magpie/internal/applog` | 7/2 | `magpie-core` | P1 | TODO(P1) | 桌面应用日志写入文件与 stderr |
| `internal/artifact` | 顶层 | `github.com/yetone/magpie/internal/artifact` | 38/55 | `magpie-agent` | P4 | PARTIAL(P4) | P4: SQLite docs/totals 列表/预览/导出/分享/外链检测与路径穿越防护完成；在线分享发布流未接 |
| `internal/artifact/linktest` | 嵌套 | `github.com/yetone/magpie/internal/artifact/linktest` | 1/0 | `magpie-agent` | P4 | PARTIAL(P4) | 嵌套子包（随顶层映射） |
| `internal/autostart` | 顶层 | `github.com/yetone/magpie/internal/autostart` | 11/15 | `magpie-app` | P4 | DONE(P4) | P4: launchd plist 生成、ProgramArguments/MAGPIE_CONFIG_DIR 保留与 plutil -lint（仅写临时目录） |
| `internal/awake` | 顶层 | `github.com/yetone/magpie/internal/awake` | 9/8 | `magpie-app` | P4 | DONE(P4) | P4: 零 unsafe caffeinate -i -w 子进程拉起、释放与 Drop 回收（附生命周期单测） |
| `internal/backup` | 顶层 | `github.com/yetone/magpie/internal/backup` | 6/32 | `magpie-app` | P4 | DONE(P4) | P4: 配置快照备份、SHA-256 校验、差异对比与原子恢复 |
| `internal/bark` | 顶层 | `github.com/yetone/magpie/internal/bark` | 1/2 | `magpie-app` | P4 | TODO(P4) | iOS Bark 推送通知 |
| `internal/beat` | 顶层 | `github.com/yetone/magpie/internal/beat` | 1/2 | `magpie-core` | P1 | TODO(P1) | 周期任务对齐时钟节拍 |
| `internal/bridgesid` | 顶层 | `github.com/yetone/magpie/internal/bridgesid` | 1/2 | `magpie-agent` | P4 | TODO(P4) | Claude 订阅桥会话 ID 识别 |
| `internal/browserext` | 顶层 | `github.com/yetone/magpie/internal/browserext` | 1/6 | `magpie-web` | P4 | PARTIAL(P4) | P4: /api/browserext/ping 本地协议骨架（严格 Host/Origin/CSRF 与鉴权）；完整扩展消息桥未接 |
| `internal/browsermcp` | 顶层 | `github.com/yetone/magpie/internal/browsermcp` | 3/4 | `magpie-agent` | P4 | TODO(P4) | 浏览器 MCP stdio 服务器 |
| `internal/budget` | 顶层 | `github.com/yetone/magpie/internal/budget` | 2/13 | `magpie-gateway` | P1 | PARTIAL(P1) | ledger 预扣/释放 QuotaGuard 已测；窗口统计与 key 上限部分实现 |
| `internal/capre` | 顶层 | `github.com/yetone/magpie/internal/capre` | 1/2 | `magpie-core` | P1 | TODO(P1) | 有界长度正则编译辅助 |
| `internal/catalog` | 顶层 | `github.com/yetone/magpie/internal/catalog` | 39/90 | `magpie-core` | P1 | TODO(P1) | 供应商/模型目录 |
| `internal/ccswitchlink` | 顶层 | `github.com/yetone/magpie/internal/ccswitchlink` | 5/4 | `magpie-app` | P4 | DONE(P4) | P4: magpie:// URL scheme 解析（拒绝 userinfo/控制字符/路径穿越） |
| `internal/chatpush` | 顶层 | `github.com/yetone/magpie/internal/chatpush` | 1/2 | `magpie-app` | P4 | TODO(P4) | Telegram/Discord 告警推送 |
| `internal/claudecode` | 顶层 | `github.com/yetone/magpie/internal/claudecode` | 6/7 | `magpie-agent` | P4 | PARTIAL(P4) | P4: Claude Code 配置发现与 settings.json 环境接线（隔离 root，dry-run/.bak）完成；自动下载未接 |
| `internal/claudelock` | 顶层 | `github.com/yetone/magpie/internal/claudelock` | 1/0 | `magpie-storage` | P4 | PARTIAL(P4) | 文件锁原语（filelock）已交付；Claude mkdir 锁跨语言协议细节按文件锁等价实现 |
| `internal/claudemem` | 顶层 | `github.com/yetone/magpie/internal/claudemem` | 2/1 | `magpie-agent` | P4 | PARTIAL(P4) | P4: 会话与记忆目录扫描/脱敏读取（sessions 模块） |
| `internal/claudeseal` | 顶层 | `github.com/yetone/magpie/internal/claudeseal` | 1/0 | `magpie-gateway` | P1 | TODO(P1) | Claude 签名思考块透传 |
| `internal/claudetui` | 顶层 | `github.com/yetone/magpie/internal/claudetui` | 11/18 | `magpie-tui` | P4 | TODO(P4) | Claude 终端 UI 集成 |
| `internal/cli` | 顶层 | `github.com/yetone/magpie/internal/cli` | 99/272 | `magpie-app` | P1 | PARTIAL(P1) | serve/status/models/config validate|diff/caller-key list 已测；其余子命令待 P4 |
| `internal/clientapp` | 顶层 | `github.com/yetone/magpie/internal/clientapp` | 9/6 | `magpie-agent` | P4 | PARTIAL(P4) | P4: 客户端应用配置路径解析与隔离根校验 |
| `internal/coderun` | 顶层 | `github.com/yetone/magpie/internal/coderun` | 2/1 | `magpie-agent` | P4 | TODO(P4) | 编码 Agent 执行器 |
| `internal/codexcat` | 顶层 | `github.com/yetone/magpie/internal/codexcat` | 5/33 | `magpie-gateway` | P1 | TODO(P1) | Codex 模型目录与能力表 |
| `internal/codexrelay` | 顶层 | `github.com/yetone/magpie/internal/codexrelay` | 3/1 | `magpie-gateway` | P1 | TODO(P1) | Codex 协议中继 |
| `internal/codexsummary` | 顶层 | `github.com/yetone/magpie/internal/codexsummary` | 1/2 | `magpie-gateway` | P1 | TODO(P1) | Codex 会话压缩响应 |
| `internal/conptypair` | 顶层 | `github.com/yetone/magpie/internal/conptypair` | 3/3 | `magpie-core` | P4 | N/A (non-macOS) | 非 macOS：Windows 控制台字符宽度配对 |
| `internal/daemon` | 顶层 | `github.com/yetone/magpie/internal/daemon` | 3/1 | `magpie-app` | P4 | DONE(P4) | P4: 无窗口托盘 daemon（tray 子命令）与共享 GatewayRuntime 生命周期；launchd 受控拉起 |
| `internal/davsync` | 顶层 | `github.com/yetone/magpie/internal/davsync` | 23/92 | `magpie-sync` | P4 | PARTIAL(P4) | P4: WebDAV PUT/GET/PROPFIND/MKCOL、S3 SigV4 GET/PUT/LIST、GitHub REST 与哈希清单冲突同步（本地 mock 测试）；坚果云/Google Drive 等具体厂商特例未逐一适配 |
| `internal/dayzone` | 顶层 | `github.com/yetone/magpie/internal/dayzone` | 1/2 | `magpie-core` | P1 | TODO(P1) | 自定义日起点的时区 |
| `internal/desktopdir` | 顶层 | `github.com/yetone/magpie/internal/desktopdir` | 1/2 | `magpie-agent` | P4 | PARTIAL(P4) | P4: Claude Desktop 配置相对路径（Library/Application Support/Claude）隔离解析 |
| `internal/desktopiso` | 顶层 | `github.com/yetone/magpie/internal/desktopiso` | 1/2 | `magpie-agent` | P4 | TODO(P4) | Claude Desktop 隔离启动 App |
| `internal/dirent` | 顶层 | `github.com/yetone/magpie/internal/dirent` | 9/8 | `magpie-core` | P1 | TODO(P1) | 目录项判定（含符号链接） |
| `internal/duplex` | 顶层 | `github.com/yetone/magpie/internal/duplex` | 1/1 | `magpie-gateway` | P1 | TODO(P1) | 反向代理双向请求透传 |
| `internal/edit` | 顶层 | `github.com/yetone/magpie/internal/edit` | 19/62 | `magpie-agent` | P4 | TODO(P4) | 配置文件与文本编辑辅助 |
| `internal/egress` | 顶层 | `github.com/yetone/magpie/internal/egress` | 2/3 | `magpie-core` | P1 | TODO(P1) | 本机出口与代理探测 |
| `internal/farend` | 顶层 | `github.com/yetone/magpie/internal/farend` | 2/1 | `magpie-core` | P1 | TODO(P1) | Unix socket 对端进程识别 |
| `internal/fasttools` | 顶层 | `github.com/yetone/magpie/internal/fasttools` | 10/3 | `magpie-gateway` | P1 | TODO(P1) | 网关内置快速工具 |
| `internal/filelock` | 顶层 | `github.com/yetone/magpie/internal/filelock` | 3/2 | `magpie-storage` | P1 | DONE(P1) | 跨进程文件锁 |
| `internal/filememo` | 顶层 | `github.com/yetone/magpie/internal/filememo` | 4/10 | `magpie-storage` | P1 | TODO(P1) | 按文件 mtime 缓存的解析结果 |
| `internal/fonts` | 顶层 | `github.com/yetone/magpie/internal/fonts` | 5/4 | `magpie-gui` | P4 | PARTIAL(P4) | 系统字体校验与栈已完成；CoreText 全量已装字体枚举仍未接 |
| `internal/fx` | 顶层 | `github.com/yetone/magpie/internal/fx` | 1/2 | `magpie-core` | P1 | TODO(P1) | 美元/人民币汇率 |
| `internal/gateway` | 顶层 | `github.com/yetone/magpie/internal/gateway` | 656/2281 | `magpie-gateway` | P1 | PARTIAL(P1) | 多协议/SSE/账号池/熔断/账本/moka 缓存已测并通过 Go 11/11 差分；插件钩子为 Noop |
| `internal/gatewaymode` | 顶层 | `github.com/yetone/magpie/internal/gatewaymode` | 1/2 | `magpie-gateway` | P1 | TODO(P1) | 局域网网关模式判定 |
| `internal/ghtoken` | 顶层 | `github.com/yetone/magpie/internal/ghtoken` | 1/2 | `magpie-sync` | P4 | PARTIAL(P4) | P4: GitHub token 环境变量注入与 Bearer 认证（不落盘）；多账号 token 轮换未接 |
| `internal/gitaddr` | 顶层 | `github.com/yetone/magpie/internal/gitaddr` | 1/2 | `magpie-core` | P1 | TODO(P1) | Git 地址 user 段解析 |
| `internal/gitrepo` | 顶层 | `github.com/yetone/magpie/internal/gitrepo` | 3/4 | `magpie-core` | P1 | P0 | Phase 0: verify_repo_state（branch/HEAD/remotes）；其余 Phase 1 |
| `internal/gitrepo/repotest` | 嵌套 | `github.com/yetone/magpie/internal/gitrepo/repotest` | 1/0 | `magpie-core` | P1 | P0 | 嵌套子包（随顶层映射） |
| `internal/groupshare` | 顶层 | `github.com/yetone/magpie/internal/groupshare` | 3/5 | `magpie-gateway` | P1 | TODO(P1) | 供应商分组共享 |
| `internal/gui` | 顶层 | `github.com/yetone/magpie/internal/gui` | 291/828 | `magpie-gui` | P3 | PARTIAL(P3) | iced daemon + tiny-skia、12 视图、Settings、托盘、SVG LRU 与关窗 Drop 已测；逐像素差异与头像描边细节待后续打磨 |
| `internal/gui/genpurposes` | 嵌套 | `github.com/yetone/magpie/internal/gui/genpurposes` | 1/0 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/gui/windowshape` | 嵌套 | `github.com/yetone/magpie/internal/gui/windowshape` | 2/0 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/gwbudget` | 顶层 | `github.com/yetone/magpie/internal/gwbudget` | 1/0 | `magpie-gateway` | P1 | TODO(P1) | 网关额度插件挂载点 |
| `internal/gwmw` | 顶层 | `github.com/yetone/magpie/internal/gwmw` | 1/2 | `magpie-gateway` | P2 | PARTIAL(P2) | 插件网关 hook/router 挂载点已接入；其余挂载点待补 |
| `internal/gwtool` | 顶层 | `github.com/yetone/magpie/internal/gwtool` | 1/0 | `magpie-gateway` | P2 | TODO(P2) | 网关内置工具插件挂载点 |
| `internal/h264` | 顶层 | `github.com/yetone/magpie/internal/h264` | 4/2 | `magpie-gui` | P3 | TODO(P3) | 截图序列 Constrained Baseline H.264/MP4 编码器（非解码器），尚未移植 |
| `internal/handoff` | 顶层 | `github.com/yetone/magpie/internal/handoff` | 5/4 | `magpie-gateway` | P1 | TODO(P1) | 更新重启时监听 socket 交接 |
| `internal/helperexe` | 顶层 | `github.com/yetone/magpie/internal/helperexe` | 6/3 | `magpie-app` | P4 | TODO(P4) | 内嵌 helper 可执行文件 |
| `internal/helperexe/cmd` | 嵌套 | `github.com/yetone/magpie/internal/helperexe/cmd` | 1/0 | `magpie-app` | P4 | TODO(P4) | 嵌套子包（随顶层映射） |
| `internal/iconproxy` | 顶层 | `github.com/yetone/magpie/internal/iconproxy` | 1/2 | `magpie-core` | P1 | TODO(P1) | 远程图标代理地址映射 |
| `internal/imagemcp` | 顶层 | `github.com/yetone/magpie/internal/imagemcp` | 2/8 | `magpie-agent` | P4 | TODO(P4) | 图像生成 MCP stdio 服务器 |
| `internal/imgmask` | 顶层 | `github.com/yetone/magpie/internal/imgmask` | 6/8 | `magpie-core` | P4 | TODO(P4) | 图片文字脱敏（PP-OCR） |
| `internal/jsascii` | 顶层 | `github.com/yetone/magpie/internal/jsascii` | 1/2 | `magpie-web` | P4 | TODO(P4) | 发布版 ASCII-only 脚本打包 |
| `internal/jsmod` | 顶层 | `github.com/yetone/magpie/internal/jsmod` | 1/0 | `magpie-plugin-js` | P2 | PARTIAL(P2) | rquickjs onRequest/onEvent/onResponse + Intl/async 回落持久化已测；完整 moejs 编译特性部分实现 |
| `internal/jsonread` | 顶层 | `github.com/yetone/magpie/internal/jsonread` | 1/2 | `magpie-core` | P1 | TODO(P1) | 流式 JSON 读取 |
| `internal/kirocrew` | 顶层 | `github.com/yetone/magpie/internal/kirocrew` | 2/2 | `magpie-agent` | P4 | TODO(P4) | Kiro Crew 本地格式读取 |
| `internal/labels` | 顶层 | `github.com/yetone/magpie/internal/labels` | 1/2 | `magpie-core` | P1 | TODO(P1) | 会话标签持久化 |
| `internal/lastgood` | 顶层 | `github.com/yetone/magpie/internal/lastgood` | 1/3 | `magpie-storage` | P1 | TODO(P1) | 状态文件最后可用版本回退 |
| `internal/lazy` | 顶层 | `github.com/yetone/magpie/internal/lazy` | 1/4 | `magpie-core` | P1 | TODO(P1) | 一次性惰性初始化 |
| `internal/lazyre` | 顶层 | `github.com/yetone/magpie/internal/lazyre` | 2/3 | `magpie-core` | P1 | TODO(P1) | 惰性正则编译 |
| `internal/lazyre/lazyretest` | 嵌套 | `github.com/yetone/magpie/internal/lazyre/lazyretest` | 1/0 | `magpie-core` | P1 | TODO(P1) | 嵌套子包（随顶层映射） |
| `internal/libc` | 顶层 | `github.com/yetone/magpie/internal/libc` | 1/2 | `magpie-core` | P1 | TODO(P1) | Linux glibc/musl 判定 |
| `internal/library` | 顶层 | `github.com/yetone/magpie/internal/library` | 205/411 | `magpie-agent` | P4 | PARTIAL(P4) | P4: library.json 分类计数 + SKILL.md 扫描 + MCP 清单（敏感 env/URL 凭据不落 UI）已交付；双向写回未做 |
| `internal/libshare` | 顶层 | `github.com/yetone/magpie/internal/libshare` | 2/2 | `magpie-agent` | P4 | TODO(P4) | Library 共享条目 |
| `internal/mailbox` | 顶层 | `github.com/yetone/magpie/internal/mailbox` | 1/2 | `magpie-agent` | P4 | TODO(P4) | 本机 Agent 间消息通道 |
| `internal/masking` | 顶层 | `github.com/yetone/magpie/internal/masking` | 3/10 | `magpie-agent` | P4 | PARTIAL(P4) | P4: 密钥/邮箱/手机号/自定义正则脱敏+确定性占位符无损还原已接入网关并单测；本地语义模型分类与图片打码未接 |
| `internal/maskrec` | 顶层 | `github.com/yetone/magpie/internal/maskrec` | 4/8 | `magpie-agent` | P4 | TODO(P4) | 脱敏命中记录 |
| `internal/mcpauth` | 顶层 | `github.com/yetone/magpie/internal/mcpauth` | 1/13 | `magpie-agent` | P4 | TODO(P4) | 远程 MCP OAuth 登录 |
| `internal/mcpauth/mcpauthtest` | 嵌套 | `github.com/yetone/magpie/internal/mcpauth/mcpauthtest` | 1/0 | `magpie-agent` | P4 | TODO(P4) | 嵌套子包（随顶层映射） |
| `internal/memdistill` | 顶层 | `github.com/yetone/magpie/internal/memdistill` | 4/13 | `magpie-agent` | P4 | TODO(P4) | 记忆蒸馏 |
| `internal/memembed` | 顶层 | `github.com/yetone/magpie/internal/memembed` | 2/1 | `magpie-agent` | P4 | TODO(P4) | 记忆向量检索（ONNX int8） |
| `internal/memory` | 顶层 | `github.com/yetone/magpie/internal/memory` | 13/19 | `magpie-agent` | P4 | TODO(P4) | Memory 页面数据与导入 |
| `internal/middleware` | 顶层 | `github.com/yetone/magpie/internal/middleware` | 5/8 | `magpie-gateway` | P2 | PARTIAL(P2) | GatewayHook/PluginRouter/JsMiddlewareHook 已接入；完整中间件管线部分实现 |
| `internal/mtls` | 顶层 | `github.com/yetone/magpie/internal/mtls` | 2/3 | `magpie-core` | P1 | TODO(P1) | 客户端证书与 TLS 配置 |
| `internal/netfs` | 顶层 | `github.com/yetone/magpie/internal/netfs` | 2/2 | `magpie-core` | P1 | TODO(P1) | 网络文件系统检测（NFS/SMB） |
| `internal/netguard` | 顶层 | `github.com/yetone/magpie/internal/netguard` | 2/4 | `magpie-core` | P1 | TODO(P1) | 出站请求地址防护 |
| `internal/netproxy` | 顶层 | `github.com/yetone/magpie/internal/netproxy` | 27/38 | `magpie-gateway` | P1 | TODO(P1) | 上游代理池与 SOCKS/HTTP 代理 |
| `internal/netproxy/sshtest` | 嵌套 | `github.com/yetone/magpie/internal/netproxy/sshtest` | 1/0 | `magpie-gateway` | P1 | TODO(P1) | 嵌套子包（随顶层映射） |
| `internal/notices` | 顶层 | `github.com/yetone/magpie/internal/notices` | 1/0 | `magpie-app` | P4 | TODO(P4) | THIRD_PARTY_NOTICES 内嵌 |
| `internal/oidc` | 顶层 | `github.com/yetone/magpie/internal/oidc` | 2/1 | `magpie-gateway` | P1 | TODO(P1) | CI OIDC token 换短期网关 key |
| `internal/oidc/oidctest` | 嵌套 | `github.com/yetone/magpie/internal/oidc/oidctest` | 1/1 | `magpie-gateway` | P1 | TODO(P1) | 嵌套子包（随顶层映射） |
| `internal/omarchy` | 顶层 | `github.com/yetone/magpie/internal/omarchy` | 5/6 | `magpie-gui` | P3 | PARTIAL(P3) | 检测、MAGPIE_OMARCHY 覆盖与 colors/shell 片段解析已测；Linux 面板集成待补 |
| `internal/onep` | 顶层 | `github.com/yetone/magpie/internal/onep` | 1/1 | `magpie-app` | P4 | TODO(P4) | helper 启动顺序协调 |
| `internal/otlp` | 顶层 | `github.com/yetone/magpie/internal/otlp` | 5/9 | `magpie-app` | P4 | TODO(P4) | OpenTelemetry 上报 |
| `internal/pii` | 顶层 | `github.com/yetone/magpie/internal/pii` | 22/34 | `magpie-agent` | P4 | TODO(P4) | PII 检测与本地 CoreML/ONNX 模型 |
| `internal/pii/guard` | 嵌套 | `github.com/yetone/magpie/internal/pii/guard` | 14/17 | `magpie-agent` | P4 | TODO(P4) | 嵌套子包（随顶层映射） |
| `internal/pii/guard/coreml` | 嵌套 | `github.com/yetone/magpie/internal/pii/guard/coreml` | 3/3 | `magpie-agent` | P4 | TODO(P4) | 嵌套子包（随顶层映射） |
| `internal/pii/guard/levelzero` | 嵌套 | `github.com/yetone/magpie/internal/pii/guard/levelzero` | 6/4 | `magpie-agent` | P4 | TODO(P4) | 嵌套子包（随顶层映射） |
| `internal/plugin` | 顶层 | `github.com/yetone/magpie/internal/plugin` | 59/223 | `magpie-plugin-bun` | P2 | PARTIAL(P2) | Phase 2: JSON-Lines 协议/Bun 宿主托管/rquickjs 回落/插件包管理/22 插件冒烟通过；目录与认证流程待补 |
| `internal/pluginrt` | 顶层 | `github.com/yetone/magpie/internal/pluginrt` | 3/4 | `magpie-plugin-protocol` | P2 | PARTIAL(P2) | JSON-Lines 帧/credit/abort/14 事件/槽位类型已测；Go 全部 schema 点部分覆盖 |
| `internal/ppocr` | 顶层 | `github.com/yetone/magpie/internal/ppocr` | 9/4 | `magpie-core` | P4 | TODO(P4) | 本地 PP-OCR 文字识别 |
| `internal/presence` | 顶层 | `github.com/yetone/magpie/internal/presence` | 3/3 | `magpie-app` | P4 | TODO(P4) | 单实例存在性检测 |
| `internal/probelog` | 顶层 | `github.com/yetone/magpie/internal/probelog` | 1/2 | `magpie-gateway` | P1 | TODO(P1) | 供应商探测请求日志 |
| `internal/proc` | 顶层 | `github.com/yetone/magpie/internal/proc` | 106/63 | `magpie-core` | P1 | TODO(P1) | 进程管理工具 |
| `internal/proc/bare` | 嵌套 | `github.com/yetone/magpie/internal/proc/bare` | 3/2 | `magpie-core` | P1 | TODO(P1) | 嵌套子包（随顶层映射） |
| `internal/profile` | 顶层 | `github.com/yetone/magpie/internal/profile` | 2/10 | `magpie-core` | P1 | TODO(P1) | 配置档案（profile）读写 |
| `internal/provider` | 顶层 | `github.com/yetone/magpie/internal/provider` | 502/1153 | `magpie-gateway` | P1 | PARTIAL(P1) | providers.json 173+54 字段 schema、模型匹配与账号池已测；部分厂商适配器未移植 |
| `internal/qoder` | 顶层 | `github.com/yetone/magpie/internal/qoder` | 1/0 | `magpie-plugin-bun` | P2 | TODO(P2) | Qoder 内置账号迁移到插件 |
| `internal/ramuse` | 顶层 | `github.com/yetone/magpie/internal/ramuse` | 1/2 | `magpie-gui` | P3 | PARTIAL(P3) | ps/top/footprint 解析与实时 RSS 采样已测；Go 运行时按包 heap breakdown 无安全等价 API |
| `internal/redact` | 顶层 | `github.com/yetone/magpie/internal/redact` | 43/126 | `magpie-agent` | P4 | PARTIAL(P4) | P4: 确定性占位符脱敏与响应还原引擎（roundtrip 与误伤边界单测）；zhdict/bip39 全量词库和 shape/NN 分类器未移植 |
| `internal/rosetta` | 顶层 | `github.com/yetone/magpie/internal/rosetta` | 2/0 | `magpie-core` | P1 | TODO(P1) | Rosetta 运行判定 |
| `internal/routes` | 顶层 | `github.com/yetone/magpie/internal/routes` | 5/14 | `magpie-gateway` | P1 | PARTIAL(P1) | 模型→provider 前缀/通配匹配与故障转移已测；完整路由表部分实现 |
| `internal/sessions` | 顶层 | `github.com/yetone/magpie/internal/sessions` | 177/330 | `magpie-agent` | P4 | PARTIAL(P4) | P4: 隔离目录会话检索、过滤、预览与详情（防路径穿越）已接 GUI；回收站恢复未做 |
| `internal/settings` | 顶层 | `github.com/yetone/magpie/internal/settings` | 19/64 | `magpie-core` | P1 | PARTIAL(P1) | 346-tag Settings + extra 无损往返与 0600 原子写已测；热重载/事件未移植 |
| `internal/settingsapi` | 顶层 | `github.com/yetone/magpie/internal/settingsapi` | 1/3 | `magpie-web` | P4 | DONE(P4) | P4: GET/POST /api/settings 无损保留 346+ 字段、未知字段与密钥，字段级 422 校验（tower 集成测试） |
| `internal/settingsmcp` | 顶层 | `github.com/yetone/magpie/internal/settingsmcp` | 1/1 | `magpie-agent` | P4 | TODO(P4) | settings MCP stdio 服务器 |
| `internal/shortcut` | 顶层 | `github.com/yetone/magpie/internal/shortcut` | 3/4 | `magpie-gui` | P4 | N/A (non-macOS) | 非 macOS：Windows `.lnk` 快捷方式处理 |
| `internal/signinpage` | 顶层 | `github.com/yetone/magpie/internal/signinpage` | 1/2 | `magpie-web` | P4 | DONE(P4) | P4: 静态 sign-in 落地页（严格 CSP、no-referrer、X-Frame-Options DENY） |
| `internal/sigv4` | 顶层 | `github.com/yetone/magpie/internal/sigv4` | 1/2 | `magpie-sync` | P4 | DONE(P4) | P4: AWS SigV4 手写签名（官方 SigV4 测试套件 + S3 文档 + Bedrock 向量 18 例全过） |
| `internal/skillscan` | 顶层 | `github.com/yetone/magpie/internal/skillscan` | 8/12 | `magpie-agent` | P4 | DONE(P4) | P4: SKILL.md 递归扫描、frontmatter name/description 解析与分组，附单测 |
| `internal/skydive` | 顶层 | `github.com/yetone/magpie/internal/skydive` | 22/22 | `magpie-gui` | P3 | PARTIAL(P3) | P3: Skydive 页面、权限卡与选项骨架；独立引擎/WebRTC/权限自动化属 P4 |
| `internal/skydive/app` | 嵌套 | `github.com/yetone/magpie/internal/skydive/app` | 1/0 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/bridge` | 嵌套 | `github.com/yetone/magpie/internal/skydive/bridge` | 6/9 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/driver` | 嵌套 | `github.com/yetone/magpie/internal/skydive/driver` | 2/3 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/ear` | 嵌套 | `github.com/yetone/magpie/internal/skydive/ear` | 2/3 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/live` | 嵌套 | `github.com/yetone/magpie/internal/skydive/live` | 3/3 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/memory` | 嵌套 | `github.com/yetone/magpie/internal/skydive/memory` | 4/3 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/record` | 嵌套 | `github.com/yetone/magpie/internal/skydive/record` | 1/2 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/relay` | 嵌套 | `github.com/yetone/magpie/internal/skydive/relay` | 1/3 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/skydive/turn` | 嵌套 | `github.com/yetone/magpie/internal/skydive/turn` | 1/2 | `magpie-gui` | P3 | PARTIAL(P3) | 嵌套子包（随顶层映射） |
| `internal/source` | 顶层 | `github.com/yetone/magpie/internal/source` | 1/2 | `magpie-core` | P1 | TODO(P1) | 下载源与镜像回退 |
| `internal/sqlitedb` | 顶层 | `github.com/yetone/magpie/internal/sqlitedb` | 2/2 | `magpie-storage` | P1 | DONE(P1) | rusqlite WAL + busy_timeout + 同步模式封装已测（替代 modernc.org/sqlite） |
| `internal/stall` | 顶层 | `github.com/yetone/magpie/internal/stall` | 1/2 | `magpie-core` | P1 | TODO(P1) | 下载停滞检测 |
| `internal/stats` | 顶层 | `github.com/yetone/magpie/internal/stats` | 3/3 | `magpie-gateway` | P1 | TODO(P1) | 网关统计聚合 |
| `internal/steady` | 顶层 | `github.com/yetone/magpie/internal/steady` | 1/5 | `magpie-app` | P4 | DONE(P4) | P4: 原子换目录/原子写文件与并发读一致性单测（不伪造线上稳态切换） |
| `internal/termsafe` | 顶层 | `github.com/yetone/magpie/internal/termsafe` | 1/2 | `magpie-tui` | P4 | DONE(P4) | P4: termsafe ANSI/CSI/OSC/C0/C1 终端注入净化（含 termfmt 单行折叠）与单测 |
| `internal/termsafe/termfmt` | 嵌套 | `github.com/yetone/magpie/internal/termsafe/termfmt` | 1/1 | `magpie-tui` | P4 | DONE(P4) | 嵌套子包（随顶层映射） |
| `internal/testenv` | 顶层 | `github.com/yetone/magpie/internal/testenv` | 15/12 | `magpie-core` | P1 | TODO(P1) | 测试环境隔离辅助 |
| `internal/textlang` | 顶层 | `github.com/yetone/magpie/internal/textlang` | 2/2 | `magpie-core` | P1 | TODO(P1) | 文本语言识别 |
| `internal/tooldefaults` | 顶层 | `github.com/yetone/magpie/internal/tooldefaults` | 1/2 | `magpie-agent` | P4 | TODO(P4) | MCP 工具默认参数 |
| `internal/tui` | 顶层 | `github.com/yetone/magpie/internal/tui` | 12/38 | `magpie-tui` | P4 | PARTIAL(P4) | P4: ratatui 0.30 + crossterm 0.29 状态总览/Providers/Groups/Usage/Logs 与快捷键，TestBackend 单测；Bubble Tea 全部二级弹窗未逐一复刻 |
| `internal/tuidrive` | 顶层 | `github.com/yetone/magpie/internal/tuidrive` | 13/15 | `magpie-tui` | P4 | PARTIAL(P4) | P4: TuiState 纯状态机按键驱动（Tab/方向// 搜索/q/r/g）不依赖 TTY，附单测 |
| `internal/tuihelper` | 顶层 | `github.com/yetone/magpie/internal/tuihelper` | 2/8 | `magpie-tui` | P4 | PARTIAL(P4) | P4: 表格/卡片/标签辅助渲染组件 |
| `internal/tuitools` | 顶层 | `github.com/yetone/magpie/internal/tuitools` | 5/7 | `magpie-tui` | P4 | PARTIAL(P4) | P4: 搜索过滤、行高亮、分页偏移、条形用量渲染工具函数 |
| `internal/tune` | 顶层 | `github.com/yetone/magpie/internal/tune` | 1/3 | `magpie-core` | P4 | TODO(P4) | 基于使用记录的参数调优 |
| `internal/uilang` | 顶层 | `github.com/yetone/magpie/internal/uilang` | 4/2 | `magpie-gui` | P3 | DONE(P3) | Pick/环境变量/AppleLanguages 解析与 zh/en 文案已测；其余支持语言的桌面译文归 GUI 后续补齐 |
| `internal/uncpath` | 顶层 | `github.com/yetone/magpie/internal/uncpath` | 1/2 | `magpie-core` | P4 | N/A (non-macOS) | 非 macOS：Windows UNC 路径处理 |
| `internal/uninstall` | 顶层 | `github.com/yetone/magpie/internal/uninstall` | 6/3 | `magpie-app` | P4 | DONE(P4) | P4: 卸载干跑计划输出（仅输出步骤，从不执行删除） |
| `internal/update` | 顶层 | `github.com/yetone/magpie/internal/update` | 48/67 | `magpie-app` | P4 | PARTIAL(P4) | P4: 更新契约与 SHA-256 校验、干跑计划（禁止在线自更新覆盖现役 App）；在线下载器刻意不启用 |
| `internal/update/delta` | 嵌套 | `github.com/yetone/magpie/internal/update/delta` | 1/2 | `magpie-app` | P4 | PARTIAL(P4) | 嵌套子包（随顶层映射） |
| `internal/update/launcher` | 嵌套 | `github.com/yetone/magpie/internal/update/launcher` | 3/2 | `magpie-app` | P4 | PARTIAL(P4) | 嵌套子包（随顶层映射） |
| `internal/upstream` | 顶层 | `github.com/yetone/magpie/internal/upstream` | 1/2 | `magpie-gateway` | P1 | TODO(P1) | 供应商状态页探测 |
| `internal/urlmemo` | 顶层 | `github.com/yetone/magpie/internal/urlmemo` | 1/4 | `magpie-core` | P1 | TODO(P1) | URL 解析缓存 |
| `internal/usage` | 顶层 | `github.com/yetone/magpie/internal/usage` | 93/241 | `magpie-gateway` | P1 | PARTIAL(P1) | TokenUsage 解析、SSE usage 统计与 SQLite 账本层已测；网关当前结算在内存 ledger，历史聚合/计费待补 |
| `internal/usageapi` | 顶层 | `github.com/yetone/magpie/internal/usageapi` | 9/19 | `magpie-web` | P4 | DONE(P4) | P4: GET /api/usage 基于 SQLite usage_records 聚合（24h/7d/30d/all + CSV 导出） |
| `internal/videoread` | 顶层 | `github.com/yetone/magpie/internal/videoread` | 12/6 | `magpie-core` | P4 | TODO(P4) | 视频内容读取 |
| `internal/webview2env` | 顶层 | `github.com/yetone/magpie/internal/webview2env` | 1/0 | `magpie-gui` | P4 | N/A (non-macOS) | 非 macOS：Windows WebView2 环境检测；macOS 用原生 iced 不依赖 WebView2 |
| `internal/winarm` | 顶层 | `github.com/yetone/magpie/internal/winarm` | 3/2 | `magpie-core` | P4 | N/A (non-macOS) | 非 macOS：Windows ARM64 检测 |
| `internal/wslrun` | 顶层 | `github.com/yetone/magpie/internal/wslrun` | 1/4 | `magpie-core` | P4 | N/A (non-macOS) | 非 macOS：WSL 进程启动器 |
| `internal/zipzstd` | 顶层 | `github.com/yetone/magpie/internal/zipzstd` | 1/1 | `magpie-core` | P1 | TODO(P1) | Zstandard zip method 93 读写 |
| `internal/zstdidle` | 顶层 | `github.com/yetone/magpie/internal/zstdidle` | 1/2 | `magpie-storage` | P1 | TODO(P1) | zstd 编码器空闲回收 |

## 4. Rust Crate 职责

| Crate | 职责 | 交付阶段 |
|---|---|---|
| `magpie-core` | 配置 schema、模型、错误枚举、仓库/清单/秘密扫描等共享基础 | P0 / P1 |
| `magpie-storage` | 原子文件写入、文件锁、rusqlite WAL、备份与 last-good 状态 | P0 / P1 |
| `magpie-gateway` | axum 网关、多协议转换、SSE 零缓冲、账号池、额度、故障转移、熔断、计费 | P1 / P2 |
| `magpie-plugin-protocol` | JSON-Lines RPC、credit 背压、事件类型与编解码 | P2 |
| `magpie-plugin-bun` | Bun 宿主托管、懒加载、安全回收、daemon/sidecar、bun add/市场 | P2 |
| `magpie-plugin-js` | rquickjs 单文件 moejs 中间件 + 自动回落 Bun | P2 |
| `magpie-gui` | iced（tiny-skia 纯 CPU）窗口、设计 token、主题、托盘 | P0 / P3 |
| `magpie-tui` | ratatui + crossterm 1:1 复刻 Bubble Tea TUI | P4 |
| `magpie-web` | axum + rust-embed 内嵌上游静态资源与 REST/WS API | P4 |
| `magpie-agent` | Claude Code / Codex / Claude Desktop 接线、会话、脱敏、MCP | P4 |
| `magpie-sync` | WebDAV / S3 / GitHub 同步与冲突处理 | P4 |
| `magpie-app` | CLI（clap）、生命周期协调、打包入口二进制 `magpie-rs` | P0 / P1 |

