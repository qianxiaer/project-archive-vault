import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { app, BrowserWindow, dialog, Menu, nativeTheme, net, protocol, shell } from 'electron'
import type { ThemeMode } from '../shared/types'
import { registerIpcHandlers } from './ipc'
import { AiService } from './services/ai'
import { resolveVaultAssetFilePath } from './services/assets'
import { ConfigService } from './services/config'
import { VaultDatabase } from './services/database'
import { AppUpdaterService } from './services/updater'

// 轻量化启动配置：关闭独立 GPU 进程并限制缓存与 V8 堆上限，显著降低 Electron 常驻内存
app.disableHardwareAcceleration()
app.commandLine.appendSwitch('disable-http-cache')
app.commandLine.appendSwitch('disk-cache-size', String(16 * 1024 * 1024))
app.commandLine.appendSwitch('js-flags', '--max-old-space-size=256')

protocol.registerSchemesAsPrivileged([
  {
    scheme: 'vault-asset',
    privileges: {
      standard: true,
      secure: true,
      supportFetchAPI: true,
      bypassCSP: true
    }
  }
])

function resolveWasmPath(): string {
  const candidates = app.isPackaged
    ? [path.join(process.resourcesPath, 'sql-wasm.wasm')]
    : [
        path.resolve(process.cwd(), 'node_modules/sql.js/dist/sql-wasm.wasm'),
        path.resolve(__dirname, '../../node_modules/sql.js/dist/sql-wasm.wasm')
      ]

  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate
    }
  }
  throw new Error(`未找到 sql-wasm.wasm，已检查路径：${candidates.join(', ')}`)
}

function resolveAppIconPath(): string | undefined {
  const candidates = app.isPackaged
    ? [path.join(process.resourcesPath, 'icon.png')]
    : [
        path.resolve(process.cwd(), 'build/icon.png'),
        path.resolve(__dirname, '../../build/icon.png')
      ]
  return candidates.find((p) => fs.existsSync(p))
}

let mainWindow: BrowserWindow | null = null
let vaultDb: VaultDatabase | null = null
let updaterService: AppUpdaterService | null = null
let loadingHotRenderer = false
let currentThemeMode: ThemeMode = 'light'

function resolveDarkMode(mode: ThemeMode): boolean {
  return mode === 'dark' || (mode === 'system' && nativeTheme.shouldUseDarkColors)
}

function applyWindowTheme(win: BrowserWindow | null, mode: ThemeMode): void {
  nativeTheme.themeSource = mode
  const dark = resolveDarkMode(mode)
  const bg = dark ? '#020617' : '#f8fafc'
  const symbol = dark ? '#cbd5e1' : '#334155'

  if (!win || win.isDestroyed()) return
  win.setBackgroundColor(bg)
  if (process.platform === 'win32' && typeof win.setTitleBarOverlay === 'function') {
    try {
      win.setTitleBarOverlay({
        color: bg,
        symbolColor: symbol,
        height: 36
      })
    } catch {
      // 忽略部分旧系统窗口覆盖层更新异常
    }
  }
}

function loadRendererPage(hotIndexHtmlPath?: string): void {
  if (!mainWindow || mainWindow.isDestroyed()) return
  if (process.env.ELECTRON_RENDERER_URL) {
    loadingHotRenderer = false
    void mainWindow.loadURL(process.env.ELECTRON_RENDERER_URL)
    return
  }

  const candidate = hotIndexHtmlPath || updaterService?.getActiveRendererEntry()?.indexHtmlPath
  if (candidate && fs.existsSync(candidate)) {
    loadingHotRenderer = true
    void mainWindow.loadFile(candidate)
    return
  }

  loadingHotRenderer = false
  void mainWindow.loadFile(path.join(__dirname, '../renderer/index.html'))
}

const gotLock = app.requestSingleInstanceLock()
if (!gotLock) {
  app.quit()
} else {
  app.on('second-instance', () => {
    if (mainWindow && !mainWindow.isDestroyed()) {
      if (mainWindow.isMinimized()) mainWindow.restore()
      if (!mainWindow.isVisible()) mainWindow.show()
      mainWindow.focus()
    } else if (app.isReady()) {
      createMainWindow()
    }
  })

  app.whenReady().then(async () => {
    try {
      Menu.setApplicationMenu(null)

      const configService = new ConfigService()
      currentThemeMode = configService.getSettings().theme
      applyWindowTheme(null, currentThemeMode)

      nativeTheme.on('updated', () => {
        if (currentThemeMode === 'system') {
          applyWindowTheme(mainWindow, currentThemeMode)
        }
      })

      const aiService = new AiService()
      updaterService = new AppUpdaterService(() => mainWindow, configService, (indexHtmlPath) => {
        loadRendererPage(indexHtmlPath)
      })
      const wasmPath = resolveWasmPath()
      vaultDb = new VaultDatabase(configService.getDataDir(), wasmPath)
      await vaultDb.init()

      protocol.handle('vault-asset', (request) => {
        const filePath = resolveVaultAssetFilePath(configService.getDataDir(), request.url)
        if (!filePath) {
          return new Response('Not Found', { status: 404 })
        }
        return net.fetch(pathToFileURL(filePath).toString())
      })

      registerIpcHandlers({
        getWindow: () => mainWindow,
        configService,
        vaultDb,
        aiService,
        updaterService,
        wasmPath,
        onThemeChanged: (mode) => {
          currentThemeMode = mode
          applyWindowTheme(mainWindow, mode)
        }
      })

      createMainWindow()
      updaterService.scheduleStartupCheck()

      app.on('activate', () => {
        if (BrowserWindow.getAllWindows().length === 0) {
          createMainWindow()
        }
      })
    } catch (err) {
      const msg = err instanceof Error ? err.stack || err.message : String(err)
      dialog.showErrorBox('项目档案库启动失败', `初始化异常：\n${msg}`)
      app.exit(1)
    }
  })

  app.on('before-quit', () => {
    updaterService?.dispose()
    vaultDb?.close()
  })

  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') {
      app.quit()
    }
  })
}

function createMainWindow(): void {
  const iconPath = resolveAppIconPath()
  nativeTheme.themeSource = currentThemeMode
  const dark = resolveDarkMode(currentThemeMode)
  const bg = dark ? '#020617' : '#f8fafc'
  const symbol = dark ? '#cbd5e1' : '#334155'

  mainWindow = new BrowserWindow({
    width: 1360,
    height: 860,
    minWidth: 1024,
    minHeight: 680,
    title: '项目档案库',
    ...(iconPath ? { icon: iconPath } : {}),
    backgroundColor: bg,
    titleBarStyle: process.platform === 'darwin' ? 'hiddenInset' : 'hidden',
    ...(process.platform === 'darwin'
      ? { trafficLightPosition: { x: 14, y: 11 } }
      : {
          titleBarOverlay: {
            color: bg,
            symbolColor: symbol,
            height: 36
          }
        }),
    show: false,
    webPreferences: {
      preload: path.join(__dirname, '../preload/index.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false,
      spellcheck: false
    }
  })

  const showWindowSafely = (): void => {
    if (mainWindow && !mainWindow.isDestroyed() && !mainWindow.isVisible()) {
      mainWindow.show()
    }
  }

  const fallbackTimer = setTimeout(showWindowSafely, 1500)

  mainWindow.once('ready-to-show', () => {
    clearTimeout(fallbackTimer)
    showWindowSafely()
  })

  mainWindow.webContents.on('did-fail-load', (_event, errorCode, errorDescription, validatedURL) => {
    clearTimeout(fallbackTimer)
    if (loadingHotRenderer) {
      loadingHotRenderer = false
      updaterService?.rollbackActiveHotUpdate(`页面加载失败 code=${errorCode}`)
      if (mainWindow && !mainWindow.isDestroyed()) {
        void mainWindow.loadFile(path.join(__dirname, '../renderer/index.html'))
      }
      return
    }
    showWindowSafely()
    dialog.showErrorBox(
      '界面加载失败',
      `错误码：${errorCode}\n说明：${errorDescription}\nURL：${validatedURL}`
    )
  })

  mainWindow.webContents.on('render-process-gone', (_event, details) => {
    if (loadingHotRenderer) {
      loadingHotRenderer = false
      updaterService?.rollbackActiveHotUpdate(`渲染异常 ${details.reason}`)
      if (mainWindow && !mainWindow.isDestroyed()) {
        void mainWindow.loadFile(path.join(__dirname, '../renderer/index.html'))
      }
      return
    }
    dialog.showErrorBox('渲染进程异常退出', `原因：${details.reason}（code=${details.exitCode}）`)
  })

  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//i.test(url)) {
      shell.openExternal(url)
    }
    return { action: 'deny' }
  })

  mainWindow.on('minimize', () => {
    void mainWindow?.webContents.session.clearCache()
  })

  mainWindow.on('closed', () => {
    clearTimeout(fallbackTimer)
    mainWindow = null
  })

  loadRendererPage()
}
