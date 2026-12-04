<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, reactive, ref, watch } from 'vue'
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
  Globe,
  Maximize2,
  Minimize2,
  Pin,
  Plus,
  RotateCcw,
  Save,
  Trash2,
  X
} from 'lucide-vue-next'
import type {
  AiProjectContext,
  ExtraLink,
  PathCheckResult,
  ProjectRecord,
  ProjectStatus,
  ProjectType,
  ProjectUpdateInput
} from '../../shared/types'
const MarkdownEditor = defineAsyncComponent(() => import('./MarkdownEditor.vue'))

const props = defineProps<{
  project: ProjectRecord | null
  availableTags: string[]
  focusMode: boolean
  hasAiKey?: boolean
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
let suppressWatch = false
let autosaveTimer: number | null = null
let pathCheckTimer: number | null = null

function cloneLinks(links: ExtraLink[]): ExtraLink[] {
  return links.map((l) => ({ ...l }))
}

function loadProjectIntoDraft(record: ProjectRecord | null): void {
  const switchedDoc = (record?.id ?? null) !== loadedId.value
  suppressWatch = true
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
  if (switchedDoc && mainScrollRef.value) {
    mainScrollRef.value.scrollTop = 0
  }
  window.setTimeout(() => {
    suppressWatch = false
  }, 0)
}

async function runPathCheck(target: string): Promise<void> {
  const trimmed = target.trim()
  if (!trimmed) {
    pathCheck.value = { kind: 'empty', exists: false }
    return
  }
  pathCheck.value = await window.vaultApi.checkPath(trimmed)
}

watch(
  () => props.project?.id,
  async (_newId, oldId) => {
    if (oldId && saveState.value === 'dirty') {
      await saveTargetById(oldId)
    }
    loadProjectIntoDraft(props.project)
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
    saveState.value = 'dirty'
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

async function saveTargetById(targetId: string): Promise<void> {
  if (autosaveTimer) {
    window.clearTimeout(autosaveTimer)
    autosaveTimer = null
  }
  saveState.value = 'saving'
  try {
    const updated = await window.vaultApi.updateProject(targetId, buildPayload())
    saveState.value = 'saved'
    emit('saved', updated)
  } catch (err) {
    saveState.value = 'dirty'
    emit('notify', {
      message: err instanceof Error ? err.message : '保存失败',
      type: 'error'
    })
  }
}

async function flushSave(): Promise<void> {
  if (!loadedId.value || props.project?.isDeleted) return
  if (saveState.value === 'saved' && !autosaveTimer) return
  await saveTargetById(loadedId.value)
}

async function handleAiApplied(): Promise<void> {
  await nextTick()
  if (!loadedId.value || props.project?.isDeleted) return
  await saveTargetById(loadedId.value)
}

defineExpose({ flushSave })

async function pickFolder(): Promise<void> {
  const picked = await window.vaultApi.selectDirectory(draft.location || undefined)
  if (picked) {
    draft.location = picked
  }
}

async function pickFile(): Promise<void> {
  const picked = await window.vaultApi.selectFile(draft.location || undefined)
  if (picked) {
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
  draft.extraLinks.push({
    id: crypto.randomUUID(),
    label: '',
    url: '',
    kind: 'url'
  })
}

function removeExtraLink(idx: number): void {
  draft.extraLinks.splice(idx, 1)
}

function addTag(raw?: string): void {
  const tag = (raw ?? newTagInput.value).trim()
  if (!tag) return
  if (!draft.tags.includes(tag)) {
    draft.tags.push(tag)
  }
  if (!raw) newTagInput.value = ''
}

function removeTag(idx: number): void {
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
  if (!props.project) return
  await flushSave()
  const res =
    kind === 'md'
      ? await window.vaultApi.exportProjectMarkdown(props.project.id)
      : await window.vaultApi.exportProjectHtml(props.project.id)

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
              @click="emit('restore', project.id)"
            >
              <RotateCcw class="w-3.5 h-3.5" />
              <span>恢复档案</span>
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-700 text-white text-xs font-medium"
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
              @click="emit('toggle-pin', project.id)"
            >
              <Pin class="w-3.5 h-3.5" :class="project.isPinned ? 'fill-amber-500' : ''" />
              <span>{{ project.isPinned ? '已置顶' : '置顶' }}</span>
            </button>

            <div class="relative">
              <button
                type="button"
                class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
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
              :disabled="project.isDeleted"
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
                  :disabled="project.isDeleted"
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
                  :disabled="project.isDeleted"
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
                :disabled="project.isDeleted"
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
                :disabled="project.isDeleted"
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
                  :disabled="project.isDeleted"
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
                    :disabled="project.isDeleted"
                    placeholder="名称（如：Git仓库）"
                    class="w-36 px-2.5 py-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-800/60 text-xs focus:outline-none focus:border-indigo-500"
                  />
                  <input
                    v-model="link.url"
                    type="text"
                    :disabled="project.isDeleted"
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
          <div class="flex items-center justify-between mb-2 px-0.5">
            <span class="text-xs font-semibold text-slate-600 dark:text-slate-300">
              其他说明（Markdown，支持分栏预览、表格、待办、代码块与粘贴截图）
            </span>
            <span class="text-[11px] text-slate-400">正文约 {{ plainCharCount }} 字</span>
          </div>

          <MarkdownEditor
            v-model="draft.notesMd"
            :doc-id="loadedId"
            :editable="!project.isDeleted"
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
    </template>
  </main>
</template>
