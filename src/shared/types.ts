export type ProjectType = 'work' | 'personal'

export type ProjectStatus = 'active' | 'maintaining' | 'paused' | 'archived'

export type ThemeMode = 'light' | 'dark' | 'system'

export interface ExtraLink {
  id: string
  label: string
  url: string
  kind: 'url' | 'path'
}

export interface ProjectRecord {
  id: string
  name: string
  type: ProjectType
  status: ProjectStatus
  description: string
  location: string
  extraLinks: ExtraLink[]
  tags: string[]
  notesHtml: string
  notesMd: string
  notesText: string
  isPinned: boolean
  isDeleted: boolean
  deletedAt: string | null
  createdAt: string
  updatedAt: string
}

export interface ProjectCreateInput {
  name?: string
  type?: ProjectType
  status?: ProjectStatus
  description?: string
  location?: string
  extraLinks?: ExtraLink[]
  tags?: string[]
  notesHtml?: string
  notesMd?: string
  isPinned?: boolean
}

export interface ProjectUpdateInput {
  name?: string
  type?: ProjectType
  status?: ProjectStatus
  description?: string
  location?: string
  extraLinks?: ExtraLink[]
  tags?: string[]
  notesHtml?: string
  notesMd?: string
  isPinned?: boolean
}

export interface ProjectFilter {
  scope: 'all' | 'pinned' | 'work' | 'personal' | 'trash'
  status?: ProjectStatus | 'all'
  tag?: string
  keyword?: string
  sortBy?: 'updatedAt' | 'createdAt' | 'name'
}

export interface ProjectStats {
  all: number
  pinned: number
  work: number
  personal: number
  trash: number
  byStatus: Record<ProjectStatus, number>
  tags: Array<{ name: string; count: number }>
}

export interface AiPublicConfig {
  baseUrl: string
  model: string
  hasApiKey: boolean
  apiKeyMasked: string
}

export interface AiConfigUpdateInput {
  baseUrl: string
  model: string
  apiKey?: string
}

export type AiOptimizeMode = 'structure' | 'polish' | 'summary' | 'complete' | 'custom'

export interface AiProjectContext {
  name?: string
  type?: ProjectType
  status?: ProjectStatus
  description?: string
  location?: string
}

export interface AiOptimizeInput {
  requestId: string
  mode: AiOptimizeMode
  scope: 'selection' | 'document'
  contentMd: string
  customInstruction?: string
  projectContext?: AiProjectContext
  fastMode?: boolean
}

export interface AiStreamProgress {
  requestId: string
  stage: 'connecting' | 'thinking' | 'generating'
  thinkingChars: number
  contentChars: number
}

export interface AiOptimizeResult {
  markdown: string
  model: string
  protectedSecretCount?: number
  usage?: {
    promptTokens?: number
    completionTokens?: number
    totalTokens?: number
  }
}

export type AiAutoSyncMode = 'manual' | 'draft' | 'apply'

export interface AiAutoSyncConfig {
  detectOnOpen: boolean
  autoMode: AiAutoSyncMode
  cooldownMinutes: number
}

export interface ProjectSyncDraft {
  markdown: string
  summary: string
  scannedFiles: string[]
  createdAt: string
  hasConflict: boolean
}

export interface ProjectSyncCheckResult {
  supported: boolean
  reason?: string
  hasChanges: boolean
  neverSynced: boolean
  isGitRepo: boolean
  gitBranch?: string
  gitHeadShort?: string
  newCommitsCount: number
  recentCommits: string[]
  scannedFiles: string[]
  currentFingerprint: string
  lastSyncedAt?: string
  cooldownRemainingSecs: number
  draft?: ProjectSyncDraft
}

export interface ProjectSyncRunInput {
  projectId: string
  requestId: string
  trigger: 'manual' | 'auto_draft' | 'auto_apply'
  fastMode?: boolean
}

export interface ProjectSyncRunResult {
  markdown: string
  summary: string
  scannedFiles: string[]
  model: string
  protectedSecretCount?: number
  usage?: {
    promptTokens?: number
    completionTokens?: number
    totalTokens?: number
  }
  applied: boolean
  conflictDowngraded: boolean
  project?: ProjectRecord
}

export interface ProjectNotesHistoryItem {
  id: string
  projectId: string
  notesMd: string
  source: string
  summary: string
  createdAt: string
}

export interface AppSettings {
  dataDir: string
  defaultDataDir: string
  theme: ThemeMode
  ai: AiPublicConfig
  aiSync: AiAutoSyncConfig
}

export interface PathCheckResult {
  kind: 'empty' | 'url' | 'local'
  exists: boolean
  isDirectory?: boolean
}

export interface ActionResult<T = unknown> {
  ok: boolean
  canceled?: boolean
  message?: string
  data?: T
}

export interface OrphanAssetsScanResult {
  totalFiles: number
  orphanCount: number
  orphanBytes: number
  files: string[]
}

export interface OrphanAssetsCleanupResult {
  deletedCount: number
  freedBytes: number
}

export interface SaveImageInput {
  dataBase64: string
  mimeType: string
  originalName?: string
}

export interface DashboardTrendPoint {
  date: string
  label: string
  activeCount: number
  createdCount: number
}

export interface DashboardPendingTask {
  projectId: string
  projectName: string
  projectType: ProjectType
  text: string
}

export interface DashboardRecentProject {
  id: string
  name: string
  type: ProjectType
  status: ProjectStatus
  location: string
  wordCount: number
  isPinned: boolean
  updatedAt: string
}

export interface DashboardIncompleteProject {
  id: string
  name: string
  type: ProjectType
  missing: Array<'描述' | '主位置'>
}

export interface DashboardData {
  total: number
  workCount: number
  personalCount: number
  pinnedCount: number
  trashCount: number
  updatedLast7Days: number
  totalWords: number
  avgWords: number
  totalImages: number
  totalLinks: number
  completeCount: number
  completenessRate: number
  todoDone: number
  todoPending: number
  byStatus: Record<ProjectStatus, number>
  tags: Array<{ name: string; count: number }>
  trend14Days: DashboardTrendPoint[]
  recentProjects: DashboardRecentProject[]
  pendingTasks: DashboardPendingTask[]
  incompleteProjects: DashboardIncompleteProject[]
}

export type UpdateStatusKind =
  | 'idle'
  | 'checking'
  | 'available'
  | 'not-available'
  | 'downloading'
  | 'applying'
  | 'downloaded'
  | 'error'

export type UpdateMode = 'hot' | 'full'

export interface HotUpdateManifest {
  version: string
  minShellVersion: string
  assetName: string
  sha256: string
  size: number
  publishedAt?: string
}

export interface UpdateState {
  status: UpdateStatusKind
  currentVersion: string
  shellVersion: string
  latestVersion: string
  updateMode: UpdateMode
  hotAssetSize: number
  ignoredVersion: string
  isHotUpdated: boolean
  releaseNotes: string
  releaseUrl: string
  progress: number
  transferred: number
  total: number
  bytesPerSecond: number
  canAutoInstall: boolean
  isPortable: boolean
  platform: string
  message: string
}

export interface VaultApi {
  listProjects: (filter: ProjectFilter) => Promise<ProjectRecord[]>
  getProject: (id: string) => Promise<ProjectRecord | null>
  createProject: (input?: ProjectCreateInput) => Promise<ProjectRecord>
  updateProject: (id: string, input: ProjectUpdateInput) => Promise<ProjectRecord>
  togglePin: (id: string) => Promise<ProjectRecord>
  softDeleteProject: (id: string) => Promise<void>
  restoreProject: (id: string) => Promise<void>
  hardDeleteProject: (id: string) => Promise<void>
  emptyTrash: () => Promise<number>
  getStats: () => Promise<ProjectStats>
  getDashboardData: () => Promise<DashboardData>

  selectDirectory: (defaultPath?: string) => Promise<string | null>
  selectFile: (defaultPath?: string) => Promise<string | null>
  checkPath: (target: string) => Promise<PathCheckResult>
  openLocation: (target: string) => Promise<ActionResult>
  openDataDir: () => Promise<ActionResult>

  saveImage: (input: SaveImageInput) => Promise<string>
  scanOrphanAssets: () => Promise<ActionResult<OrphanAssetsScanResult>>
  cleanupOrphanAssets: () => Promise<ActionResult<OrphanAssetsCleanupResult>>
  exportBackupZip: () => Promise<ActionResult<{ filePath: string }>>
  importBackupZip: () => Promise<ActionResult<{ count: number }>>
  exportProjectMarkdown: (id: string) => Promise<ActionResult<{ filePath: string }>>
  exportProjectHtml: (id: string) => Promise<ActionResult<{ filePath: string }>>

  getSettings: () => Promise<AppSettings>
  setTheme: (theme: ThemeMode) => Promise<AppSettings>
  changeDataDir: (newDir: string, migrateExisting: boolean) => Promise<ActionResult<AppSettings>>

  saveAiConfig: (input: AiConfigUpdateInput) => Promise<ActionResult<AppSettings>>
  saveAiSyncConfig: (input: AiAutoSyncConfig) => Promise<ActionResult<AppSettings>>
  testAiConnection: (
    override?: Partial<AiConfigUpdateInput>
  ) => Promise<ActionResult<{ model: string; reply: string }>>
  optimizeRichText: (input: AiOptimizeInput) => Promise<ActionResult<AiOptimizeResult>>
  cancelAiOptimize: (requestId: string) => Promise<void>
  onAiProgress: (listener: (progress: AiStreamProgress) => void) => () => void

  checkProjectSync: (projectId: string) => Promise<ActionResult<ProjectSyncCheckResult>>
  syncProjectNotes: (input: ProjectSyncRunInput) => Promise<ActionResult<ProjectSyncRunResult>>
  applyProjectSyncDraft: (
    projectId: string,
    forceOverwrite?: boolean
  ) => Promise<ActionResult<ProjectRecord>>
  discardProjectSyncDraft: (
    projectId: string,
    ignoreCurrentChange: boolean
  ) => Promise<ActionResult>
  getProjectNotesHistory: (projectId: string) => Promise<ActionResult<ProjectNotesHistoryItem[]>>
  rollbackProjectNotes: (
    projectId: string,
    historyId: string
  ) => Promise<ActionResult<ProjectRecord>>

  getUpdateState: () => Promise<UpdateState>
  checkForUpdates: () => Promise<ActionResult<UpdateState>>
  downloadUpdate: () => Promise<ActionResult<UpdateState>>
  installUpdate: () => Promise<ActionResult>
  confirmHotUpdateBoot?: () => Promise<void>
  ignoreUpdateVersion: (version: string) => Promise<UpdateState>
  clearIgnoredUpdateVersion: () => Promise<UpdateState>
  openReleasePage: (targetUrl?: string) => Promise<ActionResult>
  onUpdateState: (listener: (state: UpdateState) => void) => () => void

  minimizeWindow?: () => Promise<void>
  toggleMaximizeWindow?: () => Promise<boolean>
  isWindowMaximized?: () => Promise<boolean>
  closeWindow?: () => Promise<void>
  confirmCloseWindow?: () => Promise<void>
  showWindow?: () => Promise<void>
  onWindowMaximizedChange?: (listener: (isMaximized: boolean) => void) => () => void
  onWindowCloseRequested?: (listener: () => void) => () => void
}
