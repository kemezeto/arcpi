//! Agent 能力矩阵与 CLI 版本兼容性辅助（纯数据与纯函数，零 IO）。

use crate::ids::AgentKind;

/// 图片附件的传输方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageTransport {
    /// 不支持多模态图片。
    None,
    /// 宿主读取图片并以内联 base64 发送。
    Base64,
    /// 仅传递本地图片路径（由 Agent 自行读取）。
    LocalImagePath,
}

/// 单家 Agent 的能力描述，供 UI 统一决定控件显隐与禁用状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentCapabilities {
    pub supports_effort: bool,
    pub supports_fast_mode: bool,
    pub supports_ultracode: bool,
    pub supports_permission_switch: bool,
    pub supports_subagent_events: bool,
    pub supports_subagent_stop: bool,
    pub supports_native_fork: bool,
    pub image_transport: ImageTransport,
}

impl AgentKind {
    /// 从 UI 显示标签/键解析 Agent 类型（未知值回退 Claude）。
    pub fn from_label(label: &str) -> Self {
        if let Some(kind) = Self::parse(label) {
            return kind;
        }
        let lower = label.to_ascii_lowercase();
        if lower.contains("codex") {
            Self::Codex
        } else if lower.contains("gemini") {
            Self::Gemini
        } else if lower.contains("opencode") || lower.contains("open code") {
            Self::OpenCode
        } else if lower.contains("copilot") {
            Self::Copilot
        } else if lower.contains("qwen") {
            Self::Qwen
        } else if lower.contains("kimi") {
            Self::Kimi
        } else if lower.contains("cursor") {
            Self::Cursor
        } else if lower.contains("codebuddy") {
            Self::Codebuddy
        } else if lower.contains("trae") {
            Self::Trae
        } else if lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == "acp")
        {
            Self::Acp
        } else if lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == "pi")
        {
            Self::Pi
        } else {
            Self::Claude
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Pi => "Pi",
            Self::Gemini => "Gemini CLI",
            Self::OpenCode => "OpenCode",
            Self::Copilot => "GitHub Copilot",
            Self::Qwen => "Qwen Code",
            Self::Kimi => "Kimi Code",
            Self::Cursor => "Cursor",
            Self::Codebuddy => "Codebuddy Code",
            Self::Trae => "TRAE CLI",
            Self::Acp => "自定义 ACP",
        }
    }

    pub const fn capabilities(self) -> AgentCapabilities {
        match self {
            Self::Claude => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: true,
                supports_ultracode: true,
                supports_permission_switch: true,
                supports_subagent_events: true,
                supports_subagent_stop: true,
                supports_native_fork: true,
                image_transport: ImageTransport::Base64,
            },
            Self::Codex => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: true,
                supports_ultracode: false,
                supports_permission_switch: true,
                supports_subagent_events: false,
                supports_subagent_stop: false,
                supports_native_fork: true,
                image_transport: ImageTransport::LocalImagePath,
            },
            Self::Pi => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: false,
                supports_ultracode: false,
                supports_permission_switch: true,
                supports_subagent_events: false,
                supports_subagent_stop: false,
                supports_native_fork: true,
                image_transport: ImageTransport::Base64,
            },
            Self::Gemini
            | Self::OpenCode
            | Self::Copilot
            | Self::Qwen
            | Self::Kimi
            | Self::Cursor
            | Self::Codebuddy
            | Self::Trae
            | Self::Acp => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: false,
                supports_ultracode: false,
                supports_permission_switch: true,
                supports_subagent_events: false,
                supports_subagent_stop: false,
                supports_native_fork: false,
                image_transport: ImageTransport::Base64,
            },
        }
    }
}

pub const MIN_CLAUDE_VERSION: &str = "2.1.332";
pub const MIN_CODEX_VERSION: &str = "0.180.0";
pub const MIN_PI_VERSION: &str = "1.11.0";

/// 各家 CLI 的实测支持基准版本（对应 ADR-015 / ADR-016；ACP 类不设硬性版本下限）。
pub fn minimum_supported_version(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => MIN_CLAUDE_VERSION,
        AgentKind::Codex => MIN_CODEX_VERSION,
        AgentKind::Pi => MIN_PI_VERSION,
        AgentKind::Gemini
        | AgentKind::OpenCode
        | AgentKind::Copilot
        | AgentKind::Qwen
        | AgentKind::Kimi
        | AgentKind::Cursor
        | AgentKind::Codebuddy
        | AgentKind::Trae
        | AgentKind::Acp => "0.0.0",
    }
}

/// 从 `--version` 首行提取第一个 `x.y[.z]` 数字版本三元组。
pub fn parse_version_triplet(raw: &str) -> Option<(u64, u64, u64)> {
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let token = &raw[start..i];
            let mut parts = token.split('.');
            let major = parts.next()?.parse::<u64>().ok()?;
            let minor = parts.next()?.parse::<u64>().ok()?;
            let patch = parts
                .next()
                .and_then(|part| part.parse::<u64>().ok())
                .unwrap_or(0);
            return Some((major, minor, patch));
        }
        i += 1;
    }
    None
}

/// 版本低于实测基准时返回非阻塞警告文案；无法解析版本时返回 `None`。
pub fn version_compat_warning(kind: AgentKind, version_line: &str) -> Option<String> {
    let found = parse_version_triplet(version_line)?;
    let min_str = minimum_supported_version(kind);
    let min = parse_version_triplet(min_str)?;
    if found < min {
        Some(format!(
            "{} 版本 {} 低于实测支持基准 {}，部分协议能力可能不可用",
            kind.display_label(),
            version_line.trim(),
            min_str
        ))
    } else {
        None
    }
}

/// Agent CLI 的目标安装环境。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentInstallEnv {
    Windows,
    Wsl,
}

/// 安装路线的前置工具依赖。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallDepKind {
    PowerShell,
    WinGet,
    Node,
    Npm,
    WslCurl,
    WslNpm,
}

impl InstallDepKind {
    /// 用于探测的静态可执行文件名。
    pub const fn probe_executable(self) -> &'static str {
        match self {
            Self::PowerShell => "powershell",
            Self::WinGet => "winget",
            Self::Node => "node",
            Self::Npm | Self::WslNpm => "npm",
            Self::WslCurl => "curl",
        }
    }

    /// 依赖在 UI 中的展示名称。
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::PowerShell => "PowerShell",
            Self::WinGet => "WinGet",
            Self::Node => "Node.js",
            Self::Npm => "npm",
            Self::WslCurl => "curl (WSL)",
            Self::WslNpm => "npm (WSL)",
        }
    }

    /// 用于UI探测状态映射的稳定短键。
    pub const fn key(self) -> &'static str {
        match self {
            Self::PowerShell => "powershell",
            Self::WinGet => "winget",
            Self::Node => "node",
            Self::Npm | Self::WslNpm => "npm",
            Self::WslCurl => "curl",
        }
    }
}

/// 执行安装命令所用的终端 Shell 类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallShellKind {
    PowerShell,
    Cmd,
    WslSh,
}

/// 单条静态白名单安装路线（绝不拼接用户输入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentInstallRoute {
    pub id: &'static str,
    pub label: &'static str,
    pub recommended: bool,
    pub command: &'static str,
    pub shell: InstallShellKind,
    pub target_hint: &'static str,
    pub deps: &'static [InstallDepKind],
}

/// 单个 Agent 在特定环境下的完整引导安装信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentInstallGuide {
    pub kind: AgentKind,
    pub summary: &'static str,
    pub login_command: &'static str,
    pub docs_url: &'static str,
    pub note: Option<&'static str>,
    pub routes: &'static [AgentInstallRoute],
}

const CLAUDE_WIN_ROUTES: &[AgentInstallRoute] = &[
    AgentInstallRoute {
        id: "ps-script",
        label: "官方 PowerShell 脚本",
        recommended: true,
        command: "irm https://claude.ai/install.ps1 | iex",
        shell: InstallShellKind::PowerShell,
        target_hint: "%USERPROFILE%\\.local\\bin\\claude.exe",
        deps: &[InstallDepKind::PowerShell],
    },
    AgentInstallRoute {
        id: "winget",
        label: "WinGet 包管理器",
        recommended: false,
        command: "winget install Anthropic.ClaudeCode",
        shell: InstallShellKind::PowerShell,
        target_hint: "WinGet 管理目录",
        deps: &[InstallDepKind::WinGet],
    },
];

const CLAUDE_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-script",
    label: "官方 Shell 脚本",
    recommended: true,
    command: "curl -fsSL https://claude.ai/install.sh | bash",
    shell: InstallShellKind::WslSh,
    target_hint: "~/.local/bin/claude",
    deps: &[InstallDepKind::WslCurl],
}];

const CODEX_WIN_ROUTES: &[AgentInstallRoute] = &[
    AgentInstallRoute {
        id: "ps-script",
        label: "官方 PowerShell 脚本",
        recommended: true,
        command: "irm https://chatgpt.com/codex/install.ps1 | iex",
        shell: InstallShellKind::PowerShell,
        target_hint: "%LOCALAPPDATA%\\Programs\\OpenAI\\Codex\\bin",
        deps: &[InstallDepKind::PowerShell],
    },
    AgentInstallRoute {
        id: "npm",
        label: "npm 全局安装",
        recommended: false,
        command: "npm install -g @openai/codex",
        shell: InstallShellKind::PowerShell,
        target_hint: "%APPDATA%\\npm",
        deps: &[InstallDepKind::Node, InstallDepKind::Npm],
    },
];

const CODEX_WSL_ROUTES: &[AgentInstallRoute] = &[
    AgentInstallRoute {
        id: "wsl-script",
        label: "官方 Shell 脚本",
        recommended: true,
        command: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        shell: InstallShellKind::WslSh,
        target_hint: "~/.local/bin/codex",
        deps: &[InstallDepKind::WslCurl],
    },
    AgentInstallRoute {
        id: "wsl-npm",
        label: "npm 全局安装",
        recommended: false,
        command: "npm install -g @openai/codex",
        shell: InstallShellKind::WslSh,
        target_hint: "WSL npm 全局目录",
        deps: &[InstallDepKind::WslNpm],
    },
];

const PI_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g --ignore-scripts @earendil-works/pi-coding-agent",
    shell: InstallShellKind::PowerShell,
    target_hint: "%APPDATA%\\npm",
    deps: &[InstallDepKind::Node, InstallDepKind::Npm],
}];

const PI_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g --ignore-scripts @earendil-works/pi-coding-agent",
    shell: InstallShellKind::WslSh,
    target_hint: "WSL npm 全局目录",
    deps: &[InstallDepKind::WslNpm],
}];

const GEMINI_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @google/gemini-cli",
    shell: InstallShellKind::PowerShell,
    target_hint: "%APPDATA%\\npm",
    deps: &[InstallDepKind::Node, InstallDepKind::Npm],
}];

const GEMINI_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @google/gemini-cli",
    shell: InstallShellKind::WslSh,
    target_hint: "WSL npm 全局目录",
    deps: &[InstallDepKind::WslNpm],
}];

const OPENCODE_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @opencode/cli",
    shell: InstallShellKind::PowerShell,
    target_hint: "%APPDATA%\\npm",
    deps: &[InstallDepKind::Node, InstallDepKind::Npm],
}];

const OPENCODE_WSL_ROUTES: &[AgentInstallRoute] = &[
    AgentInstallRoute {
        id: "wsl-script",
        label: "官方 Shell 脚本",
        recommended: true,
        command: "curl -fsSL https://opencode.ai/v2/install | bash",
        shell: InstallShellKind::WslSh,
        target_hint: "~/.opencode/bin/opencode",
        deps: &[InstallDepKind::WslCurl],
    },
    AgentInstallRoute {
        id: "wsl-npm",
        label: "npm 全局安装",
        recommended: false,
        command: "npm install -g @opencode/cli",
        shell: InstallShellKind::WslSh,
        target_hint: "WSL npm 全局目录",
        deps: &[InstallDepKind::WslNpm],
    },
];

const COPILOT_WIN_ROUTES: &[AgentInstallRoute] = &[
    AgentInstallRoute {
        id: "winget",
        label: "WinGet 包管理器",
        recommended: true,
        command: "winget install GitHub.Copilot",
        shell: InstallShellKind::PowerShell,
        target_hint: "WinGet 管理目录",
        deps: &[InstallDepKind::WinGet],
    },
    AgentInstallRoute {
        id: "npm",
        label: "npm 全局安装",
        recommended: false,
        command: "npm install -g @github/copilot",
        shell: InstallShellKind::PowerShell,
        target_hint: "%APPDATA%\\npm",
        deps: &[InstallDepKind::Node, InstallDepKind::Npm],
    },
];

const COPILOT_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @github/copilot",
    shell: InstallShellKind::WslSh,
    target_hint: "WSL npm 全局目录",
    deps: &[InstallDepKind::WslNpm],
}];

const QWEN_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @qwen-code/qwen-code",
    shell: InstallShellKind::PowerShell,
    target_hint: "%APPDATA%\\npm",
    deps: &[InstallDepKind::Node, InstallDepKind::Npm],
}];

const QWEN_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @qwen-code/qwen-code",
    shell: InstallShellKind::WslSh,
    target_hint: "WSL npm 全局目录",
    deps: &[InstallDepKind::WslNpm],
}];

const KIMI_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @moonshot-ai/kimi-code",
    shell: InstallShellKind::PowerShell,
    target_hint: "%APPDATA%\\npm",
    deps: &[InstallDepKind::Node, InstallDepKind::Npm],
}];

const KIMI_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @moonshot-ai/kimi-code",
    shell: InstallShellKind::WslSh,
    target_hint: "WSL npm 全局目录",
    deps: &[InstallDepKind::WslNpm],
}];

const CURSOR_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "ps-script",
    label: "官方 PowerShell 脚本",
    recommended: true,
    command: "irm 'https://cursor.com/install?win32=true' | iex",
    shell: InstallShellKind::PowerShell,
    target_hint: "%LOCALAPPDATA%\\cursor-agent",
    deps: &[InstallDepKind::PowerShell],
}];

const CURSOR_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-script",
    label: "官方 Shell 脚本",
    recommended: true,
    command: "curl -fsSL https://cursor.com/install | bash",
    shell: InstallShellKind::WslSh,
    target_hint: "~/.local/bin/cursor-agent",
    deps: &[InstallDepKind::WslCurl],
}];

const CODEBUDDY_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @tencent-ai/codebuddy-code",
    shell: InstallShellKind::PowerShell,
    target_hint: "%APPDATA%\\npm",
    deps: &[InstallDepKind::Node, InstallDepKind::Npm],
}];

const CODEBUDDY_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-npm",
    label: "npm 全局安装",
    recommended: true,
    command: "npm install -g @tencent-ai/codebuddy-code",
    shell: InstallShellKind::WslSh,
    target_hint: "WSL npm 全局目录",
    deps: &[InstallDepKind::WslNpm],
}];

const TRAE_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "ps-script",
    label: "官方 PowerShell 脚本",
    recommended: true,
    command: "irm https://trae.cn/trae-cli/install.ps1 | iex",
    shell: InstallShellKind::PowerShell,
    target_hint: "%LOCALAPPDATA%\\Programs\\TraeCLI\\bin",
    deps: &[InstallDepKind::PowerShell],
}];

const TRAE_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-script",
    label: "官方 Shell 脚本",
    recommended: true,
    command: "curl -fsSL https://trae.cn/trae-cli/install.sh | sh",
    shell: InstallShellKind::WslSh,
    target_hint: "~/.local/bin/traecli",
    deps: &[InstallDepKind::WslCurl],
}];

const ACP_CUSTOM_WIN_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "custom",
    label: "自定义 ACP CLI",
    recommended: true,
    command: "acp-agent --acp",
    shell: InstallShellKind::PowerShell,
    target_hint: "在模板中填写实际可执行文件与参数",
    deps: &[],
}];

const ACP_CUSTOM_WSL_ROUTES: &[AgentInstallRoute] = &[AgentInstallRoute {
    id: "wsl-custom",
    label: "自定义 ACP CLI",
    recommended: true,
    command: "acp-agent --acp",
    shell: InstallShellKind::WslSh,
    target_hint: "在模板中填写 WSL 内可执行文件与参数",
    deps: &[],
}];

/// 返回指定 Agent 与环境的静态白名单安装引导信息。
pub const fn agent_install_guide(kind: AgentKind, env: AgentInstallEnv) -> AgentInstallGuide {
    match (kind, env) {
        (AgentKind::Claude, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Claude,
            summary: "Anthropic 官方编码 Agent，支持流式思考、工具审批与子 Agent",
            login_command: "claude",
            docs_url: "https://code.claude.com/docs/en/setup",
            note: Some("Windows 上不建议使用 npm 全局安装（仅生成 .cmd 垫片）；安装完成后在终端运行 claude 完成登录。"),
            routes: CLAUDE_WIN_ROUTES,
        },
        (AgentKind::Claude, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Claude,
            summary: "Anthropic 官方编码 Agent，在目标 WSL 发行版内运行",
            login_command: "claude",
            docs_url: "https://code.claude.com/docs/en/setup",
            note: Some("安装完成后在 WSL 终端运行 claude 完成登录，再点击重新检测。"),
            routes: CLAUDE_WSL_ROUTES,
        },
        (AgentKind::Codex, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Codex,
            summary: "OpenAI 官方编码 Agent，支持 app-server 协议与实时模型切换",
            login_command: "codex",
            docs_url: "https://developers.openai.com/codex/cli",
            note: None,
            routes: CODEX_WIN_ROUTES,
        },
        (AgentKind::Codex, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Codex,
            summary: "OpenAI 官方编码 Agent，在目标 WSL 发行版内运行",
            login_command: "codex",
            docs_url: "https://developers.openai.com/codex/cli",
            note: None,
            routes: CODEX_WSL_ROUTES,
        },
        (AgentKind::Pi, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Pi,
            summary: "轻量可扩展编码 Agent，通过 RPC 协议直连并复用多模型配置",
            login_command: "pi",
            docs_url: "https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/quickstart.md",
            note: Some("Pi 官方安装脚本包含终端交互提问，推荐使用 npm 全局安装。"),
            routes: PI_WIN_ROUTES,
        },
        (AgentKind::Pi, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Pi,
            summary: "轻量可扩展编码 Agent，在目标 WSL 发行版内运行",
            login_command: "pi",
            docs_url: "https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/quickstart.md",
            note: Some("Pi 官方安装脚本包含终端交互提问，推荐使用 npm 全局安装。"),
            routes: PI_WSL_ROUTES,
        },
        (AgentKind::Gemini, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Gemini,
            summary: "Google Gemini CLI，通过 ACP 协议接入（gemini --acp）",
            login_command: "gemini",
            docs_url: "https://geminicli.com/docs/get-started/installation/",
            note: Some("需要 Node.js >= 22；安装后运行 gemini 完成登录。"),
            routes: GEMINI_WIN_ROUTES,
        },
        (AgentKind::Gemini, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Gemini,
            summary: "Google Gemini CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "gemini",
            docs_url: "https://geminicli.com/docs/get-started/installation/",
            note: Some("需要 Node.js >= 22；安装后在 WSL 终端运行 gemini 完成登录。"),
            routes: GEMINI_WSL_ROUTES,
        },
        (AgentKind::OpenCode, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::OpenCode,
            summary: "OpenCode CLI，通过 ACP 协议接入（opencode acp）",
            login_command: "opencode",
            docs_url: "https://opencode.ai/v2/docs/",
            note: None,
            routes: OPENCODE_WIN_ROUTES,
        },
        (AgentKind::OpenCode, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::OpenCode,
            summary: "OpenCode CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "opencode",
            docs_url: "https://opencode.ai/v2/docs/",
            note: None,
            routes: OPENCODE_WSL_ROUTES,
        },
        (AgentKind::Copilot, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Copilot,
            summary: "GitHub Copilot CLI，通过 ACP 协议接入（copilot --acp）",
            login_command: "copilot",
            docs_url: "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli",
            note: Some("使用 npm 安装时需要 Node.js >= 22。"),
            routes: COPILOT_WIN_ROUTES,
        },
        (AgentKind::Copilot, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Copilot,
            summary: "GitHub Copilot CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "copilot",
            docs_url: "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli",
            note: Some("需要 Node.js >= 22；安装后在 WSL 终端运行 copilot 完成登录。"),
            routes: COPILOT_WSL_ROUTES,
        },
        (AgentKind::Qwen, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Qwen,
            summary: "Qwen Code CLI，通过 ACP 协议接入（qwen --acp）",
            login_command: "qwen",
            docs_url: "https://qwenlm.github.io/qwen-code-docs/en/users/overview/",
            note: Some("需要 Node.js >= 22。"),
            routes: QWEN_WIN_ROUTES,
        },
        (AgentKind::Qwen, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Qwen,
            summary: "Qwen Code CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "qwen",
            docs_url: "https://qwenlm.github.io/qwen-code-docs/en/users/overview/",
            note: Some("需要 Node.js >= 22。"),
            routes: QWEN_WSL_ROUTES,
        },
        (AgentKind::Kimi, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Kimi,
            summary: "Kimi Code CLI，通过 ACP 协议接入（kimi acp）",
            login_command: "kimi",
            docs_url: "https://moonshotai.github.io/kimi-code/en/guides/getting-started",
            note: Some("需要 Node.js >= 22.19.0。"),
            routes: KIMI_WIN_ROUTES,
        },
        (AgentKind::Kimi, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Kimi,
            summary: "Kimi Code CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "kimi",
            docs_url: "https://moonshotai.github.io/kimi-code/en/guides/getting-started",
            note: Some("需要 Node.js >= 22.19.0。"),
            routes: KIMI_WSL_ROUTES,
        },
        (AgentKind::Cursor, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Cursor,
            summary: "Cursor CLI，通过 ACP 协议接入（cursor-agent acp）",
            login_command: "cursor-agent login",
            docs_url: "https://cursor.com/docs/cli/acp",
            note: None,
            routes: CURSOR_WIN_ROUTES,
        },
        (AgentKind::Cursor, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Cursor,
            summary: "Cursor CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "cursor-agent login",
            docs_url: "https://cursor.com/docs/cli/acp",
            note: None,
            routes: CURSOR_WSL_ROUTES,
        },
        (AgentKind::Codebuddy, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Codebuddy,
            summary: "Codebuddy Code CLI，通过 ACP 协议接入（codebuddy --acp）",
            login_command: "codebuddy",
            docs_url: "https://cnb.cool/codebuddy/codebuddy-code",
            note: None,
            routes: CODEBUDDY_WIN_ROUTES,
        },
        (AgentKind::Codebuddy, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Codebuddy,
            summary: "Codebuddy Code CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "codebuddy",
            docs_url: "https://cnb.cool/codebuddy/codebuddy-code",
            note: None,
            routes: CODEBUDDY_WSL_ROUTES,
        },
        (AgentKind::Trae, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Trae,
            summary: "TRAE CLI，通过 ACP 协议接入（traecli acp serve）",
            login_command: "traecli login",
            docs_url: "https://docs.trae.cn/cli_agent-client-protocol",
            note: None,
            routes: TRAE_WIN_ROUTES,
        },
        (AgentKind::Trae, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Trae,
            summary: "TRAE CLI，在目标 WSL 发行版内通过 ACP 运行",
            login_command: "traecli login",
            docs_url: "https://docs.trae.cn/cli_agent-client-protocol",
            note: None,
            routes: TRAE_WSL_ROUTES,
        },
        (AgentKind::Acp, AgentInstallEnv::Windows) => AgentInstallGuide {
            kind: AgentKind::Acp,
            summary: "接入任意实现 ACP（JSON-RPC 2.0 over stdio）协议的 CLI Agent",
            login_command: "acp-agent",
            docs_url: "https://agentclientprotocol.com/",
            note: Some("请在「设置 → 智能体 → + 自定义 ACP Agent」中填写实际可执行文件与启动参数（例如 goose + acp）。"),
            routes: ACP_CUSTOM_WIN_ROUTES,
        },
        (AgentKind::Acp, AgentInstallEnv::Wsl) => AgentInstallGuide {
            kind: AgentKind::Acp,
            summary: "在目标 WSL 发行版内接入任意实现 ACP 协议的 CLI Agent",
            login_command: "acp-agent",
            docs_url: "https://agentclientprotocol.com/",
            note: Some("请在模板中填写 WSL 内可执行文件与启动参数。"),
            routes: ACP_CUSTOM_WSL_ROUTES,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_guides_provide_safe_whitelisted_routes_for_all_agents_and_envs() {
        for kind in AgentKind::ALL {
            for env in [AgentInstallEnv::Windows, AgentInstallEnv::Wsl] {
                let guide = agent_install_guide(kind, env);
                assert_eq!(guide.kind, kind);
                assert!(!guide.routes.is_empty(), "{kind:?}/{env:?} routes empty");
                assert!(
                    guide.docs_url.starts_with("https://"),
                    "{kind:?}/{env:?} docs_url must use https"
                );
                let rec_count = guide.routes.iter().filter(|r| r.recommended).count();
                assert_eq!(
                    rec_count, 1,
                    "{kind:?}/{env:?} must have exactly one recommended route"
                );
                for route in guide.routes {
                    assert!(!route.id.trim().is_empty());
                    assert!(!route.command.trim().is_empty());
                    assert!(!route.command.contains("dangerously-skip-permissions"));
                    assert!(!route.command.contains("http://"));
                }
            }
        }
        assert!(
            agent_install_guide(AgentKind::Claude, AgentInstallEnv::Windows)
                .routes
                .iter()
                .all(|r| r.id != "npm")
        );
        assert!(agent_install_guide(AgentKind::Pi, AgentInstallEnv::Windows)
            .routes
            .iter()
            .all(|r| r.id == "npm"));
    }

    #[test]
    fn capabilities_matrix_matches_agent_support() {
        let claude = AgentKind::Claude.capabilities();
        assert!(claude.supports_effort && claude.supports_fast_mode && claude.supports_ultracode);
        assert!(claude.supports_subagent_events && claude.supports_subagent_stop);
        assert_eq!(claude.image_transport, ImageTransport::Base64);

        let codex = AgentKind::Codex.capabilities();
        assert!(codex.supports_effort && codex.supports_fast_mode);
        assert!(!codex.supports_ultracode && !codex.supports_subagent_events);
        assert_eq!(codex.image_transport, ImageTransport::LocalImagePath);

        let pi = AgentKind::Pi.capabilities();
        assert!(pi.supports_effort && pi.supports_permission_switch);
        assert!(!pi.supports_fast_mode && !pi.supports_ultracode);
        assert_eq!(pi.image_transport, ImageTransport::Base64);

        for kind in AgentKind::ACP_PRESET_KINDS
            .into_iter()
            .chain(std::iter::once(AgentKind::Acp))
        {
            assert!(kind.is_acp());
            let caps = kind.capabilities();
            assert!(caps.supports_permission_switch);
            assert!(!caps.supports_fast_mode && !caps.supports_ultracode);
            assert_eq!(kind.protocol_badge(), "ACP");
            assert_eq!(AgentKind::parse(kind.as_str()), Some(kind));
            assert_eq!(AgentKind::parse(kind.ui_key()), Some(kind));
            assert_eq!(AgentKind::parse(kind.display_label()), Some(kind));
        }
    }

    #[test]
    fn parses_version_triplets_from_cli_banners() {
        assert_eq!(
            parse_version_triplet("2.1.332 (Claude Code)"),
            Some((2, 1, 332))
        );
        assert_eq!(
            parse_version_triplet("codex-cli 0.180.0"),
            Some((0, 180, 0))
        );
        assert_eq!(parse_version_triplet("pi 1.11.0"), Some((1, 11, 0)));
        assert_eq!(parse_version_triplet("2.1"), Some((2, 1, 0)));
        assert_eq!(parse_version_triplet("unknown"), None);
    }

    #[test]
    fn warns_only_when_version_is_below_supported_baseline() {
        assert!(version_compat_warning(AgentKind::Claude, "2.1.331 (Claude Code)").is_some());
        assert!(version_compat_warning(AgentKind::Claude, "2.1.332 (Claude Code)").is_none());
        assert!(version_compat_warning(AgentKind::Codex, "codex-cli 0.179.9").is_some());
        assert!(version_compat_warning(AgentKind::Codex, "codex-cli 0.180.0").is_none());
        assert!(version_compat_warning(AgentKind::Pi, "1.10.9").is_some());
        assert!(version_compat_warning(AgentKind::Pi, "1.11.0").is_none());
        assert!(version_compat_warning(AgentKind::Pi, "dev-build").is_none());
        assert!(version_compat_warning(AgentKind::Gemini, "0.1.0").is_none());
    }

    #[test]
    fn from_label_maps_agent_tabs_and_avoids_copilot_pi_collision() {
        assert_eq!(AgentKind::from_label("Claude Code"), AgentKind::Claude);
        assert_eq!(AgentKind::from_label("Codex"), AgentKind::Codex);
        assert_eq!(AgentKind::from_label("Pi"), AgentKind::Pi);
        assert_eq!(AgentKind::from_label("GitHub Copilot"), AgentKind::Copilot);
        assert_eq!(AgentKind::from_label("copilot"), AgentKind::Copilot);
        assert_eq!(AgentKind::from_label("Gemini CLI"), AgentKind::Gemini);
        assert_eq!(AgentKind::from_label("OpenCode"), AgentKind::OpenCode);
        assert_eq!(AgentKind::from_label("Qwen Code"), AgentKind::Qwen);
        assert_eq!(AgentKind::from_label("Kimi Code"), AgentKind::Kimi);
        assert_eq!(AgentKind::from_label("Cursor"), AgentKind::Cursor);
        assert_eq!(
            AgentKind::from_label("Codebuddy Code"),
            AgentKind::Codebuddy
        );
        assert_eq!(AgentKind::from_label("TRAE CLI"), AgentKind::Trae);
        assert_eq!(AgentKind::from_label("自定义 ACP"), AgentKind::Acp);
        assert_eq!(AgentKind::from_label("My Custom ACP Agent"), AgentKind::Acp);
        assert_eq!(AgentKind::from_label("unknown"), AgentKind::Claude);
        // Ensure "api" does not trigger Pi.
        assert_eq!(AgentKind::from_label("api-helper"), AgentKind::Claude);
    }

    #[test]
    fn default_acp_args_match_kettu_cli_conventions() {
        assert_eq!(AgentKind::Gemini.default_acp_args(), &["--acp"]);
        assert_eq!(AgentKind::OpenCode.default_acp_args(), &["acp"]);
        assert_eq!(AgentKind::Copilot.default_acp_args(), &["--acp"]);
        assert_eq!(AgentKind::Qwen.default_acp_args(), &["--acp"]);
        assert_eq!(AgentKind::Kimi.default_acp_args(), &["acp"]);
        assert_eq!(AgentKind::Cursor.default_acp_args(), &["acp"]);
        assert_eq!(AgentKind::Codebuddy.default_acp_args(), &["--acp"]);
        assert_eq!(AgentKind::Trae.default_acp_args(), &["acp", "serve"]);
        assert!(AgentKind::Acp.default_acp_args().is_empty());
        assert_eq!(AgentKind::Cursor.default_executable(), "cursor-agent");
        assert_eq!(AgentKind::Trae.default_executable(), "traecli");
    }
}
