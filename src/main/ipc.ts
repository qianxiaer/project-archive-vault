import fs from 'node:fs'
import path from 'node:path'
import { dialog, ipcMain, shell, type BrowserWindow } from 'electron'
import type {
  AiConfigUpdateInput,
  AiOptimizeInput,
  ProjectCreateInput,
  ProjectFilter,
  ProjectUpdateInput,
  SaveImageInput,
  ThemeMode
} from '../shared/types'
import type { AiService } from './services/ai'
import { saveImageAsset } from './services/assets'
import {
  buildProjectHtml,
  buildProjectMarkdown,
  exportBackupZipToPath,
  importBackupZipFromPath
} from './services/backup'
import type { ConfigService } from './services/config'
import type { VaultDatabase } from './services/database'
import type { AppUpdaterService } from './services/updater'
import {
  checkLocationPath,
  openTargetLocation,
  pickDirectoryDialog,
  pickFileDialog
} from './services/system'

function sanitizeFileName(name: string): string {
  return (name || '项目档案').replace(/[\\/:*?"<>|]/g, '_').trim() || '项目档案'
}

export function registerIpcHandlers(deps: {
  getWindow: () => BrowserWindow | null
  configService: ConfigService
  vaultDb: VaultDatabase
  aiService: AiService
  updaterService: AppUpdaterService
  wasmPath: string
  onThemeChanged?: (mode: ThemeMode) => void
}): void {
  const {
    getWindow,
    configService,
    vaultDb,
    aiService,
    updaterService,
    wasmPath,
    onThemeChanged
  } = deps

  ipcMain.handle('projects:list', (_e, filter: ProjectFilter) => vaultDb.listProjects(filter))
  ipcMain.handle('projects:get', (_e, id: string) => vaultDb.getProject(id))
  ipcMain.handle('projects:create', (_e, input?: ProjectCreateInput) => vaultDb.createProject(input))
  ipcMain.handle('projects:update', (_e, id: string, input: ProjectUpdateInput) =>
    vaultDb.updateProject(id, input)
  )
  ipcMain.handle('projects:togglePin', (_e, id: string) => vaultDb.togglePin(id))
  ipcMain.handle('projects:softDelete', (_e, id: string) => {
    vaultDb.softDelete(id)
  })
  ipcMain.handle('projects:restore', (_e, id: string) => {
    vaultDb.restoreProject(id)
  })
  ipcMain.handle('projects:hardDelete', (_e, id: string) => {
    vaultDb.hardDelete(id)
  })
  ipcMain.handle('projects:emptyTrash', () => vaultDb.emptyTrash())
  ipcMain.handle('projects:stats', () => vaultDb.getStats())
  ipcMain.handle('projects:dashboard', () => vaultDb.getDashboardData())

  ipcMain.handle('system:selectDirectory', (_e, defaultPath?: string) =>
    pickDirectoryDialog(getWindow(), defaultPath)
  )
  ipcMain.handle('system:selectFile', (_e, defaultPath?: string) =>
    pickFileDialog(getWindow(), defaultPath)
  )
  ipcMain.handle('system:checkPath', (_e, target: string) => checkLocationPath(target))
  ipcMain.handle('system:openLocation', (_e, target: string) => openTargetLocation(target))
  ipcMain.handle('system:openDataDir', async () => {
    const err = await shell.openPath(configService.getDataDir())
    return err ? { ok: false, message: err } : { ok: true }
  })

  ipcMain.handle('assets:saveImage', (_e, input: SaveImageInput) =>
    saveImageAsset(configService.getDataDir(), input)
  )

  ipcMain.handle('backup:exportZip', async () => {
    const win = getWindow()
    const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 15).replace('T', '_')
    const defaultName = `项目档案库备份_${stamp}.zip`
    const options: Electron.SaveDialogOptions = {
      title: '导出全量备份包 (.zip)',
      defaultPath: defaultName,
      filters: [{ name: 'ZIP 压缩备份', extensions: ['zip'] }]
    }
    const res = win ? await dialog.showSaveDialog(win, options) : await dialog.showSaveDialog(options)
    if (res.canceled || !res.filePath) {
      return { ok: false, canceled: true }
    }
    try {
      exportBackupZipToPath(configService.getDataDir(), res.filePath)
      return { ok: true, data: { filePath: res.filePath } }
    } catch (err) {
      return { ok: false, message: err instanceof Error ? err.message : String(err) }
    }
  })

  ipcMain.handle('backup:importZip', async () => {
    const win = getWindow()
    const options: Electron.OpenDialogOptions = {
      title: '选择要恢复的备份包 (.zip)',
      properties: ['openFile'],
      filters: [{ name: 'ZIP 压缩备份', extensions: ['zip'] }]
    }
    const res = win ? await dialog.showOpenDialog(win, options) : await dialog.showOpenDialog(options)
    if (res.canceled || res.filePaths.length === 0) {
      return { ok: false, canceled: true }
    }
    try {
      const result = await importBackupZipFromPath(
        res.filePaths[0],
        configService.getDataDir(),
        wasmPath,
        vaultDb
      )
      return { ok: true, data: result }
    } catch (err) {
      return { ok: false, message: err instanceof Error ? err.message : String(err) }
    }
  })

  ipcMain.handle('export:markdown', async (_e, id: string) => {
    const project = vaultDb.getProject(id)
    if (!project) return { ok: false, message: '项目不存在' }
    const win = getWindow()
    const options: Electron.SaveDialogOptions = {
      title: '导出为 Markdown 文档',
      defaultPath: `${sanitizeFileName(project.name)}.md`,
      filters: [{ name: 'Markdown 文件', extensions: ['md'] }]
    }
    const res = win ? await dialog.showSaveDialog(win, options) : await dialog.showSaveDialog(options)
    if (res.canceled || !res.filePath) return { ok: false, canceled: true }
    fs.writeFileSync(res.filePath, buildProjectMarkdown(project), 'utf-8')
    return { ok: true, data: { filePath: res.filePath } }
  })

  ipcMain.handle('export:html', async (_e, id: string) => {
    const project = vaultDb.getProject(id)
    if (!project) return { ok: false, message: '项目不存在' }
    const win = getWindow()
    const options: Electron.SaveDialogOptions = {
      title: '导出为 HTML 网页文档',
      defaultPath: `${sanitizeFileName(project.name)}.html`,
      filters: [{ name: 'HTML 文件', extensions: ['html'] }]
    }
    const res = win ? await dialog.showSaveDialog(win, options) : await dialog.showSaveDialog(options)
    if (res.canceled || !res.filePath) return { ok: false, canceled: true }
    fs.writeFileSync(res.filePath, buildProjectHtml(project), 'utf-8')
    return { ok: true, data: { filePath: res.filePath } }
  })

  ipcMain.handle('settings:get', () => configService.getSettings())
  ipcMain.handle('settings:setTheme', (_e, theme: ThemeMode) => {
    const updated = configService.setTheme(theme)
    onThemeChanged?.(updated.theme)
    return updated
  })
  ipcMain.handle('settings:changeDataDir', async (_e, newDir: string, migrateExisting: boolean) => {
    const changed = configService.changeDataDir(newDir, migrateExisting)
    if (!changed.ok || !changed.settings) {
      return { ok: false, message: changed.message }
    }
    await vaultDb.reload(changed.settings.dataDir)
    return { ok: true, data: changed.settings }
  })

  ipcMain.handle('settings:saveAiConfig', (_e, input: AiConfigUpdateInput) => {
    const saved = configService.saveAiConfig(input)
    if (!saved.ok || !saved.settings) {
      return { ok: false, message: saved.message }
    }
    return { ok: true, data: saved.settings }
  })

  ipcMain.handle('ai:testConnection', (_e, override?: Partial<AiConfigUpdateInput>) => {
    const saved = configService.getAiRuntimeConfig()
    const baseUrl = override?.baseUrl?.trim() || saved.baseUrl
    const model = override?.model?.trim() || saved.model
    const apiKey =
      override?.apiKey !== undefined && override.apiKey.trim()
        ? override.apiKey.trim()
        : saved.apiKey
    return aiService.testConnection({ baseUrl, model, apiKey })
  })

  ipcMain.handle('ai:optimize', (_e, input: AiOptimizeInput) =>
    aiService.optimize(configService.getAiRuntimeConfig(), input, (progress) => {
      const win = getWindow()
      if (win && !win.isDestroyed()) {
        win.webContents.send('ai:progress', progress)
      }
    })
  )

  ipcMain.handle('ai:cancel', (_e, requestId: string) => {
    aiService.cancel(requestId)
  })

  ipcMain.handle('updater:getState', () => updaterService.getState())
  ipcMain.handle('updater:check', () => updaterService.checkForUpdates(false))
  ipcMain.handle('updater:download', () => updaterService.downloadUpdate())
  ipcMain.handle('updater:install', () => updaterService.installUpdate())
  ipcMain.handle('updater:ignoreVersion', (_e, version: string) =>
    updaterService.ignoreVersion(version)
  )
  ipcMain.handle('updater:clearIgnoredVersion', () => updaterService.clearIgnoredVersion())
  ipcMain.handle('updater:openReleasePage', (_e, targetUrl?: string) =>
    updaterService.openReleasePage(targetUrl)
  )
}
