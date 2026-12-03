import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import AdmZip from 'adm-zip'
import { app, shell, type BrowserWindow } from 'electron'
import { autoUpdater } from 'electron-updater'
import type { ActionResult, HotUpdateManifest, UpdateState } from '../../shared/types'
import type { ConfigService } from './config'

export const RELEASES_PAGE_URL =
  'https://github.com/qianxiaer/project-archive-vault/releases'
export const LATEST_RELEASE_API =
  'https://api.github.com/repos/qianxiaer/project-archive-vault/releases/latest'

interface ActiveHotRecord {
  version: string
  shellVersion: string
  dir: string
}

interface PendingHotPackage {
  version: string
  sha256: string
  downloadUrl: string
  size: number
}

interface GitHubReleaseAsset {
  name?: string
  browser_download_url?: string
  size?: number
}

interface GitHubLatestReleasePayload {
  tag_name?: string
  body?: string
  html_url?: string
  assets?: GitHubReleaseAsset[]
}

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
 * 双轨分流判定：优先走轻量渲染层热更轨；壳版本不满足时自动切至完整安装包轨。
 */
export function selectUpdateTrack(input: {
  shellVersion: string
  effectiveVersion: string
  latestVersion: string
  hotManifest: HotUpdateManifest | null
}): 'none' | 'hot' | 'full' {
  const shellVer = String(input.shellVersion || '').replace(/^v/i, '').trim()
  const effectiveVer = String(input.effectiveVersion || '').replace(/^v/i, '').trim()
  const latestVer = String(input.latestVersion || '').replace(/^v/i, '').trim()
  const manifest = input.hotManifest

  if (manifest && manifest.version && manifest.minShellVersion && manifest.assetName) {
    const hotVer = String(manifest.version).replace(/^v/i, '').trim()
    const minShell = String(manifest.minShellVersion).replace(/^v/i, '').trim()
    if (
      hotVer &&
      compareSemver(hotVer, effectiveVer) > 0 &&
      compareSemver(shellVer, minShell) >= 0
    ) {
      return 'hot'
    }
  }

  if (latestVer && compareSemver(latestVer, effectiveVer) > 0) {
    return 'full'
  }

  return 'none'
}

/**
 * 校验 SHA-256 并防路径穿越（Zip Slip）安全解压渲染层热更压缩包。
 */
export function extractHotZipSafely(
  zipBuffer: Buffer,
  targetDir: string,
  expectedSha256: string
): string {
  const actualHash = crypto.createHash('sha256').update(zipBuffer).digest('hex').toLowerCase()
  const expectedHash = String(expectedSha256 || '').trim().toLowerCase()
  if (!expectedHash || actualHash !== expectedHash) {
    throw new Error(`热更新包 SHA-256 校验失败（期望 ${expectedHash}，实际 ${actualHash}）`)
  }

  const resolvedTarget = path.resolve(targetDir)
  const stagingDir = `${resolvedTarget}.staging-${Date.now()}`
  fs.rmSync(stagingDir, { recursive: true, force: true })
  fs.mkdirSync(stagingDir, { recursive: true })

  try {
    const zip = new AdmZip(zipBuffer)
    const entries = zip.getEntries()
    if (entries.length === 0) {
      throw new Error('热更新压缩包为空')
    }

    for (const entry of entries) {
      const normalized = entry.entryName.replace(/\\/g, '/')
      if (
        !normalized ||
        normalized.startsWith('/') ||
        normalized.includes(':') ||
        normalized.split('/').includes('..')
      ) {
        throw new Error(`检测到不安全的压缩包路径：${entry.entryName}`)
      }

      const destPath = path.resolve(stagingDir, normalized)
      if (destPath !== stagingDir && !destPath.startsWith(stagingDir + path.sep)) {
        throw new Error(`压缩包路径越界：${entry.entryName}`)
      }

      if (entry.isDirectory) {
        fs.mkdirSync(destPath, { recursive: true })
      } else {
        fs.mkdirSync(path.dirname(destPath), { recursive: true })
        fs.writeFileSync(destPath, entry.getData())
      }
    }

    const stagingIndex = path.join(stagingDir, 'index.html')
    if (!fs.existsSync(stagingIndex)) {
      throw new Error('热更新压缩包缺少 index.html 入口文件')
    }

    fs.rmSync(resolvedTarget, { recursive: true, force: true })
    fs.mkdirSync(path.dirname(resolvedTarget), { recursive: true })
    fs.renameSync(stagingDir, resolvedTarget)

    return path.join(resolvedTarget, 'index.html')
  } catch (err) {
    fs.rmSync(stagingDir, { recursive: true, force: true })
    throw err
  }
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

async function fetchJsonWithTimeout<T>(url: string, timeoutMs: number, userAgent: string): Promise<T> {
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), timeoutMs)
  try {
    const res = await fetch(url, {
      headers: {
        Accept: 'application/vnd.github+json, application/json',
        'User-Agent': userAgent
      },
      signal: controller.signal
    })
    if (!res.ok) {
      const err = new Error(`HTTP ${res.status}`) as Error & { status?: number }
      err.status = res.status
      throw err
    }
    return (await res.json()) as T
  } finally {
    clearTimeout(timer)
  }
}

export class AppUpdaterService {
  private state: UpdateState
  private readonly getWindow: () => BrowserWindow | null
  private readonly configService: ConfigService
  private readonly onHotUpdateApplied: (indexHtmlPath: string) => void
  private readonly hotRootDir: string
  private readonly activeFilePath: string
  private initializedAutoUpdater = false
  private startupTimer: NodeJS.Timeout | null = null
  private checkingPromise: Promise<ActionResult<UpdateState>> | null = null
  private pendingHotPackage: PendingHotPackage | null = null

  constructor(
    getWindow: () => BrowserWindow | null,
    configService: ConfigService,
    onHotUpdateApplied: (indexHtmlPath: string) => void
  ) {
    this.getWindow = getWindow
    this.configService = configService
    this.onHotUpdateApplied = onHotUpdateApplied
    this.hotRootDir = path.join(app.getPath('userData'), 'hot-updates')
    this.activeFilePath = path.join(this.hotRootDir, 'active.json')

    const shellVersion = app.getVersion()
    const isPortable = Boolean(process.env.PORTABLE_EXECUTABLE_DIR)
    const canAutoInstall = app.isPackaged && process.platform === 'win32' && !isPortable
    const activeHot = this.getActiveRendererEntry()

    this.state = {
      status: 'idle',
      currentVersion: activeHot ? activeHot.version : shellVersion,
      shellVersion,
      latestVersion: '',
      updateMode: 'full',
      hotAssetSize: 0,
      ignoredVersion: this.configService.getIgnoredUpdateVersion(),
      isHotUpdated: Boolean(activeHot),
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

  getActiveRendererEntry(): { version: string; indexHtmlPath: string } | null {
    if (!app.isPackaged) return null
    try {
      if (!fs.existsSync(this.activeFilePath)) return null
      const raw = JSON.parse(fs.readFileSync(this.activeFilePath, 'utf-8')) as Partial<ActiveHotRecord>
      const shellVersion = app.getVersion()
      if (
        !raw.version ||
        !raw.dir ||
        raw.shellVersion !== shellVersion ||
        compareSemver(raw.version, shellVersion) <= 0
      ) {
        // 壳版本已升级或记录已过时，清理失效热更标记
        fs.rmSync(this.activeFilePath, { force: true })
        return null
      }
      const indexHtmlPath = path.join(raw.dir, 'index.html')
      if (!fs.existsSync(indexHtmlPath)) {
        fs.rmSync(this.activeFilePath, { force: true })
        return null
      }
      return { version: raw.version, indexHtmlPath }
    } catch {
      return null
    }
  }

  rollbackActiveHotUpdate(reason: string): void {
    try {
      fs.rmSync(this.activeFilePath, { force: true })
    } catch {
      // 忽略清理异常
    }
    this.patchState({
      currentVersion: this.state.shellVersion,
      isHotUpdated: false,
      status: 'error',
      message: `热更新加载失败，已自动回退内置版本（${reason}）`
    })
  }

  private writeActiveHotRecord(record: ActiveHotRecord): void {
    fs.mkdirSync(this.hotRootDir, { recursive: true })
    const tmpPath = `${this.activeFilePath}.tmp`
    fs.writeFileSync(tmpPath, JSON.stringify(record, null, 2), 'utf-8')
    fs.renameSync(tmpPath, this.activeFilePath)

    // 清理更早版本的旧热更目录，避免磁盘堆积
    try {
      const keepName = path.basename(record.dir)
      for (const entry of fs.readdirSync(this.hotRootDir, { withFileTypes: true })) {
        if (entry.isDirectory() && entry.name !== keepName) {
          fs.rmSync(path.join(this.hotRootDir, entry.name), { recursive: true, force: true })
        }
      }
    } catch {
      // 忽略清理失败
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

    autoUpdater.on('download-progress', (p) => {
      this.patchState({
        status: 'downloading',
        updateMode: 'full',
        progress: Math.max(0, Math.min(100, Math.round(p.percent || 0))),
        transferred: p.transferred || 0,
        total: p.total || 0,
        bytesPerSecond: p.bytesPerSecond || 0,
        message: `正在下载差分安装包 (${Math.round(p.percent || 0)}%)...`
      })
    })

    autoUpdater.on('update-downloaded', (info) => {
      const version = String(info.version || this.state.latestVersion).replace(/^v/i, '')
      this.patchState({
        status: 'downloaded',
        updateMode: 'full',
        latestVersion: version,
        progress: 100,
        message: version ? `新版本 v${version} 已下载就绪，可重启更新` : '更新包已下载就绪'
      })
    })

    autoUpdater.on('error', (err) => {
      const msg = err instanceof Error ? err.message : String(err)
      this.patchState({
        status: 'error',
        message: `更新失败：${msg}`
      })
    })
  }

  scheduleStartupCheck(delayMs = 4500): void {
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
    if (
      this.state.status === 'downloading' ||
      this.state.status === 'applying' ||
      this.state.status === 'downloaded'
    ) {
      return { ok: true, data: this.getState() }
    }

    try {
      this.patchState({ status: 'checking', message: '正在检查新版本...' })
      const ua = `ProjectArchiveVault/${this.state.currentVersion}`
      let payload: GitHubLatestReleasePayload
      try {
        payload = await fetchJsonWithTimeout<GitHubLatestReleasePayload>(
          LATEST_RELEASE_API,
          10000,
          ua
        )
      } catch (err) {
        const status = (err as { status?: number })?.status
        if (status === 404) {
          const next = this.patchState({
            status: 'not-available',
            latestVersion: this.state.currentVersion,
            releaseNotes: '',
            message: '当前已是最新版本'
          })
          return { ok: true, data: next }
        }
        throw err
      }

      const latestVersion = String(payload.tag_name || '').replace(/^v/i, '').trim()
      const releaseUrl = payload.html_url || RELEASES_PAGE_URL
      const releaseNotes = normalizeReleaseNotes(payload.body)
      const assets = Array.isArray(payload.assets) ? payload.assets : []

      let hotManifest: HotUpdateManifest | null = null
      let hotZipAsset: GitHubReleaseAsset | undefined

      const manifestAsset = assets.find((a) => a.name === 'hot-update.json' && a.browser_download_url)
      if (manifestAsset?.browser_download_url) {
        try {
          const parsed = await fetchJsonWithTimeout<HotUpdateManifest>(
            manifestAsset.browser_download_url,
            8000,
            ua
          )
          if (parsed && parsed.assetName && parsed.sha256) {
            hotZipAsset = assets.find(
              (a) => a.name === parsed.assetName && Boolean(a.browser_download_url)
            )
            if (hotZipAsset) {
              hotManifest = parsed
            }
          }
        } catch {
          // 拉取热更清单失败时自动降级为完整包轨检测
        }
      }

      const track = selectUpdateTrack({
        shellVersion: this.state.shellVersion,
        effectiveVersion: this.state.currentVersion,
        latestVersion,
        hotManifest
      })

      if (track === 'hot' && hotManifest && hotZipAsset?.browser_download_url) {
        const hotVer = String(hotManifest.version).replace(/^v/i, '').trim()
        const hotSize = hotManifest.size || hotZipAsset.size || 0
        this.pendingHotPackage = {
          version: hotVer,
          sha256: hotManifest.sha256,
          downloadUrl: hotZipAsset.browser_download_url,
          size: hotSize
        }
        const next = this.patchState({
          status: 'available',
          updateMode: 'hot',
          latestVersion: hotVer,
          hotAssetSize: hotSize,
          releaseNotes,
          releaseUrl: `${RELEASES_PAGE_URL}/tag/v${hotVer}`,
          progress: 0,
          transferred: 0,
          total: hotSize,
          bytesPerSecond: 0,
          message: `发现热更新版本 v${hotVer}`
        })
        return { ok: true, data: next }
      }

      this.pendingHotPackage = null

      if (track === 'full') {
        const next = this.patchState({
          status: 'available',
          updateMode: 'full',
          latestVersion,
          hotAssetSize: 0,
          releaseNotes,
          releaseUrl,
          progress: 0,
          transferred: 0,
          total: 0,
          bytesPerSecond: 0,
          message: `发现新版本 v${latestVersion}`
        })
        return { ok: true, data: next }
      }

      const next = this.patchState({
        status: 'not-available',
        latestVersion: latestVersion || this.state.currentVersion,
        hotAssetSize: 0,
        releaseNotes: '',
        releaseUrl,
        progress: 0,
        message: '当前已是最新版本'
      })
      return { ok: true, data: next }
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
    if (this.state.updateMode === 'hot' && this.pendingHotPackage) {
      return this.applyHotUpdate(this.pendingHotPackage)
    }

    if (!this.state.canAutoInstall) {
      await shell.openExternal(this.state.releaseUrl || RELEASES_PAGE_URL)
      return { ok: true, data: this.getState() }
    }

    this.ensureAutoUpdaterBound()
    try {
      this.patchState({
        status: 'downloading',
        updateMode: 'full',
        progress: 0,
        message: '正在准备下载差分安装包...'
      })
      await autoUpdater.checkForUpdates()
      await autoUpdater.downloadUpdate()
      return { ok: true, data: this.getState() }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      const next = this.patchState({ status: 'error', message: `下载更新失败：${msg}` })
      return { ok: false, message: next.message, data: next }
    }
  }

  private async applyHotUpdate(pkg: PendingHotPackage): Promise<ActionResult<UpdateState>> {
    const controller = new AbortController()
    const timeout = setTimeout(() => controller.abort(), 60000)

    try {
      this.patchState({
        status: 'downloading',
        updateMode: 'hot',
        progress: 0,
        transferred: 0,
        total: pkg.size,
        bytesPerSecond: 0,
        message: '正在从 GitHub 拉取热更新包...'
      })

      const res = await fetch(pkg.downloadUrl, {
        headers: { 'User-Agent': `ProjectArchiveVault/${this.state.currentVersion}` },
        signal: controller.signal
      })
      if (!res.ok) {
        throw new Error(`下载失败 (HTTP ${res.status})`)
      }

      const total = Number(res.headers.get('content-length')) || pkg.size || 0
      const chunks: Uint8Array[] = []
      let transferred = 0
      const startedAt = Date.now()
      let lastEmit = 0

      if (res.body) {
        const reader = res.body.getReader()
        while (true) {
          const { done, value } = await reader.read()
          if (done) break
          if (value) {
            chunks.push(value)
            transferred += value.byteLength
            const now = Date.now()
            if (now - lastEmit >= 120) {
              lastEmit = now
              const elapsedSec = Math.max(0.1, (now - startedAt) / 1000)
              const progress = total > 0 ? Math.min(99, Math.round((transferred / total) * 100)) : 50
              this.patchState({
                status: 'downloading',
                progress,
                transferred,
                total,
                bytesPerSecond: Math.round(transferred / elapsedSec),
                message: `正在拉取热更新 (${progress}%)...`
              })
            }
          }
        }
      } else {
        const arr = new Uint8Array(await res.arrayBuffer())
        chunks.push(arr)
        transferred = arr.byteLength
      }

      const zipBuffer = Buffer.concat(chunks.map((c) => Buffer.from(c)))

      this.patchState({
        status: 'applying',
        progress: 100,
        transferred,
        total: total || transferred,
        message: '正在校验 SHA-256 并热部署界面...'
      })

      const targetDir = path.join(this.hotRootDir, `v${pkg.version}`)
      const indexHtmlPath = extractHotZipSafely(zipBuffer, targetDir, pkg.sha256)

      this.writeActiveHotRecord({
        version: pkg.version,
        shellVersion: this.state.shellVersion,
        dir: targetDir
      })

      if (this.state.ignoredVersion === pkg.version) {
        this.configService.setIgnoredUpdateVersion('')
      }
      this.pendingHotPackage = null

      const next = this.patchState({
        status: 'not-available',
        currentVersion: pkg.version,
        latestVersion: pkg.version,
        isHotUpdated: true,
        ignoredVersion: this.configService.getIgnoredUpdateVersion(),
        releaseNotes: '',
        progress: 100,
        message: `已热更新至 v${pkg.version}`
      })

      // 短暂延迟让前端或状态先同步，再重载渲染页面
      setTimeout(() => {
        this.onHotUpdateApplied(indexHtmlPath)
      }, 250)

      return { ok: true, data: next }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      const next = this.patchState({
        status: 'error',
        message: `热更新失败：${msg}`
      })
      return { ok: false, message: next.message, data: next }
    } finally {
      clearTimeout(timeout)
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

  ignoreVersion(version: string): UpdateState {
    const saved = this.configService.setIgnoredUpdateVersion(version)
    return this.patchState({ ignoredVersion: saved })
  }

  clearIgnoredVersion(): UpdateState {
    const saved = this.configService.setIgnoredUpdateVersion('')
    return this.patchState({ ignoredVersion: saved })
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
