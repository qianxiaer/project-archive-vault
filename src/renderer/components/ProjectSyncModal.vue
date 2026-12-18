<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  AlertTriangle,
  Check,
  Code2,
  Columns2,
  Eye,
  FileCode2,
  History,
  Loader2,
  RefreshCw,
  RotateCcw,
  Sparkles,
  Trash2,
  X
} from 'lucide-vue-next'
import type { ProjectNotesHistoryItem, ProjectSyncDraft } from '../../shared/types'
import { renderSafeMarkdownPreview } from '../utils/markdownPreview'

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

const draftViewTab = ref<'preview' | 'compare' | 'source'>('preview')
const selectedHistoryId = ref<string>('')
const confirmForceOverwrite = ref(false)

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
    class="fixed inset-0 z-40 flex items-center justify-center bg-slate-900/50 backdrop-blur-[1px] p-4"
    @click.self="emit('close')"
  >
    <div
      class="w-full max-w-4xl max-h-[86vh] rounded-2xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 shadow-2xl flex flex-col overflow-hidden"
    >
      <!-- 顶部栏 -->
      <div
        class="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3 shrink-0"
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

        <div class="flex items-center gap-2 shrink-0">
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
            class="p-1.5 rounded-lg text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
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
          <!-- 扫描来源与视图切换 -->
          <div
            class="px-5 py-2.5 border-b border-slate-200/80 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 flex flex-wrap items-center justify-between gap-2 shrink-0"
          >
            <div class="flex flex-wrap items-center gap-1.5 min-w-0">
              <span class="text-[11px] text-slate-500 dark:text-slate-400 shrink-0">
                已采集来源：
              </span>
              <span
                v-for="file in draft.scannedFiles.slice(0, 8)"
                :key="file"
                class="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 text-[11px] font-mono text-slate-600 dark:text-slate-300"
              >
                <FileCode2 class="w-3 h-3 text-indigo-500" />
                {{ file }}
              </span>
              <span
                v-if="draft.scannedFiles.length === 0"
                class="text-[11px] text-slate-400"
              >
                项目目录结构 / Git 动态
              </span>
            </div>

            <div
              class="inline-flex rounded-lg p-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 text-[11px]"
            >
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2 py-1 rounded-md transition-colors"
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
                class="inline-flex items-center gap-1 px-2 py-1 rounded-md transition-colors"
                :class="
                  draftViewTab === 'compare'
                    ? 'bg-indigo-50 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-300 font-medium'
                    : 'text-slate-500 hover:text-slate-700 dark:hover:text-slate-200'
                "
                @click="draftViewTab = 'compare'"
              >
                <Columns2 class="w-3 h-3" />
                <span>新旧对比</span>
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2 py-1 rounded-md transition-colors"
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

          <!-- 冲突提醒 -->
          <div
            v-if="draft.hasConflict"
            class="px-5 py-2 bg-amber-50 dark:bg-amber-950/40 border-b border-amber-200 dark:border-amber-800/70 flex items-center gap-2 text-xs text-amber-800 dark:text-amber-200 shrink-0"
          >
            <AlertTriangle class="w-4 h-4 shrink-0 text-amber-600 dark:text-amber-400" />
            <span>
              提示：在你生成此草稿后，当前「其他说明」已被手动修改过。建议先查看「新旧对比」或「重新同步」，确认无误后再应用。
            </span>
          </div>

          <!-- 正文展示区 -->
          <div class="flex-1 min-h-[280px] overflow-y-auto p-5">
            <div
              v-if="draftViewTab === 'preview'"
              class="prose prose-sm prose-slate dark:prose-invert max-w-none"
              v-html="draftPreviewHtml"
            />

            <div
              v-else-if="draftViewTab === 'compare'"
              class="grid grid-cols-1 md:grid-cols-2 gap-4"
            >
              <div
                class="rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50/50 dark:bg-slate-950/40 p-4 overflow-y-auto max-h-[50vh]"
              >
                <div class="text-[11px] font-semibold text-slate-500 mb-2">当前正文（将被备份）</div>
                <div
                  v-if="currentPreviewHtml"
                  class="prose prose-sm prose-slate dark:prose-invert max-w-none"
                  v-html="currentPreviewHtml"
                />
                <div v-else class="text-xs text-slate-400">（当前正文为空）</div>
              </div>

              <div
                class="rounded-xl border border-indigo-200 dark:border-indigo-800/70 bg-indigo-50/20 dark:bg-indigo-950/20 p-4 overflow-y-auto max-h-[50vh]"
              >
                <div class="text-[11px] font-semibold text-indigo-600 dark:text-indigo-300 mb-2">
                  MiniMax 建议更新内容
                </div>
                <div
                  class="prose prose-sm prose-slate dark:prose-invert max-w-none"
                  v-html="draftPreviewHtml"
                />
              </div>
            </div>

            <pre
              v-else
              class="p-4 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-800 text-xs font-mono text-slate-700 dark:text-slate-200 whitespace-pre-wrap break-words"
            >{{ draft.markdown }}</pre>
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
          class="p-10 flex items-center justify-center gap-2 text-xs text-slate-400"
        >
          <Loader2 class="w-4 h-4 animate-spin" />
          <span>正在读取历史快照...</span>
        </div>

        <div v-else-if="history.length === 0" class="p-10 text-center text-xs text-slate-400">
          该档案暂无同步历史快照。当你应用一次项目同步后，旧版正文会自动保存在这里。
        </div>

        <div v-else class="flex-1 min-h-[320px] flex overflow-hidden">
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
            <div class="flex-1 overflow-y-auto p-5">
              <div
                v-if="selectedHistoryHtml"
                class="prose prose-sm prose-slate dark:prose-invert max-w-none"
                v-html="selectedHistoryHtml"
              />
              <div v-else class="text-xs text-slate-400">（该快照正文为空）</div>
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
