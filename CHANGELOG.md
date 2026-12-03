# 更新日志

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
