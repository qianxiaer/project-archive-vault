# Project Archive Vault（项目档案库）

本地优先的桌面项目档案与 Markdown 说明管理工具，基于 **Rust + Tauri 2 + Vue 3 + TypeScript + Vite** 构建，安装包体积极小（仅数 MB）、内存占用低，帮助开发者集中整理工作与个人项目的位置路径、扩展链接、状态标签、Markdown 文档及本地截图附件。

> 安装包下载：前往 [GitHub Releases](https://github.com/qianxiaer/project-archive-vault/releases) 获取 Windows 安装包与 macOS `.dmg`。
>
> macOS 提示：未公证的开源应用从浏览器下载后首次打开若提示“已损坏，无法打开”，将 `项目档案库.app` 拖入「应用程序」后在终端运行 `xattr -cr /Applications/项目档案库.app` 移除下载隔离属性即可。

## 核心功能

- **项目档案管理**
  - 支持工作（`work`）与个人（`personal`）分类、状态管理（`active` / `maintaining` / `paused` / `archived`）、多标签筛选与置顶。
  - 支持按名称、描述、标签及正文纯文本进行关键词检索，并提供回收站软删除、恢复与永久清空。
- **轻量三模式 Markdown 编辑器**
  - 支持「分栏实时预览」「纯源码」「纯阅读」一键切换，支持标题、GFM 表格、代码块、`==文本高亮==` 及可点击双向同步的任务清单（`- [ ]` / `- [x]`）。
  - 支持粘贴或拖拽插入本地图片，自动落盘至数据目录下的 `attachments/` 并通过 `vault-asset://` 协议安全加载，支持双击图片全屏灯箱缩放与 H1–H3 大纲目录。
- **主路径与扩展链接**
  - 支持本地目录/文件选择、本地路径及 URL 存在性检测，以及一键调用系统打开目标位置或目录。
- **总览大屏（Dashboard）与快速更新**
  - 汇总项目总览统计、近 7 天更新数量、近 14 天活跃与新建趋势、累计字数与资料完整度。
  - 首页右上角支持手动「检查更新」，检测到新版时右下角弹出悬浮一键更新卡片（支持轻量渲染层热更与安装包更新双轨机制）。
- **AI 辅助文档优化（可选）**
  - 兼容 OpenAI Chat Completions 接口格式（默认配置支持 MiniMax），支持结构化、润色、摘要、补全与自定义指令模式，支持 SSE 流式进度推送与取消。
  - 发送前自动对密码、密钥等常见凭据进行本地占位脱敏并无损还原、保护本地图片占位与清洗潜在 XSS 标签/属性；API Key 优先使用系统钥匙串（Credential Manager / Keychain）加密保存。
- **数据安全、导出与个性化**
  - 支持全量数据导出为 `.zip` 备份包与一键导入恢复。
  - 支持将单个项目档案导出为 Markdown（`.md`）或 HTML（`.html`）文档。
  - 支持自定义数据存储目录并一键迁移已有数据，支持浅色 / 深色 / 跟随系统主题切换与无边框一体化顶栏。

## 技术栈

- **桌面壳体与原生后端**：Rust、Tauri 2、`rusqlite`（原生 SQLite）、`pulldown-cmark`、`reqwest`、`zip`、`keyring`
- **前端界面**：Vue 3、TypeScript、Vite、Tailwind CSS、`lucide-vue-next`
- **Markdown 渲染与安全清洗**：`marked`、`DOMPurify`

## 快速开始

### 环境要求

- Node.js 18+（推荐 Node.js 20+）
- Rust 工具链（`rustup` / `cargo`）与对应平台 C++ 编译环境（Windows 需 Visual Studio Build Tools + WebView2）

### 安装与运行

```bash
# 安装前端依赖
npm install

# 启动 Tauri 开发模式
npm run dev
```

### 常用命令

```bash
# 前端 TypeScript 类型检查
npm run typecheck

# 构建前端静态资源到 dist/
npm run build:web

# 构建轻量热更新包到 release/
npm run build:hot

# 运行 V2 构建与发版脚本校验（需先执行 npm run build:web）
npm run verify

# 运行 Rust 后端单元测试
cd src-tauri && cargo test

# 打包当前平台原生安装包（Windows NSIS / macOS DMG）
npm run build
```

## 目录结构

```text
.
├── .github/workflows/      # Windows + macOS + 热更包自动发版工作流
├── build/                  # 源图标资源
├── scripts/                # 图标生成、热更新打包与发布校验脚本
├── src/
│   ├── renderer/           # Vue 3 渲染进程页面、组件、Tauri API 适配与样式
│   └── shared/             # 前后端交互 TypeScript 类型契约
└── src-tauri/              # Rust + Tauri 2 原生后端（SQLite、AI、备份、配置、协议与更新）
```

## 数据存储与隐私说明

- 所有项目档案数据保存在本地 SQLite 数据库（`archive.db`）与 `attachments/` 附件目录中，可在设置中随时修改存储位置或打开数据目录（升级 V2 时会自动探测并兼容沿用旧版目录）。
- 仅当你主动配置并触发 AI 文档优化功能时，才会向所配置的模型接口发送经过本地凭据与图片占位脱敏处理后的内容。

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
