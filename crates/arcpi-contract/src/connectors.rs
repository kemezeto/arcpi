//! 内置精选 MCP 连接器目录与纯辅助函数（零 IO，ADR-027 Phase 2b）。
//!
//! 本模块不伪造云端连接/安装次数；仅保留公开官方文档可核验的服务端点与包名，
//! 并将所选连接器转化为 `ManagedMcpServer` 交给 `arcpi-core` 托管与多 Agent 同步。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::extensions::{ManagedMcpServer, McpTargetScope, McpTransport};

/// 连接器一级分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectorCategory {
    Development,
    Cloud,
    Design,
    Data,
    Web,
    Productivity,
}

impl ConnectorCategory {
    pub const ALL: [Self; 6] = [
        Self::Development,
        Self::Cloud,
        Self::Design,
        Self::Data,
        Self::Web,
        Self::Productivity,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Development => "开发",
            Self::Cloud => "云服务",
            Self::Design => "设计",
            Self::Data => "文档与数据",
            Self::Web => "网页",
            Self::Productivity => "效率工具",
        }
    }
}

/// 连接器认证与运行方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorAuthKind {
    RemoteOAuth,
    RemoteOpen,
    RemoteLocalDesktop,
    RemoteApiKey,
    LocalStdio,
}

impl ConnectorAuthKind {
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::RemoteOAuth => "远程 HTTP · OAuth",
            Self::RemoteOpen => "远程 HTTP · 免密",
            Self::RemoteLocalDesktop => "本地桌面 HTTP",
            Self::RemoteApiKey => "远程 HTTP · Key",
            Self::LocalStdio => "本地 stdio",
        }
    }

    pub const fn is_remote(self) -> bool {
        matches!(
            self,
            Self::RemoteOAuth | Self::RemoteOpen | Self::RemoteLocalDesktop | Self::RemoteApiKey
        )
    }

    pub const fn action_label(self) -> &'static str {
        if self.is_remote() {
            "连接"
        } else {
            "安装"
        }
    }
}

/// 连接器类型筛选条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ConnectorFilterKind {
    #[default]
    All,
    Remote,
    Local,
    Installed,
}

impl ConnectorFilterKind {
    pub const ALL: [Self; 4] = [Self::All, Self::Remote, Self::Local, Self::Installed];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Remote => "远程连接",
            Self::Local => "本地安装",
            Self::Installed => "已添加",
        }
    }
}

/// 连接器预设传输定义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectorTransportPreset {
    Http {
        url: &'static str,
    },
    Stdio {
        command: &'static str,
        args: &'static [&'static str],
    },
}

/// 连接器安装/连接向导中的输入项定义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorInputSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub prefix: &'static str,
    pub required: bool,
    pub secret: bool,
    pub hint: &'static str,
}

/// 内置精选 MCP 连接器预设条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpConnectorPreset {
    pub id: &'static str,
    pub default_name: &'static str,
    pub title: &'static str,
    pub publisher: &'static str,
    pub official: bool,
    pub category: ConnectorCategory,
    pub description: &'static str,
    pub auth_kind: ConnectorAuthKind,
    pub auth_note: &'static str,
    pub badge_bg_rgb: u32,
    pub badge_glyph: &'static str,
    pub brand_icon: Option<&'static str>,
    pub keywords: &'static [&'static str],
    pub transport: ConnectorTransportPreset,
    pub inputs: &'static [ConnectorInputSpec],
}

const INPUT_AUTH_BEARER_OPT: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "Authorization",
    label: "API Key / 访问令牌（可选）",
    placeholder: "推荐填写 ${ENV_VAR} 或直接粘贴 Token",
    prefix: "Bearer ",
    required: false,
    secret: true,
    hint: "留空时将直接写入远程端点（支持 OAuth 的 Agent 首次调用时引导登录）",
}];

const INPUT_AUTH_BEARER_REQ: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "Authorization",
    label: "API Key / 访问令牌",
    placeholder: "推荐填写 ${API_KEY}",
    prefix: "Bearer ",
    required: true,
    secret: true,
    hint: "自动补全 Bearer 前缀；使用 ${ENV_VAR} 可避免明文落盘",
}];

const INPUT_CONTEXT7: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "CONTEXT7_API_KEY",
    label: "Context7 API Key（可选）",
    placeholder: "推荐填写 ${CONTEXT7_API_KEY}",
    prefix: "",
    required: false,
    secret: true,
    hint: "公开文档可免密使用，填入 Key 可提升速率限制",
}];

const INPUT_FIRECRAWL_HEADER: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "Authorization",
    label: "Firecrawl API Key",
    placeholder: "推荐填写 ${FIRECRAWL_API_KEY}",
    prefix: "Bearer ",
    required: true,
    secret: true,
    hint: "在 firecrawl.dev 获取 API Key，自动补全 Bearer 前缀",
}];

const INPUT_TAVILY_ENV: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "TAVILY_API_KEY",
    label: "Tavily API Key",
    placeholder: "推荐填写 ${TAVILY_API_KEY}",
    prefix: "",
    required: true,
    secret: true,
    hint: "在 app.tavily.com 获取 Key，推荐使用环境变量引用",
}];

const INPUT_BRAVE_ENV: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "BRAVE_API_KEY",
    label: "Brave Search API Key",
    placeholder: "推荐填写 ${BRAVE_API_KEY}",
    prefix: "",
    required: true,
    secret: true,
    hint: "在 api.search.brave.com 获取 API Key",
}];

const INPUT_PERPLEXITY_ENV: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "PERPLEXITY_API_KEY",
    label: "Perplexity API Key",
    placeholder: "推荐填写 ${PERPLEXITY_API_KEY}",
    prefix: "",
    required: true,
    secret: true,
    hint: "在 console.perplexity.ai 获取 API Key",
}];

const INPUT_EXA_HEADER: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "Authorization",
    label: "Exa API Key（可选）",
    placeholder: "推荐填写 ${EXA_API_KEY}",
    prefix: "Bearer ",
    required: false,
    secret: true,
    hint: "填 Key 可解锁更高配额；留空时由远程服务按免费额度或登录策略处理",
}];

const INPUT_MONGODB_ENV: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "MDB_MCP_CONNECTION_STRING",
    label: "MongoDB 连接串（可选）",
    placeholder: "推荐填写 ${MDB_MCP_CONNECTION_STRING}",
    prefix: "",
    required: false,
    secret: true,
    hint: "使用环境变量引用以防凭据明文写入配置文件",
}];

const INPUT_TERRAFORM_ENV: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "TFE_TOKEN",
    label: "Terraform Token（可选）",
    placeholder: "推荐填写 ${TFE_TOKEN}",
    prefix: "",
    required: false,
    secret: true,
    hint: "仅访问 Terraform Cloud / Enterprise 资源时需要",
}];

const INPUT_KLING_AUTH: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "Authorization",
    label: "可灵 API Token（可选）",
    placeholder: "推荐填写 ${KLING_API_TOKEN}",
    prefix: "Bearer ",
    required: false,
    secret: true,
    hint: "支持 OAuth 登录，也可直接使用环境变量引用传入令牌",
}];

const INPUT_YUQUE_AUTH: &[ConnectorInputSpec] = &[ConnectorInputSpec {
    key: "Authorization",
    label: "语雀 Token（可选）",
    placeholder: "推荐填写 ${YUQUE_TOKEN}",
    prefix: "Bearer ",
    required: false,
    secret: true,
    hint: "在语雀账户设置中生成个人访问令牌，推荐使用 ${YUQUE_TOKEN}",
}];

const INPUT_FILESYSTEM_DIR: &[ConnectorInputSpec] = &[];

const NOTE_OAUTH_AGENT: &str = "此服务使用远程 OAuth 认证。添加后同步到支持远程 OAuth 的 Agent（如 Claude Code / Codex），首次调用时按提示登录；也可在此可选填入个人令牌（推荐 ${ENV_VAR}）。";
const NOTE_LOCAL_DESKTOP: &str =
    "连接本机桌面端 MCP 服务。请先启动对应桌面应用并开启本地 MCP 服务开关。";

/// 内置精选官方 MCP 连接器目录（共 40 项，覆盖 6 大分类）。
pub const CURATED_MCP_CONNECTORS: &[McpConnectorPreset] = &[
    // --- 开发 (12) ---
    McpConnectorPreset {
        id: "io.github.github/github-mcp-server",
        default_name: "github",
        title: "GitHub",
        publisher: "GitHub",
        official: true,
        category: ConnectorCategory::Development,
        description: "管理仓库、Issue、Pull Request、工作流与代码搜索。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x24292F,
        badge_glyph: "GH",
        brand_icon: Some("github"),
        keywords: &["git", "repo", "pr", "issue", "代码仓库"],
        transport: ConnectorTransportPreset::Http {
            url: "https://api.githubcopilot.com/mcp/",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "io.github.ChromeDevTools/chrome-devtools-mcp",
        default_name: "chrome-devtools",
        title: "Chrome DevTools",
        publisher: "Google",
        official: true,
        category: ConnectorCategory::Development,
        description: "操控与调试 Chrome 浏览器，读取控制台日志、网络请求与性能轨迹。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 npx 启动，需已安装 Node.js 与 Chrome。",
        badge_bg_rgb: 0x1A73E8,
        badge_glyph: "CD",
        brand_icon: Some("chrome"),
        keywords: &["chrome", "browser", "devtools", "debug", "浏览器调试"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "chrome-devtools-mcp@latest"],
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "io.github.upstash/context7",
        default_name: "context7",
        title: "Context7",
        publisher: "Upstash",
        official: true,
        category: ConnectorCategory::Development,
        description: "为智能体实时检索最新开源库文档与准确 API 代码示例。",
        auth_kind: ConnectorAuthKind::RemoteOpen,
        auth_note: "可直接免密连接，也支持填写 CONTEXT7_API_KEY 提升配额。",
        badge_bg_rgb: 0x0D9488,
        badge_glyph: "C7",
        brand_icon: None,
        keywords: &["docs", "documentation", "upstash", "文档检索"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.context7.com/mcp",
        },
        inputs: INPUT_CONTEXT7,
    },
    McpConnectorPreset {
        id: "io.github.microsoft/playwright-mcp",
        default_name: "playwright",
        title: "Playwright",
        publisher: "Microsoft",
        official: true,
        category: ConnectorCategory::Development,
        description: "基于无障碍树的端到端浏览器自动化、表单交互与页面验证。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 npx 启动，需已安装 Node.js。",
        badge_bg_rgb: 0x2EAD33,
        badge_glyph: "PW",
        brand_icon: Some("playwright"),
        keywords: &["browser", "e2e", "automation", "testing", "自动化测试"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "@playwright/mcp@latest"],
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "io.github.getsentry/sentry-mcp",
        default_name: "sentry",
        title: "Sentry",
        publisher: "Sentry",
        official: true,
        category: ConnectorCategory::Development,
        description: "查询线上异常、堆栈详情、发行版本与问题趋势。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x362D59,
        badge_glyph: "SE",
        brand_icon: Some("sentry"),
        keywords: &["error", "monitoring", "trace", "错误监控"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.sentry.dev/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.microsoft/microsoft-learn-mcp",
        default_name: "microsoft-learn",
        title: "Microsoft Learn MCP",
        publisher: "Microsoft",
        official: true,
        category: ConnectorCategory::Development,
        description: "实时检索 Microsoft Learn、Azure、.NET 与 Windows 官方文档。",
        auth_kind: ConnectorAuthKind::RemoteOpen,
        auth_note: "公开官方文档端点，免密直连即可使用。",
        badge_bg_rgb: 0x0078D4,
        badge_glyph: "MS",
        brand_icon: None,
        keywords: &["microsoft", "learn", "windows", "dotnet", "docs"],
        transport: ConnectorTransportPreset::Http {
            url: "https://learn.microsoft.com/api/mcp",
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "co.huggingface/hf-mcp-server",
        default_name: "huggingface",
        title: "Hugging Face",
        publisher: "Hugging Face",
        official: true,
        category: ConnectorCategory::Development,
        description: "搜索模型、数据集、Spaces 与论文，查询 Hub 元信息。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0xE6A100,
        badge_glyph: "HF",
        brand_icon: None,
        keywords: &["hf", "model", "dataset", "ai", "ml", "模型"],
        transport: ConnectorTransportPreset::Http {
            url: "https://huggingface.co/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.stripe/mcp",
        default_name: "stripe",
        title: "Stripe",
        publisher: "Stripe",
        official: true,
        category: ConnectorCategory::Development,
        description: "查阅客户、账单、支付状态并检索 Stripe API 文档。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x635BFF,
        badge_glyph: "ST",
        brand_icon: Some("stripe"),
        keywords: &["payment", "billing", "支付"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.stripe.com/",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.gitlab/mcp",
        default_name: "gitlab",
        title: "GitLab",
        publisher: "GitLab",
        official: true,
        category: ConnectorCategory::Development,
        description: "读取与协作 GitLab 项目、Merge Request、Issue 与流水线。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0xE24329,
        badge_glyph: "GL",
        brand_icon: Some("gitlab"),
        keywords: &["git", "mr", "ci", "pipeline"],
        transport: ConnectorTransportPreset::Http {
            url: "https://gitlab.com/api/v4/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "dev.svelte/mcp",
        default_name: "svelte",
        title: "Svelte",
        publisher: "Svelte",
        official: true,
        category: ConnectorCategory::Development,
        description: "官方 Svelte 5 / SvelteKit 文档检索与代码规范检查。",
        auth_kind: ConnectorAuthKind::RemoteOpen,
        auth_note: "官方远程文档端点，免密直连即可使用。",
        badge_bg_rgb: 0xFF3E00,
        badge_glyph: "SV",
        brand_icon: None,
        keywords: &["sveltekit", "frontend", "前端"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.svelte.dev/mcp",
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "com.postman/postman-mcp-server",
        default_name: "postman",
        title: "Postman",
        publisher: "Postman",
        official: true,
        category: ConnectorCategory::Development,
        description: "浏览 API 集合、环境变量与接口规范并辅助联调。",
        auth_kind: ConnectorAuthKind::RemoteApiKey,
        auth_note: "需要 Postman API Key（推荐写入环境变量 POSTMAN_API_KEY）。",
        badge_bg_rgb: 0xFF6C37,
        badge_glyph: "PM",
        brand_icon: None,
        keywords: &["api", "rest", "collection", "接口调试"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.postman.com/mcp",
        },
        inputs: INPUT_AUTH_BEARER_REQ,
    },
    McpConnectorPreset {
        id: "io.modelcontextprotocol/filesystem",
        default_name: "filesystem",
        title: "Filesystem",
        publisher: "MCP",
        official: true,
        category: ConnectorCategory::Development,
        description: "官方本地文件系统 MCP，提供受限目录的读写与搜索能力。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "默认挂载当前目录；添加后可在「MCP 服务」中编辑允许访问的目录参数。",
        badge_bg_rgb: 0x475569,
        badge_glyph: "FS",
        brand_icon: None,
        keywords: &["file", "local", "folder", "文件"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "@modelcontextprotocol/server-filesystem", "."],
        },
        inputs: INPUT_FILESYSTEM_DIR,
    },
    // --- 云服务 (6) ---
    McpConnectorPreset {
        id: "com.cloudflare.mcp/mcp",
        default_name: "cloudflare-docs",
        title: "Cloudflare Docs",
        publisher: "Cloudflare",
        official: true,
        category: ConnectorCategory::Cloud,
        description: "检索 Cloudflare Workers、Pages、R2、D1 与 Zero Trust 文档。",
        auth_kind: ConnectorAuthKind::RemoteOpen,
        auth_note: "官方公开文档服务，免密直连即可使用。",
        badge_bg_rgb: 0xF38020,
        badge_glyph: "CF",
        brand_icon: Some("cloudflare"),
        keywords: &["workers", "cdn", "dns", "cloud"],
        transport: ConnectorTransportPreset::Http {
            url: "https://docs.mcp.cloudflare.com/mcp",
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "com.vercel/vercel-mcp",
        default_name: "vercel",
        title: "Vercel",
        publisher: "Vercel",
        official: true,
        category: ConnectorCategory::Cloud,
        description: "查看部署记录、构建日志、项目配置与域名状态。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x111827,
        badge_glyph: "VC",
        brand_icon: Some("vercel"),
        keywords: &["deploy", "nextjs", "frontend", "部署"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.vercel.com/",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.microsoft/azure",
        default_name: "azure",
        title: "Azure",
        publisher: "Microsoft",
        official: true,
        category: ConnectorCategory::Cloud,
        description: "查询与操作 Azure 资源、日志、存储与云端诊断信息。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 npx 启动，沿用本机 Azure CLI 登录态。",
        badge_bg_rgb: 0x0089D6,
        badge_glyph: "AZ",
        brand_icon: None,
        keywords: &["cloud", "microsoft", "k8s", "微软云"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "@azure/mcp@latest", "server", "start"],
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "io.github.hashicorp/terraform-mcp-server",
        default_name: "terraform",
        title: "Terraform",
        publisher: "HashiCorp",
        official: true,
        category: ConnectorCategory::Cloud,
        description: "检索 Provider 文档、模块信息与基础设施状态。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 uvx/npx 或 Docker 运行；如需访问 TFC 可填写 TFE_TOKEN。",
        badge_bg_rgb: 0x7B42BC,
        badge_glyph: "TF",
        brand_icon: None,
        keywords: &["iac", "devops", "hashicorp", "基础设施"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "terraform-mcp-server@latest"],
        },
        inputs: INPUT_TERRAFORM_ENV,
    },
    McpConnectorPreset {
        id: "io.github.grafana/mcp-grafana",
        default_name: "grafana",
        title: "Grafana",
        publisher: "Grafana",
        official: true,
        category: ConnectorCategory::Cloud,
        description: "查询 Grafana 仪表盘、Prometheus 指标与告警上下文。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "本地启动后在「MCP 服务」中补充 GRAFANA_URL 与 GRAFANA_API_KEY。",
        badge_bg_rgb: 0xF46800,
        badge_glyph: "GF",
        brand_icon: None,
        keywords: &["metrics", "logs", "prometheus", "监控"],
        transport: ConnectorTransportPreset::Stdio {
            command: "uvx",
            args: &["mcp-grafana"],
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "io.github.TencentCloudBase/cloudbase-mcp",
        default_name: "cloudbase",
        title: "腾讯云开发 CloudBase",
        publisher: "Tencent Cloud",
        official: true,
        category: ConnectorCategory::Cloud,
        description: "管理腾讯云开发云函数、数据库、静态托管与环境配置。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 npx 启动，首次使用按提示完成环境授权。",
        badge_bg_rgb: 0x0052D9,
        badge_glyph: "CB",
        brand_icon: None,
        keywords: &["云开发", "腾讯云", "tencent", "serverless"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "@cloudbase/cloudbase-mcp@latest"],
        },
        inputs: &[],
    },
    // --- 设计 (5) ---
    McpConnectorPreset {
        id: "com.figma.mcp/mcp",
        default_name: "figma",
        title: "Figma MCP Server",
        publisher: "Figma",
        official: true,
        category: ConnectorCategory::Design,
        description: "直连 Figma Desktop 本地 MCP，读取设计稿节点、样式变量与布局。",
        auth_kind: ConnectorAuthKind::RemoteLocalDesktop,
        auth_note: NOTE_LOCAL_DESKTOP,
        badge_bg_rgb: 0xA259FF,
        badge_glyph: "FG",
        brand_icon: Some("figma"),
        keywords: &["design", "ui", "dev mode", "设计稿"],
        transport: ConnectorTransportPreset::Http {
            url: "http://127.0.0.1:3845/mcp",
        },
        inputs: &[],
    },
    McpConnectorPreset {
        id: "com.canva.mcp/mcp",
        default_name: "canva",
        title: "Canva MCP",
        publisher: "Canva",
        official: true,
        category: ConnectorCategory::Design,
        description: "创建、检索、编辑与导出 Canva 平面设计与演示文稿。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x00C4CC,
        badge_glyph: "CV",
        brand_icon: None,
        keywords: &["poster", "design", "slides", "海报"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.canva.com/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "io.github.klingai-dev/kling-ai-cn",
        default_name: "kling-ai-cn",
        title: "可灵 AI 中国区",
        publisher: "Kling AI",
        official: true,
        category: ConnectorCategory::Design,
        description: "调用可灵中国区图像与视频生成能力，支持 OAuth 或令牌接入。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x10B981,
        badge_glyph: "KL",
        brand_icon: None,
        keywords: &["可灵", "keling", "kling", "video", "image", "视频生成"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.klingai.com/cn/mcp",
        },
        inputs: INPUT_KLING_AUTH,
    },
    McpConnectorPreset {
        id: "io.github.miroapp/mcp-server",
        default_name: "miro",
        title: "Miro",
        publisher: "Miro",
        official: true,
        category: ConnectorCategory::Design,
        description: "读取与整理 Miro 白板上的流程图、便签与架构草图。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0xFFD02F,
        badge_glyph: "MR",
        brand_icon: Some("miro"),
        keywords: &["whiteboard", "diagram", "白板"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.miro.com/",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.webflow/mcp",
        default_name: "webflow",
        title: "Webflow",
        publisher: "Webflow",
        official: true,
        category: ConnectorCategory::Design,
        description: "管理 Webflow 站点页面、CMS 集合与自定义组件。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x146EF5,
        badge_glyph: "WF",
        brand_icon: Some("webflow"),
        keywords: &["cms", "website", "建站"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.webflow.com/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    // --- 文档与数据 (6) ---
    McpConnectorPreset {
        id: "com.supabase/mcp",
        default_name: "supabase",
        title: "Supabase",
        publisher: "Supabase",
        official: true,
        category: ConnectorCategory::Data,
        description: "查询与管理 Supabase 数据库表、迁移脚本、日志与边缘函数。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x3ECF8E,
        badge_glyph: "SB",
        brand_icon: Some("supabase"),
        keywords: &["postgres", "database", "sql", "数据库"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.supabase.com/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.neon/mcp",
        default_name: "neon",
        title: "Neon",
        publisher: "Neon",
        official: true,
        category: ConnectorCategory::Data,
        description: "管理 Serverless Postgres 分支、Schema 与 SQL 调优。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x00E599,
        badge_glyph: "NE",
        brand_icon: None,
        keywords: &["postgres", "serverless", "db", "数据库"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.neon.tech/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "io.prisma/mcp",
        default_name: "prisma",
        title: "Prisma",
        publisher: "Prisma",
        official: true,
        category: ConnectorCategory::Data,
        description: "操作 Prisma Postgres 实例、Schema 与数据库迁移工作流。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x2D3748,
        badge_glyph: "PR",
        brand_icon: Some("prisma"),
        keywords: &["orm", "database", "postgres"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.prisma.io/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "io.github.mongodb-js/mongodb-mcp-server",
        default_name: "mongodb",
        title: "MongoDB",
        publisher: "MongoDB",
        official: true,
        category: ConnectorCategory::Data,
        description: "连接 MongoDB 或 Atlas 集群，探索集合索引与执行聚合查询。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 npx 启动，建议通过 ${MDB_MCP_CONNECTION_STRING} 传入连接串。",
        badge_bg_rgb: 0x00ED64,
        badge_glyph: "MG",
        brand_icon: Some("mongodb"),
        keywords: &["nosql", "atlas", "db", "文档数据库"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "mongodb-mcp-server@latest"],
        },
        inputs: INPUT_MONGODB_ENV,
    },
    McpConnectorPreset {
        id: "com.posthog/mcp",
        default_name: "posthog",
        title: "PostHog",
        publisher: "PostHog",
        official: true,
        category: ConnectorCategory::Data,
        description: "读取产品分析指标、漏斗事件、Feature Flags 与异常记录。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x1D4AFF,
        badge_glyph: "PH",
        brand_icon: Some("posthog"),
        keywords: &["analytics", "events", "flags", "埋点"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.posthog.com/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "io.github.firebase/firebase-mcp",
        default_name: "firebase",
        title: "Firebase",
        publisher: "Google",
        official: true,
        category: ConnectorCategory::Data,
        description: "访问 Firebase 项目、Firestore、Authentication 与托管配置。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "通过本机 npx 启动，沿用本机 Firebase CLI 登录态。",
        badge_bg_rgb: 0xFFCA28,
        badge_glyph: "FB",
        brand_icon: Some("firebase"),
        keywords: &["firestore", "google", "baas"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "firebase-tools@latest", "mcp"],
        },
        inputs: &[],
    },
    // --- 网页 (5) ---
    McpConnectorPreset {
        id: "ai.exa/exa",
        default_name: "exa",
        title: "Exa",
        publisher: "Exa",
        official: true,
        category: ConnectorCategory::Web,
        description: "面向 AI 的语义网页搜索与正文抓取服务。",
        auth_kind: ConnectorAuthKind::RemoteOpen,
        auth_note: "支持直接连接；填入 Exa API Key（推荐 ${EXA_API_KEY}）可提高并发与配额。",
        badge_bg_rgb: 0x1D4ED8,
        badge_glyph: "EX",
        brand_icon: None,
        keywords: &["search", "web", "crawl", "搜索"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.exa.ai/mcp",
        },
        inputs: INPUT_EXA_HEADER,
    },
    McpConnectorPreset {
        id: "io.github.tavily-ai/tavily-mcp",
        default_name: "tavily",
        title: "Tavily",
        publisher: "Tavily",
        official: true,
        category: ConnectorCategory::Web,
        description: "为智能体提供实时网页检索、内容抽取与站点地图遍历。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "需本机安装 Node.js 并配置 TAVILY_API_KEY。",
        badge_bg_rgb: 0x64748B,
        badge_glyph: "TV",
        brand_icon: None,
        keywords: &["search", "extract", "web", "搜索"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "tavily-mcp@latest"],
        },
        inputs: INPUT_TAVILY_ENV,
    },
    McpConnectorPreset {
        id: "io.github.firecrawl/firecrawl-mcp-server",
        default_name: "firecrawl",
        title: "Firecrawl MCP Server",
        publisher: "Firecrawl",
        official: true,
        category: ConnectorCategory::Web,
        description: "将任意网页抓取、爬取并清洗为适合 LLM 使用的结构化 Markdown。",
        auth_kind: ConnectorAuthKind::RemoteApiKey,
        auth_note: "需要 Firecrawl API Key（推荐 ${FIRECRAWL_API_KEY}）。",
        badge_bg_rgb: 0xF97316,
        badge_glyph: "FC",
        brand_icon: None,
        keywords: &["scrape", "crawl", "markdown", "网页抓取"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.firecrawl.dev/mcp",
        },
        inputs: INPUT_FIRECRAWL_HEADER,
    },
    McpConnectorPreset {
        id: "io.github.brave/brave-search-mcp-server",
        default_name: "brave-search",
        title: "Brave Search",
        publisher: "Brave",
        official: true,
        category: ConnectorCategory::Web,
        description: "独立索引的网页搜索与本地信息检索 MCP 服务。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "需本机安装 Node.js 并配置 BRAVE_API_KEY。",
        badge_bg_rgb: 0xFB542B,
        badge_glyph: "BS",
        brand_icon: None,
        keywords: &["search", "privacy", "搜索"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "@brave/brave-search-mcp-server"],
        },
        inputs: INPUT_BRAVE_ENV,
    },
    McpConnectorPreset {
        id: "ai.perplexity/mcp-server",
        default_name: "perplexity",
        title: "Perplexity",
        publisher: "Perplexity",
        official: true,
        category: ConnectorCategory::Web,
        description: "调用 Perplexity Sonar 检索并汇总带引用的最新网络答案。",
        auth_kind: ConnectorAuthKind::LocalStdio,
        auth_note: "需本机安装 Node.js 并配置 PERPLEXITY_API_KEY。",
        badge_bg_rgb: 0x0F766E,
        badge_glyph: "PX",
        brand_icon: None,
        keywords: &["sonar", "search", "citation", "搜索"],
        transport: ConnectorTransportPreset::Stdio {
            command: "npx",
            args: &["-y", "@perplexity-ai/mcp-server"],
        },
        inputs: INPUT_PERPLEXITY_ENV,
    },
    // --- 效率工具 (6) ---
    McpConnectorPreset {
        id: "com.notion/mcp",
        default_name: "notion",
        title: "Notion",
        publisher: "Notion",
        official: true,
        category: ConnectorCategory::Productivity,
        description: "搜索、阅读、创建与更新 Notion 页面和数据库记录。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x1F2937,
        badge_glyph: "N",
        brand_icon: Some("notion"),
        keywords: &["docs", "wiki", "notes", "笔记", "知识库"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.notion.com/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "app.linear/linear",
        default_name: "linear",
        title: "Linear",
        publisher: "Linear",
        official: true,
        category: ConnectorCategory::Productivity,
        description: "查询与更新 Linear Issue、项目周期、文档与研发看板。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x5E6AD2,
        badge_glyph: "LN",
        brand_icon: Some("linear"),
        keywords: &["issue", "project", "kanban", "任务管理"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.linear.app/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.atlassian/atlassian-mcp-server",
        default_name: "atlassian",
        title: "Atlassian (Jira / Confluence)",
        publisher: "Atlassian",
        official: true,
        category: ConnectorCategory::Productivity,
        description: "检索与更新 Jira 工单和 Confluence 知识库文档。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0x0052CC,
        badge_glyph: "AT",
        brand_icon: Some("atlassian"),
        keywords: &["jira", "confluence", "wiki", "工单"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.atlassian.com/v1/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "com.zapier/mcp",
        default_name: "zapier",
        title: "Zapier",
        publisher: "Zapier",
        official: true,
        category: ConnectorCategory::Productivity,
        description: "通过 Zapier MCP 桥接数千款 SaaS 应用与自动化动作。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0xFF4A00,
        badge_glyph: "ZP",
        brand_icon: None,
        keywords: &["automation", "workflow", "saas", "自动化"],
        transport: ConnectorTransportPreset::Http {
            url: "https://mcp.zapier.com/api/mcp/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "net.todoist/mcp",
        default_name: "todoist",
        title: "Todoist",
        publisher: "Doist",
        official: true,
        category: ConnectorCategory::Productivity,
        description: "管理个人与团队待办任务、清单项目、标签与截止日期。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: NOTE_OAUTH_AGENT,
        badge_bg_rgb: 0xE44332,
        badge_glyph: "TD",
        brand_icon: Some("todoist"),
        keywords: &["todo", "tasks", "待办"],
        transport: ConnectorTransportPreset::Http {
            url: "https://ai.todoist.net/mcp",
        },
        inputs: INPUT_AUTH_BEARER_OPT,
    },
    McpConnectorPreset {
        id: "io.github.yuque/yuque-mcp",
        default_name: "yuque",
        title: "语雀 Yuque",
        publisher: "Yuque",
        official: true,
        category: ConnectorCategory::Productivity,
        description: "检索与读写语雀知识库文档，适合中文研发团队协作。",
        auth_kind: ConnectorAuthKind::RemoteOAuth,
        auth_note: "可填写语雀个人访问令牌（推荐 ${YUQUE_TOKEN}）或按远程服务授权接入。",
        badge_bg_rgb: 0x00B96B,
        badge_glyph: "语",
        brand_icon: None,
        keywords: &["语雀", "yuque", "wiki", "知识库", "文档"],
        transport: ConnectorTransportPreset::Http {
            url: "https://www.yuque.com/mcp",
        },
        inputs: INPUT_YUQUE_AUTH,
    },
];

/// 按 ID 查找内置精选连接器预设。
pub fn curated_connector_by_id(id: &str) -> Option<&'static McpConnectorPreset> {
    CURATED_MCP_CONNECTORS.iter().find(|p| p.id == id)
}

pub(crate) fn normalize_url(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

/// 在当前已托管 MCP 列表中查找与预设匹配的服务。
/// 匹配顺序：同名（忽略大小写） → 同 HTTP URL（忽略尾斜杠） → 同 stdio 命令与参数。
pub fn find_matching_managed_mcp<'a>(
    preset: &McpConnectorPreset,
    managed: &'a [ManagedMcpServer],
) -> Option<&'a ManagedMcpServer> {
    let default_name = preset.default_name;
    managed.iter().find(|srv| {
        if srv.name.eq_ignore_ascii_case(default_name) {
            return true;
        }
        match (&preset.transport, &srv.transport) {
            (
                ConnectorTransportPreset::Http { url: p_url },
                McpTransport::Http { url: s_url, .. },
            ) => normalize_url(p_url).eq_ignore_ascii_case(normalize_url(s_url)),
            (
                ConnectorTransportPreset::Stdio {
                    command: p_cmd,
                    args: p_args,
                },
                McpTransport::Stdio {
                    command: s_cmd,
                    args: s_args,
                    ..
                },
            ) => {
                p_cmd.eq_ignore_ascii_case(s_cmd.trim())
                    && p_args.len() == s_args.len()
                    && p_args
                        .iter()
                        .zip(s_args.iter())
                        .all(|(a, b)| a == &b.trim())
            }
            _ => false,
        }
    })
}

/// 按分类、类型筛选与关键词过滤连接器列表（零 IO 纯函数）。
pub fn filter_connectors(
    category: Option<ConnectorCategory>,
    filter: ConnectorFilterKind,
    query: &str,
    managed: &[ManagedMcpServer],
) -> Vec<&'static McpConnectorPreset> {
    let needle = query.trim().to_lowercase();
    CURATED_MCP_CONNECTORS
        .iter()
        .filter(|preset| category.is_none_or(|c| preset.category == c))
        .filter(|preset| match filter {
            ConnectorFilterKind::All => true,
            ConnectorFilterKind::Remote => preset.auth_kind.is_remote(),
            ConnectorFilterKind::Local => !preset.auth_kind.is_remote(),
            ConnectorFilterKind::Installed => find_matching_managed_mcp(preset, managed).is_some(),
        })
        .filter(|preset| {
            if needle.is_empty() {
                return true;
            }
            preset.title.to_lowercase().contains(&needle)
                || preset.id.to_lowercase().contains(&needle)
                || preset.default_name.to_lowercase().contains(&needle)
                || preset.publisher.to_lowercase().contains(&needle)
                || preset.description.to_lowercase().contains(&needle)
                || preset.category.label().to_lowercase().contains(&needle)
                || preset
                    .keywords
                    .iter()
                    .any(|kw| kw.to_lowercase().contains(&needle))
        })
        .collect()
}

/// 将连接器预设与用户填写的参数组装为可保存的 `ManagedMcpServer`。
pub fn build_managed_mcp_from_connector(
    preset: &McpConnectorPreset,
    custom_name: &str,
    input_values: &[(String, String)],
    scope: McpTargetScope,
) -> Result<ManagedMcpServer, String> {
    let name = custom_name.trim();
    if name.is_empty() {
        return Err("请输入 MCP 服务名称".to_owned());
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '\\')
    {
        return Err("服务名称不能包含空白、控制字符或路径分隔符".to_owned());
    }

    let mut pairs = BTreeMap::new();
    for spec in preset.inputs {
        let raw_val = input_values
            .iter()
            .find(|(k, _)| k == spec.key)
            .map(|(_, v)| v.trim())
            .unwrap_or("");
        if raw_val.is_empty() {
            if spec.required {
                return Err(format!("请填写「{}」", spec.label));
            }
            continue;
        }
        let final_val = if !spec.prefix.is_empty()
            && !raw_val
                .to_ascii_lowercase()
                .starts_with(&spec.prefix.to_ascii_lowercase())
        {
            format!("{}{}", spec.prefix, raw_val)
        } else {
            raw_val.to_owned()
        };
        pairs.insert(spec.key.to_owned(), final_val);
    }

    let transport = match preset.transport {
        ConnectorTransportPreset::Http { url } => McpTransport::Http {
            url: url.to_owned(),
            headers: pairs,
        },
        ConnectorTransportPreset::Stdio { command, args } => McpTransport::Stdio {
            command: command.to_owned(),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            env: pairs,
        },
    };

    Ok(ManagedMcpServer {
        id: String::new(),
        name: name.to_owned(),
        enabled: true,
        transport,
        scope,
        source_label: Some("连接器".to_owned()),
        updated_at_ms: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn curated_catalog_has_unique_ids_names_and_valid_transports() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut counts = BTreeMap::new();

        for preset in CURATED_MCP_CONNECTORS {
            assert!(ids.insert(preset.id), "duplicate id: {}", preset.id);
            assert!(
                names.insert(preset.default_name),
                "duplicate default_name: {}",
                preset.default_name
            );
            assert!(!preset.title.trim().is_empty());
            assert!(!preset.publisher.trim().is_empty());
            assert!(!preset.description.trim().is_empty());
            match preset.transport {
                ConnectorTransportPreset::Http { url } => {
                    assert!(
                        url.starts_with("http://") || url.starts_with("https://"),
                        "invalid url for {}: {url}",
                        preset.id
                    );
                }
                ConnectorTransportPreset::Stdio { command, .. } => {
                    assert!(
                        !command.trim().is_empty(),
                        "empty command for {}",
                        preset.id
                    );
                }
            }
            *counts.entry(preset.category.label()).or_insert(0usize) += 1;
        }

        assert!(CURATED_MCP_CONNECTORS.len() >= 36);
        for cat in ConnectorCategory::ALL {
            assert!(
                counts.get(cat.label()).copied().unwrap_or(0) >= 4,
                "category {} has fewer than 4 connectors",
                cat.label()
            );
        }
    }

    #[test]
    fn filter_connectors_supports_category_kind_and_chinese_keywords() {
        let design = filter_connectors(
            Some(ConnectorCategory::Design),
            ConnectorFilterKind::All,
            "",
            &[],
        );
        assert!(design.iter().any(|p| p.default_name == "figma"));
        assert!(design.iter().any(|p| p.default_name == "kling-ai-cn"));

        let kling = filter_connectors(None, ConnectorFilterKind::All, "可灵", &[]);
        assert_eq!(kling.len(), 1);
        assert_eq!(kling[0].default_name, "kling-ai-cn");

        let yuque = filter_connectors(None, ConnectorFilterKind::All, "语雀", &[]);
        assert_eq!(yuque.len(), 1);
        assert_eq!(yuque[0].default_name, "yuque");

        let remotes = filter_connectors(None, ConnectorFilterKind::Remote, "", &[]);
        let locals = filter_connectors(None, ConnectorFilterKind::Local, "", &[]);
        assert!(remotes.iter().all(|p| p.auth_kind.is_remote()));
        assert!(locals.iter().all(|p| !p.auth_kind.is_remote()));
        assert_eq!(remotes.len() + locals.len(), CURATED_MCP_CONNECTORS.len());
    }

    #[test]
    fn find_matching_managed_mcp_matches_name_url_and_stdio() {
        let github = curated_connector_by_id("io.github.github/github-mcp-server").unwrap();
        let figma = curated_connector_by_id("com.figma.mcp/mcp").unwrap();
        let playwright = curated_connector_by_id("io.github.microsoft/playwright-mcp").unwrap();

        let managed = vec![
            ManagedMcpServer {
                id: "1".to_owned(),
                name: "GITHUB".to_owned(),
                enabled: true,
                transport: McpTransport::Http {
                    url: "https://example.com/other".to_owned(),
                    headers: BTreeMap::new(),
                },
                scope: McpTargetScope::All,
                source_label: None,
                updated_at_ms: 0,
            },
            ManagedMcpServer {
                id: "2".to_owned(),
                name: "my-figma".to_owned(),
                enabled: true,
                transport: McpTransport::Http {
                    url: "http://127.0.0.1:3845/mcp/".to_owned(),
                    headers: BTreeMap::new(),
                },
                scope: McpTargetScope::All,
                source_label: None,
                updated_at_ms: 0,
            },
            ManagedMcpServer {
                id: "3".to_owned(),
                name: "pw".to_owned(),
                enabled: true,
                transport: McpTransport::Stdio {
                    command: "npx".to_owned(),
                    args: vec!["-y".to_owned(), "@playwright/mcp@latest".to_owned()],
                    env: BTreeMap::new(),
                },
                scope: McpTargetScope::All,
                source_label: None,
                updated_at_ms: 0,
            },
        ];

        assert_eq!(find_matching_managed_mcp(github, &managed).unwrap().id, "1");
        assert_eq!(find_matching_managed_mcp(figma, &managed).unwrap().id, "2");
        assert_eq!(
            find_matching_managed_mcp(playwright, &managed).unwrap().id,
            "3"
        );

        let installed = filter_connectors(None, ConnectorFilterKind::Installed, "", &managed);
        assert_eq!(installed.len(), 3);
    }

    #[test]
    fn build_managed_mcp_validates_required_applies_prefix_and_redacts() {
        let firecrawl =
            curated_connector_by_id("io.github.firecrawl/firecrawl-mcp-server").unwrap();
        let err =
            build_managed_mcp_from_connector(firecrawl, "firecrawl", &[], McpTargetScope::All)
                .unwrap_err();
        assert!(err.contains("Firecrawl API Key"));

        let srv_env = build_managed_mcp_from_connector(
            firecrawl,
            "firecrawl",
            &[(
                "Authorization".to_owned(),
                "${FIRECRAWL_API_KEY}".to_owned(),
            )],
            McpTargetScope::All,
        )
        .unwrap();
        assert_eq!(srv_env.source_label.as_deref(), Some("连接器"));
        match &srv_env.transport {
            McpTransport::Http { headers, .. } => {
                assert_eq!(
                    headers.get("Authorization").map(String::as_str),
                    Some("Bearer ${FIRECRAWL_API_KEY}")
                );
            }
            _ => panic!("expected http"),
        }
        match srv_env.redacted().transport {
            McpTransport::Http { headers, .. } => {
                assert_eq!(
                    headers.get("Authorization").map(String::as_str),
                    Some("Bearer ${FIRECRAWL_API_KEY}")
                );
            }
            _ => panic!("expected http"),
        }

        let srv_secret = build_managed_mcp_from_connector(
            firecrawl,
            "firecrawl",
            &[(
                "Authorization".to_owned(),
                "Bearer fc-raw-secret".to_owned(),
            )],
            McpTargetScope::All,
        )
        .unwrap();
        match srv_secret.redacted().transport {
            McpTransport::Http { headers, .. } => {
                assert_eq!(
                    headers.get("Authorization").map(String::as_str),
                    Some("••••")
                );
            }
            _ => panic!("expected http"),
        }

        let tavily = curated_connector_by_id("io.github.tavily-ai/tavily-mcp").unwrap();
        let stdio_srv = build_managed_mcp_from_connector(
            tavily,
            "tavily",
            &[("TAVILY_API_KEY".to_owned(), "tvly-123".to_owned())],
            McpTargetScope::All,
        )
        .unwrap();
        match stdio_srv.transport {
            McpTransport::Stdio { command, args, env } => {
                assert_eq!(command, "npx");
                assert_eq!(args, vec!["-y", "tavily-mcp@latest"]);
                assert_eq!(
                    env.get("TAVILY_API_KEY").map(String::as_str),
                    Some("tvly-123")
                );
            }
            _ => panic!("expected stdio"),
        }
    }
}
