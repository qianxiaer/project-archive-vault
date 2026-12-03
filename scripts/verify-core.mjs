import assert from 'node:assert/strict'
import crypto from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import AdmZip from 'adm-zip'
import { build as esbuild } from 'esbuild'
import initSqlJs from 'sql.js'

const projectRoot = process.cwd()
const wasmPath = path.resolve(projectRoot, 'node_modules/sql.js/dist/sql-wasm.wasm')
assert.ok(fs.existsSync(wasmPath), 'sql-wasm.wasm 必须存在')

// 直接验证构建出的产物 out/main/index.js 存在且引入正常模块结构
assert.ok(fs.existsSync(path.resolve(projectRoot, 'out/main/index.js')), 'out/main/index.js 必须存在')
assert.ok(fs.existsSync(path.resolve(projectRoot, 'out/preload/index.js')), 'out/preload/index.js 必须存在')
assert.ok(fs.existsSync(path.resolve(projectRoot, 'out/renderer/index.html')), 'out/renderer/index.html 必须存在')

const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'vault-verify-'))
const attachmentsDir = path.join(tempDir, 'attachments')
fs.mkdirSync(attachmentsDir, { recursive: true })

try {
  // 1. 验证 sql.js WASM 加载、建表、中文数据写入与全文检索
  const wasmBuf = fs.readFileSync(wasmPath)
  const wasmAB = wasmBuf.buffer.slice(wasmBuf.byteOffset, wasmBuf.byteOffset + wasmBuf.byteLength)
  const SQL = await initSqlJs({ wasmBinary: wasmAB })
  const db = new SQL.Database()

  db.run(`
    CREATE TABLE IF NOT EXISTS projects (
      id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      type TEXT NOT NULL DEFAULT 'work',
      status TEXT NOT NULL DEFAULT 'active',
      description TEXT NOT NULL DEFAULT '',
      location TEXT NOT NULL DEFAULT '',
      extra_links TEXT NOT NULL DEFAULT '[]',
      tags TEXT NOT NULL DEFAULT '[]',
      notes_html TEXT NOT NULL DEFAULT '',
      notes_text TEXT NOT NULL DEFAULT '',
      is_pinned INTEGER NOT NULL DEFAULT 0,
      is_deleted INTEGER NOT NULL DEFAULT 0,
      deleted_at TEXT,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );
  `)

  const now = new Date().toISOString()
  const html = '<h2>部署手册</h2><p>通过 <strong>Docker</strong> 启动核心微服务，端口 9000。</p>'
  const plain = html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim()

  db.run(
    `INSERT INTO projects (id, name, type, status, description, location, tags, notes_html, notes_text, is_pinned, is_deleted, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 1, 0, ?, ?)`,
    [
      'p-1',
      '档案测试工作项目',
      'work',
      'active',
      '用于验证中文搜索与持久化',
      'D:\\Work\\Demo',
      JSON.stringify(['Vue3', 'Electron']),
      html,
      plain,
      now,
      now
    ]
  )

  const dbPath = path.join(tempDir, 'archive.db')
  fs.writeFileSync(dbPath, Buffer.from(db.export()))
  db.close()

  // 2. 重新从磁盘读取并检索富文本纯文本字段
  const reloadedBytes = fs.readFileSync(dbPath)
  const db2 = new SQL.Database(new Uint8Array(reloadedBytes))
  const stmt = db2.prepare(`SELECT name, type, notes_text FROM projects WHERE notes_text LIKE '%Docker%' AND is_deleted = 0`)
  assert.ok(stmt.step(), '应该可以通过富文本纯文本内容检索到记录')
  const row = stmt.getAsObject()
  assert.equal(row.name, '档案测试工作项目')
  assert.equal(row.type, 'work')
  stmt.free()

  // 3. 验证软删除与恢复
  db2.run(`UPDATE projects SET is_deleted = 1, deleted_at = ? WHERE id = 'p-1'`, [now])
  const trashStmt = db2.prepare(`SELECT COUNT(*) AS cnt FROM projects WHERE is_deleted = 1`)
  trashStmt.step()
  assert.equal(Number(trashStmt.getAsObject().cnt), 1)
  trashStmt.free()
  db2.close()

  // 4. 验证附件写入与 ZIP 全量备份导出/校验
  const dummyPng = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
    'base64'
  )
  const imgPath = path.join(attachmentsDir, 'test_img.png')
  fs.writeFileSync(imgPath, dummyPng)

  const zipPath = path.join(tempDir, 'backup.zip')
  const zip = new AdmZip()
  zip.addLocalFile(dbPath, '', 'archive.db')
  zip.addLocalFile(imgPath, 'attachments', 'test_img.png')
  zip.writeZip(zipPath)

  const verifyZip = new AdmZip(zipPath)
  const names = verifyZip.getEntries().map((e) => e.entryName.replace(/\\/g, '/'))
  assert.ok(names.includes('archive.db'), '备份包必须包含 archive.db')
  assert.ok(names.includes('attachments/test_img.png'), '备份包必须包含 attachments/test_img.png')

  // 5. 验证 MiniMax AI 服务纯函数逻辑（URL 规范化、图片无损保护与还原、响应清洗与 XSS 过滤）
  const aiOutPath = path.join(tempDir, 'ai-test.mjs')
  await esbuild({
    entryPoints: [path.resolve(projectRoot, 'src/main/services/ai.ts')],
    bundle: false,
    format: 'esm',
    platform: 'node',
    outfile: aiOutPath
  })
  const aiMod = await import(pathToFileURL(aiOutPath).toString())

  assert.equal(
    aiMod.normalizeChatCompletionsUrl('https://api.minimaxi.com/v1/'),
    'https://api.minimaxi.com/v1/chat/completions'
  )
  assert.equal(
    aiMod.normalizeChatCompletionsUrl('https://api.minimax.io/v1/chat/completions'),
    'https://api.minimax.io/v1/chat/completions'
  )

  const srcHtml =
    '<p>架构如下：</p><img src="vault-asset://media/a.png" alt="图1"><p>部署图：</p><img src="vault-asset://media/b.png" />'
  const { maskedHtml, images } = aiMod.protectVaultImages(srcHtml)
  assert.equal(images.length, 2)
  assert.ok(maskedHtml.includes('[[VAULT_IMG_0]]') && maskedHtml.includes('[[VAULT_IMG_1]]'))
  // 模拟模型只保留了第一张图占位符，漏了第二张图，验证自动兜底补回
  const restored = aiMod.restoreVaultImages('<h2>架构说明</h2><p>[[VAULT_IMG_0]]</p>', images)
  assert.ok(restored.includes('vault-asset://media/a.png'))
  assert.ok(restored.includes('vault-asset://media/b.png'))

  const dirtyModelOutput = `<think>内部推理过程应被移除</think>
\`\`\`html
<h2>标题</h2>
<p onclick="alert(1)">正文<script>evil()</script><a href="javascript:void(0)">链接</a></p>
\`\`\``
  const cleanedHtml = aiMod.cleanAiHtmlResponse(dirtyModelOutput)
  assert.ok(!cleanedHtml.includes('<think>'))
  assert.ok(!cleanedHtml.includes('```'))
  assert.ok(!cleanedHtml.includes('<script'))
  assert.ok(!cleanedHtml.includes('onclick'))
  assert.ok(!cleanedHtml.includes('javascript:'))
  assert.ok(cleanedHtml.includes('<h2>标题</h2>'))

  const plainFallback = aiMod.cleanAiHtmlResponse('第一行\n第二行\n\n第二段')
  assert.equal(plainFallback, '<p>第一行<br />第二行</p><p>第二段</p>')

  // 6. 验证带缩进换行的表格 HTML 规范化（避免 Tiptap 生成空白行列）及 <pre><code> 保留换行
  const indentedTableAndCode = `
    <h2>环境配置</h2>
    <table>
      <thead>
        <tr>
          <th>项目名称</th>
          <th>状态</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td>示例业务后端服务</td>
          <td>维护中</td>
        </tr>
      </tbody>
    </table>
    <pre><code>line1\n  line2\nline3</code></pre>
  `
  const normalizedOut = aiMod.cleanAiHtmlResponse(indentedTableAndCode)
  assert.ok(!normalizedOut.includes('<thead>'), '表格应移除 thead 以统一为标准 tbody')
  assert.ok(
    normalizedOut.includes(
      '<table><tbody><tr><th><p>项目名称</p></th><th><p>状态</p></th></tr><tr><td><p>示例业务后端服务</p></td><td><p>维护中</p></td></tr></tbody></table>'
    ),
    `表格应紧贴无标签间空白，实际输出：${normalizedOut}`
  )
  assert.ok(
    normalizedOut.includes('<pre><code>line1\n  line2\nline3</code></pre>'),
    '代码块内部的换行与缩进必须完整保留'
  )

  // 7. 验证密码/密钥本地脱敏占位与无损还原
  const secretDoc = `
    <ul>
      <li><strong>账号</strong>：demo@example.com</li>
      <li><strong>密码</strong>：DemoPass!2026</li>
      <li><strong>Password</strong>: <code>Abc&lt;999&gt;</code></li>
    </ul>
    <table><tbody><tr><td><p>数据库密码</p></td><td><p>rootPass88</p></td></tr></tbody></table>
  `
  const { maskedHtml: secMasked, secrets } = aiMod.protectSensitiveValues(secretDoc)
  assert.equal(secrets.length, 3, '应识别全部 3 处密码凭据')
  assert.ok(!secMasked.includes('DemoPass!2026'), '脱敏后不能包含明文密码 1')
  assert.ok(!secMasked.includes('Abc&lt;999&gt;'), '脱敏后不能包含明文密码 2')
  assert.ok(!secMasked.includes('rootPass88'), '脱敏后不能包含表格明文密码 3')
  assert.ok(secMasked.includes('demo@example.com'), '普通账号字段不应被误脱敏')

  // 模拟模型只保留前 2 个占位符、漏掉第 3 个时，仍完整还原且自动兜底补回
  const modelPartialOut =
    '<ul><li>账号：demo@example.com</li><li>密码：[[VAULT_SECRET_0]]</li><li>Password：<code>[[VAULT_SECRET_1]]</code></li></ul>'
  const restoredSecrets = aiMod.restoreSensitiveValues(modelPartialOut, secrets)
  assert.ok(restoredSecrets.includes('DemoPass!2026'), '应无损还原密码 1')
  assert.ok(restoredSecrets.includes('Abc'), '应还原密码 2')
  assert.ok(restoredSecrets.includes('rootPass88'), '漏掉的密码 3 应自动在末尾兜底补回')

  // 8. 验证 SSE 流式增量解析器（注释/空行/thinking/content/[DONE]/错误）
  assert.equal(aiMod.extractSseDelta(''), null)
  assert.equal(aiMod.extractSseDelta(': keep-alive'), null)
  assert.deepEqual(aiMod.extractSseDelta('data: [DONE]'), { done: true })

  const thinkChunk = aiMod.extractSseDelta(
    'data: {"choices":[{"delta":{"reasoning_content":"分析结构..."}}]}'
  )
  assert.equal(thinkChunk?.reasoning, '分析结构...')

  const contentChunk = aiMod.extractSseDelta(
    'data: {"choices":[{"delta":{"content":"<h2>标题</h2>"}}],"usage":{"total_tokens":88}}'
  )
  assert.equal(contentChunk?.content, '<h2>标题</h2>')
  assert.equal(contentChunk?.usage?.total_tokens, 88)

  const errChunk = aiMod.extractSseDelta(
    'data: {"base_resp":{"status_code":1004,"status_msg":"鉴权失败"}}'
  )
  assert.equal(errChunk?.errorMsg, '鉴权失败')

  // 9. 验证大屏任务提取与 VaultDatabase.getDashboardData 完整聚合逻辑
  const dbModOut = path.join(projectRoot, 'scripts', '.tmp-db-helpers.mjs')
  try {
    await esbuild({
      entryPoints: [path.resolve(projectRoot, 'src/main/services/database.ts')],
      bundle: false,
      format: 'esm',
      platform: 'node',
      outfile: dbModOut
    })
    const dbMod = await import(`${pathToFileURL(dbModOut).toString()}?t=${Date.now()}`)
    const taskSampleHtml = `
      <ul><li>普通无序列表项不应计入待办</li></ul>
      <ul data-type="taskList">
        <li data-type="taskItem" data-checked="true"><label><input type="checkbox" checked></label><div><p>已完成任务</p></div></li>
        <li data-checked="false" data-type="taskItem"><label><input type="checkbox"></label><div><p>待处理任务A</p></div></li>
      </ul>
    `
    const extractedTasks = dbMod.extractTasksFromHtml(taskSampleHtml)
    assert.equal(extractedTasks.length, 2, '只应提取 2 条 taskItem，不能误算普通 li')
    assert.deepEqual(extractedTasks[0], { text: '已完成任务', checked: true })
    assert.deepEqual(extractedTasks[1], { text: '待处理任务A', checked: false })

    const dashTestDir = path.join(tempDir, 'dash-db')
    const vaultDb = new dbMod.VaultDatabase(dashTestDir, wasmPath)
    await vaultDb.init()
    const dash = vaultDb.getDashboardData()
    assert.equal(dash.total, 2, '初始示例应有 2 条档案')
    assert.equal(dash.workCount, 1)
    assert.equal(dash.personalCount, 1)
    assert.equal(dash.trend14Days.length, 14, '趋势图应包含近 14 天')
    assert.ok(dash.totalWords > 0, '累计字数应大于 0')
    assert.equal(dash.todoDone, 1)
    assert.equal(dash.todoPending, 1)

    // 10. 验证 listProjects 保留全文检索能力且剥离正文、getProject 按需返回完整正文
    const searchedList = dbMod.VaultDatabase.prototype.listProjects.call(vaultDb, {
      scope: 'all',
      keyword: 'Docker'
    })
    assert.equal(searchedList.length, 1, 'listProjects 应能通过富文本纯文本命中目标档案')
    assert.equal(searchedList[0].notesHtml, '', 'listProjects 返回项应剥离 notesHtml 以降低内存')
    assert.equal(searchedList[0].notesText, '', 'listProjects 返回项应剥离 notesText 以降低内存')
    const fullItem = vaultDb.getProject(searchedList[0].id)
    assert.ok(fullItem && fullItem.notesHtml.includes('Docker'), 'getProject 应按需返回完整富文本正文')

    vaultDb.close()
  } finally {
    fs.rmSync(dbModOut, { force: true })
  }

  // 11. 验证 1024x1024 高清图标尺寸（满足 macOS DMG 要求）
  const iconPng = fs.readFileSync(path.resolve(projectRoot, 'build/icon.png'))
  const iconWidth = iconPng.readUInt32BE(16)
  const iconHeight = iconPng.readUInt32BE(20)
  assert.equal(iconWidth, 1024, 'build/icon.png 宽度必须为 1024')
  assert.equal(iconHeight, 1024, 'build/icon.png 高度必须为 1024')

  // 12. 验证 CHANGELOG.md 更新日志提取脚本（动态读取 package.json 当前版本）
  const pkgJson = JSON.parse(fs.readFileSync(path.resolve(projectRoot, 'package.json'), 'utf-8'))
  const currentTag = `v${pkgJson.version}`
  const notesMod = await import(
    pathToFileURL(path.resolve(projectRoot, 'scripts/extract-release-notes.mjs')).toString()
  )
  const extractedNotes = notesMod.buildReleaseNotes(currentTag)
  assert.ok(extractedNotes.includes(`## 项目档案库 ${currentTag}`), '发布说明必须包含当前版本标题')
  assert.ok(extractedNotes.includes('### 主要更新'), '发布说明必须包含主要更新章节')

  // 13. 验证客户端更新服务版本号比较、双轨分流与安全热更解压（含 SHA-256 与防 Zip Slip）
  const updaterOut = path.join(projectRoot, 'scripts', '.tmp-updater-test.mjs')
  try {
    await esbuild({
      entryPoints: [path.resolve(projectRoot, 'src/main/services/updater.ts')],
      bundle: true,
      format: 'esm',
      platform: 'node',
      external: ['adm-zip'],
      outfile: updaterOut,
      plugins: [
        {
          name: 'stub-electron',
          setup(build) {
            build.onResolve({ filter: /^(electron|electron-updater)$/ }, (args) => ({
              path: args.path,
              namespace: 'stub'
            }))
            build.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({
              contents:
                'export const app = { isPackaged: false, getVersion: () => "1.0.1", getPath: () => "" }; export const shell = {}; export const safeStorage = { isEncryptionAvailable: () => false }; export const autoUpdater = {};',
              loader: 'js'
            }))
          }
        }
      ]
    })
    const updaterMod = await import(`${pathToFileURL(updaterOut).toString()}?t=${Date.now()}`)
    assert.equal(updaterMod.compareSemver('1.0.1', '1.0.0'), 1)
    assert.equal(updaterMod.compareSemver('v1.0.0', '1.0.0'), 0)
    assert.equal(updaterMod.compareSemver('1.10.0', '1.2.0'), 1)
    assert.equal(updaterMod.compareSemver('1.0.0-beta.1', '1.0.0'), -1)

    assert.equal(
      updaterMod.selectUpdateTrack({
        shellVersion: '1.0.1',
        effectiveVersion: '1.0.1',
        latestVersion: '1.0.2',
        hotManifest: {
          version: '1.0.2',
          minShellVersion: '1.0.1',
          assetName: 'renderer-hotfix-1.0.2.zip',
          sha256: 'abc',
          size: 100
        }
      }),
      'hot',
      '壳版本满足 minShellVersion 且存在热更清单时应走热更轨'
    )
    assert.equal(
      updaterMod.selectUpdateTrack({
        shellVersion: '1.0.1',
        effectiveVersion: '1.0.1',
        latestVersion: '1.1.0',
        hotManifest: {
          version: '1.1.0',
          minShellVersion: '1.1.0',
          assetName: 'renderer-hotfix-1.1.0.zip',
          sha256: 'abc',
          size: 100
        }
      }),
      'full',
      '壳版本低于 minShellVersion 时应回落至安装包轨'
    )
    assert.equal(
      updaterMod.selectUpdateTrack({
        shellVersion: '1.0.1',
        effectiveVersion: '1.0.2',
        latestVersion: '1.0.2',
        hotManifest: {
          version: '1.0.2',
          minShellVersion: '1.0.1',
          assetName: 'renderer-hotfix-1.0.2.zip',
          sha256: 'abc',
          size: 100
        }
      }),
      'none',
      '当前生效版本已等于最新版本时应返回 none'
    )

    // 14. 验证热更打包脚本与安全解压/防篡改/防路径穿越
    const hotMod = await import(
      pathToFileURL(path.resolve(projectRoot, 'scripts/build-hot-update.mjs')).toString()
    )
    const hotOutDir = path.join(tempDir, 'hot-bundle-out')
    const { zipPath: hotZipPath, manifest: hotManifest } = hotMod.buildHotUpdateBundle({
      rendererDir: path.resolve(projectRoot, 'out/renderer'),
      outDir: hotOutDir,
      version: pkgJson.version,
      minShellVersion: pkgJson.minShellVersion || pkgJson.version
    })
    assert.ok(
      fs.existsSync(hotZipPath),
      `应生成 renderer-hotfix-${pkgJson.version}.zip`
    )
    assert.ok(fs.existsSync(path.join(hotOutDir, 'hot-update.json')), '应生成 hot-update.json')
    const hotZipBytes = fs.readFileSync(hotZipPath)
    const realSha = crypto.createHash('sha256').update(hotZipBytes).digest('hex')
    assert.equal(hotManifest.sha256, realSha, 'hot-update.json 的 sha256 必须与压缩包一致')

    const hotExtractDir = path.join(tempDir, 'hot-extract-ok')
    const extractedIndex = updaterMod.extractHotZipSafely(
      hotZipBytes,
      hotExtractDir,
      hotManifest.sha256
    )
    assert.ok(fs.existsSync(extractedIndex), '安全解压后必须存在 index.html')

    assert.throws(
      () => updaterMod.extractHotZipSafely(hotZipBytes, path.join(tempDir, 'hot-bad-hash'), '0000'),
      /SHA-256/,
      'SHA-256 不匹配时必须拒绝解压'
    )

    const evilZip = new AdmZip()
    evilZip.addFile('index.html', Buffer.from('<html></html>'))
    evilZip.addFile('evil.txt', Buffer.from('pwned'))
    const evilEntries = evilZip.getEntries()
    evilEntries[1].entryName = '../evil.txt'
    const evilBuf = evilZip.toBuffer()
    const evilSha = crypto.createHash('sha256').update(evilBuf).digest('hex')
    assert.throws(
      () => updaterMod.extractHotZipSafely(evilBuf, path.join(tempDir, 'hot-zip-slip'), evilSha),
      /不安全|越界/,
      '包含 ../ 路径穿越的压缩包必须被拒绝'
    )
  } finally {
    fs.rmSync(updaterOut, { force: true })
  }

  console.log(
    'CORE_VERIFY_PASSED: build artifacts, sql.js WASM, CRUD/search, soft-delete, ZIP backup, AI HTML helpers, memory slimming, icon, changelog, and dual-track hot updater verified.'
  )
} finally {
  fs.rmSync(tempDir, { recursive: true, force: true })
}
