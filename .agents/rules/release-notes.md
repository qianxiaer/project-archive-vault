# 发版与更新说明规范

每次更新代码并准备发布新版本时，必须同步执行以下发版规范，确保 GitHub Release 与客户端更新提示展示结构统一的中文更新说明：

1. **同步更新版本号与日志**：
   - 递增 `package.json` 的 `version`（例如 `1.0.1`）。
   - 在根目录 `CHANGELOG.md` 顶部新增对应版本章节（`## vX.Y.Z`），严格采用如下分级结构：

```markdown
## vX.Y.Z

### 主要更新

- **核心改动模块或功能标题（一句话概括）**：
  - 具体技术说明、影响范围与关键符号（使用行内代码 \`ClassName\` / \`functionName\` 高亮）
  - 修复或优化的细节项
```

2. **触发自动发版**：
   - 本地通过 `npm run typecheck`、`npm run build`、`node scripts/verify-core.mjs` 后提交代码并推送 `main`。
   - 打上对应 `vX.Y.Z` 标签并推送到远端，`release.yml` 会自动提取 `CHANGELOG.md` 对应章节生成 GitHub Release 并完成 Windows + macOS 双平台打包上传。
