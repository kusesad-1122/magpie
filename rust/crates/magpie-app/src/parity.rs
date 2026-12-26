//! Generate `PARITY_MATRIX.md` from the live Go package inventory.
//!
//! The inventory comes from [`magpie_core::list_go_packages`], so every
//! top-level package under `internal/` must have an explicit mapping here or
//! generation fails instead of silently dropping a package.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use magpie_core::{GoPackage, list_go_packages};

/// Planned ownership of one top-level Go package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapping {
    /// Target Rust crate.
    pub krate: &'static str,
    /// Delivery phase (`P0`–`P4`).
    pub phase: &'static str,
    /// Implementation status (`P0` or `TODO(Pn)`).
    pub status: &'static str,
    /// Short Chinese note describing the package's responsibility.
    pub note: &'static str,
}

const fn entry(
    krate: &'static str,
    phase: &'static str,
    status: &'static str,
    note: &'static str,
) -> Mapping {
    Mapping {
        krate,
        phase,
        status,
        note,
    }
}

/// Mapping for every top-level directory under `internal/`.
pub fn mapping(top: &str) -> Option<Mapping> {
    let mapping = match top {
        "access" => entry(
            "magpie-gateway",
            "P1",
            "PARTIAL(P1)",
            "caller-key 鉴权 / localKey / LAN 策略与 moka 缓存已测；命名 API key 签发未移植",
        ),
        "agent" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: 核心 Agent 发现/隔离接线 dry-run+.bak 回滚（Claude Code/Codex/Claude Desktop）与脱敏已交付；agy/air 等长尾客户端未覆盖",
        ),
        "agentenv" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: env 变量存在性发现（env_var/env_set）已接入 Agents 页",
        ),
        "agentplug" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "插件声明的 Agent 模块运行",
        ),
        "androiddns" => entry(
            "magpie-core",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：Android 无 /etc/resolv.conf 的解析器适配",
        ),
        "appdir" => entry(
            "magpie-core",
            "P1",
            "PARTIAL(P1)",
            "配置目录解析 + MAGPIE_CONFIG_DIR 隔离已测；portable/平台分支未全量移植",
        ),
        "applog" => entry(
            "magpie-core",
            "P1",
            "TODO(P1)",
            "桌面应用日志写入文件与 stderr",
        ),
        "artifact" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: SQLite docs/totals 列表/预览/导出/分享/外链检测与路径穿越防护完成；在线分享发布流未接",
        ),
        "autostart" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: launchd plist 生成、ProgramArguments/MAGPIE_CONFIG_DIR 保留与 plutil -lint（仅写临时目录）",
        ),
        "awake" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: 零 unsafe caffeinate -i -w 子进程拉起、释放与 Drop 回收（附生命周期单测）",
        ),
        "backup" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: 配置快照备份、SHA-256 校验、差异对比与原子恢复",
        ),
        "bark" => entry("magpie-app", "P4", "TODO(P4)", "iOS Bark 推送通知"),
        "beat" => entry("magpie-core", "P1", "TODO(P1)", "周期任务对齐时钟节拍"),
        "bridgesid" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "Claude 订阅桥会话 ID 识别",
        ),
        "browserext" => entry(
            "magpie-web",
            "P4",
            "PARTIAL(P4)",
            "P4: /api/browserext/ping 本地协议骨架（严格 Host/Origin/CSRF 与鉴权）；完整扩展消息桥未接",
        ),
        "browsermcp" => entry("magpie-agent", "P4", "TODO(P4)", "浏览器 MCP stdio 服务器"),
        "budget" => entry(
            "magpie-gateway",
            "P1",
            "PARTIAL(P1)",
            "ledger 预扣/释放 QuotaGuard 已测；窗口统计与 key 上限部分实现",
        ),
        "capre" => entry("magpie-core", "P1", "TODO(P1)", "有界长度正则编译辅助"),
        "catalog" => entry("magpie-core", "P1", "TODO(P1)", "供应商/模型目录"),
        "ccswitchlink" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: magpie:// URL scheme 解析（拒绝 userinfo/控制字符/路径穿越）",
        ),
        "chatpush" => entry("magpie-app", "P4", "TODO(P4)", "Telegram/Discord 告警推送"),
        "claudecode" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: Claude Code 配置发现与 settings.json 环境接线（隔离 root，dry-run/.bak）完成；自动下载未接",
        ),
        "claudelock" => entry(
            "magpie-storage",
            "P4",
            "PARTIAL(P4)",
            "文件锁原语（filelock）已交付；Claude mkdir 锁跨语言协议细节按文件锁等价实现",
        ),
        "claudemem" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: 会话与记忆目录扫描/脱敏读取（sessions 模块）",
        ),
        "claudeseal" => entry("magpie-gateway", "P1", "TODO(P1)", "Claude 签名思考块透传"),
        "claudetui" => entry("magpie-tui", "P4", "TODO(P4)", "Claude 终端 UI 集成"),
        "cli" => entry(
            "magpie-app",
            "P1",
            "PARTIAL(P1)",
            "serve/status/models/config validate|diff/caller-key list 已测；其余子命令待 P4",
        ),
        "clientapp" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: 客户端应用配置路径解析与隔离根校验",
        ),
        "coderun" => entry("magpie-agent", "P4", "TODO(P4)", "编码 Agent 执行器"),
        "codexcat" => entry("magpie-gateway", "P1", "TODO(P1)", "Codex 模型目录与能力表"),
        "codexrelay" => entry("magpie-gateway", "P1", "TODO(P1)", "Codex 协议中继"),
        "codexsummary" => entry("magpie-gateway", "P1", "TODO(P1)", "Codex 会话压缩响应"),
        "conptypair" => entry(
            "magpie-core",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：Windows 控制台字符宽度配对",
        ),
        "daemon" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: 无窗口托盘 daemon（tray 子命令）与共享 GatewayRuntime 生命周期；launchd 受控拉起",
        ),
        "davsync" => entry(
            "magpie-sync",
            "P4",
            "PARTIAL(P4)",
            "P4: WebDAV PUT/GET/PROPFIND/MKCOL、S3 SigV4 GET/PUT/LIST、GitHub REST 与哈希清单冲突同步（本地 mock 测试）；坚果云/Google Drive 等具体厂商特例未逐一适配",
        ),
        "dayzone" => entry("magpie-core", "P1", "TODO(P1)", "自定义日起点的时区"),
        "desktopdir" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: Claude Desktop 配置相对路径（Library/Application Support/Claude）隔离解析",
        ),
        "desktopiso" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "Claude Desktop 隔离启动 App",
        ),
        "dirent" => entry("magpie-core", "P1", "TODO(P1)", "目录项判定（含符号链接）"),
        "duplex" => entry("magpie-gateway", "P1", "TODO(P1)", "反向代理双向请求透传"),
        "edit" => entry("magpie-agent", "P4", "TODO(P4)", "配置文件与文本编辑辅助"),
        "egress" => entry("magpie-core", "P1", "TODO(P1)", "本机出口与代理探测"),
        "farend" => entry("magpie-core", "P1", "TODO(P1)", "Unix socket 对端进程识别"),
        "fasttools" => entry("magpie-gateway", "P1", "TODO(P1)", "网关内置快速工具"),
        "filelock" => entry("magpie-storage", "P1", "DONE(P1)", "跨进程文件锁"),
        "filememo" => entry(
            "magpie-storage",
            "P1",
            "TODO(P1)",
            "按文件 mtime 缓存的解析结果",
        ),
        "fonts" => entry(
            "magpie-gui",
            "P4",
            "PARTIAL(P4)",
            "系统字体校验与栈已完成；CoreText 全量已装字体枚举仍未接",
        ),
        "fx" => entry("magpie-core", "P1", "TODO(P1)", "美元/人民币汇率"),
        "gateway" => entry(
            "magpie-gateway",
            "P1",
            "PARTIAL(P1)",
            "多协议/SSE/账号池/熔断/账本/moka 缓存已测并通过 Go 11/11 差分；插件钩子为 Noop",
        ),
        "gatewaymode" => entry("magpie-gateway", "P1", "TODO(P1)", "局域网网关模式判定"),
        "ghtoken" => entry(
            "magpie-sync",
            "P4",
            "PARTIAL(P4)",
            "P4: GitHub token 环境变量注入与 Bearer 认证（不落盘）；多账号 token 轮换未接",
        ),
        "gitaddr" => entry("magpie-core", "P1", "TODO(P1)", "Git 地址 user 段解析"),
        "gitrepo" => entry(
            "magpie-core",
            "P1",
            "P0",
            "Phase 0: verify_repo_state（branch/HEAD/remotes）；其余 Phase 1",
        ),
        "groupshare" => entry("magpie-gateway", "P1", "TODO(P1)", "供应商分组共享"),
        "gui" => entry(
            "magpie-gui",
            "P3",
            "PARTIAL(P3)",
            "iced daemon + tiny-skia、12 视图、Settings、托盘、SVG LRU 与关窗 Drop 已测；逐像素差异与头像描边细节待后续打磨",
        ),
        "gwbudget" => entry("magpie-gateway", "P1", "TODO(P1)", "网关额度插件挂载点"),
        "gwmw" => entry(
            "magpie-gateway",
            "P2",
            "PARTIAL(P2)",
            "插件网关 hook/router 挂载点已接入；其余挂载点待补",
        ),
        "gwtool" => entry("magpie-gateway", "P2", "TODO(P2)", "网关内置工具插件挂载点"),
        "h264" => entry(
            "magpie-gui",
            "P3",
            "TODO(P3)",
            "截图序列 Constrained Baseline H.264/MP4 编码器（非解码器），尚未移植",
        ),
        "handoff" => entry(
            "magpie-gateway",
            "P1",
            "TODO(P1)",
            "更新重启时监听 socket 交接",
        ),
        "helperexe" => entry("magpie-app", "P4", "TODO(P4)", "内嵌 helper 可执行文件"),
        "iconproxy" => entry("magpie-core", "P1", "TODO(P1)", "远程图标代理地址映射"),
        "imagemcp" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "图像生成 MCP stdio 服务器",
        ),
        "imgmask" => entry("magpie-core", "P4", "TODO(P4)", "图片文字脱敏（PP-OCR）"),
        "jsascii" => entry("magpie-web", "P4", "TODO(P4)", "发布版 ASCII-only 脚本打包"),
        "jsmod" => entry(
            "magpie-plugin-js",
            "P2",
            "PARTIAL(P2)",
            "rquickjs onRequest/onEvent/onResponse + Intl/async 回落持久化已测；完整 moejs 编译特性部分实现",
        ),
        "jsonread" => entry("magpie-core", "P1", "TODO(P1)", "流式 JSON 读取"),
        "kirocrew" => entry("magpie-agent", "P4", "TODO(P4)", "Kiro Crew 本地格式读取"),
        "labels" => entry("magpie-core", "P1", "TODO(P1)", "会话标签持久化"),
        "lastgood" => entry(
            "magpie-storage",
            "P1",
            "TODO(P1)",
            "状态文件最后可用版本回退",
        ),
        "lazy" => entry("magpie-core", "P1", "TODO(P1)", "一次性惰性初始化"),
        "lazyre" => entry("magpie-core", "P1", "TODO(P1)", "惰性正则编译"),
        "libc" => entry("magpie-core", "P1", "TODO(P1)", "Linux glibc/musl 判定"),
        "library" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: library.json 分类计数 + SKILL.md 扫描 + MCP 清单（敏感 env/URL 凭据不落 UI）已交付；双向写回未做",
        ),
        "libshare" => entry("magpie-agent", "P4", "TODO(P4)", "Library 共享条目"),
        "mailbox" => entry("magpie-agent", "P4", "TODO(P4)", "本机 Agent 间消息通道"),
        "masking" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: 密钥/邮箱/手机号/自定义正则脱敏+确定性占位符无损还原已接入网关并单测；本地语义模型分类与图片打码未接",
        ),
        "maskrec" => entry("magpie-agent", "P4", "TODO(P4)", "脱敏命中记录"),
        "mcpauth" => entry("magpie-agent", "P4", "TODO(P4)", "远程 MCP OAuth 登录"),
        "memdistill" => entry("magpie-agent", "P4", "TODO(P4)", "记忆蒸馏"),
        "memembed" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "记忆向量检索（ONNX int8）",
        ),
        "memory" => entry("magpie-agent", "P4", "TODO(P4)", "Memory 页面数据与导入"),
        "middleware" => entry(
            "magpie-gateway",
            "P2",
            "PARTIAL(P2)",
            "GatewayHook/PluginRouter/JsMiddlewareHook 已接入；完整中间件管线部分实现",
        ),
        "mtls" => entry("magpie-core", "P1", "TODO(P1)", "客户端证书与 TLS 配置"),
        "netfs" => entry(
            "magpie-core",
            "P1",
            "TODO(P1)",
            "网络文件系统检测（NFS/SMB）",
        ),
        "netguard" => entry("magpie-core", "P1", "TODO(P1)", "出站请求地址防护"),
        "netproxy" => entry(
            "magpie-gateway",
            "P1",
            "TODO(P1)",
            "上游代理池与 SOCKS/HTTP 代理",
        ),
        "notices" => entry("magpie-app", "P4", "TODO(P4)", "THIRD_PARTY_NOTICES 内嵌"),
        "oidc" => entry(
            "magpie-gateway",
            "P1",
            "TODO(P1)",
            "CI OIDC token 换短期网关 key",
        ),
        "omarchy" => entry(
            "magpie-gui",
            "P3",
            "PARTIAL(P3)",
            "检测、MAGPIE_OMARCHY 覆盖与 colors/shell 片段解析已测；Linux 面板集成待补",
        ),
        "onep" => entry("magpie-app", "P4", "TODO(P4)", "helper 启动顺序协调"),
        "otlp" => entry("magpie-app", "P4", "TODO(P4)", "OpenTelemetry 上报"),
        "pii" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "PII 检测与本地 CoreML/ONNX 模型",
        ),
        "plugin" => entry(
            "magpie-plugin-bun",
            "P2",
            "PARTIAL(P2)",
            "Phase 2: JSON-Lines 协议/Bun 宿主托管/rquickjs 回落/插件包管理/22 插件冒烟通过；目录与认证流程待补",
        ),
        "pluginrt" => entry(
            "magpie-plugin-protocol",
            "P2",
            "PARTIAL(P2)",
            "JSON-Lines 帧/credit/abort/14 事件/槽位类型已测；Go 全部 schema 点部分覆盖",
        ),
        "ppocr" => entry("magpie-core", "P4", "TODO(P4)", "本地 PP-OCR 文字识别"),
        "presence" => entry("magpie-app", "P4", "TODO(P4)", "单实例存在性检测"),
        "probelog" => entry("magpie-gateway", "P1", "TODO(P1)", "供应商探测请求日志"),
        "proc" => entry("magpie-core", "P1", "TODO(P1)", "进程管理工具"),
        "profile" => entry("magpie-core", "P1", "TODO(P1)", "配置档案（profile）读写"),
        "provider" => entry(
            "magpie-gateway",
            "P1",
            "PARTIAL(P1)",
            "providers.json 173+54 字段 schema、模型匹配与账号池已测；部分厂商适配器未移植",
        ),
        "qoder" => entry(
            "magpie-plugin-bun",
            "P2",
            "TODO(P2)",
            "Qoder 内置账号迁移到插件",
        ),
        "ramuse" => entry(
            "magpie-gui",
            "P3",
            "PARTIAL(P3)",
            "ps/top/footprint 解析与实时 RSS 采样已测；Go 运行时按包 heap breakdown 无安全等价 API",
        ),
        "redact" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: 确定性占位符脱敏与响应还原引擎（roundtrip 与误伤边界单测）；zhdict/bip39 全量词库和 shape/NN 分类器未移植",
        ),
        "rosetta" => entry("magpie-core", "P1", "TODO(P1)", "Rosetta 运行判定"),
        "routes" => entry(
            "magpie-gateway",
            "P1",
            "PARTIAL(P1)",
            "模型→provider 前缀/通配匹配与故障转移已测；完整路由表部分实现",
        ),
        "sessions" => entry(
            "magpie-agent",
            "P4",
            "PARTIAL(P4)",
            "P4: 隔离目录会话检索、过滤、预览与详情（防路径穿越）已接 GUI；回收站恢复未做",
        ),
        "settings" => entry(
            "magpie-core",
            "P1",
            "PARTIAL(P1)",
            "346-tag Settings + extra 无损往返与 0600 原子写已测；热重载/事件未移植",
        ),
        "settingsapi" => entry(
            "magpie-web",
            "P4",
            "DONE(P4)",
            "P4: GET/POST /api/settings 无损保留 346+ 字段、未知字段与密钥，字段级 422 校验（tower 集成测试）",
        ),
        "settingsmcp" => entry(
            "magpie-agent",
            "P4",
            "TODO(P4)",
            "settings MCP stdio 服务器",
        ),
        "shortcut" => entry(
            "magpie-gui",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：Windows `.lnk` 快捷方式处理",
        ),
        "signinpage" => entry(
            "magpie-web",
            "P4",
            "DONE(P4)",
            "P4: 静态 sign-in 落地页（严格 CSP、no-referrer、X-Frame-Options DENY）",
        ),
        "sigv4" => entry(
            "magpie-sync",
            "P4",
            "DONE(P4)",
            "P4: AWS SigV4 手写签名（官方 SigV4 测试套件 + S3 文档 + Bedrock 向量 18 例全过）",
        ),
        "skillscan" => entry(
            "magpie-agent",
            "P4",
            "DONE(P4)",
            "P4: SKILL.md 递归扫描、frontmatter name/description 解析与分组，附单测",
        ),
        "skydive" => entry(
            "magpie-gui",
            "P3",
            "PARTIAL(P3)",
            "P3: Skydive 页面、权限卡与选项骨架；独立引擎/WebRTC/权限自动化属 P4",
        ),
        "source" => entry("magpie-core", "P1", "TODO(P1)", "下载源与镜像回退"),
        "sqlitedb" => entry(
            "magpie-storage",
            "P1",
            "DONE(P1)",
            "rusqlite WAL + busy_timeout + 同步模式封装已测（替代 modernc.org/sqlite）",
        ),
        "stall" => entry("magpie-core", "P1", "TODO(P1)", "下载停滞检测"),
        "stats" => entry("magpie-gateway", "P1", "TODO(P1)", "网关统计聚合"),
        "steady" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: 原子换目录/原子写文件与并发读一致性单测（不伪造线上稳态切换）",
        ),
        "termsafe" => entry(
            "magpie-tui",
            "P4",
            "DONE(P4)",
            "P4: termsafe ANSI/CSI/OSC/C0/C1 终端注入净化（含 termfmt 单行折叠）与单测",
        ),
        "testenv" => entry("magpie-core", "P1", "TODO(P1)", "测试环境隔离辅助"),
        "textlang" => entry("magpie-core", "P1", "TODO(P1)", "文本语言识别"),
        "tooldefaults" => entry("magpie-agent", "P4", "TODO(P4)", "MCP 工具默认参数"),
        "tui" => entry(
            "magpie-tui",
            "P4",
            "PARTIAL(P4)",
            "P4: ratatui 0.30 + crossterm 0.29 状态总览/Providers/Groups/Usage/Logs 与快捷键，TestBackend 单测；Bubble Tea 全部二级弹窗未逐一复刻",
        ),
        "tuidrive" => entry(
            "magpie-tui",
            "P4",
            "PARTIAL(P4)",
            "P4: TuiState 纯状态机按键驱动（Tab/方向// 搜索/q/r/g）不依赖 TTY，附单测",
        ),
        "tuihelper" => entry(
            "magpie-tui",
            "P4",
            "PARTIAL(P4)",
            "P4: 表格/卡片/标签辅助渲染组件",
        ),
        "tuitools" => entry(
            "magpie-tui",
            "P4",
            "PARTIAL(P4)",
            "P4: 搜索过滤、行高亮、分页偏移、条形用量渲染工具函数",
        ),
        "tune" => entry("magpie-core", "P4", "TODO(P4)", "基于使用记录的参数调优"),
        "uilang" => entry(
            "magpie-gui",
            "P3",
            "DONE(P3)",
            "Pick/环境变量/AppleLanguages 解析与 zh/en 文案已测；其余支持语言的桌面译文归 GUI 后续补齐",
        ),
        "uncpath" => entry(
            "magpie-core",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：Windows UNC 路径处理",
        ),
        "uninstall" => entry(
            "magpie-app",
            "P4",
            "DONE(P4)",
            "P4: 卸载干跑计划输出（仅输出步骤，从不执行删除）",
        ),
        "update" => entry(
            "magpie-app",
            "P4",
            "PARTIAL(P4)",
            "P4: 更新契约与 SHA-256 校验、干跑计划（禁止在线自更新覆盖现役 App）；在线下载器刻意不启用",
        ),
        "upstream" => entry("magpie-gateway", "P1", "TODO(P1)", "供应商状态页探测"),
        "urlmemo" => entry("magpie-core", "P1", "TODO(P1)", "URL 解析缓存"),
        "usage" => entry(
            "magpie-gateway",
            "P1",
            "PARTIAL(P1)",
            "TokenUsage 解析、SSE usage 统计与 SQLite 账本层已测；网关当前结算在内存 ledger，历史聚合/计费待补",
        ),
        "usageapi" => entry(
            "magpie-web",
            "P4",
            "DONE(P4)",
            "P4: GET /api/usage 基于 SQLite usage_records 聚合（24h/7d/30d/all + CSV 导出）",
        ),
        "videoread" => entry("magpie-core", "P4", "TODO(P4)", "视频内容读取"),
        "webview2env" => entry(
            "magpie-gui",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：Windows WebView2 环境检测；macOS 用原生 iced 不依赖 WebView2",
        ),
        "winarm" => entry(
            "magpie-core",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：Windows ARM64 检测",
        ),
        "wslrun" => entry(
            "magpie-core",
            "P4",
            "N/A (non-macOS)",
            "非 macOS：WSL 进程启动器",
        ),
        "zipzstd" => entry(
            "magpie-core",
            "P1",
            "TODO(P1)",
            "Zstandard zip method 93 读写",
        ),
        "zstdidle" => entry("magpie-storage", "P1", "TODO(P1)", "zstd 编码器空闲回收"),
        _ => return None,
    };
    Some(mapping)
}

fn top_of(rel_dir: &str) -> Option<&str> {
    rel_dir
        .strip_prefix("internal/")
        .and_then(|rest| rest.split('/').next())
        .filter(|name| !name.is_empty())
}

fn package_top(package: &GoPackage) -> Option<String> {
    top_of(&package.rel_dir).map(str::to_string)
}

/// Render the full parity matrix for `repo` and fail on any unmapped package.
pub fn render(repo: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let internal = repo.join("internal");
    let packages = list_go_packages(&internal)?;

    let mut top_dirs: Vec<String> = Vec::new();
    for entry in fs::read_dir(&internal)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            top_dirs.push(entry.file_name().to_string_lossy().to_string());
        }
    }
    top_dirs.sort();
    top_dirs.dedup();

    let unmapped: Vec<&String> = top_dirs
        .iter()
        .filter(|name| mapping(name).is_none())
        .collect();
    if !unmapped.is_empty() {
        return Err(format!(
            "unmapped top-level packages under internal/: {}",
            unmapped
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into());
    }

    let mut packages_by_top: BTreeMap<String, Vec<&GoPackage>> = BTreeMap::new();
    for package in &packages {
        let Some(top) = package_top(package) else {
            return Err(format!("package outside internal/: {}", package.rel_dir).into());
        };
        packages_by_top.entry(top).or_default().push(package);
    }

    let total_go_files: usize = packages.iter().map(|pkg| pkg.files.len()).sum();
    let total_test_files: usize = packages.iter().map(|pkg| pkg.test_files).sum();
    let total_non_test: usize = total_go_files - total_test_files;

    let mut out = String::new();
    let _ = writeln!(out, "# MagpieRS Parity Matrix\n");
    let _ = writeln!(
        out,
        "> 自动生成：`magpie-rs parity-matrix --repo . --out rust/PARITY_MATRIX.md`。"
    );
    let _ = writeln!(
        out,
        "> 事实源：`internal/` 下全部 Go 包（只读；Go 原版保留为 1:1 对照）。\n"
    );

    let _ = writeln!(out, "## 1. 盘点摘要\n");
    let _ = writeln!(out, "| 指标 | 数值 |");
    let _ = writeln!(out, "|---|---:|");
    let _ = writeln!(
        out,
        "| `internal/` 顶层子目录（子包） | {} |",
        top_dirs.len()
    );
    let _ = writeln!(out, "| 含非测试 `.go` 文件的包目录 | {} |", packages.len());
    let _ = writeln!(out, "| 非测试 `.go` 文件 | {total_non_test} |");
    let _ = writeln!(out, "| 测试 `.go` 文件 | {total_test_files} |");
    let _ = writeln!(
        out,
        "| 已映射顶层包 | {} / {} |",
        top_dirs.len() - unmapped.len(),
        top_dirs.len()
    );
    let _ = writeln!(out, "| 未映射顶层包 | {} |", unmapped.len());
    let count_status = |status: &str| {
        top_dirs
            .iter()
            .filter(|top| mapping(top).is_some_and(|plan| plan.status == status))
            .count()
    };
    let p0_top = count_status("P0");
    let done_p1 = count_status("DONE(P1)");
    let partial_p1 = count_status("PARTIAL(P1)");
    let todo_p1 = count_status("TODO(P1)");
    let done_p2 = count_status("DONE(P2)");
    let partial_p2 = count_status("PARTIAL(P2)");
    let todo_p2 = count_status("TODO(P2)");
    let done_p3 = count_status("DONE(P3)");
    let partial_p3 = count_status("PARTIAL(P3)");
    let todo_p3 = count_status("TODO(P3)");
    let done_p4 = count_status("DONE(P4)");
    let partial_p4 = count_status("PARTIAL(P4)");
    let todo_p4 = count_status("TODO(P4)");
    let na_non_macos = count_status("N/A (non-macOS)");
    let later = top_dirs.len()
        - p0_top
        - done_p1
        - partial_p1
        - todo_p1
        - done_p2
        - partial_p2
        - todo_p2
        - done_p3
        - partial_p3
        - todo_p3
        - done_p4
        - partial_p4
        - todo_p4
        - na_non_macos;
    let _ = writeln!(out, "| 状态 `P0`（Phase 0 基线已采集） | {p0_top} |");
    let _ = writeln!(
        out,
        "| 状态 `DONE(P1)`（Phase 1 已实现且有测试覆盖） | {done_p1} |"
    );
    let _ = writeln!(
        out,
        "| 状态 `PARTIAL(P1)`（Phase 1 部分实现，缺口见备注） | {partial_p1} |"
    );
    let _ = writeln!(out, "| 状态 `TODO(P1)`（Phase 1 待实现） | {todo_p1} |");
    let _ = writeln!(
        out,
        "| 状态 `DONE(P2)`（Phase 2 已实现且有测试覆盖） | {done_p2} |"
    );
    let _ = writeln!(
        out,
        "| 状态 `PARTIAL(P2)`（Phase 2 部分实现，缺口见备注） | {partial_p2} |"
    );
    let _ = writeln!(out, "| 状态 `TODO(P2)`（Phase 2 待实现） | {todo_p2} |");
    let _ = writeln!(
        out,
        "| 状态 `DONE(P3)`（Phase 3 已实现且有测试覆盖） | {done_p3} |"
    );
    let _ = writeln!(
        out,
        "| 状态 `PARTIAL(P3)`（Phase 3 已交付 UI/部分实现，缺口见备注） | {partial_p3} |"
    );
    let _ = writeln!(out, "| 状态 `TODO(P3)`（Phase 3 待实现） | {todo_p3} |");
    let _ = writeln!(
        out,
        "| 状态 `DONE(P4)`（Phase 4 已实现且有测试覆盖） | {done_p4} |"
    );
    let _ = writeln!(
        out,
        "| 状态 `PARTIAL(P4)`（Phase 4 部分实现，缺口见备注） | {partial_p4} |"
    );
    let _ = writeln!(out, "| 状态 `TODO(P4)`（Phase 4 待实现） | {todo_p4} |");
    let _ = writeln!(
        out,
        "| 状态 `N/A (non-macOS)`（非 macOS 专属平台裁剪） | {na_non_macos} |"
    );
    let _ = writeln!(out, "| 未归入上述桶的剩余包 | {later} |\n");

    let _ = writeln!(out, "### 状态图例\n");
    let _ = writeln!(
        out,
        "- `P0`：Phase 0 已采集基线事实或交付基础模块（详见备注），完整功能仍待对应 Phase。"
    );
    let _ = writeln!(
        out,
        "- `DONE(P1)`：Phase 1 已按 1:1 实现并有单元/集成测试覆盖。"
    );
    let _ = writeln!(
        out,
        "- `PARTIAL(P1)`：Phase 1 核心已实现并有测试覆盖，缺口见备注。"
    );
    let _ = writeln!(
        out,
        "- `DONE(P2)` / `PARTIAL(P2)`：Phase 2 插件宿主与中间件已实现/部分实现，见备注。"
    );
    let _ = writeln!(
        out,
        "- `DONE(P3)` / `PARTIAL(P3)` / `TODO(P3)`：Phase 3 原生桌面、托盘与 P3 包已实现/部分实现/待实现，见备注。"
    );
    let _ = writeln!(
        out,
        "- `DONE(P4)` / `PARTIAL(P4)` / `TODO(P4)`：Phase 4 TUI / Web / Agent / 脱敏 / 同步 / macOS 生命周期状态，见备注。\n"
    );
    let _ = writeln!(
        out,
        "- `N/A (non-macOS)`：非 macOS 平台专属包（Windows/WSL/Android/UNC/WebView2 等），按裁剪原则明确不引入。"
    );
    let _ = writeln!(
        out,
        "- `TODO(P1)` / `TODO(P2)` / `TODO(P3)`：规划在早期 Phase 完成但仍有剩余缺口的项。\n"
    );

    let _ = writeln!(out, "## 2. 阶段总览\n");
    let _ = writeln!(out, "| 阶段 | 顶层包数 | 主要 Rust crate |");
    let _ = writeln!(out, "|---|---:|---|");
    let mut phase_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for top in &top_dirs {
        if let Some(plan) = mapping(top) {
            *phase_counts.entry(plan.phase).or_default() += 1;
        }
    }
    let phase_crates = [
        (
            "P0",
            "magpie-core / magpie-storage / magpie-gui（基线工具与文档）",
        ),
        (
            "P1",
            "magpie-core / magpie-storage / magpie-gateway / magpie-app",
        ),
        (
            "P2",
            "magpie-plugin-protocol / magpie-plugin-bun / magpie-plugin-js / magpie-gateway",
        ),
        ("P3", "magpie-gui（iced + tiny-skia）/ magpie-app"),
        (
            "P4",
            "magpie-agent / magpie-sync / magpie-web / magpie-tui / magpie-app",
        ),
    ];
    for (phase, crates) in phase_crates {
        let count = phase_counts.get(phase).copied().unwrap_or(0);
        let _ = writeln!(out, "| {phase} | {count} | {crates} |");
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## 3. 全量包映射（{} 个包目录）\n", packages.len());
    let _ = writeln!(
        out,
        "| Go 包目录 | 层级 | Import Path | `.go`（非测试/测试） | Rust crate | 阶段 | 状态 | 备注 |"
    );
    let _ = writeln!(out, "|---|---|---|---:|---|---|---|---|");
    for top in &top_dirs {
        let Some(plan) = mapping(top) else {
            continue;
        };
        let mut rows = packages_by_top.get(top).cloned().unwrap_or_default();
        rows.sort_by(|a, b| a.rel_dir.cmp(&b.rel_dir));
        if rows.is_empty() {
            let _ = writeln!(
                out,
                "| `internal/{top}` | 顶层 | — | 0/0 | `{}` | {} | {} | {} |",
                plan.krate, plan.phase, plan.status, plan.note
            );
            continue;
        }
        for package in rows {
            let non_test = package.files.len() - package.test_files;
            let is_top = package.rel_dir == format!("internal/{top}");
            let level = if is_top { "顶层" } else { "嵌套" };
            let note = if is_top {
                plan.note
            } else {
                "嵌套子包（随顶层映射）"
            };
            let _ = writeln!(
                out,
                "| `{}` | {level} | `{}` | {}/{} | `{}` | {} | {} | {} |",
                package.rel_dir,
                package.import_path,
                non_test,
                package.test_files,
                plan.krate,
                plan.phase,
                plan.status,
                note
            );
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## 4. Rust Crate 职责\n");
    let _ = writeln!(out, "| Crate | 职责 | 交付阶段 |");
    let _ = writeln!(out, "|---|---|---|");
    for (krate, duty, phase) in [
        (
            "magpie-core",
            "配置 schema、模型、错误枚举、仓库/清单/秘密扫描等共享基础",
            "P0 / P1",
        ),
        (
            "magpie-storage",
            "原子文件写入、文件锁、rusqlite WAL、备份与 last-good 状态",
            "P0 / P1",
        ),
        (
            "magpie-gateway",
            "axum 网关、多协议转换、SSE 零缓冲、账号池、额度、故障转移、熔断、计费",
            "P1 / P2",
        ),
        (
            "magpie-plugin-protocol",
            "JSON-Lines RPC、credit 背压、事件类型与编解码",
            "P2",
        ),
        (
            "magpie-plugin-bun",
            "Bun 宿主托管、懒加载、安全回收、daemon/sidecar、bun add/市场",
            "P2",
        ),
        (
            "magpie-plugin-js",
            "rquickjs 单文件 moejs 中间件 + 自动回落 Bun",
            "P2",
        ),
        (
            "magpie-gui",
            "iced（tiny-skia 纯 CPU）窗口、设计 token、主题、托盘",
            "P0 / P3",
        ),
        (
            "magpie-tui",
            "ratatui + crossterm 1:1 复刻 Bubble Tea TUI",
            "P4",
        ),
        (
            "magpie-web",
            "axum + rust-embed 内嵌上游静态资源与 REST/WS API",
            "P4",
        ),
        (
            "magpie-agent",
            "Claude Code / Codex / Claude Desktop 接线、会话、脱敏、MCP",
            "P4",
        ),
        ("magpie-sync", "WebDAV / S3 / GitHub 同步与冲突处理", "P4"),
        (
            "magpie-app",
            "CLI（clap）、生命周期协调、打包入口二进制 `magpie-rs`",
            "P0 / P1",
        ),
    ] {
        let _ = writeln!(out, "| `{krate}` | {duty} | {phase} |");
    }
    let _ = writeln!(out);

    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_top_level_internal_dir_is_mapped() {
        let internal = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../internal");
        let mut dirs: BTreeSet<String> = BTreeSet::new();
        for entry in fs::read_dir(&internal).expect("read internal") {
            let entry = entry.expect("entry");
            if entry.file_type().expect("file type").is_dir() {
                dirs.insert(entry.file_name().to_string_lossy().to_string());
            }
        }
        assert_eq!(dirs.len(), 143, "unexpected top-level package count");
        let missing: Vec<_> = dirs.iter().filter(|name| mapping(name).is_none()).collect();
        assert!(
            missing.is_empty(),
            "unmapped top-level packages: {missing:?}"
        );
    }

    #[test]
    fn generated_matrix_lists_every_package_directory() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let markdown = render(&repo).expect("render matrix");
        assert!(markdown.contains("| `internal/gateway` |"));
        assert!(markdown.contains("| `internal/skydive/app` |"));
        assert!(markdown.contains("| `internal/pii/guard/coreml` |"));
        let row_count = markdown
            .lines()
            .filter(|line| line.starts_with("| `internal/"))
            .count();
        assert!(
            row_count >= 168,
            "expected all package dirs, got {row_count}"
        );
    }
}
