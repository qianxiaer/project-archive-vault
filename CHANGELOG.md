# 更新日志

## v2.7.3

### 主要更新

- **安全与数据可靠性修复（代码审查高危项）**：
  - 项目扫描不再跟随符号链接逃逸项目根目录，避免敏感文件内容被同步发送到 AI 服务；导出 Markdown 时附件文件名净化，堵住路径穿越覆盖。
  - 备份导入改为暂存校验与原子切换：导入前做数据库完整性与结构校验，解压设大小上限，失败自动回滚旧库与旧附件，不再出现空库或半成品导入。
  - 前端保存串行化并引入代次校验，修复保存期间编辑丢失、切换项目丢草稿、应用同步草稿清掉其他字段修改的问题。
  - 任务清单勾选按源码行号回写，引用块/代码块等场景不再勾错任务；AI 优化增加请求与文档校验，旧结果不再应用到错误文档。
  - 收紧 Markdown 预览净化白名单，预览链接按类型分类处理，本地路径/UNC/可执行文件需确认或拒绝；初始化与列表加载增加容错和竞态保护；渲染 Diff 增加规模上限，大文档不再卡死。

### 安装说明

- **全量安装包（本次必须）**：本版本包含 Rust 后端修复，轻量热更新无法覆盖，请下载 `ProjectArchiveVault-Setup-2.7.3-x64.exe`（Windows）或 `ProjectArchiveVault-2.7.3-arm64.dmg` / `x64.dmg`（macOS）全量安装升级。

## v2.7.2

### 主要更新

- **新增同步审阅「视图对比」模式（渲染视图语义 Diff）**：
  - 在完整保留「源码单栏」与「源码左右」Diff 的基础上，新增纯前端结构化渲染 Diff 引擎（`richDiff.ts` / `computeRichMarkdownDiff`），直接在排版后的文档视图中以绿框新增、红线删除与蓝标局部修改高亮呈现变更差异。
  - 支持标题、段落、引用、列表/待办项、表格行与代码块的行内级精细差异对比，保留原有加粗、行内代码、链接与表格样式，并支持点击折叠提示条一键展开全文。

### 安装说明

- **轻量热更新（推荐）**：已安装 `v2.7.0` / `v2.7.1` 的客户端（`minShellVersion: 2.7.0`）可在右下角更新卡片点击「一键热更新」秒级生效，无需重新安装安装包。
- **全量安装包**：首次安装或从 `v2.6.x` 及更早版本升级请下载 `ProjectArchiveVault-Setup-2.7.2-x64.exe`（Windows）或 `ProjectArchiveVault-2.7.2-arm64.dmg` / `x64.dmg`（macOS）。

## v2.7.1

### 主要更新

- **优化同步审阅弹窗排版并新增类 Git Diff 变更对比视图**：
  - 新增纯前端轻量 Diff 引擎（`textDiff.ts`），支持行级增删对比（`computeLineDiff`）与行内修改片段高亮（`computeInlineSegments`），默认按 `±3` 行上下文折叠呈现标准 `@@ -x,y +a,b @@` 变更块，并支持切换「仅看变更 / 显示全文」与「单栏 Unified / 左右 Split」。
  - 重构审阅弹窗（`ProjectSyncModal.vue`），非空档案默认直接展示「变更对比」，对比与双栏模式下放宽至宽屏尺寸并支持右上角一键全屏切换；「新旧预览」去掉固定高度限制改为左右双栏撑满高度与比例同步滚动。
  - 统一复用主编辑器预览样式（`.vault-md-preview.vault-md-preview--modal`），并在 `markdownPreview.ts` 为所有表格自动包裹 `.vault-md-table-wrap` 横向滚动容器与首列防断字最小宽度（`108px`），彻底解决审阅弹窗内表格首列竖排挤压与排版不一致的问题。

### 安装说明

- **轻量热更新（推荐）**：已安装 `v2.7.0` 的客户端（`minShellVersion: 2.7.0`）可在右下角更新卡片点击「一键热更新」秒级生效，无需重新安装安装包。
- **全量安装包**：首次安装或从 `v2.6.x` 及更早版本升级请下载 `ProjectArchiveVault-Setup-2.7.1-x64.exe`（Windows）或 `ProjectArchiveVault-2.7.1-arm64.dmg` / `x64.dmg`（macOS）。

## v2.7.0

### 主要更新

- **新增基于 MiniMax 的本地项目变更感知与档案「其他说明」自动同步**：
  - 新增本地项目安全扫描模块 `project_scan.rs`，仅采集白名单工程文档（`README.md`、`CHANGELOG.md`、`package.json`、`Cargo.toml`、`pyproject.toml`、`pom.xml`、`go.mod`、`docker-compose.yml` 等）、1~2 层浅层目录树及 Git 分支/新增提交与 `diff --stat` 动态，严格拦截 `.env*`、`.key`、`.pem` 等敏感文件，并基于路径、Git 状态与内容哈希生成本地变更指纹，未变更时不消耗任何 AI 额度。
  - 扩展 `AiService::sync_notes` 与 `build_sync_prompts`，将本地快照与已有手写「其他说明」增量融合，100% 保留原有图片占位符（`[[VAULT_IMG_N]]`）、凭据占位符（`[[VAULT_SECRET_N]]`）、排坑备注与 `- [x]`/`- [ ]` 待办状态，同时对项目快照中的潜在敏感键值进行 `mask_unrestorable_secrets` 脱敏保护。
  - 数据库新增 `project_sync_state` 与 `project_notes_history` 两张表（自动平滑建表，兼容旧库与 `.zip` 备份恢复），支持待确认草稿暂存、编辑冲突保护（自动直写冲突时自动降级为草稿）以及单项目最近 5 版正文快照回滚。
  - 详情页（`ProjectDetail.vue`）新增「同步项目说明」「历史版本」按钮与轻量变更感知提示条，配套新增审阅对比与历史回滚弹窗（`ProjectSyncModal.vue`）；设置页（`SettingsModal.vue`）新增打开自动检测开关、3 档同步策略（仅提醒手动同步 / 自动生成草稿 / 静默更新）及冷却时间控制（5~1440 分钟）。

### 安装说明

- **版本壳体升级提醒（`minShellVersion: 2.7.0`）**：本次更新新增 Rust 后端本地扫描模块、数据库同步表结构与 Tauri 命令，客户端将自动引导下载完整安装包完成升级；升级后无需手动迁移数据，原有全部项目与附件截图保持完整兼容。
- **Windows**：下载并运行 `ProjectArchiveVault-Setup-2.7.0-x64.exe`。
- **macOS**：Apple Silicon 芯片下载 `ProjectArchiveVault-2.7.0-arm64.dmg`，Intel 芯片下载 `ProjectArchiveVault-2.7.0-x64.dmg`；拖入「应用程序」后如遇系统拦截，在终端执行 `xattr -cr /Applications/项目档案库.app` 即可打开。

## v2.6.1

### 主要更新

- **优化 Markdown 阅读视图与智能大纲联动体验**：
  - 打开已有内容的档案或应用 AI 优化结果后，默认自动切换至「阅读视图 + 展开大纲」；新建或正文为空的档案默认进入「纯源码」模式。
  - 将文档大纲侧栏移至正文左侧并实现工具栏与大纲双吸顶固定，消除长文档滚动时外层容器 `padding-top` 引起的 `20px` 穿透露字留白，切换档案时自动复位滚动位置。
  - 新增大纲段落滚动高亮联动（Scrollspy），并在点击大纲目录跳转时锁定中继高亮、采用局部滚动代替 `scrollIntoView`，彻底解决平滑滚动被中途打断导致跳转位置不准的问题。

### 安装说明

- **轻量热更新（推荐）**：已安装 `v2.6.0` 的客户端（`minShellVersion: 2.6.0`）可在右下角更新卡片点击「一键热更新」秒级生效，无需重新安装安装包。
- **全量安装包**：首次安装或从 `v2.5.0` 及更早版本升级请下载 `ProjectArchiveVault-Setup-2.6.1-x64.exe`（Windows）或 `ProjectArchiveVault-2.6.1-arm64.dmg` / `x64.dmg`（macOS）。

## v2.6.0

### 主要更新

- **全面升级为轻量级三模式 Markdown 编辑器（分栏预览 / 纯源码 / 纯阅读）**：
  - 移除重型 Tiptap 富文本套件，全新实现基于 `marked` + `DOMPurify` + `pulldown-cmark` 的轻量化 Markdown 编辑器（`MarkdownEditor.vue`），支持「分栏实时预览（同步滚动）」「纯源码专注编写」「纯阅读视图」一键切换。
  - 保留并强化全部生产力体验：工具栏快捷插入、Tab 缩进与列表/待办回车自动续行、预览区直接勾选 `- [ ]` 待办任务双向同步回源码、`==高亮重点==`、GFM 表格、`Ctrl+V` / 拖拽粘贴本地截图与双击图片全屏灯箱放大、可折叠 H1–H3 大纲目录以及 MiniMax AI 流式 Markdown 优化与本地凭据脱敏保护。
- **后端数据库与历史档案无损自动迁移**：
  - 数据库 `projects` 表新增 `notes_md` 字段，升级首次启动时自动将历史存量 `notes_html`（含 Tiptap 表格、任务清单、代码块与截图）无损转换为标准 Markdown 回填并保留原始 `notes_html` 兼容字段，旧版档案零丢失直接编辑。

### 安装说明

- **版本壳体升级提醒（`minShellVersion: 2.6.0`）**：本次更新包含 SQLite 表结构升级、原生 `pulldown-cmark` 解析及 AI 接口数据结构变更，客户端将自动引导下载完整安装包完成升级；升级后无需手动迁移数据，原有全部项目与附件截图将自动无损转为 Markdown。
- **Windows**：下载并运行 `ProjectArchiveVault-Setup-2.6.0-x64.exe`（仅数 MB）。
- **macOS**：Apple Silicon 芯片下载 `ProjectArchiveVault-2.6.0-arm64.dmg`，Intel 芯片下载 `ProjectArchiveVault-2.6.0-x64.dmg`；拖入「应用程序」后如遇系统拦截，在终端执行 `xattr -cr /Applications/项目档案库.app` 即可打开。

## v2.5.0

### 主要更新

- **启用系统代理与 HTTP/2，彻底打通双轨更新与清单拉取链路**：
  - 在 `Cargo.toml` 为 `reqwest` 补齐 `system-proxy`、`http2` 与 `charset` 特性，客户端请求自动复用 Windows / macOS 系统代理访问 GitHub Release 资产与 AI 接口，解决此前因 `default-features = false` 关闭系统代理读取而直连 `objects.githubusercontent.com` 超时的问题。
  - 在 `AppUpdaterService` 新增 `fetch_json_with_retry`，将 `hot-update.json` 与 `installer-manifest.json` 的拉取超时由 `8s` 放宽至 `15s` 并支持自动重试 `1 次`，避免网络抖动误降级为「前往下载安装包」。

### 安装说明

- **Windows**：从旧版升级请安装 `ProjectArchiveVault-Setup-2.5.0-x64.exe`（仅 ~3 MB）。升级至 `v2.5.0` 后，双轨热更新与全量安装包应用内一键下载均在代理/直连环境下稳定可用。
- **macOS**：Apple Silicon 芯片请下载 `ProjectArchiveVault-2.5.0-arm64.dmg`，Intel 芯片请下载 `ProjectArchiveVault-2.5.0-x64.dmg`；拖入「应用程序」后如遇系统拦截，在终端执行 `xattr -cr /Applications/项目档案库.app` 即可打开。

## v2.4.1

### 主要更新

- **修复已有新版提示时发布更高版本不刷新的问题**：
  - 点击首页顶部「发现新版」按钮且当前尚未下载安装包（`status === 'available'`）时，除展开现有提示卡片外还会向 GitHub 拉取最新 Release 信息，及时刷新至更高版本号。
  - 后端 `should_run_auto_check` 与 `check_for_updates` 放行 `available` 状态的定时与切回窗口检测（仅拦截检测中、下载中及待安装状态），并在静默检测遇网络抖动时保留已有可用版本提示不被抹除。

### 安装说明

- **轻量热更新（推荐）**：已安装 `v2.4.0` 的客户端（`minShellVersion: 2.4.0`）可通过原生 `vault-hot` 协议在右下角更新卡片点击「一键热更新」秒级生效，无需重新安装安装包。
- **全量安装包**：首次安装或从更早版本升级请下载 `ProjectArchiveVault-Setup-2.4.1-x64.exe`（Windows）或 `ProjectArchiveVault-2.4.1-arm64.dmg` / `x64.dmg`（macOS）。

## v2.4.0

### 主要更新

- **改用 `vault-hot` 原生自定义协议彻底修复热更新回滚问题**：
  - 将渲染层热更新加载方式从 `127.0.0.1` 本地 HTTP 服务切换为 Tauri 原生自定义协议 `vault-hot`（`http://vault-hot.localhost` / `vault-hot://localhost`），使热更页面与内置页面同样被识别为 `Origin::Local` 本地信任源，彻底解决 Tauri 2.13 拦截非本地源自定义 IPC 命令导致 `updater_confirm_boot` 心跳超时并自动回滚到旧版的问题。
  - 移除本地 TCP 端口监听线程与 `capabilities/default.json` 中的 `remote` HTTP URL 放行配置，消除端口占用及本地代理/防火墙干扰，安全性更高。

### 安装说明

- **Windows**：`v2.3.0` 用户可直接通过应用内悬浮更新卡片一键下载并覆盖升级至 `v2.4.0`（或手动下载 `ProjectArchiveVault-Setup-2.4.0-x64.exe`）。升级至 `v2.4.0` 后，后续小版本前端热更新均可秒级生效且不再回滚。
- **macOS**：Apple Silicon 芯片请下载 `ProjectArchiveVault-2.4.0-arm64.dmg`，Intel 芯片请下载 `ProjectArchiveVault-2.4.0-x64.dmg`；拖入「应用程序」后如遇系统拦截，在终端执行 `xattr -cr /Applications/项目档案库.app` 即可打开。

## v2.3.1

### 主要更新

- **修复总览大屏「待办 / 待完善」卡片高度截断问题**：
  - 将 `DashboardView` 底部第 3 栏卡片内「待办 / 待完善」列表容器由固定 `max-h-72` 改为随卡片剩余空间自适应撑满并内部平滑滚动（窄屏单列保留 `max-h-[420px]` 限制），解决底部留白问题，与左侧标签栏及中间最近项目栏严格等高对齐。

### 安装说明

- **轻量热更新（推荐）**：已安装 `v2.3.0` 的 Windows 与 macOS 客户端（`minShellVersion: 2.3.0`）无需重新下载安装包，直接在右下角更新卡片点击「一键热更新」即可秒级完成界面热部署。
- **全量安装包**：首次安装请下载 `ProjectArchiveVault-Setup-2.3.1-x64.exe`（Windows）或 `ProjectArchiveVault-2.3.1-arm64.dmg` / `x64.dmg`（macOS）。

## v2.3.0

### 主要更新

- **主动智能版本检测（启动重试 + 定时轮询 + 切回窗口检测）**：
  - 升级后台自动检测策略：除启动 `4s` 首次静默检查外，若首次检查受网络或代理未就绪影响失败，将在 `60s` 后自动重试一次。
  - 新增常驻每 `30 分钟` 后台静默轮询，以及切回应用窗口（`Focused`）时触发 `10 分钟` 冷却智能检测；常驻运行期间新版本发布后切回应用即可第一时间感知并弹出右下角升级提示，无需再每次手动点击检测。
  - 在 `AppUpdaterService` 新增并发重入锁（`is_checking`）与冷却时间戳（`last_checked_at`），静默检测期间不闪烁顶部状态按钮，已发现或正在下载新版本时自动跳过重复检查。
- **更新卡片日志排版优化 & macOS 打包签名加固**：
  - 清洗 `UpdateBanner` 中展示的 Markdown 粗体与反引号标记，并将嵌套列表格式化为清晰易读的层级项目符号。
  - macOS CI 发布流程改用先构建 `.app` 再执行 `codesign --force --deep --sign -` 整包深度签名与严格校验后封装 `.dmg`，提升签名完整性。

### 安装说明

- **Windows**：已安装 `v2.1.0` / `v2.2.0` 的客户端可直接在右下角更新卡片点击「一键下载更新 → 立即重启并更新」完成升级；首次安装请下载 `ProjectArchiveVault-Setup-2.3.0-x64.exe`。
- **macOS**：Apple Silicon 芯片请下载 `ProjectArchiveVault-2.3.0-arm64.dmg`，Intel 芯片请下载 `ProjectArchiveVault-2.3.0-x64.dmg`。首次从浏览器下载打开如遇 macOS 提示“已损坏，无法打开”，请将应用拖入「应用程序」后在终端执行 `xattr -cr /Applications/项目档案库.app` 移除浏览器隔离属性即可正常打开。

## v2.2.0

### 主要更新

- **离线导出图片完整性修复（HTML 单文件内联 + Markdown 资源伴生目录）**：
  - 修复导出 `.html` 档案时 `vault-asset://media/` 私有协议在外部浏览器无法看图的问题，导出时自动将本地图片编码为 `data:image/...;base64` 内联嵌入，单文件发给他人离线即可完整阅读。
  - 导出 `.md` 档案时若正文包含本地截图，自动在同级生成 `<文档名>.assets/` 目录复制图片并将链接改写为标准相对路径（无图片时不创建多余目录）。
- **关闭落盘防丢字保护、窗口状态记忆与底层稳定性**：
  - 拦截主窗口关闭请求并重构右上角关闭流程：退出前强制等待未完成的 `600ms` 防抖编辑落盘后再销毁窗口（含 `2s` 异常防卡死兜底），避免快速关窗丢失最后几行输入。
  - 持久化记录上次窗口逻辑宽高与最大化状态（高 DPI 缩放安全换算 + 最小尺寸保护），重新打开直接恢复上次布局。
  - 优化工作台编辑与搜索性能：自动保存与检索不再无条件触发全库大屏聚合重算，改为切换大屏时按需刷新；复用热更本地服务单端口，并在数据目录迁移前自动清理残留 WAL 伴生文件。
- **富文本编辑器体验增强（图片灯箱 + 文档大纲目录）**：
  - 正文截图支持双击进入暗色全屏灯箱预览，支持滚轮缩放（`50%–300%`）、`1:1` 重置与 `Esc` 退出。
  - 工具栏新增「大纲」开关按钮，实时提取文档 `H1–H3` 标题并在右侧展示可折叠目录侧栏，点击章节标题可平滑滚动定位。

### 安装说明

- **Windows**：已安装 `v2.1.0` 的客户端可在右下角更新卡片内直接「一键下载更新 → 立即重启并更新」完成自动覆盖升级；首次安装请下载 `ProjectArchiveVault-Setup-2.2.0-x64.exe`。
- **macOS**：Apple Silicon 芯片请下载 `ProjectArchiveVault-2.2.0-arm64.dmg`，Intel 芯片请下载 `ProjectArchiveVault-2.2.0-x64.dmg`。

## v2.1.0

### 主要更新

- **单实例防双开与无边框窗口手感升级**：
  - 接入 `tauri-plugin-single-instance`，重复打开应用时自动唤醒并聚焦已有主窗口，避免多实例并发读写本地数据库。
  - 主窗口默认延后到首帧主题就绪后显示（带 `1.5s` 兜底展示保护），消除暗夜模式冷启动闪白；新增 `window:maximized-changed` 事件监听，Windows 拖拽贴边最大化（Aero Snap）或快捷键调整后右上角最大化图标实时同步。
- **双轨自更新闭环与大版本一键升级**：
  - 补全热更新启动心跳确认（`updater_confirm_boot`）与 `6s` 超时自动回退内置版本保护，热更新异常永不白屏；新增 GitHub `403/429` API 限流自动降级直连检测，不受匿名接口配额影响。
  - 新增全量安装包清单（`installer-manifest.json`）与应用内一键下载安装能力：大版本壳更新可在右下角 `UpdateBanner` 内直接流式下载、强校验 `SHA-256` 并一键静默覆盖升级（Windows）或拉起 `.dmg` 镜像（macOS）。
- **数据库与前端性能优化及空间维护**：
  - SQLite 默认开启 `WAL` 日志模式、`synchronous = NORMAL` 与 `busy_timeout = 5000`，列表查询去掉 `SELECT *` 与大体积 `notes_html` 扫描；备份导入导出自动执行 `wal_checkpoint` 并清理 WAL 伴生文件。
  - 前端拆分 `vendor-tiptap` / `vendor-icons` / `vendor-vue` 独立分包，将 `RichTextEditor` 与 `SettingsModal` 改为按需异步加载，消除 `>500 kB` 打包警告并降低首屏内存占用。
  - 在「设置 → 全量备份与迁移」中新增「附件空间维护（清理未引用图片）」，自动保护回收站项目引用，支持一键扫描并安全清理孤儿图片附件。

### 安装说明

- **Windows**：已安装 `v2.0.0` 可直接从发布页覆盖安装 `ProjectArchiveVault-Setup-2.1.0-x64.exe`；自 `v2.1.0` 起，后续小版本继续支持数百 KB 轻量热更新，大版本壳更新也支持应用内一键下载与静默升级。
- **macOS**：Apple Silicon 芯片请下载 `ProjectArchiveVault-2.1.0-arm64.dmg`，Intel 芯片请下载 `ProjectArchiveVault-2.1.0-x64.dmg`。

## v2.0.0

### 主要更新

- **底层架构全面升级为 Rust + Tauri 2（体积与内存数量级瘦身）**：
  - 移除 Electron 与 `sql.js` 运行时，桌面壳体与核心后端全部采用原生 Rust（`Tauri 2` + `rusqlite` + `reqwest` + `zip`）重写，安装包体积从 ~75 MB 缩减至数 MB 级别，常驻运行内存大幅下降。
  - 完整保留 `archive.db` 数据库结构与 `attachments/` 附件格式，首次启动自动探测并无缝继承旧版本地项目档案，AI API Key 接入系统钥匙串（`keyring`）原生加密存储。
- **双端无边框一体化顶栏与完整业务迁移**：
  - Windows 采用无边框窗口 + 自绘明/暗适配控制按钮（最小化 / 最大化 / 关闭），macOS 采用原生 `TitleBarStyle::Overlay` 保留红绿灯。
  - `db.rs`、`ai.rs`、`backup.rs`、`assets.rs`、`updater.rs` 全部实现原生高性能移植，保留密码本地占位脱敏无损还原、SSE 流式优化、`.zip` 全量备份恢复及右下角悬浮一键热更能力。

### 安装说明

- **Windows**：下载 `ProjectArchiveVault-Setup-2.0.0-x64.exe` 安装即可（基于系统 WebView2，安装包仅数 MB）。
- **macOS**：Apple Silicon 芯片请下载 `ProjectArchiveVault-2.0.0-arm64.dmg`，Intel 芯片请下载 `ProjectArchiveVault-2.0.0-x64.dmg`。首次打开未签名应用如遇系统提示，右键点击图标选「打开」即可。

## v1.0.2

### 主要更新

- **无边框明/暗一体化顶栏**：
  - 彻底移除 Windows 白色原生标题栏与 macOS 独立标题栏（`titleBarStyle: hidden` / `hiddenInset`），改用与界面背景无缝融合的 `36px` 一体化拖拽顶栏，支持拖动与双击最大化。
  - 新增 `applyWindowTheme` 主题实时联动：启动及切换浅色 / 暗夜 / 跟随系统模式时自动同步更新窗口底色与 `setTitleBarOverlay` 控制按钮配色，告别暗夜模式顶部白条与启动闪白。
- **首页「检查更新」快捷入口**：
  - 在 `DashboardView` 顶部操作栏新增「检查更新」按钮，支持随时手动检测 GitHub 最新版本；发现新版时按钮高亮提示，点击即可一键呼出右下角悬浮更新卡片。

### 安装说明

- **Windows**：`ProjectArchiveVault-Setup-1.0.2.exe`（安装版）与 `ProjectArchiveVault-Portable-1.0.2.exe`（便携版）。
- **macOS**：`ProjectArchiveVault-1.0.2-arm64.dmg`（Apple Silicon）或 `ProjectArchiveVault-1.0.2-x64.dmg`（Intel）。

## v1.0.1

### 主要更新

- **双轨热更新引擎（渲染层热更优先 + 安装包自动兜底）**：
  - 新增 `buildHotUpdateBundle` 打包脚本并在 CI 同步发布 `hot-update.json` 与轻量 `renderer-hotfix-*.zip`；纯前端界面改动只需拉取约数百 KB 热更包并校验 `SHA-256` 后原地重载即可生效，同时支持 Windows 安装版、便携版与 macOS 版。
  - 当壳版本不足（`shellVersion < minShellVersion`）时自动切换至完整安装包轨道，Windows 安装版继续走 `.blockmap` 增量差分升级。
- **右下角悬浮一键更新卡片（`UpdateBanner`）**：
  - 检测到新版本时主动弹出悬浮提示卡片，直接展示当前与目标版本对比、中文更新说明、实时拉取同步计时与进度条。
  - 支持「一键热更新 / 一键下载更新」、持久化「忽略此版本」（`ignoredUpdateVersion`）及底部手动下载兜底入口。
- **热更防白屏自动回滚保护**：
  - 新增 `rollbackActiveHotUpdate` 与安全解压路径校验（防 Zip Slip）；热更页面如遇加载失败或渲染异常将自动回退内置原始页面，确保客户端始终可用。

### 安装说明

- **Windows**：推荐使用 `ProjectArchiveVault-Setup-1.0.1.exe`（后续底座与热更全支持）；免安装可选 `ProjectArchiveVault-Portable-1.0.1.exe`。
- **macOS**：Apple Silicon 芯片请下载 `arm64.dmg`，Intel 芯片请下载 `x64.dmg`；从 `v1.0.1` 起后续纯前端版本升级可在客户端内直接一键热更新。

## v1.0.0

### 主要更新

- **桌面端项目档案管理与工作台**：
  - 支持工作（`work`）与个人（`personal`）双分类管理，内置状态筛选（进行中 / 维护中 / 暂停 / 已归档）、多标签归类、置顶与回收站软删除恢复。
  - 支持主路径与多组扩展链接管理，内置 `checkLocationPath` 本地目录/文件与 URL 存在性校验及系统级一键打开。
- **Tiptap 富文本编辑器与总览大屏**：
  - 支持表格、代码块、高亮文本、任务清单（`TaskList`）及本地图片自动落盘（`attachments/` + `vault-asset://` 协议）。
  - 新增 `DashboardView` 数据总览大屏，自动统计近 14 天趋势、资料完整度、累计字数与待办任务汇总，支持 `Ctrl+K` 全文搜索。
- **可选 AI 文档辅助与数据安全**：
  - 接入兼容 OpenAI Chat Completions 的流式文档优化（结构化 / 润色 / 摘要 / 补全 / 自定义指令），内置 `protectSensitiveValues` 本地密码凭据占位脱敏与无损还原、`protectVaultImages` 图片保护及 XSS 清洗。
  - API Key 使用 Electron `safeStorage` 加密存储，支持 `.zip` 全量备份恢复、Markdown/HTML 单项目导出与自定义数据目录迁移。
- **跨平台自动发版、应用内更新与内存优化**：
  - 新增 Windows（`NSIS` 安装版 / 便携版）与 macOS（`arm64` / `x64` `.dmg`）GitHub Actions 双平台自动发版流水线。
  - 新增 `AppUpdaterService` 客户端版本检测，Windows 安装版支持基于 `.blockmap` 的增量差分自动更新与一键重启升级，便携版与 macOS 版支持新版检测及一键跳转下载。
  - 优化 Electron 轻量化启动策略并实现 `listProjects` 与 `getProject` 正文按需加载，显著降低常驻内存占用。

### 安装说明

- **Windows**：推荐使用 `ProjectArchiveVault-Setup-1.0.0.exe`（安装版支持差分增量更新）；免安装可选 `ProjectArchiveVault-Portable-1.0.0.exe`。
- **macOS**：Apple Silicon 芯片请下载 `arm64.dmg`，Intel 芯片请下载 `x64.dmg`。首次打开未签名应用如遇系统拦截提示，请右键点击应用图标选择「打开」，或在「系统设置 → 隐私与安全性」中允许运行。
