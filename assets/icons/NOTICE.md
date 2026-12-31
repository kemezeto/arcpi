# 图标资源署名与许可说明（Third-Party Icon Notices）

本目录内嵌的界面矢量图标遵循各自上游许可，文件浏览器中的类型图标（`crates/arcpi-kit/src/file_icons.rs`）为程序化自绘实现，不在此清单内。

## 1. theSVG UI Icons（`@thesvg/ui@5.1.0`，57 个）

- **来源**：thesvg UI icons by GLINR Studios — https://thesvg.org/ui
- **仓库**：https://github.com/glincker/thesvg
- **许可**：Creative Commons Attribution 4.0 International (**CC BY 4.0**)
  - 许可文本：https://github.com/glincker/thesvg/blob/main/licenses/thesvg-ui-icons-license.md
- **样式生成说明**：由官方引擎 `src/lib/ui-icons/engine/render.ts` 直接按 Style Lab **`柔和`（`soft`）** 预设重新生成（`variant: "fill"`, `corner: "round"`, `radius: 3.5`, `strokeWidth: 1.75`, `cap: "round"`, `join: "round"`, `cutTerminals: false`, `scale: 1`, `shadow: 0`）：
  - 纯线条图标（11 个）按引擎 `fillFallbackBoost: 1.3` 自动平衡为 `stroke-width="2.28"`
  - 裁剪掉未被引用的冗余遮罩定义（保留内部镂空 `-k` / `-o` 遮罩）
  - 所有颜色继续使用 `currentColor`，按语义表（对齐官方 `default-color.ts` 并映射到 `FmPalette`）与深/灰/浅主题动态着色
- **别名映射（3 个 + 1 个镜像）**：
  - `folder-code.svg` ← `folder-git-2`
  - `key-round.svg` ← `key`
  - `undo-2.svg` ← `undo`
  - `panel-right.svg` ← `panel-left` 水平镜像
- **直接引用（53 个）**：
  `archive`, `arrow-up`, `arrow-up-down`, `bell`, `bot`, `brain`, `chart-column`, `chevron-down`, `chevron-right`, `chevron-up`, `clipboard-paste`, `columns-2`, `copy`, `cpu`, `ellipsis`, `file-text`, `folder`, `folder-input`, `folder-plus`, `folders`, `git-fork`, `globe`, `grip-vertical`, `house`, `info`, `keyboard`, `layout-grid`, `layout-list`, `list`, `list-plus`, `message-square`, `minus`, `moon`, `palette`, `panel-left`, `pencil`, `pin`, `plus`, `radio`, `refresh-cw`, `search`, `settings`, `shield`, `square`, `square-check`, `star`, `sun`, `terminal`, `trash`, `user`, `workflow-graph`, `wrench`, `x`

## 2. Lucide（`1.89.0`，3 个回退引用）

- **来源**：Lucide Icons — https://lucide.dev
- **许可**：ISC License
- **保留原因**（`@thesvg/ui@5.1.0` 中无直接语义对应）：
  - `columns-3.svg`
  - `hard-drive.svg`
  - `text-align-justify.svg`

## 3. 操作系统品牌图标（`assets/icons/os/`，2 个）

- **来源**：thesvg 品牌图标集合 — https://thesvg.org（取自 `microsoft/default.svg` 与 `linux/default.svg`）
- **说明**：仅用于标识「此电脑 / 本机（Windows）」与「WSL（Linux）」主机环境，保留原始品牌配色并通过 GPUI `img()` 渲染多色与渐变；对应原占位图标 `laptop.svg` 已按需移除。商标归各自权利人所有。

## 4. Agent 品牌图标（`assets/icons/agents/`，3 个）

- **来源**：thesvg 品牌图标集合 — https://thesvg.org
  - `claude.svg` ← `claude-code/color.svg`（原版珊瑚色 `#D97757`，渲染时通过 `agent_brand_color` 动态注入）
  - `codex.svg` ← `openai-chatgpt/default.svg`（ChatGPT 经典花瓣徽标，翡翠绿 `#10A37F`）
  - `pi.svg` ← `pi/default.svg`（彩色紫罗兰：浅色 `#7C3AED` / 暗色 `#A78BFA`）
- **说明**：保留 `fill="currentColor"` 以确保高 DPI 矢量渲染与亮/暗主题对比度清晰，商标归各自权利人所有。

## 5. 连接器品牌图标（`assets/icons/brands/`，20 个）

- **来源**：Simple Icons — https://simpleicons.org （**CC0-1.0**）
- **文件清单**（18 个单色 `currentColor` + 2 个多色 `img()` 渲染）：
  - 单色：`atlassian`, `cloudflare`, `firebase`, `github`, `gitlab`, `linear`, `miro`, `mongodb`, `notion`, `playwright`, `posthog`, `prisma`, `sentry`, `stripe`, `supabase`, `todoist`, `vercel`, `webflow`
  - 多色：`chrome`、`figma`
- **说明**：仅用于「拓展 → 连接器」目录中对应官方 MCP 服务识别；商标归各自权利人所有。
