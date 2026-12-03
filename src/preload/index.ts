import { contextBridge, ipcRenderer } from 'electron'
import type {
  AiConfigUpdateInput,
  AiOptimizeInput,
  AiStreamProgress,
  ProjectCreateInput,
  ProjectFilter,
  ProjectUpdateInput,
  SaveImageInput,
  ThemeMode,
  UpdateState,
  VaultApi
} from '../shared/types'

const vaultApi: VaultApi = {
  listProjects: (filter: ProjectFilter) => ipcRenderer.invoke('projects:list', filter),
  getProject: (id: string) => ipcRenderer.invoke('projects:get', id),
  createProject: (input?: ProjectCreateInput) => ipcRenderer.invoke('projects:create', input),
  updateProject: (id: string, input: ProjectUpdateInput) =>
    ipcRenderer.invoke('projects:update', id, input),
  togglePin: (id: string) => ipcRenderer.invoke('projects:togglePin', id),
  softDeleteProject: (id: string) => ipcRenderer.invoke('projects:softDelete', id),
  restoreProject: (id: string) => ipcRenderer.invoke('projects:restore', id),
  hardDeleteProject: (id: string) => ipcRenderer.invoke('projects:hardDelete', id),
  emptyTrash: () => ipcRenderer.invoke('projects:emptyTrash'),
  getStats: () => ipcRenderer.invoke('projects:stats'),
  getDashboardData: () => ipcRenderer.invoke('projects:dashboard'),

  selectDirectory: (defaultPath?: string) =>
    ipcRenderer.invoke('system:selectDirectory', defaultPath),
  selectFile: (defaultPath?: string) => ipcRenderer.invoke('system:selectFile', defaultPath),
  checkPath: (target: string) => ipcRenderer.invoke('system:checkPath', target),
  openLocation: (target: string) => ipcRenderer.invoke('system:openLocation', target),
  openDataDir: () => ipcRenderer.invoke('system:openDataDir'),

  saveImage: (input: SaveImageInput) => ipcRenderer.invoke('assets:saveImage', input),
  exportBackupZip: () => ipcRenderer.invoke('backup:exportZip'),
  importBackupZip: () => ipcRenderer.invoke('backup:importZip'),
  exportProjectMarkdown: (id: string) => ipcRenderer.invoke('export:markdown', id),
  exportProjectHtml: (id: string) => ipcRenderer.invoke('export:html', id),

  getSettings: () => ipcRenderer.invoke('settings:get'),
  setTheme: (theme: ThemeMode) => ipcRenderer.invoke('settings:setTheme', theme),
  changeDataDir: (newDir: string, migrateExisting: boolean) =>
    ipcRenderer.invoke('settings:changeDataDir', newDir, migrateExisting),

  saveAiConfig: (input: AiConfigUpdateInput) =>
    ipcRenderer.invoke('settings:saveAiConfig', input),
  testAiConnection: (override?: Partial<AiConfigUpdateInput>) =>
    ipcRenderer.invoke('ai:testConnection', override),
  optimizeRichText: (input: AiOptimizeInput) => ipcRenderer.invoke('ai:optimize', input),
  cancelAiOptimize: (requestId: string) => ipcRenderer.invoke('ai:cancel', requestId),
  onAiProgress: (listener: (progress: AiStreamProgress) => void) => {
    const handler = (_event: Electron.IpcRendererEvent, progress: AiStreamProgress): void => {
      listener(progress)
    }
    ipcRenderer.on('ai:progress', handler)
    return () => {
      ipcRenderer.removeListener('ai:progress', handler)
    }
  },

  getUpdateState: () => ipcRenderer.invoke('updater:getState'),
  checkForUpdates: () => ipcRenderer.invoke('updater:check'),
  downloadUpdate: () => ipcRenderer.invoke('updater:download'),
  installUpdate: () => ipcRenderer.invoke('updater:install'),
  ignoreUpdateVersion: (version: string) =>
    ipcRenderer.invoke('updater:ignoreVersion', version),
  clearIgnoredUpdateVersion: () => ipcRenderer.invoke('updater:clearIgnoredVersion'),
  openReleasePage: (targetUrl?: string) =>
    ipcRenderer.invoke('updater:openReleasePage', targetUrl),
  onUpdateState: (listener: (state: UpdateState) => void) => {
    const handler = (_event: Electron.IpcRendererEvent, state: UpdateState): void => {
      listener(state)
    }
    ipcRenderer.on('updater:state', handler)
    return () => {
      ipcRenderer.removeListener('updater:state', handler)
    }
  }
}

contextBridge.exposeInMainWorld('vaultApi', vaultApi)
