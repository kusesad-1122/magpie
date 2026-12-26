//! UI language selection and the strings painted by the native desktop shell.
//!
//! The preference logic mirrors Go's `internal/uilang.Pick`: an explicit
//! supported language wins; `system`/empty follows the system tag; traditional
//! Chinese is distinguished from simplified Chinese; everything else resolves
//! to English. The desktop gate requires complete Simplified Chinese and
//! English copy.

/// Languages understood by the desktop shell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Language {
    /// Simplified Chinese.
    Zh,
    /// Traditional Chinese.
    ZhTw,
    /// English.
    #[default]
    En,
    /// Japanese.
    Ja,
    /// German.
    De,
    /// Korean.
    Ko,
}

impl Language {
    /// Stable BCP-47-like code stored by the desktop UI.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ja => "ja",
            Self::De => "de",
            Self::Ko => "ko",
        }
    }
}

/// Pick the effective UI language from the saved setting and system locale.
pub fn pick(preference: &str, system_locale: &str) -> Language {
    match preference {
        "en" => return Language::En,
        "zh" => return Language::Zh,
        "zh-TW" => return Language::ZhTw,
        "ja" => return Language::Ja,
        "de" => return Language::De,
        "ko" => return Language::Ko,
        _ => {}
    }
    let system = system_locale.replace('_', "-").to_ascii_lowercase();
    if is_traditional_chinese(&system) {
        Language::ZhTw
    } else if system.starts_with("zh") {
        Language::Zh
    } else if system.starts_with("ja") {
        Language::Ja
    } else if system.starts_with("de") {
        Language::De
    } else if system.starts_with("ko") {
        Language::Ko
    } else {
        Language::En
    }
}

fn is_traditional_chinese(system: &str) -> bool {
    ["zh-tw", "zh-hk", "zh-mo", "zh-hant"].iter().any(|prefix| {
        system == *prefix
            || system.starts_with(&format!("{prefix}-"))
            || system.starts_with(&format!("{prefix}."))
            || system.starts_with(&format!("{prefix}@"))
    })
}

/// First real locale environment variable, matching Go's `uilang.Env`.
pub fn env_locale(getenv: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
        .into_iter()
        .filter_map(getenv)
        .find(|value| {
            !value.is_empty() && value != "C" && value != "POSIX" && !value.starts_with("C.")
        })
}

/// Parse macOS `defaults read -g AppleLanguages` output into locale tags.
pub fn parse_apple_languages(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let value = line
                .trim()
                .trim_matches(|character| character == '"' || character == ',');
            (!value.is_empty() && value != "(" && value != ")").then(|| value.to_string())
        })
        .collect()
}

/// Every user-facing string owned by the native shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextKey {
    Agents,
    Sessions,
    Library,
    Artifacts,
    Providers,
    Routing,
    RoutingGroups,
    Gateway,
    Usage,
    Masking,
    Plugins,
    Skydive,
    Settings,
    MyData,
    MyModels,
    Insights,
    Extend,
    General,
    Allowances,
    NetworkSharing,
    Models,
    PrivacySecurity,
    Observability,
    SyncBackup,
    About,
    Appearance,
    Theme,
    Light,
    Dark,
    System,
    Language,
    SimplifiedChinese,
    English,
    ColorblindMode,
    ReduceMotion,
    IsolatedConfig,
    GatewayPort,
    PortStatus,
    StartGateway,
    StopGateway,
    GatewayStopped,
    RestartGateway,
    OpenMainWindow,
    ToggleTheme,
    ViewRss,
    Quit,
    Search,
    Refresh,
    Filter,
    Save,
    Saved,
    Loading,
    RealData,
    PendingBackend,
    NoMatches,
    NoAgents,
    NoSessions,
    NoLibrary,
    NoArtifacts,
    NoProviders,
    NoGroups,
    NoPlugins,
    NoUsage,
    NoMasking,
    NoSkydive,
    LocalRuntime,
    ConfigDirectory,
    Connected,
    Disconnected,
    Active,
    Disabled,
    Enabled,
    Requests,
    Tokens,
    Cost,
    ModelsCount,
    InFlight,
    Memory,
    LastSample,
    TrayIdle,
    WindowClosed,
    CloseWindow,
    OpenWindow,
    TextSize,
    TextSizeHint,
    IncreaseContrast,
    ContrastHint,
    LoadingBird,
    BirdHint,
    MenuBarOpen,
    MenuBarHint,
    QuickPanel,
    MainWindow,
    ShowInDock,
    DockHint,
    Hide,
    WithWindow,
    Show,
    AppearanceHint,
    SystemFonts,
    PrivacyMaskingDesc,
    LanLoopback,
    LanShared,
    CredentialsNote,
    CredentialsNoteDesc,
    ColorblindHint,
    MotionHint,
    MaskingSecrets,
    MaskingSecretsHint,
    MaskingPersonal,
    MaskingPersonalHint,
    MaskingWords,
    MaskingWordsHint,
    MaskingCustomRules,
    MaskingCustomRulesHint,
    MaskingSwitch,
    MaskingOffWhole,
    MaskingIdle,
    MaskingGatewayHits,
    MaskingCountedPerRequest,
    MaskingOn,
    MaskingOff,
    MaskingSecretsToggle,
    MaskingPersonalToggle,
}

impl TextKey {
    /// Every key; tests iterate this to ensure both required locales exist.
    pub const ALL: [TextKey; 124] = [
        TextKey::Agents,
        TextKey::Sessions,
        TextKey::Library,
        TextKey::Artifacts,
        TextKey::Providers,
        TextKey::Routing,
        TextKey::RoutingGroups,
        TextKey::Gateway,
        TextKey::Usage,
        TextKey::Masking,
        TextKey::Plugins,
        TextKey::Skydive,
        TextKey::Settings,
        TextKey::MyData,
        TextKey::MyModels,
        TextKey::Insights,
        TextKey::Extend,
        TextKey::General,
        TextKey::Allowances,
        TextKey::NetworkSharing,
        TextKey::Models,
        TextKey::PrivacySecurity,
        TextKey::Observability,
        TextKey::SyncBackup,
        TextKey::About,
        TextKey::Appearance,
        TextKey::Theme,
        TextKey::Light,
        TextKey::Dark,
        TextKey::System,
        TextKey::Language,
        TextKey::SimplifiedChinese,
        TextKey::English,
        TextKey::ColorblindMode,
        TextKey::ReduceMotion,
        TextKey::IsolatedConfig,
        TextKey::GatewayPort,
        TextKey::PortStatus,
        TextKey::StartGateway,
        TextKey::StopGateway,
        TextKey::GatewayStopped,
        TextKey::RestartGateway,
        TextKey::OpenMainWindow,
        TextKey::ToggleTheme,
        TextKey::ViewRss,
        TextKey::Quit,
        TextKey::Search,
        TextKey::Refresh,
        TextKey::Filter,
        TextKey::Save,
        TextKey::Saved,
        TextKey::Loading,
        TextKey::RealData,
        TextKey::PendingBackend,
        TextKey::NoMatches,
        TextKey::NoAgents,
        TextKey::NoSessions,
        TextKey::NoLibrary,
        TextKey::NoArtifacts,
        TextKey::NoProviders,
        TextKey::NoGroups,
        TextKey::NoPlugins,
        TextKey::NoUsage,
        TextKey::NoMasking,
        TextKey::NoSkydive,
        TextKey::LocalRuntime,
        TextKey::ConfigDirectory,
        TextKey::Connected,
        TextKey::Disconnected,
        TextKey::Active,
        TextKey::Disabled,
        TextKey::Enabled,
        TextKey::Requests,
        TextKey::Tokens,
        TextKey::Cost,
        TextKey::ModelsCount,
        TextKey::InFlight,
        TextKey::Memory,
        TextKey::LastSample,
        TextKey::TrayIdle,
        TextKey::WindowClosed,
        TextKey::CloseWindow,
        TextKey::OpenWindow,
        TextKey::TextSize,
        TextKey::TextSizeHint,
        TextKey::IncreaseContrast,
        TextKey::ContrastHint,
        TextKey::LoadingBird,
        TextKey::BirdHint,
        TextKey::MenuBarOpen,
        TextKey::MenuBarHint,
        TextKey::QuickPanel,
        TextKey::MainWindow,
        TextKey::ShowInDock,
        TextKey::DockHint,
        TextKey::Hide,
        TextKey::WithWindow,
        TextKey::Show,
        TextKey::AppearanceHint,
        TextKey::SystemFonts,
        TextKey::PrivacyMaskingDesc,
        TextKey::LanLoopback,
        TextKey::LanShared,
        TextKey::CredentialsNote,
        TextKey::CredentialsNoteDesc,
        TextKey::ColorblindHint,
        TextKey::MotionHint,
        TextKey::MaskingSecrets,
        TextKey::MaskingSecretsHint,
        TextKey::MaskingPersonal,
        TextKey::MaskingPersonalHint,
        TextKey::MaskingWords,
        TextKey::MaskingWordsHint,
        TextKey::MaskingCustomRules,
        TextKey::MaskingCustomRulesHint,
        TextKey::MaskingSwitch,
        TextKey::MaskingOffWhole,
        TextKey::MaskingIdle,
        TextKey::MaskingGatewayHits,
        TextKey::MaskingCountedPerRequest,
        TextKey::MaskingOn,
        TextKey::MaskingOff,
        TextKey::MaskingSecretsToggle,
        TextKey::MaskingPersonalToggle,
    ];
}

/// Resolve one string. Traditional Chinese, Japanese, German and Korean use
/// the English desktop copy until their full native-shell translation lands.
pub const fn text(language: Language, key: TextKey) -> &'static str {
    match language {
        Language::Zh => zh(key),
        _ => en(key),
    }
}

const fn en(key: TextKey) -> &'static str {
    match key {
        TextKey::Agents => "Agents",
        TextKey::Sessions => "Sessions",
        TextKey::Library => "Library",
        TextKey::Artifacts => "Artifacts",
        TextKey::Providers => "Providers",
        TextKey::Routing => "Routing",
        TextKey::RoutingGroups => "Routing groups",
        TextKey::Gateway => "Gateway",
        TextKey::Usage => "Usage",
        TextKey::Masking => "Masking",
        TextKey::Plugins => "Plugins",
        TextKey::Skydive => "Skydive",
        TextKey::Settings => "Settings",
        TextKey::MyData => "My data",
        TextKey::MyModels => "My models",
        TextKey::Insights => "Insights",
        TextKey::Extend => "Extend",
        TextKey::General => "General",
        TextKey::Allowances => "Allowances",
        TextKey::NetworkSharing => "Network and sharing",
        TextKey::Models => "Models",
        TextKey::PrivacySecurity => "Privacy & Security",
        TextKey::Observability => "Observability",
        TextKey::SyncBackup => "Sync and backup",
        TextKey::About => "About",
        TextKey::Appearance => "Appearance",
        TextKey::Theme => "Appearance",
        TextKey::Light => "Light",
        TextKey::Dark => "Dark",
        TextKey::System => "System",
        TextKey::Language => "Language",
        TextKey::SimplifiedChinese => "简体中文",
        TextKey::English => "English",
        TextKey::ColorblindMode => "Colorblind mode",
        TextKey::ReduceMotion => "Reduce motion",
        TextKey::IsolatedConfig => "Isolated config directory",
        TextKey::GatewayPort => "Gateway port",
        TextKey::PortStatus => "Port status",
        TextKey::StartGateway => "Start gateway",
        TextKey::StopGateway => "Stop gateway",
        TextKey::GatewayStopped => "Gateway stopped",
        TextKey::RestartGateway => "Restart gateway",
        TextKey::OpenMainWindow => "Open the main window",
        TextKey::ToggleTheme => "Toggle theme",
        TextKey::ViewRss => "View live RSS",
        TextKey::Quit => "Quit",
        TextKey::Search => "Search",
        TextKey::Refresh => "Refresh",
        TextKey::Filter => "Filter…",
        TextKey::Save => "Save",
        TextKey::Saved => "Saved",
        TextKey::Loading => "Loading…",
        TextKey::RealData => "Live data",
        TextKey::PendingBackend => "Phase 4 backend pending",
        TextKey::NoMatches => "No matches",
        TextKey::NoAgents => "No agents found",
        TextKey::NoSessions => "No sessions yet",
        TextKey::NoLibrary => "No library items yet",
        TextKey::NoArtifacts => "No artifacts yet",
        TextKey::NoProviders => "No providers configured",
        TextKey::NoGroups => "No routing groups yet",
        TextKey::NoPlugins => "No plugins installed",
        TextKey::NoUsage => "No usage recorded",
        TextKey::NoMasking => "No masking records yet",
        TextKey::NoSkydive => "Skydive is not running",
        TextKey::LocalRuntime => "Local runtime",
        TextKey::ConfigDirectory => "Config directory",
        TextKey::Connected => "Connected",
        TextKey::Disconnected => "Disconnected",
        TextKey::Active => "Active",
        TextKey::Disabled => "Off",
        TextKey::Enabled => "On",
        TextKey::Requests => "Requests",
        TextKey::Tokens => "Tokens",
        TextKey::Cost => "Cost",
        TextKey::ModelsCount => "Models",
        TextKey::InFlight => "In flight",
        TextKey::Memory => "Memory",
        TextKey::LastSample => "Last sample",
        TextKey::TrayIdle => "Menu-bar daemon · no windows",
        TextKey::WindowClosed => "Window closed · UI state released",
        TextKey::CloseWindow => "Close window",
        TextKey::OpenWindow => "Open window",
        TextKey::ColorblindHint => "Okabe–Ito series palette with distinct chart line patterns.",
        TextKey::MotionHint => "Keep animations and transitions still.",
        TextKey::MaskingSecrets => "Secrets",
        TextKey::MaskingSecretsHint => "API keys, tokens, passwords",
        TextKey::MaskingPersonal => "Personal",
        TextKey::MaskingPersonalHint => "emails, phone, ID numbers",
        TextKey::MaskingWords => "Words",
        TextKey::MaskingWordsHint => "user-supplied words",
        TextKey::MaskingCustomRules => "Custom rules",
        TextKey::MaskingCustomRulesHint => "redactRules",
        TextKey::MaskingSwitch => "Masking switch",
        TextKey::MaskingOffWhole => "off as a whole",
        TextKey::MaskingIdle => "idle",
        TextKey::MaskingGatewayHits => "Gateway hits",
        TextKey::MaskingCountedPerRequest => "counted per request",
        TextKey::MaskingOn => "on",
        TextKey::MaskingOff => "off",
        TextKey::MaskingSecretsToggle => "Secrets",
        TextKey::MaskingPersonalToggle => "Personal",
        TextKey::TextSize => "Text size",
        TextKey::TextSizeHint => "Scales text across the window with native text rendering.",
        TextKey::IncreaseContrast => "Increase contrast",
        TextKey::ContrastHint => "Darker text and clearer edges, matching macOS Increase Contrast.",
        TextKey::LoadingBird => "Loading bird",
        TextKey::BirdHint => "Decorative loading indicator preference stored in settings.json.",
        TextKey::MenuBarOpen => "Open from the menu bar",
        TextKey::MenuBarHint => "Choose what a menu-bar click opens.",
        TextKey::QuickPanel => "Quick panel",
        TextKey::MainWindow => "Main window",
        TextKey::ShowInDock => "Show in Dock",
        TextKey::DockHint => "Dock visibility preference saved in settings.json.",
        TextKey::Hide => "Hide",
        TextKey::WithWindow => "With window",
        TextKey::Show => "Show",
        TextKey::AppearanceHint => {
            "Light, Dark or the current macOS appearance; chart series and chrome update immediately."
        }
        TextKey::SystemFonts => "System fonts",
        TextKey::PrivacyMaskingDesc => {
            "Masking rules and gateway counters are shown on the Masking page."
        }
        TextKey::LanLoopback => "Loopback only",
        TextKey::LanShared => "Enabled for the configured gateway port",
        TextKey::CredentialsNote => "Credentials",
        TextKey::CredentialsNoteDesc => "Secrets are never copied into UI state or rendered text.",
    }
}

const fn zh(key: TextKey) -> &'static str {
    match key {
        TextKey::Agents => "Agent",
        TextKey::Sessions => "会话",
        TextKey::Library => "资源库",
        TextKey::Artifacts => "Artifacts",
        TextKey::Providers => "供应商",
        TextKey::Routing => "路由",
        TextKey::RoutingGroups => "路由组",
        TextKey::Gateway => "网关",
        TextKey::Usage => "用量",
        TextKey::Masking => "脱敏",
        TextKey::Plugins => "插件",
        TextKey::Skydive => "Skydive",
        TextKey::Settings => "设置",
        TextKey::MyData => "我的数据",
        TextKey::MyModels => "我的模型",
        TextKey::Insights => "观测",
        TextKey::Extend => "扩展",
        TextKey::General => "常规",
        TextKey::Allowances => "额度",
        TextKey::NetworkSharing => "网络与共享",
        TextKey::Models => "模型",
        TextKey::PrivacySecurity => "隐私与安全",
        TextKey::Observability => "可观测性",
        TextKey::SyncBackup => "同步与备份",
        TextKey::About => "关于",
        TextKey::Appearance => "外观",
        TextKey::Theme => "外观",
        TextKey::Light => "浅色",
        TextKey::Dark => "深色",
        TextKey::System => "跟随系统",
        TextKey::Language => "语言",
        TextKey::SimplifiedChinese => "简体中文",
        TextKey::English => "English",
        TextKey::ColorblindMode => "色盲模式",
        TextKey::ReduceMotion => "减弱动态效果",
        TextKey::IsolatedConfig => "隔离配置目录",
        TextKey::GatewayPort => "网关端口",
        TextKey::PortStatus => "端口状态",
        TextKey::StartGateway => "启动网关",
        TextKey::StopGateway => "停止网关",
        TextKey::GatewayStopped => "网关未运行",
        TextKey::RestartGateway => "重启网关",
        TextKey::OpenMainWindow => "打开主窗口",
        TextKey::ToggleTheme => "切换主题",
        TextKey::ViewRss => "查看实时 RSS",
        TextKey::Quit => "退出",
        TextKey::Search => "搜索",
        TextKey::Refresh => "刷新",
        TextKey::Filter => "筛选…",
        TextKey::Save => "保存",
        TextKey::Saved => "已保存",
        TextKey::Loading => "加载中…",
        TextKey::RealData => "实时数据",
        TextKey::PendingBackend => "Phase 4 后端待接入",
        TextKey::NoMatches => "没有匹配项",
        TextKey::NoAgents => "没有找到 Agent",
        TextKey::NoSessions => "还没有会话",
        TextKey::NoLibrary => "还没有资源库条目",
        TextKey::NoArtifacts => "还没有 Artifacts",
        TextKey::NoProviders => "尚未配置供应商",
        TextKey::NoGroups => "还没有路由组",
        TextKey::NoPlugins => "尚未安装插件",
        TextKey::NoUsage => "还没有用量记录",
        TextKey::NoMasking => "还没有脱敏记录",
        TextKey::NoSkydive => "Skydive 未运行",
        TextKey::LocalRuntime => "本地运行时",
        TextKey::ConfigDirectory => "配置目录",
        TextKey::Connected => "已连接",
        TextKey::Disconnected => "未连接",
        TextKey::Active => "运行中",
        TextKey::Disabled => "关闭",
        TextKey::Enabled => "开启",
        TextKey::Requests => "请求",
        TextKey::Tokens => "Token",
        TextKey::Cost => "费用",
        TextKey::ModelsCount => "模型",
        TextKey::InFlight => "进行中",
        TextKey::Memory => "内存",
        TextKey::LastSample => "最近采样",
        TextKey::TrayIdle => "菜单栏常驻 · 零窗口",
        TextKey::WindowClosed => "窗口已关闭 · UI 状态已释放",
        TextKey::CloseWindow => "关闭窗口",
        TextKey::OpenWindow => "打开窗口",
        TextKey::ColorblindHint => "Okabe–Ito 色盲安全色板与清晰的图表区分。",
        TextKey::MotionHint => "保持动画与过渡静止。",
        TextKey::MaskingSecrets => "密钥",
        TextKey::MaskingSecretsHint => "API keys、tokens、密码",
        TextKey::MaskingPersonal => "个人信息",
        TextKey::MaskingPersonalHint => "邮箱、手机号、证件号",
        TextKey::MaskingWords => "用户词",
        TextKey::MaskingWordsHint => "自定义用户词表",
        TextKey::MaskingCustomRules => "自定义规则",
        TextKey::MaskingCustomRulesHint => "redactRules",
        TextKey::MaskingSwitch => "脱敏总开关",
        TextKey::MaskingOffWhole => "整体关闭",
        TextKey::MaskingIdle => "空闲",
        TextKey::MaskingGatewayHits => "网关命中",
        TextKey::MaskingCountedPerRequest => "按请求计数",
        TextKey::MaskingOn => "开启",
        TextKey::MaskingOff => "关闭",
        TextKey::MaskingSecretsToggle => "密钥脱敏",
        TextKey::MaskingPersonalToggle => "个人脱敏",
        TextKey::TextSize => "字号",
        TextKey::TextSizeHint => "调整窗口文字大小，原生文字渲染即时缩放。",
        TextKey::IncreaseContrast => "提高对比度",
        TextKey::ContrastHint => "加深文字与边框对比，对应 macOS「提高对比度」。",
        TextKey::LoadingBird => "加载小鸟",
        TextKey::BirdHint => "界面加载动画偏好，保存于 settings.json。",
        TextKey::MenuBarOpen => "点击菜单栏图标时",
        TextKey::MenuBarHint => "选择点击菜单栏图标时打开的内容。",
        TextKey::QuickPanel => "快捷面板",
        TextKey::MainWindow => "主窗口",
        TextKey::ShowInDock => "在程序坞中显示",
        TextKey::DockHint => "程序坞显示偏好，保存于 settings.json。",
        TextKey::Hide => "隐藏",
        TextKey::WithWindow => "随窗口显示",
        TextKey::Show => "始终显示",
        TextKey::AppearanceHint => "浅色、深色或跟随系统外观，图表色板与界面立即更新。",
        TextKey::SystemFonts => "系统字体",
        TextKey::PrivacyMaskingDesc => "脱敏规则与网关命中计数显示在「脱敏」页面。",
        TextKey::LanLoopback => "仅本机回环",
        TextKey::LanShared => "已对配置的网关端口开启局域网共享",
        TextKey::CredentialsNote => "凭据",
        TextKey::CredentialsNoteDesc => "密钥不会被复制到界面状态或渲染文本中。",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_and_system_preferences_match_upstream_pick() {
        let cases = [
            ("zh", "en-US", Language::Zh),
            ("en", "zh-Hans-CN", Language::En),
            ("system", "zh-Hans-CN", Language::Zh),
            ("", "zh_CN.UTF-8", Language::Zh),
            ("system", "", Language::En),
            ("system", "ja-JP", Language::Ja),
            ("", "de_AT.UTF-8", Language::De),
            ("system", "ko-KR", Language::Ko),
            ("ko", "en-US", Language::Ko),
            ("system", "zh-Hant-TW", Language::ZhTw),
            ("", "zh_HK", Language::ZhTw),
            ("system", "zh-Hans-HK", Language::Zh),
            ("bogus", "fr-FR", Language::En),
        ];
        for (preference, system, expected) in cases {
            assert_eq!(pick(preference, system), expected, "{preference}/{system}");
        }
    }

    #[test]
    fn environment_and_apple_language_parsers_match_upstream() {
        let env = |key: &str| match key {
            "LC_ALL" => Some("C".to_string()),
            "LANG" => Some("zh_CN.UTF-8".to_string()),
            _ => None,
        };
        assert_eq!(env_locale(env).as_deref(), Some("zh_CN.UTF-8"));
        assert_eq!(
            parse_apple_languages("(\n    \"zh-Hans-CN\",\n    \"en-US\"\n)\n"),
            ["zh-Hans-CN", "en-US"]
        );
        assert!(parse_apple_languages("(\n)\n").is_empty());
    }

    #[test]
    fn every_shell_string_has_zh_and_en_copy() {
        for key in TextKey::ALL {
            let english = text(Language::En, key);
            let chinese = text(Language::Zh, key);
            assert!(!english.trim().is_empty(), "empty English for {key:?}");
            assert!(!chinese.trim().is_empty(), "empty Chinese for {key:?}");
        }
        assert_eq!(text(Language::Zh, TextKey::Providers), "供应商");
        assert_eq!(text(Language::En, TextKey::Providers), "Providers");
        assert_eq!(text(Language::Zh, TextKey::StartGateway), "启动网关");
        assert_eq!(
            text(Language::En, TextKey::OpenMainWindow),
            "Open the main window"
        );
    }
}
