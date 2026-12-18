import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type {
  ActionResult,
  AiAutoSyncConfig,
  AiConfigUpdateInput,
  AiOptimizeInput,
  AiStreamProgress,
  ProjectCreateInput,
  ProjectFilter,
  ProjectNotesHistoryItem,
  ProjectRecord,
  ProjectSyncCheckResult,
  ProjectSyncRunInput,
  ProjectSyncRunResult,
  ProjectUpdateInput,
  SaveImageInput,
  ThemeMode,
  UpdateState,
  VaultApi
} from '../../shared/types'

const isWindowsWebView =
  typeof navigator !== 'undefined' && /Win/i.test(navigator.platform || navigator.userAgent)

/**
 * Windows WebView2 对自定义协议采用 http://<scheme>.localhost/ 映射，
 * 入库统一保持 vault-asset://media/，展示前按需映射，确保跨平台数据库 100% 兼容。
 */
function toDisplayAssetUrls(html: string): string {
  if (!isWindowsWebView || !html) return html
  return html.replace(/vault-asset:\/\/media\//g, 'http://vault-asset.localhost/media/')
}

function toStorageAssetUrls(html: string): string {
  if (!html) return html
  return html.replace(/https?:\/\/vault-asset\.localhost\/media\//gi, 'vault-asset://media/')
}

function adaptProjectForView(project: ProjectRecord): ProjectRecord {
  if (!isWindowsWebView) return project
  return {
    ...project,
    notesHtml: project.notesHtml ? toDisplayAssetUrls(project.notesHtml) : project.notesHtml,
    notesMd: project.notesMd ? toDisplayAssetUrls(project.notesMd) : project.notesMd
  }
}

function createSafeEventSubscriber<T>(eventName: string, listener: (payload: T) => void): () => void {
  let unlisten: UnlistenFn | null = null
  let cancelled = false

  void listen<T>(eventName, (event) => {
    if (!cancelled) {
      listener(event.payload)
    }
  }).then((fn) => {
    if (cancelled) {
      fn()
    } else {
      unlisten = fn
    }
  })

  return () => {
    cancelled = true
    if (unlisten) {
      unlisten()
      unlisten = null
    }
  }
}

export function installTauriVaultApi(): void {
  const api: VaultApi = {
    listProjects: (filter: ProjectFilter) =>
      invoke<ProjectRecord[]>('projects_list', { filter }),

    getProject: async (id: string) => {
      const rec = await invoke<ProjectRecord | null>('projects_get', { id })
      return rec ? adaptProjectForView(rec) : null
    },

    createProject: async (input?: ProjectCreateInput) => {
      const normalized = input
        ? {
            ...input,
            notesHtml: input.notesHtml !== undefined ? toStorageAssetUrls(input.notesHtml) : undefined,
            notesMd: input.notesMd !== undefined ? toStorageAssetUrls(input.notesMd) : undefined
          }
        : input
      const rec = await invoke<ProjectRecord>('projects_create', { input: normalized })
      return adaptProjectForView(rec)
    },

    updateProject: async (id: string, input: ProjectUpdateInput) => {
      const normalized: ProjectUpdateInput = {
        ...input,
        ...(input.notesHtml !== undefined ? { notesHtml: toStorageAssetUrls(input.notesHtml) } : {}),
        ...(input.notesMd !== undefined ? { notesMd: toStorageAssetUrls(input.notesMd) } : {})
      }
      const rec = await invoke<ProjectRecord>('projects_update', { id, input: normalized })
      return adaptProjectForView(rec)
    },

    togglePin: async (id: string) => {
      const rec = await invoke<ProjectRecord>('projects_toggle_pin', { id })
      return adaptProjectForView(rec)
    },

    softDeleteProject: (id: string) => invoke('projects_soft_delete', { id }),
    restoreProject: (id: string) => invoke('projects_restore', { id }),
    hardDeleteProject: (id: string) => invoke('projects_hard_delete', { id }),
    emptyTrash: () => invoke('projects_empty_trash'),
    getStats: () => invoke('projects_stats'),
    getDashboardData: () => invoke('projects_dashboard'),

    selectDirectory: (defaultPath?: string) =>
      invoke('system_select_directory', { defaultPath }),
    selectFile: (defaultPath?: string) => invoke('system_select_file', { defaultPath }),
    checkPath: (target: string) => invoke('system_check_path', { target }),
    openLocation: (target: string) => invoke('system_open_location', { target }),
    openDataDir: () => invoke('system_open_data_dir'),

    saveImage: async (input: SaveImageInput) => {
      const rawUrl = await invoke<string>('assets_save_image', { input })
      return toDisplayAssetUrls(rawUrl)
    },
    scanOrphanAssets: () => invoke('assets_scan_orphans'),
    cleanupOrphanAssets: () => invoke('assets_cleanup_orphans'),

    exportBackupZip: () => invoke('backup_export_zip'),
    importBackupZip: () => invoke('backup_import_zip'),
    exportProjectMarkdown: (id: string) => invoke('export_markdown', { id }),
    exportProjectHtml: (id: string) => invoke('export_html', { id }),

    getSettings: () => invoke('settings_get'),
    setTheme: (theme: ThemeMode) => invoke('settings_set_theme', { theme }),
    changeDataDir: (newDir: string, migrateExisting: boolean) =>
      invoke('settings_change_data_dir', { newDir, migrateExisting }),

    saveAiConfig: (input: AiConfigUpdateInput) =>
      invoke('settings_save_ai_config', { input }),
    saveAiSyncConfig: (input: AiAutoSyncConfig) =>
      invoke('settings_save_ai_sync_config', { input }),
    testAiConnection: (override?: Partial<AiConfigUpdateInput>) =>
      invoke('ai_test_connection', {
        baseUrl: override?.baseUrl,
        model: override?.model,
        apiKey: override?.apiKey
      }),
    optimizeRichText: async (input: AiOptimizeInput) => {
      const res = await invoke<Awaited<ReturnType<VaultApi['optimizeRichText']>>>('ai_optimize', {
        input: {
          ...input,
          contentMd: toStorageAssetUrls(input.contentMd)
        }
      })
      if (res.ok && res.data?.markdown) {
        return {
          ...res,
          data: {
            ...res.data,
            markdown: toDisplayAssetUrls(res.data.markdown)
          }
        }
      }
      return res
    },
    cancelAiOptimize: (requestId: string) => invoke('ai_cancel', { requestId }),
    onAiProgress: (listener: (progress: AiStreamProgress) => void) =>
      createSafeEventSubscriber<AiStreamProgress>('ai:progress', listener),

    checkProjectSync: async (projectId: string) => {
      const res = await invoke<ActionResult<ProjectSyncCheckResult>>('project_check_sync', {
        projectId
      })
      if (res.ok && res.data?.draft?.markdown) {
        return {
          ...res,
          data: {
            ...res.data,
            draft: {
              ...res.data.draft,
              markdown: toDisplayAssetUrls(res.data.draft.markdown)
            }
          }
        }
      }
      return res
    },
    syncProjectNotes: async (input: ProjectSyncRunInput) => {
      const res = await invoke<ActionResult<ProjectSyncRunResult>>('project_sync_notes', {
        input
      })
      if (res.ok && res.data) {
        return {
          ...res,
          data: {
            ...res.data,
            markdown: toDisplayAssetUrls(res.data.markdown),
            project: res.data.project ? adaptProjectForView(res.data.project) : undefined
          }
        }
      }
      return res
    },
    applyProjectSyncDraft: async (projectId: string, forceOverwrite?: boolean) => {
      const res = await invoke<ActionResult<ProjectRecord>>('project_apply_sync_draft', {
        projectId,
        forceOverwrite
      })
      if (res.ok && res.data) {
        return { ...res, data: adaptProjectForView(res.data) }
      }
      return res
    },
    discardProjectSyncDraft: (projectId: string, ignoreCurrentChange: boolean) =>
      invoke('project_discard_sync_draft', { projectId, ignoreCurrentChange }),
    getProjectNotesHistory: async (projectId: string) => {
      const res = await invoke<ActionResult<ProjectNotesHistoryItem[]>>('project_notes_history', {
        projectId
      })
      if (res.ok && res.data) {
        return {
          ...res,
          data: res.data.map((item) => ({
            ...item,
            notesMd: toDisplayAssetUrls(item.notesMd)
          }))
        }
      }
      return res
    },
    rollbackProjectNotes: async (projectId: string, historyId: string) => {
      const res = await invoke<ActionResult<ProjectRecord>>('project_rollback_notes', {
        projectId,
        historyId
      })
      if (res.ok && res.data) {
        return { ...res, data: adaptProjectForView(res.data) }
      }
      return res
    },

    getUpdateState: () => invoke('updater_get_state'),
    checkForUpdates: () => invoke('updater_check'),
    downloadUpdate: () => invoke('updater_download'),
    installUpdate: () => invoke('updater_install'),
    confirmHotUpdateBoot: () => invoke('updater_confirm_boot'),
    ignoreUpdateVersion: (version: string) =>
      invoke('updater_ignore_version', { version }),
    clearIgnoredUpdateVersion: () => invoke('updater_clear_ignored_version'),
    openReleasePage: (targetUrl?: string) =>
      invoke('updater_open_release_page', { targetUrl }),
    onUpdateState: (listener: (state: UpdateState) => void) =>
      createSafeEventSubscriber<UpdateState>('updater:state', listener),

    minimizeWindow: () => invoke('window_minimize'),
    toggleMaximizeWindow: () => invoke('window_toggle_maximize'),
    isWindowMaximized: () => invoke('window_is_maximized'),
    closeWindow: () => invoke('window_close'),
    confirmCloseWindow: () => invoke('window_confirm_close'),
    showWindow: () => invoke('window_show'),
    onWindowMaximizedChange: (listener: (isMaximized: boolean) => void) =>
      createSafeEventSubscriber<boolean>('window:maximized-changed', listener),
    onWindowCloseRequested: (listener: () => void) =>
      createSafeEventSubscriber<void>('window:close-requested', listener)
  }

  window.vaultApi = api
}
