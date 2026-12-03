import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import initSqlJs, { type Database, type SqlJsStatic } from 'sql.js'
import type {
  DashboardData,
  DashboardIncompleteProject,
  DashboardPendingTask,
  DashboardRecentProject,
  DashboardTrendPoint,
  ExtraLink,
  ProjectCreateInput,
  ProjectFilter,
  ProjectRecord,
  ProjectStats,
  ProjectStatus,
  ProjectType,
  ProjectUpdateInput
} from '../../shared/types'

export function extractTasksFromHtml(html: string): Array<{ text: string; checked: boolean }> {
  if (!html) return []
  const tasks: Array<{ text: string; checked: boolean }> = []
  const liRegex = /<li\b([^>]*)>([\s\S]*?)<\/li>/gi
  let match: RegExpExecArray | null
  while ((match = liRegex.exec(html)) !== null) {
    const attrs = match[1] || ''
    if (!/data-type\s*=\s*["']taskItem["']/i.test(attrs)) {
      continue
    }
    const checked = /data-checked\s*=\s*["']true["']/i.test(attrs)
    const text = htmlToPlainText(match[2] || '').replace(/\s+/g, ' ').trim()
    if (text) {
      tasks.push({ text, checked })
    }
  }
  return tasks
}

function toLocalDateKey(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return ''
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

export function htmlToPlainText(html: string): string {
  if (!html) return ''
  return html
    .replace(/<(?:br|hr)\s*\/?>/gi, '\n')
    .replace(/<\/(?:p|div|li|tr|h[1-6]|blockquote|pre)>/gi, '\n')
    .replace(/<\/(?:td|th)>/gi, ' ')
    .replace(/<[^>]+>/g, '')
    .replace(/&nbsp;/gi, ' ')
    .replace(/&lt;/gi, '<')
    .replace(/&gt;/gi, '>')
    .replace(/&amp;/gi, '&')
    .replace(/&quot;/gi, '"')
    .replace(/&#39;/gi, "'")
    .replace(/\n{3,}/g, '\n\n')
    .replace(/[ \t]{2,}/g, ' ')
    .trim()
}

function safeParseJson<T>(raw: unknown, fallback: T): T {
  if (typeof raw !== 'string' || !raw.trim()) return fallback
  try {
    return JSON.parse(raw) as T
  } catch {
    return fallback
  }
}

function normalizeExtraLinks(links: ExtraLink[] | undefined): ExtraLink[] {
  if (!Array.isArray(links)) return []
  return links
    .filter((item) => item && (item.label?.trim() || item.url?.trim()))
    .map((item) => ({
      id: item.id || crypto.randomUUID(),
      label: String(item.label ?? '').trim(),
      url: String(item.url ?? '').trim(),
      kind: item.kind === 'path' ? 'path' : 'url'
    }))
}

function normalizeTags(tags: string[] | undefined): string[] {
  if (!Array.isArray(tags)) return []
  const seen = new Set<string>()
  const result: string[] = []
  for (const tag of tags) {
    const clean = String(tag ?? '').trim()
    if (clean && !seen.has(clean)) {
      seen.add(clean)
      result.push(clean)
    }
  }
  return result
}

export class VaultDatabase {
  private sqlJs: SqlJsStatic | null = null
  private db: Database | null = null
  private dataDir: string
  private readonly wasmPath: string

  constructor(dataDir: string, wasmPath: string) {
    this.dataDir = dataDir
    this.wasmPath = wasmPath
  }

  getDbPath(): string {
    return path.join(this.dataDir, 'archive.db')
  }

  async init(): Promise<void> {
    if (!this.sqlJs) {
      const wasmBuf = fs.readFileSync(this.wasmPath)
      const wasmArrayBuffer = wasmBuf.buffer.slice(
        wasmBuf.byteOffset,
        wasmBuf.byteOffset + wasmBuf.byteLength
      )
      const initFn =
        typeof initSqlJs === 'function'
          ? initSqlJs
          : (initSqlJs as unknown as { default: typeof initSqlJs }).default
      this.sqlJs = await initFn({
        wasmBinary: wasmArrayBuffer
      })
    }

    fs.mkdirSync(this.dataDir, { recursive: true })
    fs.mkdirSync(path.join(this.dataDir, 'attachments'), { recursive: true })

    const dbPath = this.getDbPath()
    if (this.db) {
      this.db.close()
      this.db = null
    }

    if (fs.existsSync(dbPath)) {
      const fileBytes = fs.readFileSync(dbPath)
      this.db = new this.sqlJs.Database(new Uint8Array(fileBytes))
    } else {
      this.db = new this.sqlJs.Database()
    }

    this.ensureSchema()
    this.seedInitialDataIfNeeded()
    this.persist()
  }

  async reload(newDataDir: string): Promise<void> {
    this.dataDir = newDataDir
    await this.init()
  }

  close(): void {
    if (this.db) {
      this.persist()
      this.db.close()
      this.db = null
    }
  }

  private getConn(): Database {
    if (!this.db) {
      throw new Error('数据库尚未初始化')
    }
    return this.db
  }

  private ensureSchema(): void {
    const db = this.getConn()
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
      CREATE INDEX IF NOT EXISTS idx_projects_deleted_updated ON projects(is_deleted, updated_at);
      CREATE INDEX IF NOT EXISTS idx_projects_type ON projects(type);
      CREATE INDEX IF NOT EXISTS idx_projects_status ON projects(status);

      CREATE TABLE IF NOT EXISTS meta (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
      );
    `)
  }

  private seedInitialDataIfNeeded(): void {
    const db = this.getConn()
    const checkSeedStmt = db.prepare(`SELECT value FROM meta WHERE key = 'seeded'`)
    let alreadySeeded = false
    if (checkSeedStmt.step()) {
      alreadySeeded = true
    }
    checkSeedStmt.free()
    if (alreadySeeded) return

    const countStmt = db.prepare(`SELECT COUNT(*) AS cnt FROM projects`)
    countStmt.step()
    const row = countStmt.getAsObject() as { cnt?: number }
    countStmt.free()

    if ((row.cnt ?? 0) === 0) {
      const now = new Date().toISOString()
      const samples: Array<ProjectCreateInput & { id: string; createdAt: string; updatedAt: string }> = [
        {
          id: crypto.randomUUID(),
          name: '示例：智慧园区管理平台（工作）',
          type: 'work',
          status: 'active',
          description: '记录工作在管项目的代码目录、环境地址、负责人与架构说明，方便随时回溯。',
          location: 'D:\\Projects\\smart-park-platform',
          extraLinks: [
            { id: crypto.randomUUID(), label: '测试环境后台', url: 'https://test-admin.example.com', kind: 'url' },
            { id: crypto.randomUUID(), label: 'Git 仓库地址', url: 'https://git.example.com/team/smart-park', kind: 'url' }
          ],
          tags: ['工作台账', 'Vue3', 'Java'],
          isPinned: true,
          notesHtml: `
            <h2>项目背景与核心说明</h2>
            <p>这是一个<strong>工作项目示例档案</strong>。你可以将日常开发或维护项目的关键信息集中保存在这里，避免“半年后找不到代码在哪、测试环境地址忘了、部署步骤散落各处”。</p>
            <h3>当前待办清单</h3>
            <ul data-type="taskList">
              <li data-type="taskItem" data-checked="true"><label><input type="checkbox" checked="checked"><span></span></label><div><p>替换上方「主位置」为你的真实本地代码目录</p></div></li>
              <li data-type="taskItem" data-checked="false"><label><input type="checkbox"><span></span></label><div><p>补充常用命令、部署注意项或直接 <code>Ctrl+V</code> 粘贴架构截图</p></div></li>
            </ul>
            <h3>常用启动与发布备注</h3>
            <pre><code># 后端打包\nmvn clean package -DskipTests\n# 前端构建\nnpm run build:prod</code></pre>
            <table><tbody>
              <tr><th><p>环境</p></th><th><p>说明</p></th><th><p>备注</p></th></tr>
              <tr><td><p>本地联调</p></td><td><p>端口 8080 / 5173</p></td><td><p>依赖内网 VPN</p></td></tr>
              <tr><td><p>预发环境</p></td><td><p>Docker Compose 部署</p></td><td><p>发版前需同步 SQL 脚本</p></td></tr>
            </tbody></table>
          `.trim(),
          createdAt: now,
          updatedAt: now
        },
        {
          id: crypto.randomUUID(),
          name: '示例：个人桌面效率工具集（自研）',
          type: 'personal',
          status: 'maintaining',
          description: '个人自研工具、技术验证原型与迭代灵感记录，支持打标签和全文检索。',
          location: 'https://github.com/example/personal-toolkit',
          extraLinks: [],
          tags: ['自研项目', 'Electron', '工具'],
          isPinned: false,
          notesHtml: `
            <h2>功能规划与迭代日志</h2>
            <p>你可以在这里写技术选型理由、踩坑记录、打包命令或待优化想法。支持 <mark>高亮重点</mark>、代码块、表格和截图粘贴。</p>
            <blockquote><p>提示：左侧支持按「工作 / 自研」「状态」「标签」组合过滤，顶部按 <code>Ctrl+K</code> 可随时全局搜索富文本正文内容。</p></blockquote>
          `.trim(),
          createdAt: now,
          updatedAt: now
        }
      ]

      for (const sample of samples) {
        const notesHtml = sample.notesHtml ?? ''
        const notesText = htmlToPlainText(notesHtml)
        db.run(
          `INSERT INTO projects (
            id, name, type, status, description, location, extra_links, tags,
            notes_html, notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at
          ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, NULL, ?, ?)`,
          [
            sample.id,
            sample.name ?? '未命名项目',
            sample.type ?? 'work',
            sample.status ?? 'active',
            sample.description ?? '',
            sample.location ?? '',
            JSON.stringify(sample.extraLinks ?? []),
            JSON.stringify(sample.tags ?? []),
            notesHtml,
            notesText,
            sample.isPinned ? 1 : 0,
            sample.createdAt,
            sample.updatedAt
          ]
        )
      }
    }

    db.run(`INSERT OR REPLACE INTO meta (key, value) VALUES ('seeded', '1')`)
  }

  persist(): void {
    const db = this.getConn()
    const data = db.export()
    const dbPath = this.getDbPath()
    const tmpPath = `${dbPath}.tmp`
    fs.writeFileSync(tmpPath, Buffer.from(data))
    fs.renameSync(tmpPath, dbPath)
  }

  private mapRow(row: Record<string, unknown>): ProjectRecord {
    const typeVal = row.type === 'personal' ? 'personal' : 'work'
    const validStatuses: ProjectStatus[] = ['active', 'maintaining', 'paused', 'archived']
    const statusVal = validStatuses.includes(row.status as ProjectStatus)
      ? (row.status as ProjectStatus)
      : 'active'

    return {
      id: String(row.id),
      name: String(row.name ?? ''),
      type: typeVal,
      status: statusVal,
      description: String(row.description ?? ''),
      location: String(row.location ?? ''),
      extraLinks: safeParseJson<ExtraLink[]>(row.extra_links, []),
      tags: safeParseJson<string[]>(row.tags, []),
      notesHtml: String(row.notes_html ?? ''),
      notesText: String(row.notes_text ?? ''),
      isPinned: Number(row.is_pinned) === 1,
      isDeleted: Number(row.is_deleted) === 1,
      deletedAt: row.deleted_at ? String(row.deleted_at) : null,
      createdAt: String(row.created_at),
      updatedAt: String(row.updated_at)
    }
  }

  listProjects(filter: ProjectFilter): ProjectRecord[] {
    const db = this.getConn()
    const where: string[] = []
    const params: Array<string | number> = []

    if (filter.scope === 'trash') {
      where.push('is_deleted = 1')
    } else {
      where.push('is_deleted = 0')
      if (filter.scope === 'pinned') {
        where.push('is_pinned = 1')
      } else if (filter.scope === 'work' || filter.scope === 'personal') {
        where.push('type = ?')
        params.push(filter.scope)
      }
    }

    if (filter.status && filter.status !== 'all') {
      where.push('status = ?')
      params.push(filter.status)
    }

    let orderBy = 'is_pinned DESC, updated_at DESC'
    if (filter.scope === 'trash') {
      orderBy = 'deleted_at DESC, updated_at DESC'
    } else if (filter.sortBy === 'createdAt') {
      orderBy = 'is_pinned DESC, created_at DESC'
    } else if (filter.sortBy === 'name') {
      orderBy = 'is_pinned DESC, name COLLATE NOCASE ASC'
    }

    const sql = `SELECT * FROM projects WHERE ${where.join(' AND ')} ORDER BY ${orderBy}`
    const stmt = db.prepare(sql)
    stmt.bind(params)

    const items: ProjectRecord[] = []
    while (stmt.step()) {
      items.push(this.mapRow(stmt.getAsObject()))
    }
    stmt.free()

    const tagFilter = filter.tag?.trim()
    const keywords = (filter.keyword ?? '')
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean)

    return items
      .filter((item) => {
        if (tagFilter && !item.tags.includes(tagFilter)) {
          return false
        }
        if (keywords.length > 0) {
          const haystack = [
            item.name,
            item.description,
            item.location,
            item.tags.join(' '),
            item.extraLinks.map((l) => `${l.label} ${l.url}`).join(' '),
            item.notesText
          ]
            .join('\n')
            .toLowerCase()

          for (const kw of keywords) {
            if (!haystack.includes(kw)) return false
          }
        }
        return true
      })
      // 列表视图不展示富文本正文，返回前剥离以节省 IPC 传输与渲染进程常驻内存（详情由 getProject 按需加载）
      .map((item) => ({
        ...item,
        notesHtml: '',
        notesText: ''
      }))
  }

  getProject(id: string): ProjectRecord | null {
    const db = this.getConn()
    const stmt = db.prepare(`SELECT * FROM projects WHERE id = ?`)
    stmt.bind([id])
    let result: ProjectRecord | null = null
    if (stmt.step()) {
      result = this.mapRow(stmt.getAsObject())
    }
    stmt.free()
    return result
  }

  createProject(input: ProjectCreateInput = {}): ProjectRecord {
    const db = this.getConn()
    const now = new Date().toISOString()
    const id = crypto.randomUUID()
    const type: ProjectType = input.type === 'personal' ? 'personal' : 'work'
    const status: ProjectStatus = input.status ?? 'active'
    const notesHtml = input.notesHtml ?? ''
    const notesText = htmlToPlainText(notesHtml)
    const extraLinks = normalizeExtraLinks(input.extraLinks)
    const tags = normalizeTags(input.tags)

    db.run(
      `INSERT INTO projects (
        id, name, type, status, description, location, extra_links, tags,
        notes_html, notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, NULL, ?, ?)`,
      [
        id,
        input.name?.trim() || '新建项目档案',
        type,
        status,
        input.description ?? '',
        input.location ?? '',
        JSON.stringify(extraLinks),
        JSON.stringify(tags),
        notesHtml,
        notesText,
        input.isPinned ? 1 : 0,
        now,
        now
      ]
    )

    this.persist()
    return this.getProject(id)!
  }

  updateProject(id: string, input: ProjectUpdateInput): ProjectRecord {
    const existing = this.getProject(id)
    if (!existing) {
      throw new Error(`项目不存在: ${id}`)
    }

    const db = this.getConn()
    const now = new Date().toISOString()
    const name = input.name !== undefined ? input.name : existing.name
    const type: ProjectType = input.type !== undefined ? input.type : existing.type
    const status: ProjectStatus = input.status !== undefined ? input.status : existing.status
    const description = input.description !== undefined ? input.description : existing.description
    const location = input.location !== undefined ? input.location : existing.location
    const extraLinks =
      input.extraLinks !== undefined ? normalizeExtraLinks(input.extraLinks) : existing.extraLinks
    const tags = input.tags !== undefined ? normalizeTags(input.tags) : existing.tags
    const notesHtml = input.notesHtml !== undefined ? input.notesHtml : existing.notesHtml
    const notesText = htmlToPlainText(notesHtml)
    const isPinned = input.isPinned !== undefined ? input.isPinned : existing.isPinned

    db.run(
      `UPDATE projects SET
        name = ?,
        type = ?,
        status = ?,
        description = ?,
        location = ?,
        extra_links = ?,
        tags = ?,
        notes_html = ?,
        notes_text = ?,
        is_pinned = ?,
        updated_at = ?
      WHERE id = ?`,
      [
        name,
        type,
        status,
        description,
        location,
        JSON.stringify(extraLinks),
        JSON.stringify(tags),
        notesHtml,
        notesText,
        isPinned ? 1 : 0,
        now,
        id
      ]
    )

    this.persist()
    return this.getProject(id)!
  }

  togglePin(id: string): ProjectRecord {
    const existing = this.getProject(id)
    if (!existing) {
      throw new Error(`项目不存在: ${id}`)
    }
    const db = this.getConn()
    db.run(`UPDATE projects SET is_pinned = ? WHERE id = ?`, [existing.isPinned ? 0 : 1, id])
    this.persist()
    return this.getProject(id)!
  }

  softDelete(id: string): void {
    const db = this.getConn()
    const now = new Date().toISOString()
    db.run(`UPDATE projects SET is_deleted = 1, is_pinned = 0, deleted_at = ? WHERE id = ?`, [now, id])
    this.persist()
  }

  restoreProject(id: string): void {
    const db = this.getConn()
    const now = new Date().toISOString()
    db.run(`UPDATE projects SET is_deleted = 0, deleted_at = NULL, updated_at = ? WHERE id = ?`, [now, id])
    this.persist()
  }

  hardDelete(id: string): void {
    const db = this.getConn()
    db.run(`DELETE FROM projects WHERE id = ?`, [id])
    this.persist()
  }

  emptyTrash(): number {
    const db = this.getConn()
    const countStmt = db.prepare(`SELECT COUNT(*) AS cnt FROM projects WHERE is_deleted = 1`)
    countStmt.step()
    const row = countStmt.getAsObject() as { cnt?: number }
    countStmt.free()
    const deletedCount = Number(row.cnt ?? 0)
    db.run(`DELETE FROM projects WHERE is_deleted = 1`)
    this.persist()
    return deletedCount
  }

  getStats(): ProjectStats {
    const db = this.getConn()
    const stmt = db.prepare(`SELECT type, status, tags, is_pinned, is_deleted FROM projects`)
    const stats: ProjectStats = {
      all: 0,
      pinned: 0,
      work: 0,
      personal: 0,
      trash: 0,
      byStatus: {
        active: 0,
        maintaining: 0,
        paused: 0,
        archived: 0
      },
      tags: []
    }
    const tagMap = new Map<string, number>()

    while (stmt.step()) {
      const row = stmt.getAsObject()
      if (Number(row.is_deleted) === 1) {
        stats.trash += 1
        continue
      }
      stats.all += 1
      if (Number(row.is_pinned) === 1) stats.pinned += 1
      if (row.type === 'personal') stats.personal += 1
      else stats.work += 1

      const status = row.status as ProjectStatus
      if (status in stats.byStatus) {
        stats.byStatus[status] += 1
      }

      const tags = safeParseJson<string[]>(row.tags, [])
      for (const tag of tags) {
        tagMap.set(tag, (tagMap.get(tag) ?? 0) + 1)
      }
    }
    stmt.free()

    stats.tags = Array.from(tagMap.entries())
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name, 'zh-CN'))

    return stats
  }

  getDashboardData(): DashboardData {
    const db = this.getConn()
    const stmt = db.prepare(`SELECT * FROM projects ORDER BY updated_at DESC`)
    const activeProjects: ProjectRecord[] = []
    let trashCount = 0

    while (stmt.step()) {
      const record = this.mapRow(stmt.getAsObject())
      if (record.isDeleted) {
        trashCount += 1
      } else {
        activeProjects.push(record)
      }
    }
    stmt.free()

    const byStatus: Record<ProjectStatus, number> = {
      active: 0,
      maintaining: 0,
      paused: 0,
      archived: 0
    }
    const tagMap = new Map<string, number>()

    // 初始化近 14 天日期桶（从早到晚）
    const trendMap = new Map<string, DashboardTrendPoint>()
    const trend14Days: DashboardTrendPoint[] = []
    const nowDate = new Date()
    const sevenDaysAgoMs = nowDate.getTime() - 7 * 24 * 60 * 60 * 1000

    for (let offset = 13; offset >= 0; offset--) {
      const d = new Date(nowDate.getFullYear(), nowDate.getMonth(), nowDate.getDate() - offset)
      const dateStr = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(
        d.getDate()
      ).padStart(2, '0')}`
      const label = `${String(d.getMonth() + 1).padStart(2, '0')}/${String(d.getDate()).padStart(2, '0')}`
      const point: DashboardTrendPoint = {
        date: dateStr,
        label,
        activeCount: 0,
        createdCount: 0
      }
      trendMap.set(dateStr, point)
      trend14Days.push(point)
    }

    let workCount = 0
    let personalCount = 0
    let pinnedCount = 0
    let updatedLast7Days = 0
    let totalWords = 0
    let totalImages = 0
    let totalLinks = 0
    let completeCount = 0
    let todoDone = 0
    let todoPending = 0

    const pendingTasks: DashboardPendingTask[] = []
    const incompleteProjects: DashboardIncompleteProject[] = []
    const recentProjects: DashboardRecentProject[] = []

    for (const p of activeProjects) {
      if (p.type === 'personal') personalCount += 1
      else workCount += 1

      if (p.isPinned) pinnedCount += 1
      if (p.status in byStatus) byStatus[p.status] += 1

      const updatedMs = new Date(p.updatedAt).getTime()
      if (!Number.isNaN(updatedMs) && updatedMs >= sevenDaysAgoMs) {
        updatedLast7Days += 1
      }

      const wordCount = p.notesText.replace(/\s+/g, '').length
      totalWords += wordCount

      const imgMatches = p.notesHtml.match(/<img\b/gi)
      if (imgMatches) totalImages += imgMatches.length

      if (p.location.trim()) totalLinks += 1
      totalLinks += p.extraLinks.filter((l) => l.url.trim()).length

      const missing: Array<'描述' | '主位置'> = []
      if (!p.description.trim()) missing.push('描述')
      if (!p.location.trim()) missing.push('主位置')
      if (missing.length === 0) {
        completeCount += 1
      } else if (incompleteProjects.length < 8) {
        incompleteProjects.push({
          id: p.id,
          name: p.name || '未命名项目',
          type: p.type,
          missing
        })
      }

      for (const tag of p.tags) {
        tagMap.set(tag, (tagMap.get(tag) ?? 0) + 1)
      }

      const tasks = extractTasksFromHtml(p.notesHtml)
      for (const t of tasks) {
        if (t.checked) {
          todoDone += 1
        } else {
          todoPending += 1
          if (pendingTasks.length < 15) {
            pendingTasks.push({
              projectId: p.id,
              projectName: p.name || '未命名项目',
              projectType: p.type,
              text: t.text
            })
          }
        }
      }

      const createdKey = toLocalDateKey(p.createdAt)
      const updatedKey = toLocalDateKey(p.updatedAt)
      if (createdKey && trendMap.has(createdKey)) {
        trendMap.get(createdKey)!.createdCount += 1
      }
      if (updatedKey && trendMap.has(updatedKey)) {
        trendMap.get(updatedKey)!.activeCount += 1
      }

      if (recentProjects.length < 6) {
        recentProjects.push({
          id: p.id,
          name: p.name || '未命名项目',
          type: p.type,
          status: p.status,
          location: p.location,
          wordCount,
          isPinned: p.isPinned,
          updatedAt: p.updatedAt
        })
      }
    }

    const total = activeProjects.length
    const avgWords = total > 0 ? Math.round(totalWords / total) : 0
    const completenessRate = total > 0 ? Math.round((completeCount / total) * 100) : 0
    const tags = Array.from(tagMap.entries())
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name, 'zh-CN'))

    return {
      total,
      workCount,
      personalCount,
      pinnedCount,
      trashCount,
      updatedLast7Days,
      totalWords,
      avgWords,
      totalImages,
      totalLinks,
      completeCount,
      completenessRate,
      todoDone,
      todoPending,
      byStatus,
      tags,
      trend14Days,
      recentProjects,
      pendingTasks,
      incompleteProjects
    }
  }
}
