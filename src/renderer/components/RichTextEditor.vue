<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { EditorContent, useEditor } from '@tiptap/vue-3'
import { DOMSerializer } from '@tiptap/pm/model'
import StarterKit from '@tiptap/starter-kit'
import Placeholder from '@tiptap/extension-placeholder'
import Link from '@tiptap/extension-link'
import Image from '@tiptap/extension-image'
import Table from '@tiptap/extension-table'
import TableRow from '@tiptap/extension-table-row'
import TableCell from '@tiptap/extension-table-cell'
import TableHeader from '@tiptap/extension-table-header'
import TaskList from '@tiptap/extension-task-list'
import TaskItem from '@tiptap/extension-task-item'
import Highlight from '@tiptap/extension-highlight'
import Underline from '@tiptap/extension-underline'
import TextAlign from '@tiptap/extension-text-align'
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Bold,
  Check,
  CheckSquare,
  Code,
  Copy,
  ExternalLink,
  FileCode2,
  Heading1,
  Heading2,
  Heading3,
  Highlighter,
  ImagePlus,
  Italic,
  Link2,
  List,
  ListOrdered,
  ListTree,
  Loader2,
  Minus,
  Quote,
  Redo2,
  RefreshCw,
  RotateCcw,
  Sparkles,
  Square,
  Strikethrough,
  Table as TableIcon,
  Trash2,
  Underline as UnderlineIcon,
  Undo2,
  X,
  ZoomIn,
  ZoomOut
} from 'lucide-vue-next'
import type { AiOptimizeMode, AiProjectContext, AiStreamProgress } from '../../shared/types'

const props = defineProps<{
  modelValue: string
  editable?: boolean
  projectContext?: AiProjectContext
  hasAiKey?: boolean
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
  (e: 'ai-applied'): void
  (e: 'open-settings'): void
  (e: 'notify', payload: { message: string; type: 'success' | 'error' | 'info' }): void
}>()

const fileInputRef = ref<HTMLInputElement | null>(null)
const editorBodyRef = ref<HTMLElement | null>(null)
const showLinkPopover = ref(false)
const linkUrlInput = ref('')
const linkBubble = ref<{ visible: boolean; href: string; top: number; left: number }>({
  visible: false,
  href: '',
  top: 0,
  left: 12
})
let syncingFromProp = false

// 图片灯箱预览与可折叠大纲目录
const lightbox = reactive({
  visible: false,
  src: '',
  alt: '',
  scale: 1
})
const tocOpen = ref(false)
const tocItems = ref<Array<{ idx: number; level: number; text: string }>>([])
let tocTimer: number | null = null

function openImageLightbox(src: string, alt = ''): void {
  lightbox.src = src
  lightbox.alt = alt
  lightbox.scale = 1
  lightbox.visible = true
}

function adjustLightboxScale(delta: number): void {
  const next = Math.min(3, Math.max(0.5, Number((lightbox.scale + delta).toFixed(2))))
  lightbox.scale = next
}

function handleLightboxWheel(event: WheelEvent): void {
  adjustLightboxScale(event.deltaY < 0 ? 0.15 : -0.15)
}

function handleLightboxKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && lightbox.visible) {
    lightbox.visible = false
  }
}

function refreshToc(): void {
  const root = editorBodyRef.value?.querySelector('.ProseMirror')
  if (!root) {
    tocItems.value = []
    return
  }
  const headings = Array.from(root.querySelectorAll('h1, h2, h3'))
  tocItems.value = headings
    .map((el, idx) => ({
      idx,
      level: Number(el.tagName.slice(1)) || 1,
      text: (el.textContent || '').trim()
    }))
    .filter((item) => item.text.length > 0)
}

function scheduleRefreshToc(): void {
  if (tocTimer) window.clearTimeout(tocTimer)
  tocTimer = window.setTimeout(() => {
    refreshToc()
  }, 120)
}

function scrollToHeading(idx: number): void {
  const root = editorBodyRef.value?.querySelector('.ProseMirror')
  if (!root) return
  const headings = root.querySelectorAll('h1, h2, h3')
  const target = headings[idx] as HTMLElement | undefined
  target?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

// MiniMax AI 优化面板状态
const aiPanelOpen = ref(false)
const aiMode = ref<AiOptimizeMode>('structure')
const aiCustomInstruction = ref('')
const aiScope = ref<'selection' | 'document'>('document')
const aiCapturedRange = ref<{ from: number; to: number } | null>(null)
const aiCapturedHtml = ref('')
const aiLoading = ref(false)
const aiFastMode = ref(true)
const aiRequestId = ref<string | null>(null)
const aiProgress = ref<AiStreamProgress | null>(null)
const aiPreviewHtml = ref('')
const aiPreviewMeta = ref<{ model: string; tokens?: number; protectedSecretCount?: number } | null>(
  null
)
const aiErrorMsg = ref('')

const aiStatusText = computed(() => {
  const p = aiProgress.value
  if (!p || p.stage === 'connecting') {
    return '正在连接 MiniMax 服务...'
  }
  if (p.stage === 'thinking') {
    return `MiniMax 正在思考中（已思考 ${p.thinkingChars} 字）...`
  }
  return `正在流式输出排版正文（已生成 ${p.contentChars} 字）...`
})

const aiModeOptions: Array<{ key: AiOptimizeMode; label: string; hint: string }> = [
  { key: 'structure', label: '结构化排版', hint: '自动整理标题层级、列表、表格与待办清单' },
  { key: 'polish', label: '专业润色', hint: '提升条理性与专业度，保留原有技术细节' },
  { key: 'summary', label: '提炼摘要与待办', hint: '浓缩核心结论并提取可勾选待办事项' },
  { key: 'complete', label: '补全项目文档', hint: '结合项目名称、类型与位置完善说明框架' },
  { key: 'custom', label: '自定义指令', hint: '自由输入优化要求' }
]

function readFileAsBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result || ''))
    reader.onerror = () => reject(new Error('读取图片失败'))
    reader.readAsDataURL(file)
  })
}

async function handleImageFiles(files: File[]): Promise<void> {
  if (!editor.value || props.editable === false) return
  for (const file of files) {
    if (!file.type.startsWith('image/')) continue
    try {
      const dataBase64 = await readFileAsBase64(file)
      const assetUrl = await window.vaultApi.saveImage({
        dataBase64,
        mimeType: file.type,
        originalName: file.name
      })
      editor.value.chain().focus().setImage({ src: assetUrl, alt: file.name }).run()
    } catch (err) {
      emit('notify', {
        message: err instanceof Error ? err.message : '保存图片失败',
        type: 'error'
      })
    }
  }
}

function updateLinkBubble(): void {
  const ed = editor.value
  const bodyEl = editorBodyRef.value
  if (!ed || !bodyEl || props.editable === false) {
    linkBubble.value.visible = false
    return
  }
  const href = ed.isActive('link') ? String(ed.getAttributes('link').href || '').trim() : ''
  if (!href) {
    linkBubble.value.visible = false
    return
  }
  try {
    const pos = ed.state.selection.from
    const coords = ed.view.coordsAtPos(pos)
    const rect = bodyEl.getBoundingClientRect()
    const top = Math.max(8, coords.bottom - rect.top + bodyEl.scrollTop + 6)
    const maxLeft = Math.max(12, bodyEl.clientWidth - 430)
    const left = Math.max(12, Math.min(coords.left - rect.left, maxLeft))
    linkBubble.value = { visible: true, href, top, left }
  } catch {
    linkBubble.value.visible = false
  }
}

const editor = useEditor({
  content: props.modelValue || '',
  editable: props.editable !== false,
  extensions: [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] }
    }),
    Placeholder.configure({
      placeholder:
        '在这里记录项目的详细说明、部署步骤、账号备注（注意脱敏）、问题排查或直接 Ctrl+V 粘贴截图...'
    }),
    Underline,
    Highlight.configure({ multicolor: false }),
    Link.configure({
      openOnClick: false,
      HTMLAttributes: {
        rel: 'noopener noreferrer nofollow'
      }
    }),
    Image.configure({
      inline: false,
      allowBase64: false
    }),
    Table.configure({
      resizable: false
    }),
    TableRow,
    TableHeader,
    TableCell,
    TaskList,
    TaskItem.configure({
      nested: true
    }),
    TextAlign.configure({
      types: ['heading', 'paragraph']
    })
  ],
  editorProps: {
    attributes: {
      spellcheck: 'false'
    },
    handleDOMEvents: {
      click: (_view, event) => {
        const target = event.target as HTMLElement | null
        const anchor = target?.closest('a[href]') as HTMLAnchorElement | null
        if (!anchor) return false
        const href = anchor.getAttribute('href')?.trim() || ''
        event.preventDefault()
        if (!href) return false
        if (props.editable === false || event.ctrlKey || event.metaKey) {
          void openEditorLink(href)
          return true
        }
        return false
      },
      auxclick: (_view, event) => {
        if (event.button !== 1) return false
        const target = event.target as HTMLElement | null
        const anchor = target?.closest('a[href]') as HTMLAnchorElement | null
        if (!anchor) return false
        const href = anchor.getAttribute('href')?.trim() || ''
        if (!href) return false
        event.preventDefault()
        void openEditorLink(href)
        return true
      },
      dblclick: (_view, event) => {
        const target = event.target as HTMLElement | null
        if (target?.tagName === 'IMG') {
          const src = (target as HTMLImageElement).src
          if (src) {
            event.preventDefault()
            openImageLightbox(src, (target as HTMLImageElement).alt || '')
            return true
          }
        }
        return false
      }
    },
    handlePaste: (_view, event) => {
      const items = event.clipboardData?.items
      if (!items) return false
      const imageFiles: File[] = []
      for (const item of Array.from(items)) {
        if (item.kind === 'file' && item.type.startsWith('image/')) {
          const f = item.getAsFile()
          if (f) imageFiles.push(f)
        }
      }
      if (imageFiles.length > 0) {
        event.preventDefault()
        void handleImageFiles(imageFiles)
        return true
      }
      return false
    },
    handleDrop: (_view, event) => {
      const files = event.dataTransfer?.files
      if (!files || files.length === 0) return false
      const imageFiles = Array.from(files).filter((f) => f.type.startsWith('image/'))
      if (imageFiles.length > 0) {
        event.preventDefault()
        void handleImageFiles(imageFiles)
        return true
      }
      return false
    }
  },
  onUpdate: ({ editor: ed }) => {
    if (syncingFromProp) return
    emit('update:modelValue', ed.getHTML())
    updateLinkBubble()
    scheduleRefreshToc()
  },
  onSelectionUpdate: () => {
    updateLinkBubble()
  },
  onBlur: ({ event }) => {
    const related = event.relatedTarget as HTMLElement | null
    if (related && editorBodyRef.value?.contains(related)) return
    linkBubble.value.visible = false
  }
})

watch(
  () => props.modelValue,
  (val) => {
    const ed = editor.value
    if (!ed) return
    const current = ed.getHTML()
    if ((val || '') === current) return
    syncingFromProp = true
    ed.commands.setContent(val || '', false)
    syncingFromProp = false
    scheduleRefreshToc()
  }
)

watch(
  () => props.editable,
  (val) => {
    editor.value?.setEditable(val !== false)
  }
)

let stopProgressListener: (() => void) | null = null

onMounted(() => {
  stopProgressListener = window.vaultApi.onAiProgress((progress) => {
    if (aiRequestId.value && progress.requestId === aiRequestId.value) {
      aiProgress.value = progress
    }
  })
  window.addEventListener('keydown', handleLightboxKeydown)
  void nextTick(() => {
    refreshToc()
  })
})

onBeforeUnmount(() => {
  stopProgressListener?.()
  stopProgressListener = null
  if (tocTimer) {
    window.clearTimeout(tocTimer)
    tocTimer = null
  }
  window.removeEventListener('keydown', handleLightboxKeydown)
  editor.value?.destroy()
})

function openLinkEditor(): void {
  if (!editor.value) return
  const prev = editor.value.getAttributes('link').href as string | undefined
  linkUrlInput.value = prev || 'https://'
  showLinkPopover.value = !showLinkPopover.value
}

function applyLink(): void {
  if (!editor.value) return
  const url = linkUrlInput.value.trim()
  if (!url) {
    editor.value.chain().focus().unsetLink().run()
  } else {
    editor.value.chain().focus().extendMarkRange('link').setLink({ href: url }).run()
  }
  showLinkPopover.value = false
}

function triggerImagePick(): void {
  fileInputRef.value?.click()
}

function onFileSelected(event: Event): void {
  const input = event.target as HTMLInputElement
  const files = input.files ? Array.from(input.files) : []
  if (files.length > 0) {
    void handleImageFiles(files)
  }
  input.value = ''
}

function insertTable(): void {
  editor.value?.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()
}

async function openEditorLink(rawHref?: string): Promise<void> {
  const href = (rawHref ?? (editor.value?.getAttributes('link').href as string | undefined) ?? '').trim()
  if (!href) return
  const res = await window.vaultApi.openLocation(href)
  if (!res.ok) {
    emit('notify', { message: res.message || '打开链接失败', type: 'error' })
  }
}

async function copyEditorLink(rawHref?: string): Promise<void> {
  const href = (rawHref ?? (editor.value?.getAttributes('link').href as string | undefined) ?? '').trim()
  if (!href) return
  await navigator.clipboard.writeText(href)
  emit('notify', { message: '已复制链接地址', type: 'success' })
}

function handlePreviewClick(event: MouseEvent): void {
  const target = event.target as HTMLElement | null
  const anchor = target?.closest('a[href]') as HTMLAnchorElement | null
  if (!anchor) return
  event.preventDefault()
  const href = anchor.getAttribute('href')?.trim()
  if (href) {
    void openEditorLink(href)
  }
}

function captureCurrentSelection(): void {
  const ed = editor.value
  if (!ed) return
  const { from, to, empty } = ed.state.selection
  if (!empty && to > from) {
    const serializer = DOMSerializer.fromSchema(ed.schema)
    const fragment = serializer.serializeFragment(ed.state.selection.content().content)
    const div = document.createElement('div')
    div.appendChild(fragment)
    if (div.innerHTML.trim()) {
      aiScope.value = 'selection'
      aiCapturedRange.value = { from, to }
      aiCapturedHtml.value = div.innerHTML
      return
    }
  }
  aiScope.value = 'document'
  aiCapturedRange.value = null
  aiCapturedHtml.value = ed.getHTML()
}

function toggleAiPanel(): void {
  if (!props.hasAiKey) {
    emit('notify', {
      message: '请先在「备份与设置」中配置 MiniMax API Key',
      type: 'info'
    })
    emit('open-settings')
    return
  }
  if (aiPanelOpen.value) {
    closeAiPanel()
    return
  }
  captureCurrentSelection()
  aiErrorMsg.value = ''
  aiPreviewHtml.value = ''
  aiPreviewMeta.value = null
  aiPanelOpen.value = true
}

function closeAiPanel(): void {
  if (aiLoading.value && aiRequestId.value) {
    void window.vaultApi.cancelAiOptimize(aiRequestId.value)
  }
  aiLoading.value = false
  aiRequestId.value = null
  aiPanelOpen.value = false
  aiPreviewHtml.value = ''
  aiErrorMsg.value = ''
}

async function runAiOptimize(modeOverride?: AiOptimizeMode): Promise<void> {
  if (!editor.value) return
  if (modeOverride) {
    aiMode.value = modeOverride
    if (modeOverride === 'custom' && !aiCustomInstruction.value.trim()) {
      aiPreviewHtml.value = ''
      aiErrorMsg.value = ''
      return
    }
  }
  if (aiMode.value === 'custom' && !aiCustomInstruction.value.trim()) {
    aiErrorMsg.value = '请输入自定义优化指令'
    return
  }

  // 若面板刚打开未捕获过或处于全文模式，重新读取最新正文
  if (aiScope.value === 'document') {
    aiCapturedHtml.value = editor.value.getHTML()
  }

  const reqId = crypto.randomUUID()
  aiRequestId.value = reqId
  aiLoading.value = true
  aiProgress.value = {
    requestId: reqId,
    stage: 'connecting',
    thinkingChars: 0,
    contentChars: 0
  }
  aiErrorMsg.value = ''
  aiPreviewHtml.value = ''
  aiPreviewMeta.value = null

  try {
    const res = await window.vaultApi.optimizeRichText({
      requestId: reqId,
      mode: aiMode.value,
      scope: aiScope.value,
      contentHtml: aiCapturedHtml.value,
      customInstruction: aiCustomInstruction.value,
      projectContext: props.projectContext,
      fastMode: aiFastMode.value
    })

    if (aiRequestId.value !== reqId) return
    if (res.canceled) return

    if (res.ok && res.data) {
      aiPreviewHtml.value = res.data.html
      aiPreviewMeta.value = {
        model: res.data.model,
        tokens: res.data.usage?.totalTokens,
        protectedSecretCount: res.data.protectedSecretCount
      }
    } else {
      aiErrorMsg.value = res.message || 'MiniMax 优化失败'
    }
  } catch (err) {
    aiErrorMsg.value = err instanceof Error ? err.message : '调用 AI 优化异常'
  } finally {
    if (aiRequestId.value === reqId) {
      aiLoading.value = false
      aiRequestId.value = null
      aiProgress.value = null
    }
  }
}

function stopAiOptimize(): void {
  if (aiRequestId.value) {
    void window.vaultApi.cancelAiOptimize(aiRequestId.value)
  }
  aiLoading.value = false
  aiRequestId.value = null
  aiProgress.value = null
}

function applyAiResult(action: 'replace' | 'append'): void {
  const ed = editor.value
  if (!ed || !aiPreviewHtml.value) return

  if (action === 'append') {
    const isDocEmpty = ed.getText().trim().length === 0
    const payload = isDocEmpty ? aiPreviewHtml.value : `<hr />${aiPreviewHtml.value}`
    ed.chain().focus('end').insertContent(payload).run()
    emit('notify', { message: '已追加到说明文末（可按 Ctrl+Z 撤销）', type: 'success' })
  } else if (aiScope.value === 'selection' && aiCapturedRange.value) {
    ed.chain().focus().insertContentAt(aiCapturedRange.value, aiPreviewHtml.value).run()
    emit('notify', { message: '已替换选中片段（可按 Ctrl+Z 撤销）', type: 'success' })
  } else {
    ed.chain().focus().clearContent(true).insertContent(aiPreviewHtml.value).run()
    emit('notify', { message: '已替换说明正文（可按 Ctrl+Z 撤销）', type: 'success' })
  }

  emit('update:modelValue', ed.getHTML())
  emit('ai-applied')

  aiPanelOpen.value = false
  aiPreviewHtml.value = ''
  aiErrorMsg.value = ''
}
</script>

<template>
  <div
    class="flex flex-col rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-slate-900 overflow-hidden"
  >
    <!-- 顶部工具栏 -->
    <div
      v-if="editable !== false && editor"
      class="relative flex flex-wrap items-center gap-0.5 px-2.5 py-2 border-b border-slate-200/80 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-800/60"
    >
      <button
        type="button"
        class="toolbar-btn"
        title="撤销 (Ctrl+Z)"
        :disabled="!editor.can().undo()"
        @click="editor.chain().focus().undo().run()"
      >
        <Undo2 class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        title="重做 (Ctrl+Y)"
        :disabled="!editor.can().redo()"
        @click="editor.chain().focus().redo().run()"
      >
        <Redo2 class="w-4 h-4" />
      </button>

      <div class="toolbar-divider" />

      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('heading', { level: 1 }) }"
        title="一级标题"
        @click="editor.chain().focus().toggleHeading({ level: 1 }).run()"
      >
        <Heading1 class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('heading', { level: 2 }) }"
        title="二级标题"
        @click="editor.chain().focus().toggleHeading({ level: 2 }).run()"
      >
        <Heading2 class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('heading', { level: 3 }) }"
        title="三级标题"
        @click="editor.chain().focus().toggleHeading({ level: 3 }).run()"
      >
        <Heading3 class="w-4 h-4" />
      </button>

      <div class="toolbar-divider" />

      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('bold') }"
        title="加粗"
        @click="editor.chain().focus().toggleBold().run()"
      >
        <Bold class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('italic') }"
        title="斜体"
        @click="editor.chain().focus().toggleItalic().run()"
      >
        <Italic class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('underline') }"
        title="下划线"
        @click="editor.chain().focus().toggleUnderline().run()"
      >
        <UnderlineIcon class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('strike') }"
        title="删除线"
        @click="editor.chain().focus().toggleStrike().run()"
      >
        <Strikethrough class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('highlight') }"
        title="高亮标记"
        @click="editor.chain().focus().toggleHighlight().run()"
      >
        <Highlighter class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('code') }"
        title="行内代码"
        @click="editor.chain().focus().toggleCode().run()"
      >
        <Code class="w-4 h-4" />
      </button>

      <div class="toolbar-divider" />

      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive({ textAlign: 'left' }) }"
        title="左对齐"
        @click="editor.chain().focus().setTextAlign('left').run()"
      >
        <AlignLeft class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive({ textAlign: 'center' }) }"
        title="居中对齐"
        @click="editor.chain().focus().setTextAlign('center').run()"
      >
        <AlignCenter class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive({ textAlign: 'right' }) }"
        title="右对齐"
        @click="editor.chain().focus().setTextAlign('right').run()"
      >
        <AlignRight class="w-4 h-4" />
      </button>

      <div class="toolbar-divider" />

      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('bulletList') }"
        title="无序列表"
        @click="editor.chain().focus().toggleBulletList().run()"
      >
        <List class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('orderedList') }"
        title="有序列表"
        @click="editor.chain().focus().toggleOrderedList().run()"
      >
        <ListOrdered class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('taskList') }"
        title="待办清单"
        @click="editor.chain().focus().toggleTaskList().run()"
      >
        <CheckSquare class="w-4 h-4" />
      </button>

      <div class="toolbar-divider" />

      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('blockquote') }"
        title="引用块"
        @click="editor.chain().focus().toggleBlockquote().run()"
      >
        <Quote class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('codeBlock') }"
        title="代码块"
        @click="editor.chain().focus().toggleCodeBlock().run()"
      >
        <FileCode2 class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        title="分割线"
        @click="editor.chain().focus().setHorizontalRule().run()"
      >
        <Minus class="w-4 h-4" />
      </button>
      <button type="button" class="toolbar-btn" title="插入表格 (3x3)" @click="insertTable">
        <TableIcon class="w-4 h-4" />
      </button>
      <button
        type="button"
        class="toolbar-btn"
        :class="{ active: editor.isActive('link') }"
        title="插入/编辑链接"
        @click="openLinkEditor"
      >
        <Link2 class="w-4 h-4" />
      </button>
      <button type="button" class="toolbar-btn" title="插入图片 (也支持 Ctrl+V 粘贴截图)" @click="triggerImagePick">
        <ImagePlus class="w-4 h-4" />
      </button>

      <div class="ml-auto flex items-center gap-1.5 pl-2">
        <button
          type="button"
          class="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-xs border transition-colors"
          :class="
            tocOpen
              ? 'bg-indigo-50 text-indigo-700 border-indigo-200 dark:bg-indigo-950/60 dark:text-indigo-300 dark:border-indigo-800'
              : 'bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300 border-slate-200 dark:border-slate-700 hover:border-indigo-400'
          "
          title="展开/收起文档大纲目录 (H1-H3)"
          @click="tocOpen = !tocOpen; if (tocOpen) refreshToc()"
        >
          <ListTree class="w-3.5 h-3.5" />
          <span>大纲</span>
          <span
            v-if="tocItems.length > 0"
            class="px-1 rounded text-[10px] font-mono bg-slate-100 dark:bg-slate-800 text-slate-500 dark:text-slate-400"
          >
            {{ tocItems.length }}
          </span>
        </button>

        <button
          type="button"
          class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium transition-all shadow-sm"
          :class="
            aiPanelOpen
              ? 'bg-indigo-600 text-white'
              : 'bg-gradient-to-r from-indigo-500 to-purple-600 hover:from-indigo-600 hover:to-purple-700 text-white'
          "
          title="使用 MiniMax AI 优化富文本说明"
          @click="toggleAiPanel"
        >
          <Sparkles class="w-3.5 h-3.5" />
          <span>AI 优化</span>
        </button>
      </div>

      <input
        ref="fileInputRef"
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp,image/svg+xml"
        multiple
        class="hidden"
        @change="onFileSelected"
      />

      <!-- 链接输入浮层 -->
      <div
        v-if="showLinkPopover"
        class="absolute left-3 top-full mt-1 z-20 flex items-center gap-1.5 p-2 rounded-lg bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 shadow-lg"
      >
        <input
          v-model="linkUrlInput"
          type="text"
          placeholder="输入 https://... (留空移除链接)"
          class="w-64 px-2 py-1 text-xs rounded border border-slate-300 dark:border-slate-600 bg-slate-50 dark:bg-slate-900 focus:outline-none focus:border-indigo-500"
          @keydown.enter.prevent="applyLink"
          @keydown.esc="showLinkPopover = false"
        />
        <button
          type="button"
          class="px-2.5 py-1 rounded bg-indigo-600 hover:bg-indigo-700 text-white text-xs"
          @click="applyLink"
        >
          确定
        </button>
        <button
          type="button"
          class="px-2 py-1 rounded text-xs text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-700"
          @click="showLinkPopover = false"
        >
          取消
        </button>
      </div>
    </div>

    <!-- MiniMax AI 优化面板 -->
    <div
      v-if="editable !== false && aiPanelOpen"
      class="border-b border-indigo-200/80 dark:border-indigo-800/70 bg-indigo-50/50 dark:bg-indigo-950/25 px-3.5 py-3 space-y-2.5"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-xs">
          <span class="inline-flex items-center gap-1 font-semibold text-indigo-700 dark:text-indigo-300">
            <Sparkles class="w-3.5 h-3.5" />
            <span>MiniMax AI 优化</span>
          </span>
          <span
            class="px-2 py-0.5 rounded-full text-[11px] bg-white dark:bg-slate-800 border border-indigo-200 dark:border-indigo-800 text-slate-600 dark:text-slate-300"
          >
            作用范围：{{ aiScope === 'selection' ? '已选中片段' : '整篇说明' }}
          </span>
          <div
            class="inline-flex rounded-full p-0.5 bg-white dark:bg-slate-800 border border-indigo-200 dark:border-indigo-800 text-[11px]"
            title="快速模式减少推理耗时防超时；深度模式适合复杂长文档整理"
          >
            <button
              type="button"
              :disabled="aiLoading"
              class="px-2 py-0.5 rounded-full transition-colors disabled:opacity-50"
              :class="
                aiFastMode
                  ? 'bg-indigo-600 text-white'
                  : 'text-slate-500 hover:text-slate-800 dark:hover:text-slate-200'
              "
              @click="aiFastMode = true"
            >
              快速
            </button>
            <button
              type="button"
              :disabled="aiLoading"
              class="px-2 py-0.5 rounded-full transition-colors disabled:opacity-50"
              :class="
                !aiFastMode
                  ? 'bg-indigo-600 text-white'
                  : 'text-slate-500 hover:text-slate-800 dark:hover:text-slate-200'
              "
              @click="aiFastMode = false"
            >
              深度
            </button>
          </div>
        </div>

        <button
          type="button"
          class="p-1 rounded text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
          title="关闭 AI 面板"
          @click="closeAiPanel"
        >
          <X class="w-4 h-4" />
        </button>
      </div>

      <!-- 快捷模式按钮 -->
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          v-for="opt in aiModeOptions"
          :key="opt.key"
          type="button"
          :disabled="aiLoading"
          :title="opt.hint"
          class="px-2.5 py-1 rounded-lg text-xs border transition-colors disabled:opacity-50"
          :class="
            aiMode === opt.key
              ? 'bg-indigo-600 text-white border-indigo-600'
              : 'bg-white dark:bg-slate-900 text-slate-700 dark:text-slate-200 border-slate-200 dark:border-slate-700 hover:border-indigo-400'
          "
          @click="opt.key === 'custom' ? (aiMode = 'custom') : runAiOptimize(opt.key)"
        >
          {{ opt.label }}
        </button>

        <button
          v-if="aiMode !== 'custom' && !aiLoading && !aiPreviewHtml"
          type="button"
          class="ml-auto inline-flex items-center gap-1 px-3 py-1 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium"
          @click="runAiOptimize()"
        >
          <Sparkles class="w-3.5 h-3.5" />
          <span>开始优化</span>
        </button>
      </div>

      <!-- 自定义指令输入 -->
      <div v-if="aiMode === 'custom'" class="flex items-center gap-2">
        <input
          v-model="aiCustomInstruction"
          type="text"
          :disabled="aiLoading"
          placeholder="输入指令，例如：整理成上线前检查清单、把接口字段整理成表格..."
          class="flex-1 px-3 py-1.5 rounded-lg border border-indigo-200 dark:border-indigo-800 bg-white dark:bg-slate-900 text-xs focus:outline-none focus:border-indigo-500"
          @keydown.enter.prevent="runAiOptimize()"
        />
        <button
          type="button"
          :disabled="aiLoading"
          class="px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium disabled:opacity-50"
          @click="runAiOptimize()"
        >
          执行优化
        </button>
      </div>

      <!-- 生成中提示 -->
      <div
        v-if="aiLoading"
        class="flex items-center justify-between px-3 py-2.5 rounded-lg bg-white dark:bg-slate-900 border border-indigo-200 dark:border-indigo-800 text-xs"
      >
        <span class="inline-flex items-center gap-2 text-indigo-600 dark:text-indigo-400">
          <Loader2 class="w-4 h-4 animate-spin" />
          <span>{{ aiStatusText }}</span>
        </span>
        <button
          type="button"
          class="inline-flex items-center gap-1 px-2 py-1 rounded border border-rose-200 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/50"
          @click="stopAiOptimize"
        >
          <Square class="w-3 h-3 fill-current" />
          <span>停止</span>
        </button>
      </div>

      <!-- 错误提示 -->
      <div
        v-if="aiErrorMsg"
        class="flex items-center justify-between px-3 py-2 rounded-lg bg-rose-50 dark:bg-rose-950/60 border border-rose-200 dark:border-rose-800 text-xs text-rose-700 dark:text-rose-300"
      >
        <span>{{ aiErrorMsg }}</span>
        <button
          type="button"
          class="underline ml-2 shrink-0"
          @click="emit('open-settings')"
        >
          检查 AI 设置
        </button>
      </div>

      <!-- 预览与确认应用 -->
      <div
        v-if="aiPreviewHtml"
        class="rounded-xl border border-indigo-200 dark:border-indigo-800 bg-white dark:bg-slate-900 overflow-hidden shadow-sm"
      >
        <div
          class="px-3 py-2 border-b border-slate-200/80 dark:border-slate-800 bg-slate-50 dark:bg-slate-800/70 flex flex-wrap items-center justify-between gap-2"
        >
          <div class="flex flex-wrap items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
            <span class="font-semibold text-indigo-600 dark:text-indigo-400">优化结果预览</span>
            <span v-if="aiPreviewMeta" class="text-[11px] text-slate-400">
              {{ aiPreviewMeta.model }}
              <template v-if="aiPreviewMeta.tokens"> · {{ aiPreviewMeta.tokens }} tokens</template>
            </span>
            <span
              v-if="aiPreviewMeta?.protectedSecretCount"
              class="px-2 py-0.5 rounded-full text-[11px] bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800"
            >
              已本地脱敏保护 {{ aiPreviewMeta.protectedSecretCount }} 处凭据（不上传明文）
            </span>
          </div>

          <div class="flex items-center gap-1.5">
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium"
              @click="applyAiResult('replace')"
            >
              <Check class="w-3.5 h-3.5" />
              <span>{{ aiScope === 'selection' ? '替换选中内容' : '替换全文' }}</span>
            </button>
            <button
              type="button"
              class="px-2.5 py-1 rounded-lg border border-slate-200 dark:border-slate-700 text-xs hover:bg-slate-100 dark:hover:bg-slate-800"
              @click="applyAiResult('append')"
            >
              追加到文末
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2 py-1 rounded-lg border border-slate-200 dark:border-slate-700 text-xs hover:bg-slate-100 dark:hover:bg-slate-800"
              @click="runAiOptimize()"
            >
              <RefreshCw class="w-3 h-3" />
              <span>重新生成</span>
            </button>
            <button
              type="button"
              class="px-2 py-1 rounded-lg text-xs text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
              @click="aiPreviewHtml = ''"
            >
              取消
            </button>
          </div>
        </div>

        <div class="vault-editor max-h-72 overflow-y-auto" @click="handlePreviewClick">
          <div class="ProseMirror !min-h-0 !py-3" v-html="aiPreviewHtml" />
        </div>
      </div>
    </div>

    <!-- 编辑器正文区（相对定位，承载零跳动悬浮气泡与可折叠大纲） -->
    <div class="relative flex-1 flex min-h-0 bg-white dark:bg-slate-900">
      <div class="relative flex-1 flex flex-col min-w-0 min-h-0">
        <div ref="editorBodyRef" class="vault-editor relative flex-1 overflow-y-auto">
          <EditorContent :editor="editor" />

          <!-- 链接悬浮气泡（跟随光标正下方，不占文档流高度） -->
          <div
            v-if="editable !== false && linkBubble.visible"
            class="absolute z-20 flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl bg-white/95 dark:bg-slate-800/95 backdrop-blur border border-slate-200 dark:border-slate-700 shadow-lg text-xs"
            :style="{ top: `${linkBubble.top}px`, left: `${linkBubble.left}px` }"
            @mousedown.prevent
          >
            <Link2 class="w-3.5 h-3.5 text-indigo-500 shrink-0" />
            <span
              class="max-w-[180px] truncate font-mono text-[11px] text-slate-600 dark:text-slate-300"
              :title="`${linkBubble.href}（Ctrl+点击可直接打开）`"
            >
              {{ linkBubble.href }}
            </span>
            <button
              type="button"
              class="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800 hover:bg-indigo-100"
              @click="openEditorLink(linkBubble.href)"
            >
              <ExternalLink class="w-3 h-3" />
              <span>打开</span>
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 tbl-op-btn"
              title="复制链接"
              @click="copyEditorLink(linkBubble.href)"
            >
              <Copy class="w-3 h-3" />
            </button>
            <button type="button" class="tbl-op-btn" @click="openLinkEditor">
              修改
            </button>
            <button
              type="button"
              class="tbl-op-btn text-rose-600 dark:text-rose-400"
              title="取消链接"
              @click="editor?.chain().focus().unsetLink().run()"
            >
              移除
            </button>
          </div>
        </div>

        <!-- 表格悬浮操作条（右下角固定浮层，不占文档流高度） -->
        <div
          v-if="editable !== false && editor?.isActive('table')"
          class="absolute bottom-3 right-4 z-20 flex flex-wrap items-center gap-1 px-2.5 py-1.5 rounded-xl bg-white/95 dark:bg-slate-800/95 backdrop-blur border border-slate-200 dark:border-slate-700 shadow-lg text-xs"
          @mousedown.prevent
        >
          <span class="text-slate-400 mr-1">表格：</span>
          <button type="button" class="tbl-op-btn" @click="editor.chain().focus().addRowAfter().run()">
            +行
          </button>
          <button type="button" class="tbl-op-btn" @click="editor.chain().focus().deleteRow().run()">
            删行
          </button>
          <button type="button" class="tbl-op-btn" @click="editor.chain().focus().addColumnAfter().run()">
            +列
          </button>
          <button type="button" class="tbl-op-btn" @click="editor.chain().focus().deleteColumn().run()">
            删列
          </button>
          <button
            type="button"
            class="tbl-op-btn text-rose-600 dark:text-rose-400"
            @click="editor.chain().focus().deleteTable().run()"
          >
            <Trash2 class="w-3 h-3 inline mr-0.5" />删表
          </button>
        </div>
      </div>

      <!-- 可折叠大纲目录侧栏 -->
      <aside
        v-if="tocOpen"
        class="w-52 shrink-0 border-l border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/70 flex flex-col min-h-0"
      >
        <div
          class="px-3 py-2 border-b border-slate-200/80 dark:border-slate-800 flex items-center justify-between text-[11px] font-semibold text-slate-500 dark:text-slate-400"
        >
          <span>文档大纲</span>
          <button
            type="button"
            class="p-0.5 rounded hover:bg-slate-200/70 dark:hover:bg-slate-800"
            title="关闭大纲"
            @click="tocOpen = false"
          >
            <X class="w-3.5 h-3.5" />
          </button>
        </div>
        <div class="flex-1 overflow-y-auto p-2 space-y-0.5">
          <button
            v-for="item in tocItems"
            :key="`${item.idx}-${item.text}`"
            type="button"
            class="w-full text-left px-2 py-1 rounded-md text-xs text-slate-600 dark:text-slate-300 hover:bg-indigo-50 hover:text-indigo-700 dark:hover:bg-indigo-950/60 dark:hover:text-indigo-300 truncate transition-colors"
            :class="
              item.level === 1
                ? 'font-semibold'
                : item.level === 2
                  ? 'pl-4'
                  : 'pl-6 text-[11px] text-slate-500 dark:text-slate-400'
            "
            :title="item.text"
            @click="scrollToHeading(item.idx)"
          >
            {{ item.text }}
          </button>
          <div
            v-if="tocItems.length === 0"
            class="px-2 py-4 text-center text-[11px] text-slate-400 dark:text-slate-500"
          >
            暂无 H1–H3 标题
          </div>
        </div>
      </aside>
    </div>

    <!-- 图片全屏灯箱预览 -->
    <div
      v-if="lightbox.visible"
      class="fixed inset-0 z-50 flex flex-col bg-slate-950/85 backdrop-blur-sm"
      @click.self="lightbox.visible = false"
      @wheel.prevent="handleLightboxWheel"
    >
      <div
        class="h-12 shrink-0 px-4 flex items-center justify-between text-xs text-slate-200 border-b border-white/10"
      >
        <span class="truncate max-w-md font-medium">{{ lightbox.alt || '截图预览（双击正文图片可放大查看）' }}</span>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="p-1.5 rounded-lg hover:bg-white/10"
            title="缩小"
            @click="adjustLightboxScale(-0.25)"
          >
            <ZoomOut class="w-4 h-4" />
          </button>
          <span class="w-12 text-center font-mono">{{ Math.round(lightbox.scale * 100) }}%</span>
          <button
            type="button"
            class="p-1.5 rounded-lg hover:bg-white/10"
            title="放大"
            @click="adjustLightboxScale(0.25)"
          >
            <ZoomIn class="w-4 h-4" />
          </button>
          <button
            type="button"
            class="p-1.5 rounded-lg hover:bg-white/10"
            title="重置 1:1"
            @click="lightbox.scale = 1"
          >
            <RotateCcw class="w-4 h-4" />
          </button>
          <button
            type="button"
            class="p-1.5 rounded-lg hover:bg-rose-500/80 ml-1"
            title="关闭 (Esc)"
            @click="lightbox.visible = false"
          >
            <X class="w-4 h-4" />
          </button>
        </div>
      </div>
      <div
        class="flex-1 min-h-0 overflow-auto flex items-center justify-center p-6"
        @click.self="lightbox.visible = false"
      >
        <img
          :src="lightbox.src"
          :alt="lightbox.alt"
          class="max-w-full max-h-full rounded-lg shadow-2xl transition-transform duration-150 select-none"
          :style="{ transform: `scale(${lightbox.scale})` }"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.vault-editor :deep(.ProseMirror img) {
  cursor: zoom-in;
}
.toolbar-btn {
  @apply p-1.5 rounded-md text-slate-600 dark:text-slate-300 hover:bg-slate-200/80 dark:hover:bg-slate-700/80 disabled:opacity-35 disabled:pointer-events-none transition-colors;
}
.toolbar-btn.active {
  @apply bg-indigo-100 text-indigo-700 dark:bg-indigo-900/70 dark:text-indigo-300;
}
.toolbar-divider {
  @apply w-px h-4 bg-slate-300/80 dark:bg-slate-700 mx-1;
}
.tbl-op-btn {
  @apply px-2 py-0.5 rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300 hover:border-indigo-400;
}
</style>
