<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef } from 'vue'
import { Copy, Minus, Square, X } from 'lucide-vue-next'
import type {
  AppSettings,
  DashboardData,
  ProjectFilter,
  ProjectRecord,
  ProjectStats,
  ProjectStatus,
  UpdateState
} from '../shared/types'
import ConfirmModal from './components/ConfirmModal.vue'
import DashboardView from './components/DashboardView.vue'
import ProjectDetail from './components/ProjectDetail.vue'
import ProjectList from './components/ProjectList.vue'
import Sidebar from './components/Sidebar.vue'
import UpdateBanner from './components/UpdateBanner.vue'

const SettingsModal = defineAsyncComponent(() => import('./components/SettingsModal.vue'))
import { useTheme } from './composables/useTheme'
import { useToast } from './composables/useToast'

const { themeMode, isDark, initTheme, setTheme, toggleQuickTheme } = useTheme()
const { toasts, showToast } = useToast()

const filter = reactive<ProjectFilter>({
  scope: 'all',
  status: 'all',
  tag: '',
  keyword: '',
  sortBy: 'updatedAt'
})

const viewMode = ref<'dashboard' | 'workspace'>('dashboard')
const dashboardData = ref<DashboardData | null>(null)
const dashboardLoading = ref(false)
const projects = shallowRef<ProjectRecord[]>([])
const selectedId = ref<string | null>(null)
const selectedProject = ref<ProjectRecord | null>(null)
const loading = ref(false)
const focusMode = ref(false)
const showSettings = ref(false)
const settings = ref<AppSettings | null>(null)
const updateState = ref<UpdateState | null>(null)
const updateBannerDismissed = ref(false)
const isMaximized = ref(false)
const isMacClient =
  typeof navigator !== 'undefined' && /Mac/i.test(navigator.platform || navigator.userAgent)
let lastAlertedUpdateVer = ''
let stopUpdateListener: (() => void) | null = null
let stopWindowMaxListener: (() => void) | null = null
let stopWindowCloseListener: (() => void) | null = null
let isClosingWindow = false

const isUpdateBannerVisible = computed(() => {
  const s = updateState.value
  if (!s) return false
  if (s.status === 'downloading' || s.status === 'applying' || s.status === 'downloaded') {
    return true
  }
  if (s.status === 'available' && s.latestVersion) {
    if (updateBannerDismissed.value) return false
    if (s.ignoredVersion && s.ignoredVersion === s.latestVersion) return false
    return true
  }
  return false
})

const stats = ref<ProjectStats>({
  all: 0,
  pinned: 0,
  work: 0,
  personal: 0,
  trash: 0,
  byStatus: { active: 0, maintaining: 0, paused: 0, archived: 0 },
  tags: []
})

const projectListRef = ref<InstanceType<typeof ProjectList> | null>(null)
const projectDetailRef = ref<InstanceType<typeof ProjectDetail> | null>(null)

const confirmState = reactive<{
  visible: boolean
  title: string
  message: string
  confirmText: string
  danger: boolean
  action: (() => Promise<void>) | null
}>({
  visible: false,
  title: '',
  message: '',
  confirmText: '确认',
  danger: false,
  action: null
})

const availableTags = computed(() => stats.value.tags.map((t) => t.name))

async function refreshDashboard(): Promise<void> {
  dashboardLoading.value = true
  try {
    dashboardData.value = await window.vaultApi.getDashboardData()
  } finally {
    dashboardLoading.value = false
  }
}

async function loadSelectedDetail(id: string | null): Promise<void> {
  if (!id) {
    selectedId.value = null
    selectedProject.value = null
    return
  }
  selectedId.value = id
  const detail = await window.vaultApi.getProject(id)
  if (selectedId.value === id) {
    selectedProject.value = detail
  }
}

async function loadAll(preferredId?: string | null): Promise<void> {
  loading.value = true
  try {
    const needDash = viewMode.value === 'dashboard'
    const [list, st, dash] = await Promise.all([
      window.vaultApi.listProjects({ ...filter }),
      window.vaultApi.getStats(),
      needDash ? window.vaultApi.getDashboardData() : Promise.resolve(dashboardData.value)
    ])
    projects.value = list
    stats.value = st
    if (needDash && dash) {
      dashboardData.value = dash
    }

    const targetId = preferredId !== undefined ? preferredId : selectedId.value
    const matched = targetId ? list.find((p) => p.id === targetId) : undefined
    const nextId = matched ? matched.id : list[0]?.id ?? null
    await loadSelectedDetail(nextId)
  } finally {
    loading.value = false
  }
}

async function selectDashboard(): Promise<void> {
  await projectDetailRef.value?.flushSave()
  focusMode.value = false
  viewMode.value = 'dashboard'
  void refreshDashboard()
}

async function selectScope(scope: ProjectFilter['scope']): Promise<void> {
  await projectDetailRef.value?.flushSave()
  viewMode.value = 'workspace'
  filter.scope = scope
  if (scope === 'trash') {
    filter.status = 'all'
    filter.tag = ''
  } else if (scope === 'all') {
    filter.status = 'all'
    filter.tag = ''
  }
  await loadAll(null)
}

async function selectStatus(status: ProjectStatus | 'all'): Promise<void> {
  await projectDetailRef.value?.flushSave()
  viewMode.value = 'workspace'
  if (filter.scope === 'trash') filter.scope = 'all'
  filter.status = status
  await loadAll(null)
}

async function selectTag(tag: string): Promise<void> {
  await projectDetailRef.value?.flushSave()
  viewMode.value = 'workspace'
  if (filter.scope === 'trash') filter.scope = 'all'
  filter.tag = tag
  await loadAll(null)
}

async function openProjectFromDashboard(id: string): Promise<void> {
  filter.scope = 'all'
  filter.status = 'all'
  filter.tag = ''
  filter.keyword = ''
  viewMode.value = 'workspace'
  await loadAll(id)
}

async function openLocationFromDashboard(target: string): Promise<void> {
  const res = await window.vaultApi.openLocation(target)
  if (!res.ok) {
    showToast(res.message || '无法打开位置', 'error')
  }
}

let searchDebounce: number | null = null
function onKeywordChange(kw: string): void {
  filter.keyword = kw
  if (searchDebounce) window.clearTimeout(searchDebounce)
  searchDebounce = window.setTimeout(() => {
    void loadAll()
  }, 150)
}

function onSortByChange(sortBy: 'updatedAt' | 'createdAt' | 'name'): void {
  filter.sortBy = sortBy
  void loadAll()
}

async function selectProject(id: string): Promise<void> {
  if (selectedId.value === id && selectedProject.value?.id === id) return
  await projectDetailRef.value?.flushSave()
  await loadSelectedDetail(id)
}

async function createProject(): Promise<void> {
  await projectDetailRef.value?.flushSave()
  viewMode.value = 'workspace'
  if (filter.scope === 'trash') {
    filter.scope = 'all'
    filter.status = 'all'
    filter.tag = ''
  }
  const initialType = filter.scope === 'personal' ? 'personal' : 'work'
  const created = await window.vaultApi.createProject({
    name: '新建项目档案',
    type: initialType,
    status: 'active'
  })
  await loadAll(created.id)
  showToast('已创建新档案', 'success')
}

async function onProjectSaved(updated: ProjectRecord): Promise<void> {
  const lightItem: ProjectRecord = { ...updated, notesHtml: '', notesMd: '', notesText: '' }
  const idx = projects.value.findIndex((p) => p.id === updated.id)
  if (idx >= 0) {
    const next = projects.value.slice()
    next[idx] = lightItem
    projects.value = next
  }
  if (selectedProject.value?.id === updated.id) {
    selectedProject.value = updated
  }
  stats.value = await window.vaultApi.getStats()
}

async function togglePin(id: string): Promise<void> {
  const updated = await window.vaultApi.togglePin(id)
  await loadAll(updated.id)
  showToast(updated.isPinned ? '已置顶项目' : '已取消置顶', 'info')
}

async function softDelete(id: string): Promise<void> {
  await window.vaultApi.softDeleteProject(id)
  await loadAll(null)
  showToast('已移入回收站，可随时恢复', 'info')
}

async function restoreProject(id: string): Promise<void> {
  await window.vaultApi.restoreProject(id)
  await loadAll(null)
  showToast('档案已恢复', 'success')
}

function requestHardDelete(id: string): void {
  confirmState.visible = true
  confirmState.title = '彻底删除项目档案'
  confirmState.message = '彻底删除后该档案将无法恢复，确定要继续吗？'
  confirmState.confirmText = '彻底删除'
  confirmState.danger = true
  confirmState.action = async () => {
    await window.vaultApi.hardDeleteProject(id)
    await loadAll(null)
    showToast('已彻底删除', 'info')
  }
}

function requestEmptyTrash(): void {
  confirmState.visible = true
  confirmState.title = '清空回收站'
  confirmState.message = `确定永久删除回收站中的全部 ${stats.value.trash} 条项目档案吗？此操作不可撤销。`
  confirmState.confirmText = '确认清空'
  confirmState.danger = true
  confirmState.action = async () => {
    const count = await window.vaultApi.emptyTrash()
    await loadAll(null)
    showToast(`已清空回收站（共 ${count} 条）`, 'info')
  }
}

function requestImportConfirm(callback: () => Promise<void>): void {
  confirmState.visible = true
  confirmState.title = '确认导入备份包'
  confirmState.message =
    '导入备份包将替换当前档案库数据（系统会自动先将当前数据库备份为 .bak 文件）。确定继续选择备份文件吗？'
  confirmState.confirmText = '选择备份文件'
  confirmState.danger = false
  confirmState.action = callback
}

async function runConfirmAction(): Promise<void> {
  const fn = confirmState.action
  confirmState.visible = false
  confirmState.action = null
  if (fn) await fn()
}

function handleGlobalKeydown(e: KeyboardEvent): void {
  if (!(e.ctrlKey || e.metaKey)) return
  const key = e.key.toLowerCase()
  if (key === 'n') {
    e.preventDefault()
    void createProject()
  } else if (key === 'k') {
    e.preventDefault()
    if (focusMode.value) focusMode.value = false
    if (viewMode.value !== 'workspace') {
      viewMode.value = 'workspace'
      if (projects.value.length === 0) {
        void loadAll()
      }
      void nextTick(() => {
        projectListRef.value?.focusSearch()
      })
    } else {
      projectListRef.value?.focusSearch()
    }
  } else if (key === 's') {
    e.preventDefault()
    void projectDetailRef.value?.flushSave().then(() => {
      showToast('已保存', 'success', 1500)
    })
  }
}

function handleBeforeUnload(): void {
  void projectDetailRef.value?.flushSave()
}

async function handleBannerUpdateNow(): Promise<void> {
  const res = await window.vaultApi.downloadUpdate()
  if (!res.ok && res.message) {
    showToast(res.message, 'error')
  }
}

async function handleBannerInstallNow(): Promise<void> {
  const res = await window.vaultApi.installUpdate()
  if (!res.ok && res.message) {
    showToast(res.message, 'error')
  }
}

async function handleBannerIgnore(version: string): Promise<void> {
  updateState.value = await window.vaultApi.ignoreUpdateVersion(version)
  showToast(`已忽略版本 v${version}，后续可在设置中恢复提示`, 'info')
}

async function handleBannerOpenRelease(): Promise<void> {
  await window.vaultApi.openReleasePage(updateState.value?.releaseUrl)
}

async function handleManualCheckUpdates(): Promise<void> {
  const current = updateState.value
  if (current && current.status === 'downloaded') {
    if (current.ignoredVersion && current.ignoredVersion === current.latestVersion) {
      updateState.value = await window.vaultApi.clearIgnoredUpdateVersion()
    }
    updateBannerDismissed.value = false
    return
  }
  if (current && current.status === 'available') {
    if (current.ignoredVersion && current.ignoredVersion === current.latestVersion) {
      updateState.value = await window.vaultApi.clearIgnoredUpdateVersion()
    }
    updateBannerDismissed.value = false
  }

  const res = await window.vaultApi.checkForUpdates()
  if (!res.ok) {
    showToast(res.message || '检查更新失败，请检查网络连接', 'error')
    return
  }
  const next = res.data
  if (!next) return
  if (next.status === 'available' || next.status === 'downloaded') {
    if (next.ignoredVersion && next.ignoredVersion === next.latestVersion) {
      updateState.value = await window.vaultApi.clearIgnoredUpdateVersion()
    }
    updateBannerDismissed.value = false
  } else if (next.status === 'not-available') {
    showToast(`当前已是最新版本 v${next.currentVersion}`, 'success')
  }
}

async function handleMinimize(): Promise<void> {
  await window.vaultApi.minimizeWindow?.()
}

async function handleToggleMaximize(): Promise<void> {
  const next = await window.vaultApi.toggleMaximizeWindow?.()
  if (typeof next === 'boolean') {
    isMaximized.value = next
  }
}

async function performSafeClose(): Promise<void> {
  if (isClosingWindow) return
  isClosingWindow = true
  try {
    await projectDetailRef.value?.flushSave()
  } catch {
    // 忽略落盘异常，确保用户始终可以关闭窗口
  }
  if (window.vaultApi.confirmCloseWindow) {
    await window.vaultApi.confirmCloseWindow()
  } else {
    await window.vaultApi.closeWindow?.()
  }
}

function handleCloseWindow(): void {
  void performSafeClose()
}

onMounted(async () => {
  const [loadedSettings, initialUpdate, maxState] = await Promise.all([
    window.vaultApi.getSettings(),
    window.vaultApi.getUpdateState(),
    window.vaultApi.isWindowMaximized?.() ?? Promise.resolve(false)
  ])
  settings.value = loadedSettings
  updateState.value = initialUpdate
  isMaximized.value = Boolean(maxState)
  initTheme(loadedSettings.theme)

  // 主题就绪并完成首帧绘制后显示主窗口并上报热更启动心跳
  await nextTick()
  void window.vaultApi.showWindow?.()
  void window.vaultApi.confirmHotUpdateBoot?.()

  stopWindowMaxListener =
    window.vaultApi.onWindowMaximizedChange?.((next) => {
      isMaximized.value = next
    }) ?? null

  stopWindowCloseListener =
    window.vaultApi.onWindowCloseRequested?.(() => {
      void performSafeClose()
    }) ?? null

  stopUpdateListener = window.vaultApi.onUpdateState((next) => {
    updateState.value = next
    if (next.status === 'available' && next.latestVersion && lastAlertedUpdateVer !== next.latestVersion) {
      lastAlertedUpdateVer = next.latestVersion
      updateBannerDismissed.value = false
    }
  })

  // 默认首屏为数据总览大屏，仅加载统计与大屏聚合数据，进入工作台后再按需拉取项目列表
  const [st, dash] = await Promise.all([
    window.vaultApi.getStats(),
    window.vaultApi.getDashboardData()
  ])
  stats.value = st
  dashboardData.value = dash

  window.addEventListener('keydown', handleGlobalKeydown)
  window.addEventListener('beforeunload', handleBeforeUnload)
})

onBeforeUnmount(() => {
  stopUpdateListener?.()
  stopWindowMaxListener?.()
  stopWindowCloseListener?.()
  window.removeEventListener('keydown', handleGlobalKeydown)
  window.removeEventListener('beforeunload', handleBeforeUnload)
})
</script>

<template>
  <div class="h-screen w-screen flex flex-col overflow-hidden bg-slate-50 dark:bg-slate-950 text-slate-900 dark:text-slate-100">
    <!-- 无边框一体化拖拽顶栏 -->
    <header
      data-tauri-drag-region
      class="app-drag h-9 shrink-0 flex items-center justify-between border-b border-slate-200/70 dark:border-slate-800/80 bg-slate-50 dark:bg-slate-950 select-none"
      :class="
        updateState?.platform === 'darwin' || isMacClient
          ? 'pl-[76px] pr-4'
          : 'pl-3.5 pr-0'
      "
      @dblclick="handleToggleMaximize"
    >
      <div data-tauri-drag-region class="flex items-center gap-2 min-w-0 pointer-events-none">
        <span class="text-xs font-semibold tracking-tight text-slate-700 dark:text-slate-200 truncate">
          项目档案库
        </span>
        <span
          class="px-1.5 py-0.5 rounded text-[10px] font-mono bg-slate-200/70 dark:bg-slate-800 text-slate-500 dark:text-slate-400"
        >
          v{{ updateState?.currentVersion || '2.0.0' }}
        </span>
      </div>

      <!-- Windows / Linux 自绘最小化/最大化/关闭按钮 -->
      <div
        v-if="!(updateState?.platform === 'darwin' || isMacClient)"
        class="app-no-drag flex items-stretch h-full shrink-0"
      >
        <button
          type="button"
          title="最小化"
          class="w-11 h-full flex items-center justify-center text-slate-500 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-slate-800 transition-colors"
          @click="handleMinimize"
        >
          <Minus class="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          :title="isMaximized ? '还原窗口' : '最大化'"
          class="w-11 h-full flex items-center justify-center text-slate-500 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-slate-800 transition-colors"
          @click="handleToggleMaximize"
        >
          <Copy v-if="isMaximized" class="w-3 h-3" />
          <Square v-else class="w-3 h-3" />
        </button>
        <button
          type="button"
          title="关闭"
          class="w-11 h-full flex items-center justify-center text-slate-500 dark:text-slate-300 hover:bg-rose-600 hover:text-white transition-colors"
          @click="handleCloseWindow"
        >
          <X class="w-3.5 h-3.5" />
        </button>
      </div>
    </header>

    <div class="flex-1 min-h-0 flex overflow-hidden">
      <!-- 左栏导航 -->
      <Sidebar
        v-show="!focusMode"
        :stats="stats"
        :filter="filter"
        :is-dark="isDark"
        :view-mode="viewMode"
        @create="createProject"
        @select-dashboard="selectDashboard"
        @select-scope="selectScope"
        @select-status="selectStatus"
        @select-tag="selectTag"
        @open-settings="showSettings = true"
        @toggle-theme="toggleQuickTheme"
      />

      <!-- 数据总览大屏模式 -->
      <DashboardView
        v-if="viewMode === 'dashboard'"
        :data="dashboardData"
        :loading="dashboardLoading"
        :update-state="updateState"
        @refresh="refreshDashboard"
        @check-updates="handleManualCheckUpdates"
        @create="createProject"
        @enter-workspace="selectScope('all')"
        @open-project="openProjectFromDashboard"
        @filter-scope="selectScope"
        @filter-status="selectStatus"
        @filter-tag="selectTag"
        @open-location="openLocationFromDashboard"
      />

      <!-- 三栏档案管理与编辑模式 -->
      <template v-else>
        <!-- 中栏列表 -->
        <ProjectList
          v-show="!focusMode"
          ref="projectListRef"
          :projects="projects"
          :selected-id="selectedId"
          :filter="filter"
          :loading="loading"
          @select="selectProject"
          @update:keyword="onKeywordChange"
          @update:sort-by="onSortByChange"
          @create="createProject"
          @empty-trash="requestEmptyTrash"
        />

        <!-- 右栏详情与富文本编辑器 -->
        <ProjectDetail
          ref="projectDetailRef"
          :project="selectedProject"
          :available-tags="availableTags"
          :focus-mode="focusMode"
          :has-ai-key="Boolean(settings?.ai?.hasApiKey)"
          :ai-sync-config="settings?.aiSync"
          @saved="onProjectSaved"
          @toggle-pin="togglePin"
          @soft-delete="softDelete"
          @restore="restoreProject"
          @hard-delete="requestHardDelete"
          @toggle-focus="focusMode = !focusMode"
          @open-settings="showSettings = true"
          @notify="showToast($event.message, $event.type)"
        />
      </template>
    </div>

    <!-- 设置与备份弹窗 -->
    <SettingsModal
      v-if="showSettings"
      :visible="showSettings"
      :settings="settings"
      :theme-mode="themeMode"
      :update-state="updateState"
      @close="showSettings = false"
      @change-theme="setTheme"
      @settings-updated="settings = $event"
      @data-changed="loadAll(null)"
      @notify="showToast($event.message, $event.type)"
      @request-import-confirm="requestImportConfirm"
    />

    <!-- 二次确认弹窗 -->
    <ConfirmModal
      :visible="confirmState.visible"
      :title="confirmState.title"
      :message="confirmState.message"
      :confirm-text="confirmState.confirmText"
      :danger="confirmState.danger"
      @confirm="runConfirmAction"
      @cancel="confirmState.visible = false"
    />

    <!-- 右下角悬浮一键更新卡片 -->
    <UpdateBanner
      :update-state="updateState"
      :dismissed-for-session="updateBannerDismissed"
      @dismiss="updateBannerDismissed = true"
      @update-now="handleBannerUpdateNow"
      @install-now="handleBannerInstallNow"
      @ignore-version="handleBannerIgnore"
      @open-release="handleBannerOpenRelease"
    />

    <!-- 全局轻提示 -->
    <div
      class="fixed right-5 z-50 flex flex-col gap-2 pointer-events-none"
      :class="isUpdateBannerVisible ? 'top-4' : 'bottom-4'"
    >
      <div
        v-for="t in toasts"
        :key="t.id"
        class="px-3.5 py-2 rounded-lg shadow-lg text-xs font-medium border backdrop-blur-sm max-w-sm"
        :class="
          t.type === 'error'
            ? 'bg-rose-600 text-white border-rose-500'
            : t.type === 'success'
              ? 'bg-emerald-600 text-white border-emerald-500'
              : 'bg-slate-800 text-white border-slate-700'
        "
      >
        {{ t.message }}
      </div>
    </div>
  </div>
</template>
