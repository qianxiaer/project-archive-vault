<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue'
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  ExternalLink,
  FileText,
  FolderOpen,
  GitBranch,
  Globe,
  History,
  Loader2,
  Maximize2,
  Minimize2,
  Pin,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Sparkles,
  Trash2,
  X
} from 'lucide-vue-next'
import type {
  AiAutoSyncConfig,
  AiProjectContext,
  ExtraLink,
  PathCheckResult,
  ProjectNotesHistoryItem,
  ProjectRecord,
  ProjectStatus,
  ProjectSyncCheckResult,
  ProjectType,
  ProjectUpdateInput
} from '../../shared/types'
import ProjectSyncModal from './ProjectSyncModal.vue'
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))

const props = defineProps<{
  project: ProjectRecord | null
  availableTags: string[]
  focusMode: boolean
  hasAiKey?: boolean
  aiSyncConfig?: AiAutoSyncConfig
}>()

const emit = defineEmits<{
  (e: 'saved', updated: ProjectRecord): void
  (e: 'toggle-pin', id: string): void
  (e: 'soft-delete', id: string): void
  (e: 'restore', id: string): void
  (e: 'hard-delete', id: string): void
  (e: 'toggle-focus'): void
  (e: 'open-settings'): void
  (e: 'notify', payload: { message: string; type: 'success' | 'error' | 'info' }): void
}>()

interface DraftState {
  name: string
  type: ProjectType
  status: ProjectStatus
  description: string
  location: string
  extraLinks: ExtraLink[]
  tags: string[]
  notesMd: string
}

const draft = reactive<DraftState>({
  name: '',
  type: 'work',
  status: 'active',
  description: '',
  location: '',
  extraLinks: [],
  tags: [],
  notesMd: ''
})

const saveState = ref<'saved' | 'dirty' | 'saving'>('saved')
const metaCollapsed = ref(false)
const showExportMenu = ref(false)
const newTagInput = ref('')
const pathCheck = ref<PathCheckResult>({ kind: 'empty', exists: false })
const loadedId = ref<string | null>(null)
const mainScrollRef = ref<HTMLElement | null>(null)
// 系统流程（切换项目 / 应用外部正文）进行中时锁定编辑，避免草稿与目标项目错位
const systemEditLock = ref(0)
const editLocked = computed(() => !!props.project?.isDeleted || systemEditLock.value > 0)
let suppressWatch = false
let suppressWatchToken = 0
let autosaveTimer: number | null = null
let pathCheckTimer: number | null = null
// 保存串行化与脏标记代次：只有保存期间没有新编辑时才置为 saved
let dirtyGeneration = 0
let savedGeneration = 0
let saveQueue: Promise<unknown> = Promise.resolve()
let queuedSave: {
  targetId: string
  generation: number
  payloadKey: string
  promise: Promise<boolean>
} | null = null
let switchLocked = false
let switchSeq = 0

const syncCheck = ref<ProjectSyncCheckResult | null>(null)
const syncChecking = ref(false)
const syncRunning = ref(false)
const syncStage = ref<'connecting' | 'thinking' | 'generating'>('connecting')
const syncThinkingChars = ref(0)
const syncContentChars = ref(0)
const syncModalVisible = ref(false)
const syncModalMode = ref<'draft' | 'history'>('draft')
const syncModalBusy = ref(false)
const notesHistory = ref<ProjectNotesHistoryItem[]>([])
const historyLoading = ref(false)
let activeSyncRequestId = ''
let unlistenSyncProgress: (() => void) | null = null
const autoTriggeredFingerprints = new Set<string>()

function cloneLinks(links: ExtraLink[]): ExtraLink[] {
  return links.map((l) => ({ ...l }))
}

function beginSuppressWatch(): void {
  suppressWatch = true
  const token = ++suppressWatchToken
  window.setTimeout(() => {
    if (suppressWatchToken === token) {
      suppressWatch = false
    }
  }, 0)
}

function loadProjectIntoDraft(record: ProjectRecord | null): void {
  const switchedDoc = (record?.id ?? null) !== loadedId.value
  beginSuppressWatch()
  if (autosaveTimer) {
    window.clearTimeout(autosaveTimer)
    autosaveTimer = null
  }
  if (!record) {
    loadedId.value = null
    draft.name = ''
    draft.type = 'work'
    draft.status = 'active'
    draft.description = ''
    draft.location = ''
    draft.extraLinks = []
    draft.tags = []
    draft.notesMd = ''
    pathCheck.value = { kind: 'empty', exists: false }
  } else {
    loadedId.value = record.id
    draft.name = record.name
    draft.type = record.type
    draft.status = record.status
    draft.description = record.description
    draft.location = record.location
    draft.extraLinks = cloneLinks(record.extraLinks)
    draft.tags = [...record.tags]
    draft.notesMd = record.notesMd
    void runPathCheck(record.location)
  }
  saveState.value = 'saved'
  savedGeneration = dirtyGeneration
  if (switchedDoc && mainScrollRef.value) {
    mainScrollRef.value.scrollTop = 0
  }
}

async function runPathCheck(target: string): Promise<void> {
  const trimmed = target.trim()
  if (!trimmed) {
    pathCheck.value = { kind: 'empty', exists: false }
    return
  }
  const prevSupported = syncCheck.value?.supported ?? false
  pathCheck.value = await window.vaultApi.checkPath(trimmed)
  if (
    pathCheck.value.kind === 'local' &&
    pathCheck.value.exists &&
    loadedId.value &&
    !props.project?.isDeleted &&
    !prevSupported &&
    props.aiSyncConfig?.detectOnOpen !== false
  ) {
    void runSyncCheck(loadedId.value, false)
  }
}

function releaseSwitchLock(): void {
  if (switchLocked) {
    switchLocked = false
    systemEditLock.value = Math.max(0, systemEditLock.value - 1)
  }
}

watch(
  () => props.project?.id,
  async (newId, oldId) => {
    const seq = ++switchSeq
    if (syncRunning.value && activeSyncRequestId) {
      void window.vaultApi.cancelAiOptimize(activeSyncRequestId)
      syncRunning.value = false
      activeSyncRequestId = ''
    }
    syncCheck.value = null
    syncModalVisible.value = false
    // 草稿仍属于当前已加载项目（例如保存失败后重新选中它）：保留草稿，不重新加载
    if (newId && newId === loadedId.value) {
      releaseSwitchLock()
      return
    }
    const draftOwnerId = loadedId.value
    if (oldId && draftOwnerId && draftOwnerId !== newId) {
      // 切换期间锁定编辑，避免新项目标题下编辑旧草稿、编辑被丢弃
      if (!switchLocked) {
        switchLocked = true
        systemEditLock.value += 1
      }
      if (dirtyGeneration > savedGeneration || autosaveTimer) {
        const ok = await saveTargetById(draftOwnerId)
        if (seq !== switchSeq) return
        if (!ok) {
          // 保存失败：不加载新项目，保留旧草稿并保持锁定，用户可点「保存」重试
          emit('notify', {
            message: '当前档案保存失败，已保留未保存草稿，未切换项目；请点击「保存」重试',
            type: 'error'
          })
          return
        }
      }
    }
    if (seq !== switchSeq) return
    loadProjectIntoDraft(props.project)
    releaseSwitchLock()
    if (props.project && !props.project.isDeleted && props.aiSyncConfig?.detectOnOpen !== false) {
      void runSyncCheck(props.project.id, true)
    }
  },
  { immediate: true }
)

watch(
  () => [
    draft.name,
    draft.type,
    draft.status,
    draft.description,
    draft.location,
    JSON.stringify(draft.extraLinks),
    JSON.stringify(draft.tags),
    draft.notesMd
  ],
  () => {
    if (suppressWatch || !loadedId.value || props.project?.isDeleted) return
    dirtyGeneration += 1
    if (saveState.value !== 'saving') {
      saveState.value = 'dirty'
    }
    if (autosaveTimer) window.clearTimeout(autosaveTimer)
    autosaveTimer = window.setTimeout(() => {
      void flushSave()
    }, 600)
  }
)

watch(
  () => draft.location,
  (val) => {
    if (pathCheckTimer) window.clearTimeout(pathCheckTimer)
    pathCheckTimer = window.setTimeout(() => {
      void runPathCheck(val)
    }, 260)
  }
)

function buildPayload(): ProjectUpdateInput {
  return {
    name: draft.name,
    type: draft.type,
    status: draft.status,
    description: draft.description,
    location: draft.location,
    extraLinks: cloneLinks(draft.extraLinks),
    tags: [...draft.tags],
    notesMd: draft.notesMd
  }
}

function saveTargetById(
  targetId: string,
  payload: ProjectUpdateInput = buildPayload(),
  generation: number = dirtyGeneration
): Promise<boolean> {
  if (autosaveTimer) {
    window.clearTimeout(autosaveTimer)
    autosaveTimer = null
  }
  // 已有同目标、同代次、同内容的保存排队/进行中时合并，避免并发重复请求
  const payloadKey = JSON.stringify(payload)
  if (
    queuedSave &&
    queuedSave.targetId === targetId &&
    queuedSave.generation === generation &&
    queuedSave.payloadKey === payloadKey
  ) {
    return queuedSave.promise
  }
  const run = async (): Promise<boolean> => {
    saveState.value = 'saving'
    try {
      const updated = await window.vaultApi.updateProject(targetId, payload)
      if (generation > savedGeneration) {
        savedGeneration = generation
      }
      // 保存期间又有新编辑时保持 dirty，等待下一次自动保存/手动保存
      saveState.value = dirtyGeneration > savedGeneration ? 'dirty' : 'saved'
      emit('saved', updated)
      return true
    } catch (err) {
      saveState.value = 'dirty'
      emit('notify', {
        message: err instanceof Error ? err.message : '保存失败',
        type: 'error'
      })
      return false
    }
  }
  const promise = saveQueue.then(run, run)
  saveQueue = promise.then(
    () => undefined,
    () => undefined
  )
  queuedSave = { targetId, generation, payloadKey, promise }
  void promise.then(() => {
    if (queuedSave?.promise === promise) {
      queuedSave = null
    }
  })
  return promise
}

async function flushSave(): Promise<boolean> {
  if (!loadedId.value) return true
  if (props.project?.isDeleted && props.project.id === loadedId.value) return true
  if (dirtyGeneration <= savedGeneration && !autosaveTimer) return true
  const ok = await saveTargetById(loadedId.value)
  if (ok && switchLocked && (props.project?.id ?? null) !== loadedId.value) {
    // 切换时保存失败后手动重试成功：完成之前被阻止的切换
    loadProjectIntoDraft(props.project)
    releaseSwitchLock()
    if (props.project && !props.project.isDeleted && props.aiSyncConfig?.detectOnOpen !== false) {
      void runSyncCheck(props.project.id, true)
    }
  }
  return ok
}

async function handleAiApplied(): Promise<void> {
  await nextTick()
  if (!loadedId.value || props.project?.isDeleted) return
  await saveTargetById(loadedId.value)
}

defineExpose({ flushSave })

async function pickFolder(): Promise<void> {
  if (editLocked.value) return
  const ownerId = loadedId.value
  const picked = await window.vaultApi.selectDirectory(draft.location || undefined)
  if (picked && loadedId.value === ownerId && !editLocked.value) {
    draft.location = picked
  }
}

async function pickFile(): Promise<void> {
  if (editLocked.value) return
  const ownerId = loadedId.value
  const picked = await window.vaultApi.selectFile(draft.location || undefined)
  if (picked && loadedId.value === ownerId && !editLocked.value) {
    draft.location = picked
  }
}

async function openTarget(target: string): Promise<void> {
  const res = await window.vaultApi.openLocation(target)
  if (!res.ok) {
    emit('notify', { message: res.message || '无法打开位置', type: 'error' })
  }
}

async function copyText(text: string): Promise<void> {
  if (!text.trim()) return
  await navigator.clipboard.writeText(text)
  emit('notify', { message: '已复制到剪贴板', type: 'success' })
}

function addExtraLink(): void {
  if (editLocked.value) return
  draft.extraLinks.push({
    id: crypto.randomUUID(),
    label: '',
    url: '',
    kind: 'url'
  })
}

function removeExtraLink(idx: number): void {
  if (editLocked.value) return
  draft.extraLinks.splice(idx, 1)
}

function addTag(raw?: string): void {
  if (editLocked.value) return
  const tag = (raw ?? newTagInput.value).trim()
  if (!tag) return
  if (!draft.tags.includes(tag)) {
    draft.tags.push(tag)
  }
  if (!raw) newTagInput.value = ''
}

function removeTag(idx: number): void {
  if (editLocked.value) return
  draft.tags.splice(idx, 1)
}

const suggestedTags = computed(() =>
  props.availableTags.filter((t) => !draft.tags.includes(t)).slice(0, 8)
)

const plainCharCount = computed(() => {
  const stripped = (draft.notesMd || '')
    .replace(/!\[[^\]]*\]\([^)]+\)/g, '')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/```[\s\S]*?```/g, (m) => m.replace(/```[^\n]*\n?|```/g, ''))
    .replace(/<[^>]+>/g, '')
    .replace(/[#>*`~\-=|[\]]/g, '')
    .replace(/\s+/g, '')
  return stripped.length
})

async function handleExport(kind: 'md' | 'html'): Promise<void> {
  showExportMenu.value = false
  if (!props.project || systemEditLock.value > 0) return
  const exportId = props.project.id
  const ok = await flushSave()
  if (!ok || loadedId.value !== exportId) return
  const res =
    kind === 'md'
      ? await window.vaultApi.exportProjectMarkdown(exportId)
      : await window.vaultApi.exportProjectHtml(exportId)

  if (res.canceled) return
  if (res.ok) {
    emit('notify', { message: `导出成功：${res.data?.filePath}`, type: 'success' })
  } else {
    emit('notify', { message: res.message || '导出失败', type: 'error' })
  }
}

const aiProjectContext = computed<AiProjectContext>(() => ({
  name: draft.name,
  type: draft.type,
  status: draft.status,
  description: draft.description,
  location: draft.location
}))

const canLocalSync = computed(
  () => !props.project?.isDeleted && pathCheck.value.kind === 'local' && pathCheck.value.exists
)

const syncStatusText = computed(() => {
  if (!syncRunning.value) return ''
  if (syncStage.value === 'connecting') return '正在扫描本地项目并连接 MiniMax...'
  if (syncStage.value === 'thinking') {
    return syncThinkingChars.value > 0
      ? `MiniMax 正在分析变更（思考 ${syncThinkingChars.value} 字）...`
      : 'MiniMax 正在分析项目快照...'
  }
  return syncContentChars.value > 0
    ? `MiniMax 正在生成增量说明（已输出 ${syncContentChars.value} 字）...`
    : 'MiniMax 正在生成说明...'
})

function ensureSyncProgressListener(): void {
  if (unlistenSyncProgress) return
  unlistenSyncProgress = window.vaultApi.onAiProgress((progress) => {
    if (!syncRunning.value || progress.requestId !== activeSyncRequestId) return
    syncStage.value = progress.stage
    syncThinkingChars.value = progress.thinkingChars
    syncContentChars.value = progress.contentChars
  })
}

async function applyExternalNotesUpdate(updated: ProjectRecord): Promise<boolean> {
  if (loadedId.value !== updated.id) return false
  // 应用期间锁定编辑，先把名称/标签/链接等未保存字段落盘（正文用外部新版，避免把旧正文写回库）
  systemEditLock.value += 1
  try {
    let flushed = false
    if (dirtyGeneration > savedGeneration || autosaveTimer) {
      const ok = await saveTargetById(updated.id, { ...buildPayload(), notesMd: updated.notesMd })
      if (!ok) {
        emit('notify', {
          message: '本地未保存修改保存失败，已取消应用外部正文，草稿已保留',
          type: 'error'
        })
        return false
      }
      flushed = true
    }
    if (loadedId.value !== updated.id) return false
    beginSuppressWatch()
    if (autosaveTimer) {
      window.clearTimeout(autosaveTimer)
      autosaveTimer = null
    }
    draft.notesMd = updated.notesMd
    savedGeneration = dirtyGeneration
    saveState.value = 'saved'
    // flush 时已 emit 过包含最新字段的记录，避免用外部旧字段覆盖列表
    if (!flushed) {
      emit('saved', updated)
    }
    return true
  } finally {
    systemEditLock.value = Math.max(0, systemEditLock.value - 1)
  }
}

async function runSyncCheck(targetId?: string, allowAutoTrigger = true): Promise<void> {
  const pid = targetId || loadedId.value
  if (!pid || props.project?.isDeleted) return
  syncChecking.value = true
  try {
    const res = await window.vaultApi.checkProjectSync(pid)
    if (loadedId.value !== pid) return
    if (res.ok && res.data) {
      syncCheck.value = res.data
      const cfg = props.aiSyncConfig
      if (
        allowAutoTrigger &&
        cfg &&
        cfg.autoMode !== 'manual' &&
        res.data.supported &&
        res.data.hasChanges &&
        !res.data.draft &&
        res.data.cooldownRemainingSecs === 0 &&
        props.hasAiKey &&
        saveState.value !== 'dirty' &&
        !syncRunning.value
      ) {
        const key = `${pid}:${res.data.currentFingerprint}`
        if (!autoTriggeredFingerprints.has(key)) {
          autoTriggeredFingerprints.add(key)
          void triggerProjectSync(cfg.autoMode === 'apply' ? 'auto_apply' : 'auto_draft')
        }
      }
    }
  } finally {
    if (loadedId.value === pid) {
      syncChecking.value = false
    }
  }
}

async function triggerProjectSync(
  trigger: 'manual' | 'auto_draft' | 'auto_apply' = 'manual'
): Promise<void> {
  const pid = loadedId.value
  if (!pid || props.project?.isDeleted || syncRunning.value) return
  if (!props.hasAiKey) {
    if (trigger === 'manual') {
      emit('notify', { message: '请先在「备份与设置」中配置 MiniMax API Key', type: 'info' })
      emit('open-settings')
    }
    return
  }

  if (dirtyGeneration > savedGeneration || autosaveTimer) {
    const ok = await flushSave()
    if (!ok) return
    if (loadedId.value !== pid || syncRunning.value) return
  }

  ensureSyncProgressListener()
  const reqId = `sync-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
  activeSyncRequestId = reqId
  syncRunning.value = true
  syncStage.value = 'connecting'
  syncThinkingChars.value = 0
  syncContentChars.value = 0

  try {
    const res = await window.vaultApi.syncProjectNotes({
      projectId: pid,
      requestId: reqId,
      trigger,
      fastMode: true
    })
    if (loadedId.value !== pid) return
    if (res.canceled) {
      if (trigger === 'manual') {
        emit('notify', { message: '已取消本次项目说明同步', type: 'info' })
      }
      return
    }
    if (!res.ok || !res.data) {
      if (trigger === 'manual') {
        emit('notify', { message: res.message || '同步项目说明失败', type: 'error' })
      }
      return
    }

    if (res.data.applied && res.data.project) {
      const appliedOk = await applyExternalNotesUpdate(res.data.project)
      if (appliedOk) {
        emit('notify', {
          message: `已自动更新「其他说明」：${res.data.summary}`,
          type: 'success'
        })
      }
      await runSyncCheck(pid, false)
    } else {
      await runSyncCheck(pid, false)
      if (res.data.conflictDowngraded) {
        emit('notify', {
          message: '检测到你正在手动编辑正文，已安全转为待确认草稿',
          type: 'info'
        })
      } else if (trigger === 'manual') {
        await loadNotesHistory(pid)
        syncModalMode.value = 'draft'
        syncModalVisible.value = true
      } else {
        emit('notify', {
          message: `已生成待确认同步草稿：${res.data.summary}`,
          type: 'info'
        })
      }
    }
  } finally {
    if (activeSyncRequestId === reqId) {
      syncRunning.value = false
      activeSyncRequestId = ''
    }
  }
}

async function cancelProjectSync(): Promise<void> {
  if (!activeSyncRequestId) return
  await window.vaultApi.cancelAiOptimize(activeSyncRequestId)
  syncRunning.value = false
  activeSyncRequestId = ''
}

async function loadNotesHistory(targetId?: string): Promise<void> {
  const pid = targetId || loadedId.value
  if (!pid) return
  historyLoading.value = true
  try {
    const res = await window.vaultApi.getProjectNotesHistory(pid)
    if (loadedId.value === pid && res.ok && res.data) {
      notesHistory.value = res.data
    }
  } finally {
    if (loadedId.value === pid) {
      historyLoading.value = false
    }
  }
}

async function openSyncModal(mode: 'draft' | 'history'): Promise<void> {
  const pid = loadedId.value
  if (!pid) return
  syncModalMode.value = mode
  syncModalVisible.value = true
  await loadNotesHistory(pid)
}

async function flushBeforeExternalChange(actionLabel: string): Promise<boolean> {
  if (dirtyGeneration <= savedGeneration && !autosaveTimer) return true
  const ok = await flushSave()
  if (!ok) {
    emit('notify', {
      message: `本地未保存修改保存失败，已取消${actionLabel}，草稿已保留`,
      type: 'error'
    })
  }
  return ok
}

async function handleApplyDraft(forceOverwrite = false): Promise<void> {
  const pid = loadedId.value
  if (!pid) return
  syncModalBusy.value = true
  try {
    if (!(await flushBeforeExternalChange('应用同步草稿'))) return
    if (loadedId.value !== pid) return
    const res = await window.vaultApi.applyProjectSyncDraft(pid, forceOverwrite)
    if (loadedId.value !== pid) return
    if (res.ok && res.data) {
      const appliedOk = await applyExternalNotesUpdate(res.data)
      if (!appliedOk) return
      syncModalVisible.value = false
      emit('notify', { message: '已应用同步草稿（旧版正文已保留至历史快照）', type: 'success' })
      await runSyncCheck(pid, false)
    } else {
      emit('notify', { message: res.message || '应用草稿失败', type: 'error' })
    }
  } finally {
    syncModalBusy.value = false
  }
}

async function handleDiscardDraft(ignoreCurrentChange: boolean): Promise<void> {
  const pid = loadedId.value
  if (!pid) return
  syncModalBusy.value = true
  try {
    const res = await window.vaultApi.discardProjectSyncDraft(pid, ignoreCurrentChange)
    if (loadedId.value !== pid) return
    if (res.ok) {
      syncModalVisible.value = false
      emit('notify', {
        message: ignoreCurrentChange ? '已忽略本次本地变更提示' : '已丢弃同步草稿',
        type: 'info'
      })
      await runSyncCheck(pid, false)
    } else {
      emit('notify', { message: res.message || '操作失败', type: 'error' })
    }
  } finally {
    syncModalBusy.value = false
  }
}

async function handleRollbackHistory(historyId: string): Promise<void> {
  const pid = loadedId.value
  if (!pid) return
  syncModalBusy.value = true
  try {
    if (!(await flushBeforeExternalChange('恢复历史版本'))) return
    if (loadedId.value !== pid) return
    const res = await window.vaultApi.rollbackProjectNotes(pid, historyId)
    if (loadedId.value !== pid) return
    if (res.ok && res.data) {
      const appliedOk = await applyExternalNotesUpdate(res.data)
      if (!appliedOk) return
      syncModalVisible.value = false
      emit('notify', { message: '已恢复到所选历史版本', type: 'success' })
      await runSyncCheck(pid, false)
    } else {
      emit('notify', { message: res.message || '恢复历史版本失败', type: 'error' })
    }
  } finally {
    syncModalBusy.value = false
  }
}

onBeforeUnmount(() => {
  // 卸载前尝试把未保存草稿落盘（payload 在调用时同步快照）
  if (loadedId.value && dirtyGeneration > savedGeneration) {
    void saveTargetById(loadedId.value)
  }
  if (autosaveTimer) window.clearTimeout(autosaveTimer)
  if (pathCheckTimer) window.clearTimeout(pathCheckTimer)
  if (syncRunning.value && activeSyncRequestId) {
    void window.vaultApi.cancelAiOptimize(activeSyncRequestId)
  }
  if (unlistenSyncProgress) {
    unlistenSyncProgress()
    unlistenSyncProgress = null
  }
})

function formatFullTime(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleString('zh-CN', { hour12: false })
}
</script>

<template>
  <main class="flex-1 h-full min-w-0 flex flex-col bg-slate-50/50 dark:bg-slate-950">
    <!-- 未选中空状态 -->
    <div
      v-if="!project"
      class="flex-1 flex flex-col items-center justify-center text-slate-400 px-6 text-center"
    >
      <FileText class="w-12 h-12 mb-3 opacity-35" />
      <p class="text-sm font-medium text-slate-500 dark:text-slate-400">
        请在左侧选择一条项目档案，或点击「新建档案」开始记录
      </p>
      <p class="text-xs mt-1.5 text-slate-400">快捷键：Ctrl+N 新建 · Ctrl+K 搜索 · Ctrl+S 保存</p>
    </div>

    <template v-else>
      <!-- 顶部工具栏 -->
      <header
        class="h-12 shrink-0 px-5 border-b border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 flex items-center justify-between gap-3"
      >
        <div class="flex items-center gap-2.5 text-xs">
          <span
            v-if="project.isDeleted"
            class="px-2 py-0.5 rounded-full bg-rose-100 text-rose-700 dark:bg-rose-950/70 dark:text-rose-300 font-medium"
          >
            已移入回收站（只读预览）
          </span>
          <template v-else>
            <span
              v-if="saveState === 'saving'"
              class="inline-flex items-center gap-1 text-indigo-600 dark:text-indigo-400"
            >
              正在保存...
            </span>
            <span
              v-else-if="saveState === 'dirty'"
              class="inline-flex items-center gap-1 text-amber-600 dark:text-amber-400"
            >
              有未保存修改
            </span>
            <span
              v-else
              class="inline-flex items-center gap-1 text-emerald-600 dark:text-emerald-400"
            >
              <Check class="w-3.5 h-3.5" />
              已自动保存
            </span>
          </template>
        </div>

        <div class="flex items-center gap-1.5">
          <template v-if="project.isDeleted">
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white text-xs font-medium"
              :disabled="systemEditLock > 0"
              @click="emit('restore', project.id)"
            >
              <RotateCcw class="w-3.5 h-3.5" />
              <span>恢复档案</span>
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-700 text-white text-xs font-medium"
              :disabled="systemEditLock > 0"
              @click="emit('hard-delete', project.id)"
            >
              <Trash2 class="w-3.5 h-3.5" />
              <span>彻底删除</span>
            </button>
          </template>

          <template v-else>
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
              title="立即保存 (Ctrl+S)"
              @click="flushSave"
            >
              <Save class="w-3.5 h-3.5" />
              <span>保存</span>
            </button>

            <button
              type="button"
              class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border text-xs transition-colors"
              :class="
                project.isPinned
                  ? 'border-amber-300 bg-amber-50 text-amber-700 dark:border-amber-700 dark:bg-amber-950/50 dark:text-amber-300'
                  : 'border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
              "
              :disabled="systemEditLock > 0"
              @click="emit('toggle-pin', project.id)"
            >
              <Pin class="w-3.5 h-3.5" :class="project.isPinned ? 'fill-amber-500' : ''" />
              <span>{{ project.isPinned ? '已置顶' : '置顶' }}</span>
            </button>

            <div class="relative">
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
                :disabled="systemEditLock > 0"
                @click="showExportMenu = !showExportMenu"
              >
                <Download class="w-3.5 h-3.5" />
                <span>导出</span>
              </button>
              <div
                v-if="showExportMenu"
                class="absolute right-0 top-full mt-1 w-40 py-1 rounded-lg bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 shadow-lg z-30 text-xs"
              >
                <button
                  type="button"
                  class="w-full text-left px-3 py-1.5 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="handleExport('md')"
                >
                  导出为 Markdown (.md)
                </button>
                <button
                  type="button"
                  class="w-full text-left px-3 py-1.5 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="handleExport('html')"
                >
                  导出为 HTML 网页 (.html)
                </button>
              </div>
            </div>

            <button
              type="button"
              class="p-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
              :title="focusMode ? '退出专注编辑' : '专注编辑模式（隐藏左侧栏）'"
              @click="emit('toggle-focus')"
            >
              <Minimize2 v-if="focusMode" class="w-3.5 h-3.5" />
              <Maximize2 v-else class="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              class="p-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-500 hover:text-rose-600 hover:border-rose-300 dark:hover:text-rose-400"
              title="移入回收站"
              :disabled="systemEditLock > 0"
              @click="emit('soft-delete', project.id)"
            >
              <Trash2 class="w-3.5 h-3.5" />
            </button>
          </template>
        </div>
      </header>

      <!-- 主内容滚动容器（零内边距以确保内部吸顶工具栏与大纲严格贴顶，不漏出滚动正文） -->
      <div ref="mainScrollRef" class="flex-1 overflow-y-auto">
        <div class="px-6 py-5 space-y-4 min-h-full flex flex-col">
        <!-- 档案基础信息卡 -->
        <div
          class="rounded-xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm space-y-4"
        >
          <!-- 名称与折叠控制 -->
          <div class="flex items-start gap-3">
            <input
              v-model="draft.name"
              type="text"
              :disabled="editLocked"
              placeholder="输入项目名称..."
              class="flex-1 text-xl font-bold bg-transparent text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none border-b border-transparent focus:border-indigo-500 pb-1"
            />
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2 py-1 rounded-md text-xs text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 shrink-0"
              @click="metaCollapsed = !metaCollapsed"
            >
              <span>{{ metaCollapsed ? '展开属性' : '收起属性' }}</span>
              <ChevronDown v-if="metaCollapsed" class="w-3.5 h-3.5" />
              <ChevronUp v-else class="w-3.5 h-3.5" />
            </button>
          </div>

          <!-- 类型与状态行 -->
          <div class="flex flex-wrap items-center gap-4">
            <div class="flex items-center gap-2">
              <span class="text-xs font-medium text-slate-500 dark:text-slate-400">项目类型：</span>
              <div
                class="inline-flex rounded-lg p-0.5 bg-slate-100 dark:bg-slate-800 border border-slate-200/70 dark:border-slate-700"
              >
                <button
                  type="button"
                  :disabled="editLocked"
                  class="px-3 py-1 rounded-md text-xs font-medium transition-colors"
                  :class="
                    draft.type === 'work'
                      ? 'bg-white dark:bg-slate-700 text-blue-600 dark:text-blue-300 shadow-sm'
                      : 'text-slate-500 hover:text-slate-800 dark:hover:text-slate-200'
                  "
                  @click="draft.type = 'work'"
                >
                  工作
                </button>
                <button
                  type="button"
                  :disabled="editLocked"
                  class="px-3 py-1 rounded-md text-xs font-medium transition-colors"
                  :class="
                    draft.type === 'personal'
                      ? 'bg-white dark:bg-slate-700 text-purple-600 dark:text-purple-300 shadow-sm'
                      : 'text-slate-500 hover:text-slate-800 dark:hover:text-slate-200'
                  "
                  @click="draft.type = 'personal'"
                >
                  自研
                </button>
              </div>
            </div>

            <div class="flex items-center gap-2">
              <span class="text-xs font-medium text-slate-500 dark:text-slate-400">项目状态：</span>
              <select
                v-model="draft.status"
                :disabled="editLocked"
                class="px-2.5 py-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 text-xs text-slate-700 dark:text-slate-200 focus:outline-none focus:border-indigo-500"
              >
                <option value="active">进行中</option>
                <option value="maintaining">维护中</option>
                <option value="paused">暂停</option>
                <option value="archived">已归档</option>
              </select>
            </div>
          </div>

          <template v-if="!metaCollapsed">
            <!-- 项目描述 -->
            <div>
              <label class="block text-xs font-medium text-slate-500 dark:text-slate-400 mb-1.5">
                项目描述
              </label>
              <textarea
                v-model="draft.description"
                rows="2"
                :disabled="editLocked"
                placeholder="一句话概括项目背景、职责或核心目标..."
                class="w-full px-3 py-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-800/60 text-sm text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none focus:ring-2 focus:ring-indigo-500/25 focus:border-indigo-500 resize-y"
              />
            </div>

            <!-- 主位置 -->
            <div>
              <div class="flex items-center justify-between mb-1.5">
                <label class="text-xs font-medium text-slate-500 dark:text-slate-400">
                  项目位置（本地文件夹、文件路径或网址）
                </label>
                <span
                  v-if="pathCheck.kind === 'url'"
                  class="inline-flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400"
                >
                  <Globe class="w-3 h-3" /> 网址链接
                </span>
                <span
                  v-else-if="pathCheck.kind === 'local' && pathCheck.exists"
                  class="inline-flex items-center gap-1 text-[11px] text-emerald-600 dark:text-emerald-400"
                >
                  <CheckCircle2 class="w-3 h-3" />
                  {{ pathCheck.isDirectory ? '本地目录有效' : '本地文件有效' }}
                </span>
                <span
                  v-else-if="pathCheck.kind === 'local' && !pathCheck.exists"
                  class="inline-flex items-center gap-1 text-[11px] text-rose-600 dark:text-rose-400"
                >
                  <AlertTriangle class="w-3 h-3" /> 本地路径不存在
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-1.5">
                <input
                  v-model="draft.location"
                  type="text"
                  :disabled="editLocked"
                  placeholder="例如：D:\Workspace\my-project 或 https://github.com/..."
                  class="flex-1 min-w-[240px] px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-800/60 text-xs font-mono text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none focus:ring-2 focus:ring-indigo-500/25 focus:border-indigo-500"
                />
                <button
                  v-if="!project.isDeleted"
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs hover:bg-slate-100 dark:hover:bg-slate-800"
                  @click="pickFolder"
                >
                  <FolderOpen class="w-3.5 h-3.5" />
                  <span>选文件夹</span>
                </button>
                <button
                  v-if="!project.isDeleted"
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs hover:bg-slate-100 dark:hover:bg-slate-800"
                  @click="pickFile"
                >
                  <span>选文件</span>
                </button>
                <button
                  type="button"
                  :disabled="!draft.location.trim()"
                  class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800 text-xs hover:bg-indigo-100 disabled:opacity-40"
                  @click="openTarget(draft.location)"
                >
                  <ExternalLink class="w-3.5 h-3.5" />
                  <span>打开</span>
                </button>
                <button
                  type="button"
                  :disabled="!draft.location.trim()"
                  class="p-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-40"
                  title="复制位置"
                  @click="copyText(draft.location)"
                >
                  <Copy class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            <!-- 关联链接/路径 -->
            <div>
              <div class="flex items-center justify-between mb-1.5">
                <label class="text-xs font-medium text-slate-500 dark:text-slate-400">
                  关联链接 / 快捷入口（仓库、测试环境、文档等）
                </label>
                <button
                  v-if="!project.isDeleted"
                  type="button"
                  class="inline-flex items-center gap-1 text-xs text-indigo-600 dark:text-indigo-400 hover:underline"
                  @click="addExtraLink"
                >
                  <Plus class="w-3.5 h-3.5" />
                  <span>添加入口</span>
                </button>
              </div>

              <div v-if="draft.extraLinks.length > 0" class="space-y-1.5">
                <div
                  v-for="(link, idx) in draft.extraLinks"
                  :key="link.id"
                  class="flex items-center gap-1.5"
                >
                  <input
                    v-model="link.label"
                    type="text"
                    :disabled="editLocked"
                    placeholder="名称（如：Git仓库）"
                    class="w-36 px-2.5 py-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-800/60 text-xs focus:outline-none focus:border-indigo-500"
                  />
                  <input
                    v-model="link.url"
                    type="text"
                    :disabled="editLocked"
                    placeholder="URL 或本地路径"
                    class="flex-1 px-2.5 py-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-800/60 text-xs font-mono focus:outline-none focus:border-indigo-500"
                  />
                  <button
                    type="button"
                    :disabled="!link.url.trim()"
                    class="p-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-indigo-600 dark:text-indigo-400 hover:bg-indigo-50 dark:hover:bg-indigo-950/50 disabled:opacity-40"
                    title="打开"
                    @click="openTarget(link.url)"
                  >
                    <ExternalLink class="w-3.5 h-3.5" />
                  </button>
                  <button
                    v-if="!project.isDeleted"
                    type="button"
                    class="p-1.5 rounded-lg text-slate-400 hover:text-rose-600"
                    title="移除"
                    @click="removeExtraLink(idx)"
                  >
                    <X class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            </div>

            <!-- 标签管理 -->
            <div>
              <label class="block text-xs font-medium text-slate-500 dark:text-slate-400 mb-1.5">
                标签
              </label>
              <div class="flex flex-wrap items-center gap-1.5">
                <span
                  v-for="(tag, idx) in draft.tags"
                  :key="tag"
                  class="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-300 text-xs"
                >
                  <span>#{{ tag }}</span>
                  <button
                    v-if="!project.isDeleted"
                    type="button"
                    class="hover:text-rose-500"
                    @click="removeTag(idx)"
                  >
                    <X class="w-3 h-3" />
                  </button>
                </span>

                <input
                  v-if="!project.isDeleted"
                  v-model="newTagInput"
                  type="text"
                  placeholder="输入标签回车添加..."
                  class="w-36 px-2 py-0.5 rounded-md border border-dashed border-slate-300 dark:border-slate-700 bg-transparent text-xs focus:outline-none focus:border-indigo-500"
                  @keydown.enter.prevent="addTag()"
                />
              </div>

              <div v-if="!project.isDeleted && suggestedTags.length > 0" class="flex flex-wrap items-center gap-1 mt-1.5">
                <span class="text-[11px] text-slate-400 mr-1">常用标签：</span>
                <button
                  v-for="stag in suggestedTags"
                  :key="stag"
                  type="button"
                  class="px-1.5 py-0.5 rounded text-[11px] bg-slate-100 dark:bg-slate-800 text-slate-500 dark:text-slate-400 hover:text-indigo-600 dark:hover:text-indigo-300"
                  @click="addTag(stag)"
                >
                  + {{ stag }}
                </button>
              </div>
            </div>
          </template>
        </div>

        <!-- Markdown 其他说明 -->
        <div class="flex flex-col flex-1 min-h-[420px]">
          <div class="flex flex-wrap items-center justify-between gap-2 mb-2 px-0.5">
            <span class="text-xs font-semibold text-slate-600 dark:text-slate-300">
              其他说明（Markdown，支持分栏预览、表格、待办、代码块与粘贴截图）
            </span>
            <div class="flex items-center gap-2">
              <button
                v-if="canLocalSync"
                type="button"
                :disabled="syncRunning"
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-indigo-200 dark:border-indigo-800/80 bg-indigo-50/70 dark:bg-indigo-950/50 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-100 dark:hover:bg-indigo-950/80 text-[11px] font-medium disabled:opacity-60 transition-colors"
                title="扫描本地项目目录文档与 Git 动态，结合 MiniMax 增量更新说明"
                @click="triggerProjectSync('manual')"
              >
                <Loader2 v-if="syncRunning" class="w-3 h-3 animate-spin" />
                <Sparkles v-else class="w-3 h-3" />
                <span>{{ syncRunning ? '同步中...' : '同步项目说明' }}</span>
              </button>

              <button
                v-if="!project.isDeleted"
                type="button"
                class="inline-flex items-center gap-1 px-2 py-1 rounded-lg border border-slate-200 dark:border-slate-700 text-[11px] text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
                title="查看并恢复同步前的历史快照"
                @click="openSyncModal('history')"
              >
                <History class="w-3 h-3" />
                <span>历史版本</span>
              </button>

              <span class="text-[11px] text-slate-400">正文约 {{ plainCharCount }} 字</span>
            </div>
          </div>

          <!-- MiniMax 本地项目变更感知提示条 -->
          <div
            v-if="syncRunning"
            class="mb-2.5 px-3.5 py-2 rounded-xl border border-indigo-200 dark:border-indigo-800/80 bg-indigo-50/80 dark:bg-indigo-950/40 flex items-center justify-between gap-3 text-xs"
          >
            <div class="flex items-center gap-2 text-indigo-700 dark:text-indigo-300 min-w-0">
              <Loader2 class="w-3.5 h-3.5 animate-spin shrink-0" />
              <span class="truncate">{{ syncStatusText }}</span>
            </div>
            <button
              type="button"
              class="px-2 py-0.5 rounded-md border border-indigo-300 dark:border-indigo-700 text-[11px] text-indigo-700 dark:text-indigo-200 hover:bg-indigo-100 dark:hover:bg-indigo-900/60 shrink-0"
              @click="cancelProjectSync"
            >
              取消
            </button>
          </div>

          <div
            v-else-if="!project.isDeleted && syncCheck?.draft"
            class="mb-2.5 px-3.5 py-2 rounded-xl border border-emerald-200 dark:border-emerald-800/80 bg-emerald-50/75 dark:bg-emerald-950/35 flex flex-wrap items-center justify-between gap-2 text-xs"
          >
            <div class="flex items-center gap-2 text-emerald-800 dark:text-emerald-200 min-w-0">
              <Sparkles class="w-3.5 h-3.5 shrink-0 text-emerald-600 dark:text-emerald-400" />
              <span class="truncate">
                <strong>待确认同步草稿：</strong>{{ syncCheck.draft.summary }}
                <span v-if="syncCheck.draft.hasConflict" class="text-amber-600 dark:text-amber-300">
                  （正文有新修改，建议对比后应用）
                </span>
              </span>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                class="px-2.5 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white text-[11px] font-medium"
                @click="openSyncModal('draft')"
              >
                查看并应用
              </button>
              <button
                type="button"
                class="px-2 py-1 rounded-lg border border-emerald-200 dark:border-emerald-800 text-[11px] text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100/70 dark:hover:bg-emerald-900/40"
                @click="handleDiscardDraft(true)"
              >
                放弃
              </button>
            </div>
          </div>

          <div
            v-else-if="canLocalSync && syncCheck?.supported && syncCheck?.hasChanges"
            class="mb-2.5 px-3.5 py-2 rounded-xl border border-sky-200 dark:border-sky-800/80 bg-sky-50/75 dark:bg-sky-950/35 flex flex-wrap items-center justify-between gap-2 text-xs"
          >
            <div class="flex items-center gap-2 text-sky-800 dark:text-sky-200 min-w-0">
              <GitBranch class="w-3.5 h-3.5 shrink-0 text-sky-600 dark:text-sky-400" />
              <span class="truncate">
                <template v-if="syncCheck.neverSynced">
                  检测到本地项目（{{ syncCheck.scannedFiles.length }} 个关键文件<template v-if="syncCheck.gitBranch"> · 分支 {{ syncCheck.gitBranch }}</template>），尚未执行过项目同步
                </template>
                <template v-else-if="syncCheck.newCommitsCount > 0">
                  检测到本地项目新增 {{ syncCheck.newCommitsCount }} 条提交<template v-if="syncCheck.recentCommits[0]">（{{ syncCheck.recentCommits[0] }}）</template>
                </template>
                <template v-else>
                  检测到本地项目文档或配置发生变化（{{ syncCheck.scannedFiles.slice(0, 3).join(', ') || '目录结构' }}）
                </template>
              </span>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-sky-600 hover:bg-sky-700 text-white text-[11px] font-medium"
                @click="triggerProjectSync('manual')"
              >
                <RefreshCw class="w-3 h-3" />
                <span>立即同步</span>
              </button>
              <button
                type="button"
                class="px-2 py-1 rounded-lg border border-sky-200 dark:border-sky-800 text-[11px] text-sky-700 dark:text-sky-300 hover:bg-sky-100/70 dark:hover:bg-sky-900/40"
                @click="handleDiscardDraft(true)"
              >
                忽略本次
              </button>
            </div>
          </div>

          <MarkdownEditor
            v-model="draft.notesMd"
            :doc-id="loadedId"
            :editable="!editLocked"
            :project-context="aiProjectContext"
            :has-ai-key="hasAiKey"
            class="flex-1 min-h-[420px]"
            @ai-applied="handleAiApplied"
            @open-settings="emit('open-settings')"
            @notify="emit('notify', $event)"
          />
        </div>
        </div>
      </div>

      <!-- 底部元信息栏 -->
      <footer
        class="h-8 shrink-0 px-6 border-t border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 flex items-center justify-between text-[11px] text-slate-400"
      >
        <span>创建时间：{{ formatFullTime(project.createdAt) }}</span>
        <span>最后更新：{{ formatFullTime(project.updatedAt) }}</span>
      </footer>

      <ProjectSyncModal
        :visible="syncModalVisible"
        :mode="syncModalMode"
        :project-name="draft.name"
        :current-md="draft.notesMd"
        :draft="syncCheck?.draft || null"
        :history="notesHistory"
        :history-loading="historyLoading"
        :busy="syncModalBusy"
        @close="syncModalVisible = false"
        @update:mode="syncModalMode = $event"
        @apply-draft="handleApplyDraft"
        @discard-draft="handleDiscardDraft"
        @resync="syncModalVisible = false; triggerProjectSync('manual')"
        @rollback="handleRollbackHistory"
      />
    </template>
  </main>
</template>
