import assert from 'node:assert/strict'
import crypto from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

const projectRoot = process.cwd()
const pkg = JSON.parse(fs.readFileSync(path.resolve(projectRoot, 'package.json'), 'utf-8'))

// 1. 校验 Vite 前端构建产物
assert.ok(fs.existsSync(path.resolve(projectRoot, 'dist/index.html')), 'dist/index.html 必须存在')

// 2. 校验 1024x1024 高清图标与 Tauri 跨平台图标
const iconPng = fs.readFileSync(path.resolve(projectRoot, 'build/icon.png'))
assert.equal(iconPng.readUInt32BE(16), 1024, 'build/icon.png 宽度必须为 1024')
assert.equal(iconPng.readUInt32BE(20), 1024, 'build/icon.png 高度必须为 1024')
assert.ok(fs.existsSync(path.resolve(projectRoot, 'src-tauri/icons/icon.ico')), 'src-tauri/icons/icon.ico 必须存在')
assert.ok(fs.existsSync(path.resolve(projectRoot, 'src-tauri/icons/icon.icns')), 'src-tauri/icons/icon.icns 必须存在')

// 3. 校验 CHANGELOG.md 更新日志提取脚本
const notesMod = await import(
  pathToFileURL(path.resolve(projectRoot, 'scripts/extract-release-notes.mjs')).toString()
)
const tag = `v${pkg.version}`
const extractedNotes = notesMod.buildReleaseNotes(tag)
assert.ok(extractedNotes.includes(`## 项目档案库 ${tag}`), `发布说明必须包含 ${tag} 标题`)
assert.ok(extractedNotes.includes('### 主要更新'), '发布说明必须包含主要更新章节')

// 4. 校验热更包生成脚本（针对 dist/）
const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'vault-v2-verify-'))
try {
  const hotMod = await import(
    pathToFileURL(path.resolve(projectRoot, 'scripts/build-hot-update.mjs')).toString()
  )
  const { zipPath, manifest } = hotMod.buildHotUpdateBundle({
    rendererDir: path.resolve(projectRoot, 'dist'),
    outDir: tempDir,
    version: pkg.version,
    minShellVersion: pkg.minShellVersion || pkg.version
  })
  assert.ok(fs.existsSync(zipPath), '应生成热更新压缩包')
  assert.ok(fs.existsSync(path.join(tempDir, 'hot-update.json')), '应生成 hot-update.json')
  const sha = crypto.createHash('sha256').update(fs.readFileSync(zipPath)).digest('hex')
  assert.equal(manifest.sha256, sha, 'hot-update.json 的 sha256 必须与压缩包一致')
  console.log(`V2_VERIFY_PASSED: dist, icons, changelog (${tag}), and hot-update bundle verified.`)
} finally {
  fs.rmSync(tempDir, { recursive: true, force: true })
}
