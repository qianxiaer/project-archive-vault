<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  AlertTriangle,
  Check,
  Code2,
  Columns2,
  Eye,
  FileCode2,
  GitCompare,
  History,
  Link2,
  Loader2,
  Maximize2,
  Minimize2,
  RefreshCw,
  RotateCcw,
  Sparkles,
  Trash2,
  X
} from 'lucide-vue-next'
import type { ProjectNotesHistoryItem, ProjectSyncDraft } from '../../shared/types'
import { renderSafeMarkdownPreview } from '../utils/markdownPreview'
import { computeRichMarkdownDiff } from '../utils/richDiff'
import { buildSplitDiffRows, computeLineDiff, type DiffLine } from '../utils/textDiff'

const props = defineProps<{
  visible: boolean
  mode: 'draft' | 'history'
  projectName: string
  currentMd: string
  draft: ProjectSyncDraft | null
  history: ProjectNotesHistoryItem[]
  historyLoading?: boolean
  busy?: boolean
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'update:mode', mode: 'draft' | 'history'): void
  (e: 'apply-draft', forceOverwrite: boolean): void
  (e: 'discard-draft', ignoreCurrentChange: boolean): void
  (e: 'resync'): void
  (e: 'rollback', historyId: string): void
}>()

type DraftViewTab = 'diff' | 'compare' | 'preview' | 'source'

const draftViewTab = ref<DraftViewTab>('diff')
const diffLayout = ref<'rich' | 'unified' | 'split'>('rich')
const diffShowFull = ref(false)
const syncCompareScroll = ref(true)
const isExpanded = ref(false)
const selectedHistoryId = ref<string>('')
const confirmForceOverwrite = ref(false)

const compareLeftRef = ref<HTMLElement | null>(null)
const compareRightRef = ref<HTMLElement | null>(null)
let isSyncingScroll = false

watch(
  () => props.visible,
  (vis) => {
    if (vis) {
      confirmForceOverwrite.value = false
      diffShowFull.value = false
      if (props.mode === 'draft') {
        draftViewTab.value = (props.currentMd || '').trim() ? 'diff' : 'preview'
      }
    }
  }
)

watch(
  () => [props.visible, props.mode, props.history],
  () => {
    confirmForceOverwrite.value = false
    if (props.visible && props.history.length > 0) {
      if (!props.history.some((h) => h.id === selectedHistoryId.value)) {
        selectedHistoryId.value = props.history[0].id
      }
    }
  },
  { immediate: true }
)

const modalSizeClass = computed(() => {
  if (isExpanded.value) {
    return 'w-[98vw] h-[94vh] max-w-none'
  }
  if (props.mode === 'draft' && (draftViewTab.value === 'diff' || draftViewTab.value === 'compare')) {
    return 'w-[95vw] max-w-[1440px] h-[88vh]'
  }
  return 'w-[90vw] max-w-5xl h-[86vh]'
})

const diffResult = computed(() => {
  if (!props.draft) {
    return computeLineDiff('', '', 3)
  }
  return computeLineDiff(props.currentMd || '', props.draft.markdown || '', 3)
})

const richDiff = computed(() => {
  if (!props.draft) {
    return computeRichMarkdownDiff('', '')
  }
  return computeRichMarkdownDiff(props.currentMd || '', props.draft.markdown || '')
})

function handleRichDiffClick(event: MouseEvent): void {
  const target = event.target as HTMLElement | null
  if (target?.closest('[data-rich-expand]')) {
    diffShowFull.value = true
  }
}

const splitFullRows = computed(() => buildSplitDiffRows(diffResult.value.allLines))

const splitHunkGroups = computed(() =>
  diffResult.value.hunks.map((hunk) => ({
    ...hunk,
    rows: buildSplitDiffRows(hunk.lines)
  }))
)

const visibleScannedFiles = computed(() => props.draft?.scannedFiles.slice(0, 6) ?? [])
const extraScannedCount = computed(() =>
  Math.max(0, (props.draft?.scannedFiles.length ?? 0) - 6)
)

const draftPreviewHtml = computed(() =>
  props.draft ? renderSafeMarkdownPreview(props.draft.markdown) : ''
)

const currentPreviewHtml = computed(() => renderSafeMarkdownPreview(props.currentMd || ''))

const selectedHistoryItem = computed<ProjectNotesHistoryItem | null>(
  () => props.history.find((h) => h.id === selectedHistoryId.value) || props.history[0] || null
)

const selectedHistoryHtml = computed(() =>
  selectedHistoryItem.value ? renderSafeMarkdownPreview(selectedHistoryItem.value.notesMd) : ''
)

function handleCompareScroll(side: 'left' | 'right'): void {
  if (!syncCompareScroll.value || isSyncingScroll) return
  const src = side === 'left' ? compareLeftRef.value : compareRightRef.value
  const dst = side === 'left' ? compareRightRef.value : compareLeftRef.value
  if (!src || !dst) return

  const maxSrc = src.scrollHeight - src.clientHeight
  const maxDst = dst.scrollHeight - dst.clientHeight
  if (maxSrc <= 0 || maxDst <= 0) return

  isSyncingScroll = true
  const ratio = src.scrollTop / maxSrc
  dst.scrollTop = ratio * maxDst
  window.requestAnimationFrame(() => {
    isSyncingScroll = false
  })
}

function lineSign(kind: DiffLine['kind']): string {
  if (kind === 'insert') return '+'
  if (kind === 'delete') return '-'
  return ' '
}

function formatTime(iso?: string): string {
  if (!iso) return ''
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleString('zh-CN', { hour12: false })
}

function sourceLabel(src: string): string {
  if (src === 'before_rollback') return '回滚前备份'
  if (src === 'ai_sync') return '同步前备份'
  return '历史快照'
}

function handleApplyClick(): void {
  if (props.draft?.hasConflict && !confirmForceOverwrite.value) {
    confirmForceOverwrite.value = true
    return
  }
  emit('apply-draft', Boolean(props.draft?.hasConflict))
}
</script>

<template>
  <div
    v-if="visible"
    class="fixed inset-0 z-40 flex items-center justify-center bg-slate-900/55 backdrop-blur-[1px] p-3"
    @click.self="emit('close')"
  >
    <div
      class="rounded-2xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 shadow-2xl flex flex-col overflow-hidden transition-[width,height] duration-150"
      :class="modalSizeClass"
    >
      <!-- 顶部栏 -->
      <div
        class="px-5 py-3 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3 shrink-0"
      >
        <div class="flex items-center gap-3 min-w-0">
          <div
            class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0"
            :class="
              mode === 'draft'
                ? 'bg-indigo-100 text-indigo-600 dark:bg-indigo-950/70 dark:text-indigo-300'
                : 'bg-amber-100 text-amber-600 dark:bg-amber-950/70 dark:text-amber-300'
            "
          >
            <Sparkles v-if="mode === 'draft'" class="w-4 h-4" />
            <History v-else class="w-4 h-4" />
          </div>
          <div class="min-w-0">
            <h2 class="text-sm font-bold text-slate-900 dark:text-slate-100 truncate">
              {{ projectName || '未命名项目' }} ·
              {{ mode === 'draft' ? '项目同步草稿审阅' : '其他说明历史快照（最近 5 版）' }}
            </h2>
            <p class="text-[11px] text-slate-500 dark:text-slate-400 truncate">
              <template v-if="mode === 'draft' && draft">
                {{ draft.summary }} · 生成于 {{ formatTime(draft.createdAt) }}
              </template>
              <template v-else>
                每次自动/确认应用项目同步前均会自动备份原正文，支持随时一键恢复
              </template>
            </p>
          </div>
        </div>

        <div class="flex items-center gap-1.5 shrink-0">
          <div
            class="inline-flex rounded-lg p-0.5 bg-slate-100 dark:bg-slate-800 border border-slate-200/70 dark:border-slate-700 text-xs"
          >
            <button
              v-if="draft"
              type="button"
              class="px-2.5 py-1 rounded-md transition-colors"
              :class="
                mode === 'draft'
                  ? 'bg-white dark:bg-slate-700 text-indigo-600 dark:text-indigo-300 font-medium shadow-sm'
                  : 'text-slate-500 hover:text-slate-800 dark:hover:text-slate-200'
              "
              @click="emit('update:mode', 'draft')"
            >
              待确认草稿
            </button>
            <button
              type="button"
              class="px-2.5 py-1 rounded-md transition-colors"
              :class="
                mode === 'history'
                  ? 'bg-white dark:bg-slate-700 text-amber-600 dark:text-amber-300 font-medium shadow-sm'
                  : 'text-slate-500 hover:text-slate-800 dark:hover:text-slate-200'
              "
              @click="emit('update:mode', 'history')"
            >
              历史快照 ({{ history.length }})
            </button>
          </div>

          <button
            type="button"
            class="p-1.5 rounded-lg text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
            :title="isExpanded ? '还原窗口大小' : '全屏宽敞查看'"
            @click="isExpanded = !isExpanded"
          >
            <Minimize2 v-if="isExpanded" class="w-4 h-4" />
            <Maximize2 v-else class="w-4 h-4" />
          </button>

          <button
            type="button"
            class="p-1.5 rounded-lg text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
            @click="emit('close')"
          >
            <X class="w-4 h-4" />
          </button>
        </div>
      </div>

      <!-- 草稿审阅模式 -->
      <template v-if="mode === 'draft'">
        <div v-if="!draft" class="p-10 text-center text-xs text-slate-400">
          当前暂无待确认的同步草稿。
        </div>

        <template v-else>
          <!-- 来源与主视图切换工具栏 -->
          <div
            class="px-5 py-2 border-b border-slate-200/80 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 flex flex-wrap items-center justify-between gap-2 shrink-0"
          >
            <div class="flex flex-wrap items-center gap-1.5 min-w-0">
              <span class="text-[11px] text-slate-500 dark:text-slate-400 shrink-0">
                已采集来源：
              </span>
              <span
                v-for="file in visibleScannedFiles"
                :key="file"
                class="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 text-[11px] font-mono text-slate-600 dark:text-slate-300"
              >
                <FileCode2 class="w-3 h-3 text-indigo-500" />
                {{ file }}
              </span>
              <span
                v-if="extraScannedCount > 0"
                class="px-1.5 py-0.5 rounded-md bg-slate-200/70 dark:bg-slate-800 text-[11px] text-slate-500 dark:text-slate-400"
                :title="draft.scannedFiles.join(', ')"
              >
                +{{ extraScannedCount }}
              </span>
              <span v-if="draft.scannedFiles.length === 0" class="text-[11px] text-slate-400">
                项目目录结构 / Git 动态
              </span>
            </div>

            <div
              class="inline-flex rounded-lg p-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 text-[11px] shrink-0"
            >
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md transition-colors"
                :class="
                  draftViewTab === 'diff'
                    ? 'bg-indigo-50 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-300 font-medium'
                    : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                "
                @click="draftViewTab = 'diff'"
              >
                <GitCompare class="w-3 h-3" />
                <span>变更对比</span>
                <span
                  v-if="diffResult.hasChanges"
                  class="ml-0.5 text-[10px] font-mono text-emerald-600 dark:text-emerald-400"
                >
                  +{{ diffResult.addedCount }}
                </span>
                <span
                  v-if="diffResult.removedCount > 0"
                  class="text-[10px] font-mono text-rose-600 dark:text-rose-400"
                >
                  -{{ diffResult.removedCount }}
                </span>
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md transition-colors"
                :class="
                  draftViewTab === 'compare'
                    ? 'bg-indigo-50 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-300 font-medium'
                    : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                "
                @click="draftViewTab = 'compare'"
              >
                <Columns2 class="w-3 h-3" />
                <span>新旧预览</span>
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md transition-colors"
                :class="
                  draftViewTab === 'preview'
                    ? 'bg-indigo-50 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-300 font-medium'
                    : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                "
                @click="draftViewTab = 'preview'"
              >
                <Eye class="w-3 h-3" />
                <span>新稿预览</span>
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md transition-colors"
                :class="
                  draftViewTab === 'source'
                    ? 'bg-indigo-50 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-300 font-medium'
                    : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                "
                @click="draftViewTab = 'source'"
              >
                <Code2 class="w-3 h-3" />
                <span>Markdown 源码</span>
              </button>
            </div>
          </div>

          <!-- Diff / Compare 二级控制条 -->
          <div
            v-if="draftViewTab === 'diff'"
            class="px-5 py-1.5 border-b border-slate-200/70 dark:border-slate-800 bg-white dark:bg-slate-900 flex flex-wrap items-center justify-between gap-2 text-[11px] shrink-0"
          >
            <div class="flex items-center gap-2">
              <span
                class="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-emerald-50 dark:bg-emerald-950/50 text-emerald-700 dark:text-emerald-300 font-mono"
              >
                +{{ diffResult.addedCount }} 行新增
              </span>
              <span
                class="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-rose-50 dark:bg-rose-950/50 text-rose-700 dark:text-rose-300 font-mono"
              >
                -{{ diffResult.removedCount }} 行删除
              </span>
              <span
                v-if="diffLayout === 'rich'"
                class="hidden sm:inline-flex items-center gap-2 text-slate-500 dark:text-slate-400"
              >
                <span class="inline-flex items-center gap-1">
                  <span class="w-2 h-2 rounded-full bg-emerald-500" />绿框新增
                </span>
                <span class="inline-flex items-center gap-1">
                  <span class="w-2 h-2 rounded-full bg-rose-500" />红线删除
                </span>
                <span class="inline-flex items-center gap-1">
                  <span class="w-2 h-2 rounded-full bg-indigo-500" />蓝标修改
                </span>
              </span>
              <span v-else class="text-slate-400 hidden sm:inline">
                （类似 Git Diff，高亮显示具体增删行与行内修改片段）
              </span>
            </div>

            <div class="flex items-center gap-2">
              <div
                class="inline-flex rounded-md p-0.5 bg-slate-100 dark:bg-slate-800 border border-slate-200/70 dark:border-slate-700"
              >
                <button
                  type="button"
                  class="px-2 py-0.5 rounded transition-colors"
                  :class="
                    !diffShowFull
                      ? 'bg-white dark:bg-slate-700 text-slate-800 dark:text-slate-100 font-medium shadow-sm'
                      : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                  "
                  @click="diffShowFull = false"
                >
                  {{ diffLayout === 'rich' ? '仅看变更' : '仅看变更 (±3行)' }}
                </button>
                <button
                  type="button"
                  class="px-2 py-0.5 rounded transition-colors"
                  :class="
                    diffShowFull
                      ? 'bg-white dark:bg-slate-700 text-slate-800 dark:text-slate-100 font-medium shadow-sm'
                      : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                  "
                  @click="diffShowFull = true"
                >
                  显示全文
                </button>
              </div>

              <div
                class="inline-flex rounded-md p-0.5 bg-slate-100 dark:bg-slate-800 border border-slate-200/70 dark:border-slate-700"
              >
                <button
                  type="button"
                  class="px-2 py-0.5 rounded transition-colors"
                  :class="
                    diffLayout === 'rich'
                      ? 'bg-white dark:bg-slate-700 text-indigo-600 dark:text-indigo-300 font-medium shadow-sm'
                      : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                  "
                  @click="diffLayout = 'rich'"
                >
                  视图对比
                </button>
                <button
                  type="button"
                  class="px-2 py-0.5 rounded transition-colors"
                  :class="
                    diffLayout === 'unified'
                      ? 'bg-white dark:bg-slate-700 text-slate-800 dark:text-slate-100 font-medium shadow-sm'
                      : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                  "
                  @click="diffLayout = 'unified'"
                >
                  源码单栏
                </button>
                <button
                  type="button"
                  class="px-2 py-0.5 rounded transition-colors"
                  :class="
                    diffLayout === 'split'
                      ? 'bg-white dark:bg-slate-700 text-slate-800 dark:text-slate-100 font-medium shadow-sm'
                      : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                  "
                  @click="diffLayout = 'split'"
                >
                  源码左右
                </button>
              </div>
            </div>
          </div>

          <div
            v-else-if="draftViewTab === 'compare'"
            class="px-5 py-1.5 border-b border-slate-200/70 dark:border-slate-800 bg-white dark:bg-slate-900 flex items-center justify-between gap-2 text-[11px] shrink-0"
          >
            <span class="text-slate-500 dark:text-slate-400">
              渲染排版对照（支持表格横向滚动，与主阅读视图样式一致）
            </span>
            <label class="inline-flex items-center gap-1.5 text-slate-600 dark:text-slate-300 cursor-pointer">
              <input v-model="syncCompareScroll" type="checkbox" class="accent-indigo-600 rounded" />
              <Link2 class="w-3 h-3" />
              <span>双栏同步滚动</span>
            </label>
          </div>

          <!-- 冲突提醒 -->
          <div
            v-if="draft.hasConflict"
            class="px-5 py-2 bg-amber-50 dark:bg-amber-950/40 border-b border-amber-200 dark:border-amber-800/70 flex items-center gap-2 text-xs text-amber-800 dark:text-amber-200 shrink-0"
          >
            <AlertTriangle class="w-4 h-4 shrink-0 text-amber-600 dark:text-amber-400" />
            <span>
              提示：在你生成此草稿后，当前「其他说明」已被手动修改过。建议先查看「变更对比」或「重新同步」，确认无误后再应用。
            </span>
          </div>

          <!-- 正文展示容器 -->
          <div class="flex-1 min-h-0 flex flex-col overflow-hidden">
            <!-- 1) 类 Git Diff 变更视图 -->
            <div v-if="draftViewTab === 'diff'" class="flex-1 min-h-0 overflow-y-auto p-4 bg-slate-50/40 dark:bg-slate-950/40">
              <div
                v-if="!diffResult.hasChanges"
                class="h-full min-h-[220px] flex flex-col items-center justify-center text-xs text-slate-400 gap-1.5"
              >
                <Check class="w-6 h-6 text-emerald-500" />
                <span>建议内容与当前正文完全一致，未检测到文本变更</span>
              </div>

              <!-- Rich 渲染视图对比 -->
              <div
                v-else-if="diffLayout === 'rich'"
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden"
                @click="handleRichDiffClick"
              >
                <div
                  class="vault-md-preview vault-md-preview--modal vault-rich-diff max-w-4xl mx-auto"
                  v-html="diffShowFull ? richDiff.fullHtml : richDiff.html"
                />
              </div>

              <!-- Unified Diff -->
              <div
                v-else-if="diffLayout === 'unified'"
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden font-mono text-[12.5px] leading-[1.65]"
              >
                <template v-if="!diffShowFull">
                  <template v-for="hunk in diffResult.hunks" :key="hunk.id">
                    <button
                      v-if="hunk.collapsedBefore > 0"
                      type="button"
                      class="w-full px-3 py-1 text-left text-[11px] bg-slate-100/80 dark:bg-slate-800/70 text-slate-500 dark:text-slate-400 hover:bg-indigo-50 dark:hover:bg-indigo-950/40 hover:text-indigo-600 dark:hover:text-indigo-300 border-y border-slate-200/70 dark:border-slate-800 transition-colors"
                      @click="diffShowFull = true"
                    >
                      ··· 折叠了 {{ hunk.collapsedBefore }} 行未变更内容（点击显示全文）
                    </button>
                    <div
                      class="px-3 py-1 bg-sky-50/80 dark:bg-sky-950/35 text-sky-700 dark:text-sky-300 text-[11px] border-b border-slate-200/70 dark:border-slate-800 select-none"
                    >
                      {{ hunk.header }}
                    </div>
                    <div
                      v-for="(line, lIdx) in hunk.lines"
                      :key="`${hunk.id}-${lIdx}`"
                      class="flex items-stretch border-b border-slate-100/70 dark:border-slate-800/40 last:border-b-0"
                      :class="
                        line.kind === 'insert'
                          ? 'bg-emerald-50/85 dark:bg-emerald-950/35 text-emerald-950 dark:text-emerald-100'
                          : line.kind === 'delete'
                            ? 'bg-rose-50/85 dark:bg-rose-950/35 text-rose-950 dark:text-rose-100'
                            : 'text-slate-700 dark:text-slate-300'
                      "
                    >
                      <span
                        class="w-11 shrink-0 px-2 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                      >
                        {{ line.oldLineNo ?? '' }}
                      </span>
                      <span
                        class="w-11 shrink-0 px-2 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                      >
                        {{ line.newLineNo ?? '' }}
                      </span>
                      <span
                        class="w-6 shrink-0 py-0.5 text-center select-none font-semibold"
                        :class="
                          line.kind === 'insert'
                            ? 'text-emerald-600 dark:text-emerald-400'
                            : line.kind === 'delete'
                              ? 'text-rose-600 dark:text-rose-400'
                              : 'text-slate-300 dark:text-slate-600'
                        "
                      >
                        {{ lineSign(line.kind) }}
                      </span>
                      <div class="flex-1 min-w-0 px-2.5 py-0.5 whitespace-pre-wrap break-words">
                        <template v-if="line.segments && line.segments.length">
                          <span
                            v-for="(seg, sIdx) in line.segments"
                            :key="sIdx"
                            :class="
                              seg.kind === 'insert'
                                ? 'bg-emerald-300/60 dark:bg-emerald-700/70 rounded-[2px] px-0.5'
                                : seg.kind === 'delete'
                                  ? 'bg-rose-300/65 dark:bg-rose-700/70 rounded-[2px] px-0.5 line-through decoration-rose-500/70'
                                  : ''
                            "
                          >{{ seg.text }}</span>
                        </template>
                        <template v-else>{{ line.text || ' ' }}</template>
                      </div>
                    </div>
                  </template>
                </template>

                <!-- Unified 全文 -->
                <template v-else>
                  <div
                    v-for="(line, lIdx) in diffResult.allLines"
                    :key="lIdx"
                    class="flex items-stretch border-b border-slate-100/70 dark:border-slate-800/40 last:border-b-0"
                    :class="
                      line.kind === 'insert'
                        ? 'bg-emerald-50/85 dark:bg-emerald-950/35 text-emerald-950 dark:text-emerald-100'
                        : line.kind === 'delete'
                          ? 'bg-rose-50/85 dark:bg-rose-950/35 text-rose-950 dark:text-rose-100'
                          : 'text-slate-700 dark:text-slate-300'
                    "
                  >
                    <span
                      class="w-11 shrink-0 px-2 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                    >
                      {{ line.oldLineNo ?? '' }}
                    </span>
                    <span
                      class="w-11 shrink-0 px-2 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                    >
                      {{ line.newLineNo ?? '' }}
                    </span>
                    <span
                      class="w-6 shrink-0 py-0.5 text-center select-none font-semibold"
                      :class="
                        line.kind === 'insert'
                          ? 'text-emerald-600 dark:text-emerald-400'
                          : line.kind === 'delete'
                            ? 'text-rose-600 dark:text-rose-400'
                            : 'text-slate-300 dark:text-slate-600'
                      "
                    >
                      {{ lineSign(line.kind) }}
                    </span>
                    <div class="flex-1 min-w-0 px-2.5 py-0.5 whitespace-pre-wrap break-words">
                      <template v-if="line.segments && line.segments.length">
                        <span
                          v-for="(seg, sIdx) in line.segments"
                          :key="sIdx"
                          :class="
                            seg.kind === 'insert'
                              ? 'bg-emerald-300/60 dark:bg-emerald-700/70 rounded-[2px] px-0.5'
                              : seg.kind === 'delete'
                                ? 'bg-rose-300/65 dark:bg-rose-700/70 rounded-[2px] px-0.5 line-through decoration-rose-500/70'
                                : ''
                          "
                        >{{ seg.text }}</span>
                      </template>
                      <template v-else>{{ line.text || ' ' }}</template>
                    </div>
                  </div>
                </template>
              </div>

              <!-- Split 左右对照 Diff -->
              <div
                v-else
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden font-mono text-[12px] leading-[1.6]"
              >
                <div
                  class="grid grid-cols-2 border-b border-slate-200 dark:border-slate-800 bg-slate-100/80 dark:bg-slate-800/80 text-[11px] font-sans font-semibold text-slate-600 dark:text-slate-300"
                >
                  <div class="px-3 py-1.5 border-r border-slate-200 dark:border-slate-700">
                    修改前（当前正文）
                  </div>
                  <div class="px-3 py-1.5">修改后（MiniMax 建议）</div>
                </div>

                <template v-if="!diffShowFull">
                  <template v-for="hunk in splitHunkGroups" :key="hunk.id">
                    <button
                      v-if="hunk.collapsedBefore > 0"
                      type="button"
                      class="w-full px-3 py-1 text-left text-[11px] bg-slate-100/80 dark:bg-slate-800/70 text-slate-500 dark:text-slate-400 hover:bg-indigo-50 dark:hover:bg-indigo-950/40 hover:text-indigo-600 dark:hover:text-indigo-300 border-y border-slate-200/70 dark:border-slate-800"
                      @click="diffShowFull = true"
                    >
                      ··· 折叠了 {{ hunk.collapsedBefore }} 行未变更内容（点击显示全文）
                    </button>
                    <div
                      class="px-3 py-1 bg-sky-50/80 dark:bg-sky-950/35 text-sky-700 dark:text-sky-300 text-[11px] border-b border-slate-200/70 dark:border-slate-800 select-none"
                    >
                      {{ hunk.header }}
                    </div>
                    <div
                      v-for="(row, rIdx) in hunk.rows"
                      :key="`${hunk.id}-s-${rIdx}`"
                      class="grid grid-cols-2 border-b border-slate-100/70 dark:border-slate-800/40 last:border-b-0"
                    >
                      <!-- 左栏 -->
                      <div
                        class="flex items-stretch min-w-0 border-r border-slate-200/80 dark:border-slate-800"
                        :class="
                          row.left?.kind === 'delete'
                            ? 'bg-rose-50/85 dark:bg-rose-950/35 text-rose-950 dark:text-rose-100'
                            : row.left
                              ? 'text-slate-700 dark:text-slate-300'
                              : 'bg-slate-50/70 dark:bg-slate-950/40'
                        "
                      >
                        <span
                          class="w-10 shrink-0 px-1.5 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                        >
                          {{ row.left?.oldLineNo ?? '' }}
                        </span>
                        <div class="flex-1 min-w-0 px-2 py-0.5 whitespace-pre-wrap break-words">
                          <template v-if="row.left?.segments?.length">
                            <span
                              v-for="(seg, sIdx) in row.left.segments"
                              :key="sIdx"
                              :class="
                                seg.kind === 'delete'
                                  ? 'bg-rose-300/65 dark:bg-rose-700/70 rounded-[2px] px-0.5'
                                  : ''
                              "
                            >{{ seg.text }}</span>
                          </template>
                          <template v-else>{{ row.left ? row.left.text || ' ' : '' }}</template>
                        </div>
                      </div>
                      <!-- 右栏 -->
                      <div
                        class="flex items-stretch min-w-0"
                        :class="
                          row.right?.kind === 'insert'
                            ? 'bg-emerald-50/85 dark:bg-emerald-950/35 text-emerald-950 dark:text-emerald-100'
                            : row.right
                              ? 'text-slate-700 dark:text-slate-300'
                              : 'bg-slate-50/70 dark:bg-slate-950/40'
                        "
                      >
                        <span
                          class="w-10 shrink-0 px-1.5 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                        >
                          {{ row.right?.newLineNo ?? '' }}
                        </span>
                        <div class="flex-1 min-w-0 px-2 py-0.5 whitespace-pre-wrap break-words">
                          <template v-if="row.right?.segments?.length">
                            <span
                              v-for="(seg, sIdx) in row.right.segments"
                              :key="sIdx"
                              :class="
                                seg.kind === 'insert'
                                  ? 'bg-emerald-300/60 dark:bg-emerald-700/70 rounded-[2px] px-0.5'
                                  : ''
                              "
                            >{{ seg.text }}</span>
                          </template>
                          <template v-else>{{ row.right ? row.right.text || ' ' : '' }}</template>
                        </div>
                      </div>
                    </div>
                  </template>
                </template>

                <template v-else>
                  <div
                    v-for="(row, rIdx) in splitFullRows"
                    :key="`full-s-${rIdx}`"
                    class="grid grid-cols-2 border-b border-slate-100/70 dark:border-slate-800/40 last:border-b-0"
                  >
                    <div
                      class="flex items-stretch min-w-0 border-r border-slate-200/80 dark:border-slate-800"
                      :class="
                        row.left?.kind === 'delete'
                          ? 'bg-rose-50/85 dark:bg-rose-950/35 text-rose-950 dark:text-rose-100'
                          : row.left
                            ? 'text-slate-700 dark:text-slate-300'
                            : 'bg-slate-50/70 dark:bg-slate-950/40'
                      "
                    >
                      <span
                        class="w-10 shrink-0 px-1.5 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                      >
                        {{ row.left?.oldLineNo ?? '' }}
                      </span>
                      <div class="flex-1 min-w-0 px-2 py-0.5 whitespace-pre-wrap break-words">
                        <template v-if="row.left?.segments?.length">
                          <span
                            v-for="(seg, sIdx) in row.left.segments"
                            :key="sIdx"
                            :class="
                              seg.kind === 'delete'
                                ? 'bg-rose-300/65 dark:bg-rose-700/70 rounded-[2px] px-0.5'
                                : ''
                            "
                          >{{ seg.text }}</span>
                        </template>
                        <template v-else>{{ row.left ? row.left.text || ' ' : '' }}</template>
                      </div>
                    </div>
                    <div
                      class="flex items-stretch min-w-0"
                      :class="
                        row.right?.kind === 'insert'
                          ? 'bg-emerald-50/85 dark:bg-emerald-950/35 text-emerald-950 dark:text-emerald-100'
                          : row.right
                            ? 'text-slate-700 dark:text-slate-300'
                            : 'bg-slate-50/70 dark:bg-slate-950/40'
                      "
                    >
                      <span
                        class="w-10 shrink-0 px-1.5 py-0.5 text-right text-[11px] select-none border-r border-slate-200/60 dark:border-slate-800/70 text-slate-400"
                      >
                        {{ row.right?.newLineNo ?? '' }}
                      </span>
                      <div class="flex-1 min-w-0 px-2 py-0.5 whitespace-pre-wrap break-words">
                        <template v-if="row.right?.segments?.length">
                          <span
                            v-for="(seg, sIdx) in row.right.segments"
                            :key="sIdx"
                            :class="
                              seg.kind === 'insert'
                                ? 'bg-emerald-300/60 dark:bg-emerald-700/70 rounded-[2px] px-0.5'
                                : ''
                            "
                          >{{ seg.text }}</span>
                        </template>
                        <template v-else>{{ row.right ? row.right.text || ' ' : '' }}</template>
                      </div>
                    </div>
                  </div>
                </template>
              </div>
            </div>

            <!-- 2) 撑满高度的新旧预览对比 -->
            <div
              v-else-if="draftViewTab === 'compare'"
              class="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-2 gap-4 p-4 overflow-hidden bg-slate-50/40 dark:bg-slate-950/40"
            >
              <div
                class="flex flex-col min-h-0 min-w-0 rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 overflow-hidden"
              >
                <div
                  class="px-4 py-2 border-b border-slate-200/80 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/50 flex items-center justify-between shrink-0"
                >
                  <span class="text-[11px] font-semibold text-slate-600 dark:text-slate-300">
                    当前正文（应用后将自动备份）
                  </span>
                  <span class="text-[11px] font-mono text-slate-400">
                    {{ (currentMd || '').length }} 字符
                  </span>
                </div>
                <div
                  ref="compareLeftRef"
                  class="flex-1 min-h-0 overflow-y-auto"
                  @scroll="handleCompareScroll('left')"
                >
                  <div
                    v-if="currentPreviewHtml"
                    class="vault-md-preview vault-md-preview--modal"
                    v-html="currentPreviewHtml"
                  />
                  <div v-else class="p-6 text-xs text-slate-400">（当前正文为空）</div>
                </div>
              </div>

              <div
                class="flex flex-col min-h-0 min-w-0 rounded-xl border border-indigo-200 dark:border-indigo-800/70 bg-white dark:bg-slate-900 overflow-hidden"
              >
                <div
                  class="px-4 py-2 border-b border-indigo-200/70 dark:border-indigo-800/70 bg-indigo-50/70 dark:bg-indigo-950/40 flex items-center justify-between shrink-0"
                >
                  <span class="text-[11px] font-semibold text-indigo-700 dark:text-indigo-300">
                    MiniMax 建议更新内容
                  </span>
                  <span class="text-[11px] font-mono text-indigo-500 dark:text-indigo-300">
                    {{ draft.markdown.length }} 字符
                  </span>
                </div>
                <div
                  ref="compareRightRef"
                  class="flex-1 min-h-0 overflow-y-auto"
                  @scroll="handleCompareScroll('right')"
                >
                  <div
                    class="vault-md-preview vault-md-preview--modal"
                    v-html="draftPreviewHtml"
                  />
                </div>
              </div>
            </div>

            <!-- 3) 单栏新稿预览 -->
            <div v-else-if="draftViewTab === 'preview'" class="flex-1 min-h-0 overflow-y-auto p-5">
              <div
                class="vault-md-preview vault-md-preview--modal max-w-4xl mx-auto"
                v-html="draftPreviewHtml"
              />
            </div>

            <!-- 4) Markdown 源码 -->
            <div v-else class="flex-1 min-h-0 overflow-y-auto p-5">
              <pre
                class="p-4 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-800 text-xs font-mono text-slate-700 dark:text-slate-200 whitespace-pre-wrap break-words leading-relaxed"
              >{{ draft.markdown }}</pre>
            </div>
          </div>

          <!-- 底部操作栏 -->
          <div
            class="px-5 py-3 border-t border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/60 flex flex-wrap items-center justify-between gap-2 shrink-0"
          >
            <div class="flex items-center gap-2">
              <button
                type="button"
                :disabled="busy"
                class="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
                @click="emit('discard-draft', true)"
              >
                <Trash2 class="w-3.5 h-3.5" />
                <span>放弃草稿并忽略本次变更</span>
              </button>
              <button
                type="button"
                :disabled="busy"
                class="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
                @click="emit('resync')"
              >
                <RefreshCw class="w-3.5 h-3.5" />
                <span>基于最新正文重生成</span>
              </button>
            </div>

            <div class="flex items-center gap-2">
              <button
                type="button"
                class="px-3 py-1.5 rounded-lg text-xs text-slate-500 hover:bg-slate-200/70 dark:hover:bg-slate-800"
                @click="emit('close')"
              >
                稍后处理
              </button>
              <button
                type="button"
                :disabled="busy"
                class="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg text-white text-xs font-medium disabled:opacity-50 transition-colors"
                :class="
                  confirmForceOverwrite
                    ? 'bg-amber-600 hover:bg-amber-700'
                    : 'bg-indigo-600 hover:bg-indigo-700'
                "
                @click="handleApplyClick"
              >
                <Loader2 v-if="busy" class="w-3.5 h-3.5 animate-spin" />
                <Check v-else class="w-3.5 h-3.5" />
                <span>
                  {{
                    confirmForceOverwrite
                      ? '确认覆盖当前手工修改并应用'
                      : '应用到其他说明（自动备份旧版）'
                  }}
                </span>
              </button>
            </div>
          </div>
        </template>
      </template>

      <!-- 历史快照模式 -->
      <template v-else>
        <div
          v-if="historyLoading"
          class="flex-1 flex items-center justify-center gap-2 text-xs text-slate-400"
        >
          <Loader2 class="w-4 h-4 animate-spin" />
          <span>正在读取历史快照...</span>
        </div>

        <div
          v-else-if="history.length === 0"
          class="flex-1 flex items-center justify-center p-10 text-center text-xs text-slate-400"
        >
          该档案暂无同步历史快照。当你应用一次项目同步后，旧版正文会自动保存在这里。
        </div>

        <div v-else class="flex-1 min-h-0 flex overflow-hidden">
          <!-- 左侧快照列表 -->
          <div
            class="w-64 shrink-0 border-r border-slate-200 dark:border-slate-800 overflow-y-auto p-3 space-y-1.5 bg-slate-50/50 dark:bg-slate-950/30"
          >
            <button
              v-for="item in history"
              :key="item.id"
              type="button"
              class="w-full text-left p-2.5 rounded-xl border transition-colors"
              :class="
                selectedHistoryItem?.id === item.id
                  ? 'border-indigo-400 bg-indigo-50/70 dark:bg-indigo-950/50 dark:border-indigo-700'
                  : 'border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 hover:border-slate-300 dark:hover:border-slate-700'
              "
              @click="selectedHistoryId = item.id"
            >
              <div class="flex items-center justify-between gap-1.5">
                <span
                  class="px-1.5 py-0.5 rounded text-[10px] font-medium"
                  :class="
                    item.source === 'before_rollback'
                      ? 'bg-amber-100 text-amber-700 dark:bg-amber-950/70 dark:text-amber-300'
                      : 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300'
                  "
                >
                  {{ sourceLabel(item.source) }}
                </span>
                <span class="text-[10px] text-slate-400 truncate">
                  {{ formatTime(item.createdAt) }}
                </span>
              </div>
              <div class="text-xs font-medium text-slate-700 dark:text-slate-200 mt-1.5 line-clamp-2">
                {{ item.summary || '同步前自动保留的旧版正文' }}
              </div>
            </button>
          </div>

          <!-- 右侧内容预览 -->
          <div class="flex-1 flex flex-col min-w-0 overflow-hidden">
            <div class="flex-1 min-h-0 overflow-y-auto p-4">
              <div
                v-if="selectedHistoryHtml"
                class="vault-md-preview vault-md-preview--modal"
                v-html="selectedHistoryHtml"
              />
              <div v-else class="p-4 text-xs text-slate-400">（该快照正文为空）</div>
            </div>

            <div
              class="px-5 py-3 border-t border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/60 flex items-center justify-between shrink-0"
            >
              <span class="text-[11px] text-slate-500 dark:text-slate-400">
                恢复此版本前，系统也会自动把当前正文再留一份快照
              </span>
              <button
                v-if="selectedHistoryItem"
                type="button"
                :disabled="busy"
                class="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-amber-600 hover:bg-amber-700 text-white text-xs font-medium disabled:opacity-50"
                @click="emit('rollback', selectedHistoryItem.id)"
              >
                <Loader2 v-if="busy" class="w-3.5 h-3.5 animate-spin" />
                <RotateCcw v-else class="w-3.5 h-3.5" />
                <span>恢复此历史版本</span>
              </button>
            </div>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>
