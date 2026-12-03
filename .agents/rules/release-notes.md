# 发版与更新说明规范

每次更新代码并准备发布新版本时，必须同步执行以下发版规范，确保 GitHub Release 与客户端更新提示展示结构统一的中文更新说明，并正确触发双轨热更新：

1. **同步更新版本号、`minShellVersion` 与日志**：
   - 递增 `package.json` 的 `version`、`src-tauri/Cargo.toml` 的 `version` 及 `src-tauri/tauri.conf.json` 的 `version`（例如 `2.0.1`）。
   - 根据改动范围维护 `package.json` 中的 `minShellVersion`：
     - **仅修改 `src/renderer/` 前端界面与样式**：保持 `minShellVersion` 不变，已安装客户端将走**轻量热更轨**直接一键秒更。
     - **修改了 `src-tauri/` Rust 代码、依赖或构建配置**：将 `minShellVersion` 同步提升为新版本号，客户端将自动走**安装包轨道**提醒升级整包。
   - 在根目录 `CHANGELOG.md` 顶部新增对应版本章节（`## vX.Y.Z`），严格采用如下分级结构：

```markdown
## vX.Y.Z

### 主要更新

- **核心改动模块或功能标题（一句话概括）**：
  - 具体技术说明、影响范围与关键符号（使用行内代码 \`StructName\` / \`function_name\` 高亮）
  - 修复或优化的细节项
```

2. **触发自动发版**：
   - 本地通过 `npm run typecheck`、`npm run build:web`、`node scripts/build-hot-update.mjs`、`npm run verify` 与 `cd src-tauri && cargo test` 后提交代码并推送 `main`。
   - 打上对应 `vX.Y.Z` 标签并推送到远端，`release.yml` 会自动提取 `CHANGELOG.md` 对应章节生成 GitHub Release 并完成 Windows + macOS 双平台包及热更包上传。

3. **Git 提交备注规范**：
   - 本项目所有 `git commit` 的提交备注（commit message）**一律使用简体中文**描述改动内容（如 `feat: 新增xxx`、`fix: 修复xxx`、`docs: 更新xxx`、`chore: 调整xxx`，类名、方法名与技术标识可保留原始英文）。
