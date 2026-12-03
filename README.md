# Project Archive Vault（项目档案库）

本地优先的桌面项目档案与富文本说明管理工具，基于 Electron + Vue 3 + TypeScript 构建，帮助开发者集中整理工作与个人项目的位置路径、扩展链接、状态标签、富文本文档及本地截图附件。

> 安装包下载：前往 [GitHub Releases](https://github.com/qianxiaer/project-archive-vault/releases) 获取 Windows 安装版与便携版。

## 核心功能

- **项目档案管理**
  - 支持工作（`work`）与个人（`personal`）分类、状态管理（`active` / `maintaining` / `paused` / `archived`）、多标签筛选与置顶。
  - 支持按名称、描述、标签及富文本纯文本进行关键词检索，并提供回收站软删除、恢复与永久清空。
- **富文本说明编辑器（Tiptap）**
  - 支持标题、表格、代码块、文本高亮、下划线、文本对齐及任务清单（TaskList）。
  - 支持粘贴或插入本地图片，自动落盘至数据目录下的 `attachments/` 并通过 `vault-asset://` 协议安全加载。
- **主路径与扩展链接**
  - 支持本地目录/文件选择、本地路径及 URL 存在性检测，以及一键调用系统打开目标位置或目录。
- **总览大屏（Dashboard）**
  - 汇总项目总览统计、近 7 天更新数量、近 14 天活跃与新建趋势、累计字数与资料完整度。
  - 自动提取各项目文档中的未完成待办任务与待补全字段（描述 / 主位置）。
- **AI 辅助文档优化（可选）**
  - 兼容 OpenAI Chat Completions 接口格式（默认配置支持 MiniMax），支持结构化、润色、摘要、补全与自定义指令模式，支持 SSE 流式进度推送与取消。
  - 发送给 AI 前自动对密码、密钥等常见凭据进行本地占位脱敏并在返回后无损还原，同时保护本地图片占位与清洗潜在 XSS 标签/属性。
  - API Key 优先使用 Electron `safeStorage` 加密保存在本地配置中。
- **数据安全、导出与个性化**
  - 支持全量数据导出为 `.zip` 备份包与一键导入恢复。
  - 支持将单个项目档案导出为 Markdown（`.md`）或 HTML（`.html`）文档。
  - 支持自定义数据存储目录并一键迁移已有数据，支持浅色 / 深色 / 跟随系统主题切换。

## 技术栈

- **桌面框架**：Electron 33、`electron-vite`、`electron-builder`
- **前端界面**：Vue 3、TypeScript、Tailwind CSS、`lucide-vue-next`
- **富文本编辑**：Tiptap（StarterKit、Table、TaskList、Image、Highlight 等）
- **本地存储与打包**：`sql.js`（SQLite WASM）、`adm-zip`

## 快速开始

### 环境要求

- Node.js 18+（推荐 Node.js 20+）
- npm

### 安装与运行

```bash
# 安装依赖
npm install

# 启动开发环境
npm run dev
```

### 常用命令

```bash
# TypeScript 类型检查（主进程与渲染进程）
npm run typecheck

# 构建应用产物到 out/
npm run build

# 本地预览构建产物
npm run preview

# 打包 Windows 安装版与便携版到 release/
npm run build:win

# 运行核心逻辑与构建产物校验（需先执行 npm run build）
node scripts/verify-core.mjs
```

## 目录结构

```text
.
├── build/                  # 应用打包图标等资源
├── scripts/                # 图标生成与核心逻辑校验脚本
└── src/
    ├── main/               # Electron 主进程、IPC 注册与业务服务（数据库、AI、备份、配置、系统交互）
    ├── preload/            # Preload 预加载桥接脚本
    ├── renderer/           # Vue 3 渲染进程页面、组件与样式
    └── shared/             # 主进程与渲染进程共享 TypeScript 类型定义
```

## 数据存储与隐私说明

- 所有项目档案数据默认保存在本地 SQLite 数据库（`archive.db`）与 `attachments/` 附件目录中，默认位于系统 `userData/vault-data` 目录下，可在应用设置中随时修改存储位置或打开数据目录。
- 仅当你主动配置并触发 AI 文档优化功能时，才会向所配置的模型接口发送经过本地凭据与图片占位脱敏处理后的内容。

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
