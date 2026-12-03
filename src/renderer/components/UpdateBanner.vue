<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Sparkles, X } from 'lucide-vue-next'
import type { UpdateState } from '../../shared/types'

const props = defineProps<{
  updateState: UpdateState | null
  dismissedForSession: boolean
}>()

const emit = defineEmits<{
  (e: 'dismiss'): void
  (e: 'update-now'): void
  (e: 'install-now'): void
  (e: 'ignore-version', version: string): void
  (e: 'open-release'): void
}>()

const elapsedSeconds = ref(0)
let elapsedTimer: number | null = null

const isBusy = computed(
  () => props.updateState?.status === 'downloading' || props.updateState?.status === 'applying'
)

const isVisible = computed(() => {
  const s = props.updateState
  if (!s) return false
  if (s.status === 'downloading' || s.status === 'applying' || s.status === 'downloaded') {
    return true
  }
  if (s.status === 'available' && s.latestVersion) {
    if (props.dismissedForSession) return false
    if (s.ignoredVersion && s.ignoredVersion === s.latestVersion) return false
    return true
  }
  return false
})

watch(
  isBusy,
  (busy) => {
    if (busy) {
      elapsedSeconds.value = 0
      if (elapsedTimer) window.clearInterval(elapsedTimer)
      elapsedTimer = window.setInterval(() => {
        elapsedSeconds.value += 1
      }, 1000)
    } else if (elapsedTimer) {
      window.clearInterval(elapsedTimer)
      elapsedTimer = null
    }
  },
  { immediate: true }
)

onBeforeUnmount(() => {
  if (elapsedTimer) {
    window.clearInterval(elapsedTimer)
    elapsedTimer = null
  }
})

const trackBadge = computed(() => {
  const s = props.updateState
  if (!s) return ''
  if (s.updateMode === 'hot') {
    if (s.hotAssetSize > 0) {
      const kb = Math.max(1, Math.round(s.hotAssetSize / 1024))
      return kb >= 1024 ? `热更新 · ${(kb / 1024).toFixed(1)} MB` : `热更新 · ${kb} KB`
    }
    return '轻量热更新'
  }
  if (s.canAutoInstall && s.total > 0) {
    const mb = (s.total / 1024 / 1024).toFixed(1)
    return `安装包 · ${mb} MB`
  }
  return s.canAutoInstall ? '应用内安装包' : '完整安装包'
})

const formattedNotes = computed(() => {
  const raw = props.updateState?.releaseNotes || ''
  if (!raw) return '包含新功能改进与问题修复，建议升级到最新版本以获得最佳体验。'
  return raw
    .replace(/^##\s*项目档案库\s+v?[^\r\n]+\s*/i, '')
    .replace(/^###\s*/gm, '')
    .replace(/\*\*(.+?)\*\*/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/^\s{2,}-\s+/gm, '  ◦ ')
    .replace(/^-\s+/gm, '• ')
    .trim()
})

const primaryActionLabel = computed(() => {
  const s = props.updateState
  if (!s) return '立即更新'
  if (s.status === 'downloading' || s.status === 'applying') {
    return s.updateMode === 'full' ? `正在下载 (${s.progress}%)` : '正在同步更新...'
  }
  if (s.status === 'downloaded') {
    return s.platform === 'darwin' ? '打开安装镜像' : '立即重启并更新'
  }
  if (s.updateMode === 'hot') return '一键热更新'
  if (s.canAutoInstall) return '一键下载更新'
  return '前往下载安装包'
})

function handlePrimaryClick(): void {
  const s = props.updateState
  if (!s || isBusy.value) return
  if (s.status === 'downloaded') {
    emit('install-now')
  } else {
    emit('update-now')
  }
}
</script>

<template>
  <transition
    enter-active-class="transition duration-200 ease-out"
    enter-from-class="translate-y-3 opacity-0 scale-95"
    enter-to-class="translate-y-0 opacity-100 scale-100"
    leave-active-class="transition duration-150 ease-in"
    leave-from-class="translate-y-0 opacity-100 scale-100"
    leave-to-class="translate-y-2 opacity-0 scale-95"
  >
    <aside
      v-if="isVisible && updateState"
      class="fixed bottom-4 right-5 z-40 w-[360px] max-w-[calc(100vw-2.5rem)] rounded-2xl border border-slate-200/90 dark:border-slate-700/80 bg-white/95 dark:bg-slate-900/95 shadow-2xl backdrop-blur-md p-4 text-slate-800 dark:text-slate-100"
    >
      <!-- 标题栏 -->
      <div class="flex items-start justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0 flex-wrap">
          <Sparkles class="w-4 h-4 text-amber-500 shrink-0" />
          <span class="text-sm font-semibold tracking-tight">项目档案库有新版本</span>
          <span
            class="px-2 py-0.5 rounded-full text-[11px] font-mono font-semibold bg-indigo-50 text-indigo-600 dark:bg-indigo-500/20 dark:text-indigo-300"
          >
            v{{ updateState.latestVersion }}
          </span>
          <span
            v-if="trackBadge"
            class="px-1.5 py-0.5 rounded text-[10px] font-medium"
            :class="
              updateState.updateMode === 'hot'
                ? 'bg-emerald-50 text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300'
                : 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300'
            "
          >
            {{ trackBadge }}
          </span>
        </div>

        <button
          v-if="!isBusy"
          type="button"
          title="暂时关闭"
          class="p-1 -mr-1 -mt-1 rounded-lg text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="emit('dismiss')"
        >
          <X class="w-4 h-4" />
        </button>
      </div>

      <!-- 版本对比 -->
      <div class="mt-1.5 text-xs text-slate-500 dark:text-slate-400 font-mono">
        当前版本 v{{ updateState.currentVersion }} → 最新版本 v{{ updateState.latestVersion }}
      </div>

      <!-- 更新日志内容 -->
      <div
        class="mt-2.5 max-h-36 overflow-y-auto pr-1 text-xs leading-relaxed text-slate-600 dark:text-slate-300 whitespace-pre-wrap"
      >
        {{ formattedNotes }}
      </div>

      <!-- 实时拉取与同步状态条 -->
      <div
        v-if="isBusy || updateState.status === 'downloaded'"
        class="mt-3 rounded-xl px-3 py-2 bg-slate-100/90 dark:bg-slate-800/80 border border-slate-200/80 dark:border-slate-700/70 space-y-1.5"
      >
        <div class="flex items-center gap-2 text-xs text-slate-700 dark:text-slate-200">
          <span
            class="w-2 h-2 rounded-full shrink-0"
            :class="
              updateState.status === 'downloaded'
                ? 'bg-emerald-500'
                : 'bg-indigo-500 animate-pulse'
            "
          />
          <span class="truncate">
            <template v-if="updateState.status === 'downloaded'">
              更新包已就绪，点击下方按钮重启即可完成升级
            </template>
            <template v-else-if="updateState.status === 'applying'">
              正在校验 SHA-256 并热部署界面（已用时 {{ elapsedSeconds }}s）...
            </template>
            <template v-else-if="updateState.updateMode === 'full'">
              {{ updateState.message || `正在从 GitHub 下载安装包（已用时 ${elapsedSeconds}s）...` }}
            </template>
            <template v-else>
              正在从 GitHub 拉取并同步安装（已用时 {{ elapsedSeconds }}s）...
            </template>
          </span>
        </div>
        <div
          v-if="isBusy"
          class="w-full h-1.5 rounded-full bg-slate-200 dark:bg-slate-700 overflow-hidden"
        >
          <div
            class="h-full bg-gradient-to-r from-indigo-500 via-purple-500 to-emerald-500 transition-all duration-200"
            :style="{ width: `${Math.max(8, updateState.progress)}%` }"
          />
        </div>
      </div>

      <!-- 双按钮操作栏 -->
      <div class="mt-3.5 grid grid-cols-2 gap-2.5">
        <button
          type="button"
          :disabled="isBusy"
          class="h-9 px-3 rounded-xl text-xs font-semibold text-white shadow-sm transition-all disabled:opacity-75 bg-gradient-to-r from-indigo-600 via-violet-600 to-amber-500 hover:brightness-105 active:scale-[0.99]"
          @click="handlePrimaryClick"
        >
          {{ primaryActionLabel }}
        </button>

        <button
          type="button"
          :disabled="isBusy"
          class="h-9 px-3 rounded-xl text-xs font-medium border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/90 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
          @click="emit('ignore-version', updateState.latestVersion)"
        >
          忽略此版本
        </button>
      </div>

      <!-- 底部兜底提示 -->
      <p class="mt-2.5 text-[11px] leading-relaxed text-slate-400 dark:text-slate-500">
        如果无法热更新，可前往
        <button
          type="button"
          class="text-indigo-500 hover:underline font-medium"
          @click="emit('open-release')"
        >
          GitHub Releases
        </button>
        手动下载安装包更新。
      </p>
    </aside>
  </transition>
</template>
