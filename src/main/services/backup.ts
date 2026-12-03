import fs from 'node:fs'
import path from 'node:path'
import AdmZip from 'adm-zip'
import initSqlJs from 'sql.js'
import type { ProjectRecord, ProjectStatus } from '../../shared/types'
import type { VaultDatabase } from './database'

const STATUS_LABELS: Record<ProjectStatus, string> = {
  active: '进行中',
  maintaining: '维护中',
  paused: '暂停',
  archived: '已归档'
}

export function exportBackupZipToPath(dataDir: string, targetZipPath: string): void {
  const zip = new AdmZip()
  const dbPath = path.join(dataDir, 'archive.db')
  if (fs.existsSync(dbPath)) {
    zip.addLocalFile(dbPath, '', 'archive.db')
  }

  const attachmentsDir = path.join(dataDir, 'attachments')
  if (fs.existsSync(attachmentsDir)) {
    for (const file of fs.readdirSync(attachmentsDir)) {
      const fullPath = path.join(attachmentsDir, file)
      if (fs.statSync(fullPath).isFile()) {
        zip.addLocalFile(fullPath, 'attachments', file)
      }
    }
  }

  zip.writeZip(targetZipPath)
}

export async function importBackupZipFromPath(
  zipPath: string,
  dataDir: string,
  wasmPath: string,
  vaultDb: VaultDatabase
): Promise<{ count: number }> {
  const zip = new AdmZip(zipPath)
  const entries = zip.getEntries()
  const dbEntry = entries.find((e) => !e.isDirectory && e.entryName.replace(/\\/g, '/') === 'archive.db')
  if (!dbEntry) {
    throw new Error('无效的备份包：未找到 archive.db 文件')
  }

  const dbBytes = dbEntry.getData()
  const wasmBuf = fs.readFileSync(wasmPath)
  const wasmArrayBuffer = wasmBuf.buffer.slice(
    wasmBuf.byteOffset,
    wasmBuf.byteOffset + wasmBuf.byteLength
  )
  const initFn =
    typeof initSqlJs === 'function'
      ? initSqlJs
      : (initSqlJs as unknown as { default: typeof initSqlJs }).default
  const SQL = await initFn({ wasmBinary: wasmArrayBuffer })

  let count = 0
  const testDb = new SQL.Database(new Uint8Array(dbBytes))
  try {
    const tblStmt = testDb.prepare(
      `SELECT name FROM sqlite_master WHERE type='table' AND name='projects'`
    )
    const hasProjectsTable = tblStmt.step()
    tblStmt.free()
    if (!hasProjectsTable) {
      throw new Error('无效的备份包：缺少 projects 数据表')
    }

    const cntStmt = testDb.prepare(`SELECT COUNT(*) AS cnt FROM projects WHERE is_deleted = 0`)
    cntStmt.step()
    const row = cntStmt.getAsObject() as { cnt?: number }
    cntStmt.free()
    count = Number(row.cnt ?? 0)
  } finally {
    testDb.close()
  }

  // 导入前先关闭当前库并自动备份旧库
  vaultDb.close()
  const currentDbPath = path.join(dataDir, 'archive.db')
  if (fs.existsSync(currentDbPath)) {
    const stamp = new Date().toISOString().replace(/[-:T.Z]/g, '').slice(0, 14)
    fs.copyFileSync(currentDbPath, path.join(dataDir, `archive.db.bak_${stamp}`))
  }

  fs.mkdirSync(dataDir, { recursive: true })
  const attachmentsDir = path.join(dataDir, 'attachments')
  fs.mkdirSync(attachmentsDir, { recursive: true })

  // 写入新数据库（原子替换）
  const tmpDbPath = `${currentDbPath}.tmp`
  fs.writeFileSync(tmpDbPath, dbBytes)
  fs.renameSync(tmpDbPath, currentDbPath)

  // 安全提取 attachments/ 内的文件（防 Zip Slip）
  for (const entry of entries) {
    if (entry.isDirectory) continue
    const normalized = entry.entryName.replace(/\\/g, '/')
    if (!normalized.startsWith('attachments/')) continue
    const fileName = path.basename(normalized)
    if (!fileName || fileName === '.' || fileName === '..') continue
    const destPath = path.resolve(attachmentsDir, fileName)
    if (!destPath.startsWith(path.resolve(attachmentsDir) + path.sep)) continue
    fs.writeFileSync(destPath, entry.getData())
  }

  await vaultDb.reload(dataDir)
  return { count }
}

function htmlDecode(text: string): string {
  return text
    .replace(/&nbsp;/gi, ' ')
    .replace(/&lt;/gi, '<')
    .replace(/&gt;/gi, '>')
    .replace(/&amp;/gi, '&')
    .replace(/&quot;/gi, '"')
    .replace(/&#39;/gi, "'")
}

export function htmlToMarkdown(html: string): string {
  if (!html) return ''
  let md = html
  md = md.replace(/<pre[^>]*><code[^>]*>([\s\S]*?)<\/code><\/pre>/gi, (_m, code) => {
    return `\n\`\`\`\n${htmlDecode(code.replace(/<br\s*\/?>/gi, '\n').replace(/<[^>]+>/g, ''))}\n\`\`\`\n`
  })
  md = md.replace(/<h([1-6])[^>]*>([\s\S]*?)<\/h\1>/gi, (_m, lvl, inner) => {
    return `\n${'#'.repeat(Number(lvl))} ${inner.replace(/<[^>]+>/g, '').trim()}\n\n`
  })
  md = md.replace(/<img[^>]*src=["']([^"']+)["'][^>]*alt=["']?([^"'>]*)["']?[^>]*\/?>/gi, '![$2]($1)')
  md = md.replace(/<img[^>]*src=["']([^"']+)["'][^>]*\/?>/gi, '![]($1)')
  md = md.replace(/<a[^>]*href=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>/gi, '[$2]($1)')
  md = md.replace(/<(?:strong|b)[^>]*>([\s\S]*?)<\/(?:strong|b)>/gi, '**$1**')
  md = md.replace(/<(?:em|i)[^>]*>([\s\S]*?)<\/(?:em|i)>/gi, '*$1*')
  md = md.replace(/<(?:s|del|strike)[^>]*>([\s\S]*?)<\/(?:s|del|strike)>/gi, '~~$1~~')
  md = md.replace(/<code[^>]*>([\s\S]*?)<\/code>/gi, '`$1`')
  md = md.replace(/<mark[^>]*>([\s\S]*?)<\/mark>/gi, '==$1==')
  md = md.replace(/<blockquote[^>]*>([\s\S]*?)<\/blockquote>/gi, (_m, inner) => {
    const clean = inner.replace(/<\/?p[^>]*>/gi, '\n').replace(/<[^>]+>/g, '').trim()
    return `\n${clean
      .split('\n')
      .map((line: string) => `> ${line}`)
      .join('\n')}\n\n`
  })
  md = md.replace(/<li[^>]*data-checked="true"[^>]*>([\s\S]*?)<\/li>/gi, (_m, inner) => {
    return `- [x] ${inner.replace(/<[^>]+>/g, '').trim()}\n`
  })
  md = md.replace(/<li[^>]*data-checked="false"[^>]*>([\s\S]*?)<\/li>/gi, (_m, inner) => {
    return `- [ ] ${inner.replace(/<[^>]+>/g, '').trim()}\n`
  })
  md = md.replace(/<li[^>]*>([\s\S]*?)<\/li>/gi, (_m, inner) => {
    return `- ${inner.replace(/<[^>]+>/g, '').trim()}\n`
  })
  md = md.replace(/<tr[^>]*>([\s\S]*?)<\/tr>/gi, (_m, rowInner) => {
    const cells: string[] = []
    rowInner.replace(/<(?:th|td)[^>]*>([\s\S]*?)<\/(?:th|td)>/gi, (_cm: string, cell: string) => {
      cells.push(cell.replace(/<[^>]+>/g, '').trim())
      return ''
    })
    return cells.length ? `| ${cells.join(' | ')} |\n` : ''
  })
  md = md.replace(/<hr\s*\/?>/gi, '\n---\n')
  md = md.replace(/<br\s*\/?>/gi, '\n')
  md = md.replace(/<\/p>/gi, '\n\n')
  md = md.replace(/<[^>]+>/g, '')
  md = htmlDecode(md)
  return md.replace(/\n{3,}/g, '\n\n').trim()
}

export function buildProjectMarkdown(project: ProjectRecord): string {
  const lines: string[] = [
    `# ${project.name || '未命名项目'}`,
    '',
    `- **项目类型**：${project.type === 'personal' ? '自研' : '工作'}`,
    `- **项目状态**：${STATUS_LABELS[project.status] ?? project.status}`,
    `- **主位置**：${project.location || '未填写'}`,
    `- **标签**：${project.tags.length ? project.tags.join('、') : '无'}`,
    `- **创建时间**：${project.createdAt}`,
    `- **最后更新**：${project.updatedAt}`
  ]

  if (project.description) {
    lines.push('', '## 项目描述', '', project.description)
  }

  if (project.extraLinks.length > 0) {
    lines.push('', '## 关联链接 / 路径', '')
    for (const link of project.extraLinks) {
      lines.push(`- ${link.label || '链接'}: ${link.url}`)
    }
  }

  lines.push('', '## 其他说明', '', htmlToMarkdown(project.notesHtml) || '（暂无补充说明）')
  return lines.join('\n')
}

function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

export function buildProjectHtml(project: ProjectRecord): string {
  const tagsHtml = project.tags.length
    ? project.tags.map((t) => `<span class="tag">${escapeHtml(t)}</span>`).join('')
    : '<span class="muted">无标签</span>'

  const linksHtml = project.extraLinks.length
    ? `<h2>关联链接 / 路径</h2><ul>${project.extraLinks
        .map(
          (l) =>
            `<li><strong>${escapeHtml(l.label || '链接')}</strong>：<code>${escapeHtml(l.url)}</code></li>`
        )
        .join('')}</ul>`
    : ''

  return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <title>${escapeHtml(project.name)} - 项目档案</title>
  <style>
    body { font-family: "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif; max-width: 900px; margin: 40px auto; padding: 0 24px; color: #1e293b; line-height: 1.7; background: #f8fafc; }
    .card { background: #fff; border: 1px solid #e2e8f0; border-radius: 12px; padding: 32px; box-shadow: 0 4px 20px rgba(15,23,42,0.05); }
    h1 { margin-top: 0; font-size: 26px; color: #0f172a; }
    .meta { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px 18px; background: #f1f5f9; padding: 16px; border-radius: 8px; margin: 16px 0 24px; font-size: 14px; }
    .tag { display: inline-block; background: #e0e7ff; color: #3730a3; padding: 2px 8px; border-radius: 999px; font-size: 12px; margin-right: 6px; }
    .muted { color: #64748b; }
    .notes { border-top: 1px solid #e2e8f0; padding-top: 20px; margin-top: 20px; }
    pre { background: #0f172a; color: #e2e8f0; padding: 14px; border-radius: 8px; overflow-x: auto; }
    code { background: #f1f5f9; padding: 2px 5px; border-radius: 4px; font-size: 0.9em; }
    pre code { background: transparent; padding: 0; }
    table { border-collapse: collapse; width: 100%; margin: 12px 0; }
    th, td { border: 1px solid #cbd5e1; padding: 8px 12px; text-align: left; }
    th { background: #f8fafc; }
    blockquote { border-left: 4px solid #6366f1; margin: 12px 0; padding: 6px 14px; color: #475569; background: #f8fafc; }
    img { max-width: 100%; border-radius: 8px; }
  </style>
</head>
<body>
  <div class="card">
    <h1>${escapeHtml(project.name)}</h1>
    <div class="meta">
      <div><strong>类型：</strong>${project.type === 'personal' ? '自研' : '工作'}</div>
      <div><strong>状态：</strong>${escapeHtml(STATUS_LABELS[project.status] ?? project.status)}</div>
      <div><strong>主位置：</strong><code>${escapeHtml(project.location || '未填写')}</code></div>
      <div><strong>标签：</strong>${tagsHtml}</div>
      <div><strong>创建时间：</strong>${escapeHtml(project.createdAt)}</div>
      <div><strong>最后更新：</strong>${escapeHtml(project.updatedAt)}</div>
    </div>
    ${project.description ? `<h2>项目描述</h2><p>${escapeHtml(project.description)}</p>` : ''}
    ${linksHtml}
    <div class="notes">
      <h2>其他说明</h2>
      ${project.notesHtml || '<p class="muted">（暂无补充说明）</p>'}
    </div>
  </div>
</body>
</html>`
}
