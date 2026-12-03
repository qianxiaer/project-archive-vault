import { app, shell, type BrowserWindow } from 'electron'
import { autoUpdater } from 'electron-updater'
import type { ActionResult, UpdateState } from '../../shared/types'

export const RELEASES_PAGE_URL =
  'https://github.com/qianxiaer/project-archive-vault/releases'
export const LATEST_RELEASE_API =
  'https://api.github.com/repos/qianxiaer/project-archive-vault/releases/latest'

function parseSemverParts(raw: string): [number, number, number, string] {
  const cleaned = String(raw || '')
    .trim()
    .replace(/^v/i, '')
  const [core, pre = ''] = cleaned.split('-', 2)
  const nums = core.split('.').map((p) => {
    const n = Number.parseInt(p, 10)
    return Number.isFinite(n) && n >= 0 ? n : 0
  })
  return [nums[0] ?? 0, nums[1] ?? 0, nums[2] ?? 0, pre]
}

/**
 * 比较两个语义化版本号：a > b 返回 1，a < b 返回 -1，相等返回 0。
 */
export function compareSemver(a: string, b: string): number {
  const [a0, a1, a2, aPre] = parseSemverParts(a)
  const [b0, b1, b2, bPre] = parseSemverParts(b)
  if (a0 !== b0) return a0 > b0 ? 1 : -1
  if (a1 !== b1) return a1 > b1 ? 1 : -1
  if (a2 !== b2) return a2 > b2 ? 1 : -1
  if (!aPre && bPre) return 1
  if (aPre && !bPre) return -1
  if (aPre !== bPre) return aPre > bPre ? 1 : -1
  return 0
}

/**
 * 清洗 electron-updater 或 GitHub API 返回的更新说明（兼容数组、HTML 与 Markdown）。
 */
export function normalizeReleaseNotes(raw: unknown): string {
  if (!raw) return ''
  if (typeof raw === 'string') {
    return raw
      .replace(/<br\s*\/?>/gi, '\n')
      .replace(/<\/(?:p|li|h[1-6]|div)>/gi, '\n')
      .replace(/<li\b[^>]*>/gi, '- ')
      .replace(/<[^>]+>/g, '')
      .replace(/&nbsp;/g, ' ')
      .replace(/&lt;/g, '<')
      .replace(/&gt;/g, '>')
      .replace(/&amp;/g, '&')
      .replace(/\n{3,}/g, '\n\n')
      .trim()
  }
  if (Array.isArray(raw)) {
    return raw
      .map((item) => {
        if (typeof item === 'string') return normalizeReleaseNotes(item)
        if (item && typeof item === 'object' && 'note' in item) {
          return normalizeReleaseNotes((item as { note?: unknown }).note)
        }
        return ''
      })
      .filter(Boolean)
      .join('\n\n')
      .trim()
  }
  return ''
}

export class AppUpdaterService {
  private state: UpdateState
  private readonly getWindow: () => BrowserWindow | null
  private initializedAutoUpdater = false
  private startupTimer: NodeJS.Timeout | null = null
  private checkingPromise: Promise<ActionResult<UpdateState>> | null = null

  constructor(getWindow: () => BrowserWindow | null) {
    this.getWindow = getWindow
    const isPortable = Boolean(process.env.PORTABLE_EXECUTABLE_DIR)
    const canAutoInstall = app.isPackaged && process.platform === 'win32' && !isPortable

    this.state = {
      status: 'idle',
      currentVersion: app.getVersion(),
      latestVersion: '',
      releaseNotes: '',
      releaseUrl: RELEASES_PAGE_URL,
      progress: 0,
      transferred: 0,
      total: 0,
      bytesPerSecond: 0,
      canAutoInstall,
      isPortable,
      platform: process.platform,
      message: ''
    }
  }

  getState(): UpdateState {
    return { ...this.state }
  }

  private patchState(partial: Partial<UpdateState>): UpdateState {
    this.state = { ...this.state, ...partial }
    const win = this.getWindow()
    if (win && !win.isDestroyed()) {
      win.webContents.send('updater:state', this.getState())
    }
    return this.getState()
  }

  private ensureAutoUpdaterBound(): void {
    if (this.initializedAutoUpdater) return
    this.initializedAutoUpdater = true

    autoUpdater.autoDownload = false
    autoUpdater.autoInstallOnAppQuit = true

    autoUpdater.on('checking-for-update', () => {
      this.patchState({
        status: 'checking',
        message: '正在检查新版本...'
      })
    })

    autoUpdater.on('update-available', (info) => {
      const version = String(info.version || '').replace(/^v/i, '')
      const notes = normalizeReleaseNotes(info.releaseNotes)
      const releaseUrl = version
        ? `${RELEASES_PAGE_URL}/tag/v${version}`
        : RELEASES_PAGE_URL
      this.patchState({
        status: 'available',
        latestVersion: version,
        releaseNotes: notes,
        releaseUrl,
        progress: 0,
        transferred: 0,
        total: 0,
        bytesPerSecond: 0,
        message: version ? `发现新版本 v${version}` : '发现新版本'
      })
    })

    autoUpdater.on('update-not-available', (info) => {
      const version = String(info?.version || this.state.currentVersion).replace(/^v/i, '')
      this.patchState({
        status: 'not-available',
        latestVersion: version,
        releaseNotes: '',
        progress: 0,
        message: '当前已是最新版本'
      })
    })

    autoUpdater.on('download-progress', (p) => {
      this.patchState({
        status: 'downloading',
        progress: Math.max(0, Math.min(100, Math.round(p.percent || 0))),
        transferred: p.transferred || 0,
        total: p.total || 0,
        bytesPerSecond: p.bytesPerSecond || 0,
        message: `正在下载更新 (${Math.round(p.percent || 0)}%)...`
      })
    })

    autoUpdater.on('update-downloaded', (info) => {
      const version = String(info.version || this.state.latestVersion).replace(/^v/i, '')
      this.patchState({
        status: 'downloaded',
        latestVersion: version,
        progress: 100,
        message: version ? `新版本 v${version} 已下载就绪` : '更新包已下载就绪'
      })
    })

    autoUpdater.on('error', (err) => {
      const msg = err instanceof Error ? err.message : String(err)
      this.patchState({
        status: 'error',
        message: `更新检测失败：${msg}`
      })
    })
  }

  scheduleStartupCheck(delayMs = 5000): void {
    if (!app.isPackaged) return
    if (this.startupTimer) clearTimeout(this.startupTimer)
    this.startupTimer = setTimeout(() => {
      this.startupTimer = null
      void this.checkForUpdates(true)
    }, delayMs)
  }

  dispose(): void {
    if (this.startupTimer) {
      clearTimeout(this.startupTimer)
      this.startupTimer = null
    }
  }

  async checkForUpdates(silent = false): Promise<ActionResult<UpdateState>> {
    if (this.checkingPromise) {
      return this.checkingPromise
    }

    this.checkingPromise = this.doCheckForUpdates(silent).finally(() => {
      this.checkingPromise = null
    })
    return this.checkingPromise
  }

  private async doCheckForUpdates(silent: boolean): Promise<ActionResult<UpdateState>> {
    if (this.state.status === 'downloading' || this.state.status === 'downloaded') {
      return { ok: true, data: this.getState() }
    }

    if (this.state.canAutoInstall) {
      this.ensureAutoUpdaterBound()
      try {
        this.patchState({ status: 'checking', message: '正在检查新版本...' })
        await autoUpdater.checkForUpdates()
        return { ok: true, data: this.getState() }
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err)
        if (silent) {
          this.patchState({ status: 'idle', message: '' })
          return { ok: false, message: msg, data: this.getState() }
        }
        const next = this.patchState({ status: 'error', message: `检查更新失败：${msg}` })
        return { ok: false, message: next.message, data: next }
      }
    }

    // 非 Windows 安装版环境（开发模式 / Windows 便携版 / 未签名 macOS .dmg）通过 GitHub API 检查版本
    try {
      this.patchState({ status: 'checking', message: '正在检查新版本...' })
      const controller = new AbortController()
      const timer = setTimeout(() => controller.abort(), 10000)
      try {
        const res = await fetch(LATEST_RELEASE_API, {
          headers: {
            Accept: 'application/vnd.github+json',
            'User-Agent': `ProjectArchiveVault/${this.state.currentVersion}`
          },
          signal: controller.signal
        })

        if (res.status === 404) {
          const next = this.patchState({
            status: 'not-available',
            latestVersion: this.state.currentVersion,
            message: '当前暂无已发布的远端版本'
          })
          return { ok: true, data: next }
        }

        if (!res.ok) {
          throw new Error(`HTTP ${res.status}`)
        }

        const payload = (await res.json()) as {
          tag_name?: string
          body?: string
          html_url?: string
        }
        const latest = String(payload.tag_name || '').replace(/^v/i, '').trim()
        const releaseUrl = payload.html_url || RELEASES_PAGE_URL
        const releaseNotes = normalizeReleaseNotes(payload.body)

        if (latest && compareSemver(latest, this.state.currentVersion) > 0) {
          const next = this.patchState({
            status: 'available',
            latestVersion: latest,
            releaseNotes,
            releaseUrl,
            message: `发现新版本 v${latest}`
          })
          return { ok: true, data: next }
        }

        const next = this.patchState({
          status: 'not-available',
          latestVersion: latest || this.state.currentVersion,
          releaseNotes: '',
          releaseUrl,
          message: '当前已是最新版本'
        })
        return { ok: true, data: next }
      } finally {
        clearTimeout(timer)
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      if (silent) {
        this.patchState({ status: 'idle', message: '' })
        return { ok: false, message: msg, data: this.getState() }
      }
      const next = this.patchState({ status: 'error', message: `检查更新失败：${msg}` })
      return { ok: false, message: next.message, data: next }
    }
  }

  async downloadUpdate(): Promise<ActionResult<UpdateState>> {
    if (!this.state.canAutoInstall) {
      await shell.openExternal(this.state.releaseUrl || RELEASES_PAGE_URL)
      return { ok: true, data: this.getState() }
    }
    this.ensureAutoUpdaterBound()
    try {
      this.patchState({
        status: 'downloading',
        progress: 0,
        message: '正在准备下载差分更新...'
      })
      await autoUpdater.downloadUpdate()
      return { ok: true, data: this.getState() }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      const next = this.patchState({ status: 'error', message: `下载更新失败：${msg}` })
      return { ok: false, message: next.message, data: next }
    }
  }

  installUpdate(): ActionResult {
    if (!this.state.canAutoInstall || this.state.status !== 'downloaded') {
      return { ok: false, message: '当前没有已下载完成的更新包' }
    }
    setImmediate(() => {
      autoUpdater.quitAndInstall(false, true)
    })
    return { ok: true }
  }

  async openReleasePage(targetUrl?: string): Promise<ActionResult> {
    const url =
      targetUrl && /^https:\/\//i.test(targetUrl)
        ? targetUrl
        : this.state.releaseUrl || RELEASES_PAGE_URL
    await shell.openExternal(url)
    return { ok: true }
  }
}
