<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { Marked } from 'marked'
import {
  Bold,
  Check,
  CheckSquare,
  Code,
  Code2,
  Columns2,
  Eye,
  FileCode,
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
  RefreshCw,
  RotateCcw,
  Sparkles,
  Square,
  Strikethrough,
  Table as TableIcon,
  X,
  ZoomIn,
  ZoomOut
} from 'lucide-vue-next'
import type { AiOptimizeMode, AiProjectContext } from '../../shared/types'
import { sanitizeMarkdownHtml, stripNonCheckboxInputs } from '../utils/markdownPreview'

type ViewMode = 'split' | 'source' | 'preview'

interface TocItem {
  id: string
  level: number
  text: string
}

const props = defineProps<{
  modelValue: string
  docId?: string | null
  editable?: boolean
  projectContext?: AiProjectContext
  hasAiKey?: boolean
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
  (e: 'ai-applied', payload: { scope: 'selection' | 'document' }): void
  (e: 'open-settings'): void
  (e: 'notify', payload: { message: string; type: 'success' | 'error' | 'info' }): void
}>()

// 待渲染任务项的源码行号队列：渲染 checkbox 时按序注入 data-task-line，
// 点击时按行号回写源码，避免用 DOM 序号与源码正则计数对齐而错位
let taskLineQueue: number[] = []

// 独立 Marked 实例（支持 ==高亮== 语法），避免污染全局 marked 单例
const mdParser = new Marked({
  gfm: true,
  breaks: true,
  renderer: {
    checkbox({ checked }) {
      const line = taskLineQueue.shift()
      const lineAttr = line !== undefined && line >= 0 ? ` data-task-line="${line}"` : ''
      return `<input ${checked ? 'checked="" ' : ''}disabled="" type="checkbox"${lineAttr}> `
    }
  },
  extensions: [
    {
      name: 'highlight',
      level: 'inline',
      start(src: string) {
        return src.indexOf('==')
      },
      tokenizer(src: string) {
        const match = /^==([^\n=][\s\S]*?[^\n=]?|[^\n=])==/.exec(src)
        if (!match) return undefined
        const inner = match[1]
        return {
          type: 'highlight',
          raw: match[0],
          text: inner,
          tokens: this.lexer.inlineTokens(inner)
        }
      },
      renderer(token) {
        const tokens = (token as { tokens?: unknown[] }).tokens || []
        return `<mark>${this.parser.parseInline(tokens as never)}</mark>`
      }
    }
  ]
})

const viewMode = ref<ViewMode>('source')
const effectiveMode = computed<ViewMode>(() =>
  props.editable === false ? 'preview' : viewMode.value
)

// 可折叠大纲目录状态
const tocOpen = ref(false)

const rootRef = ref<HTMLElement | null>(null)
const toolbarRef = ref<HTMLElement | null>(null)
const tocListRef = ref<HTMLElement | null>(null)
const textareaRef = ref<HTMLTextAreaElement | null>(null)
const previewRef = ref<HTMLDivElement | null>(null)
const fileInputRef = ref<HTMLInputElement | null>(null)
const toolbarHeight = ref(45)
const activeHeadingId = ref('')

// 图片灯箱预览状态
const lightbox = ref<{
  visible: boolean
  src: string
  alt: string
  scale: number
}>({
  visible: false,
  src: '',
  alt: '',
  scale: 1
})

function openLightbox(src: string, alt = ''): void {
  lightbox.value = { visible: true, src, alt, scale: 1 }
}

function adjustLightboxScale(delta: number): void {
  const next = Math.min(3, Math.max(0.4, Number((lightbox.value.scale + delta).toFixed(2))))
  lightbox.value.scale = next
}

function handleLightboxWheel(e: WheelEvent): void {
  adjustLightboxScale(e.deltaY < 0 ? 0.15 : -0.15)
}

function handleGlobalKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape' && lightbox.value.visible) {
    lightbox.value.visible = false
  }
}

window.addEventListener('keydown', handleGlobalKeydown)

interface MdTokenLike {
  type: string
  raw?: string
  task?: boolean
  items?: MdTokenLike[]
  tokens?: MdTokenLike[]
}

const BLOCK_LEAF_TOKEN_TYPES = new Set([
  'paragraph',
  'heading',
  'code',
  'html',
  'table',
  'hr',
  'space',
  'def'
])

// 按 lexer token 树顺序定位每个任务项在源码中的行号（0 起）。
// 代码块/注释/原始 HTML 中的 "- [ ]" 不是任务 token，不会进入队列；
// 引用块、有序列表（1. / 1)）、嵌套列表的任务项都能定位到真实行。
// 定位失败时记 -1，渲染出的 checkbox 不带行号、不可勾选，宁可不改也不改错。
function collectTaskSourceLines(tokens: MdTokenLike[], rawMd: string): number[] {
  const src = rawMd.replace(/\r\n?/g, '\n')
  const lines: number[] = []
  let cursor = 0

  const lineAt = (idx: number): number => src.slice(0, idx).split('\n').length - 1
  const locate = (needle: string): number => (needle ? src.indexOf(needle, cursor) : -1)

  // 跳过一整个块级 token，避免其内部与任务行相同的文本被后续任务误匹配
  function advancePastBlock(raw: string): void {
    if (!raw) return
    const idx = locate(raw)
    if (idx !== -1) {
      cursor = idx + raw.length
      return
    }
    // 引用块子 token 的 raw 已去掉 "> " 前缀：按相同行数跳过源码行
    const first = raw.split('\n')[0].trimStart()
    const firstIdx = locate(first)
    if (firstIdx === -1) return
    const lineCount = raw.replace(/\n$/, '').split('\n').length
    let pos = src.lastIndexOf('\n', firstIdx - 1) + 1
    for (let i = 0; i < lineCount; i += 1) {
      const nl = src.indexOf('\n', pos)
      if (nl === -1) {
        pos = src.length
        break
      }
      pos = nl + 1
    }
    cursor = Math.max(cursor, pos)
  }

  function walk(list: MdTokenLike[]): void {
    for (const token of list) {
      if (token.type === 'list' && token.items) {
        const first = (token.raw || '').split('\n')[0].trimStart()
        const idx = locate(first)
        if (idx !== -1) cursor = idx
        for (const item of token.items) {
          walkItem(item)
        }
      } else if (token.type === 'blockquote' && token.tokens) {
        const first = (token.raw || '').split('\n')[0]
        const idx = locate(first)
        if (idx !== -1) cursor = idx
        walk(token.tokens)
      } else if (BLOCK_LEAF_TOKEN_TYPES.has(token.type)) {
        advancePastBlock(token.raw || '')
      }
      // 行内 token（text/checkbox/link 等）不移动 cursor
    }
  }

  function walkItem(item: MdTokenLike): void {
    const needle = (item.raw || '').split('\n')[0].trimStart()
    const idx = locate(needle)
    if (item.task) {
      lines.push(idx === -1 ? -1 : lineAt(idx))
    }
    if (idx !== -1) {
      cursor = idx + needle.length
    }
    if (item.tokens) {
      walk(item.tokens)
    }
  }

  walk(tokens)
  return lines
}

function renderMarkdownWithMetadata(
  rawMd: string,
  options: { assignHeadingIds: boolean; allowTaskToggle: boolean }
): { html: string; toc: TocItem[] } {
  const md = rawMd || ''
  if (!md.trim()) {
    return { html: '', toc: [] }
  }

  const tokens = mdParser.lexer(md)
  taskLineQueue = collectTaskSourceLines(tokens as unknown as MdTokenLike[], md)
  let parsedHtml: string
  try {
    parsedHtml = mdParser.parser(tokens) as string
  } finally {
    taskLineQueue = []
  }
  // 与预览共用收紧后的白名单（见 utils/markdownPreview.ts）
  const sanitized = sanitizeMarkdownHtml(parsedHtml)

  if (typeof DOMParser === 'undefined') {
    return { html: sanitized, toc: [] }
  }

  const doc = new DOMParser().parseFromString(sanitized, 'text/html')
  stripNonCheckboxInputs(doc.body)
  const toc: TocItem[] = []

  const headings = doc.body.querySelectorAll('h1, h2, h3')
  headings.forEach((heading, idx) => {
    const level = Number(heading.tagName.slice(1))
    const text = (heading.textContent || '').trim()
    const id = `vault-md-h-${idx}`
    if (options.assignHeadingIds) {
      heading.id = id
    }
    if (text) {
      toc.push({ id, level, text })
    }
  })

  const checkboxes = doc.body.querySelectorAll('input[type="checkbox"]')
  checkboxes.forEach((box) => {
    const inputEl = box as HTMLInputElement
    const li = inputEl.closest('li')
    const checked = inputEl.hasAttribute('checked')
    // 只有带源码行号的任务 checkbox 可勾选；原始 HTML checkbox 一律禁用，避免错位回写
    if (options.allowTaskToggle && inputEl.hasAttribute('data-task-line')) {
      inputEl.removeAttribute('disabled')
    } else {
      inputEl.setAttribute('disabled', 'true')
    }
    if (li) {
      li.classList.add('md-task-item')
      if (checked) {
        li.classList.add('md-task-done')
      }
    }
  })

  doc.body.querySelectorAll('a').forEach((a) => {
    a.setAttribute('rel', 'noopener noreferrer')
  })

  return { html: doc.body.innerHTML, toc }
}

const previewRender = computed(() =>
  renderMarkdownWithMetadata(props.modelValue, {
    assignHeadingIds: true,
    allowTaskToggle: props.editable !== false
  })
)

const renderedHtml = computed(() => previewRender.value.html)
const tocItems = computed(() => previewRender.value.toc)

function getHeadingScrollContainer(): HTMLElement | null {
  if (effectiveMode.value === 'split') return previewRef.value
  if (effectiveMode.value === 'preview') return outerScrollEl
  return null
}

function findScrollParent(el: HTMLElement | null): HTMLElement | null {
  let curr = el?.parentElement || null
  while (curr) {
    const style = window.getComputedStyle(curr)
    if (/(auto|scroll)/.test(style.overflowY)) {
      return curr
    }
    curr = curr.parentElement
  }
  return null
}

let outerScrollEl: HTMLElement | null = null
let toolbarResizeObserver: ResizeObserver | null = null
let scrollSpyRaf = 0
let scrollSpyLockTimer: number | null = null
let isProgrammaticScroll = false

function ensureTocButtonVisible(btn: HTMLElement | null | undefined): void {
  const list = tocListRef.value
  if (!list || !btn) return
  const listRect = list.getBoundingClientRect()
  const btnRect = btn.getBoundingClientRect()
  if (btnRect.top < listRect.top) {
    list.scrollTop -= listRect.top - btnRect.top + 8
  } else if (btnRect.bottom > listRect.bottom) {
    list.scrollTop += btnRect.bottom - listRect.bottom + 8
  }
}

function updateActiveHeading(): void {
  if (isProgrammaticScroll) return
  const items = tocItems.value
  if (items.length === 0) {
    activeHeadingId.value = ''
    return
  }
  if (effectiveMode.value === 'source') return

  const container = getHeadingScrollContainer()
  const previewEl = previewRef.value
  if (!container || !previewEl) {
    activeHeadingId.value = items[0].id
    return
  }

  const headings = Array.from(previewEl.querySelectorAll<HTMLElement>('h1[id], h2[id], h3[id]'))
  if (headings.length === 0) {
    activeHeadingId.value = ''
    return
  }

  const containerRect = container.getBoundingClientRect()
  const stickyOffset = effectiveMode.value === 'preview' ? toolbarHeight.value : 0
  const triggerY = containerRect.top + stickyOffset + 32

  let matchedId = headings[0].id
  for (const h of headings) {
    if (h.getBoundingClientRect().top <= triggerY) {
      matchedId = h.id
    } else {
      break
    }
  }

  // 若已滚动至最底部，优先高亮最后一个可见末段标题
  const atBottom =
    container.scrollHeight > container.clientHeight &&
    container.scrollTop + container.clientHeight >= container.scrollHeight - 8
  if (atBottom) {
    const last = headings[headings.length - 1]
    if (last.getBoundingClientRect().top < containerRect.bottom) {
      matchedId = last.id
    }
  }

  if (activeHeadingId.value !== matchedId) {
    activeHeadingId.value = matchedId
    nextTick(() => {
      const btn = tocListRef.value?.querySelector<HTMLElement>(`[data-toc-id="${matchedId}"]`)
      ensureTocButtonVisible(btn)
    })
  }
}

function releaseProgrammaticScrollLock(): void {
  isProgrammaticScroll = false
  if (scrollSpyLockTimer) {
    window.clearTimeout(scrollSpyLockTimer)
    scrollSpyLockTimer = null
  }
}

function scheduleScrollSpy(): void {
  if (isProgrammaticScroll) return
  if (scrollSpyRaf) return
  scrollSpyRaf = window.requestAnimationFrame(() => {
    scrollSpyRaf = 0
    updateActiveHeading()
  })
}

function handleOuterScroll(): void {
  if (effectiveMode.value === 'preview') {
    scheduleScrollSpy()
  }
}

function handlePreviewScroll(): void {
  syncScroll('preview')
  if (effectiveMode.value === 'split') {
    scheduleScrollSpy()
  }
}

function scrollToHeading(id: string): void {
  if (effectiveMode.value === 'source') {
    viewMode.value = 'split'
  }
  if (toolbarRef.value) {
    toolbarHeight.value = Math.ceil(toolbarRef.value.getBoundingClientRect().height)
  }
  activeHeadingId.value = id
  isProgrammaticScroll = true
  if (scrollSpyLockTimer) window.clearTimeout(scrollSpyLockTimer)
  scrollSpyLockTimer = window.setTimeout(() => {
    isProgrammaticScroll = false
    scrollSpyLockTimer = null
  }, 700)

  nextTick(() => {
    const btn = tocListRef.value?.querySelector<HTMLElement>(`[data-toc-id="${id}"]`)
    ensureTocButtonVisible(btn)

    const target = previewRef.value?.querySelector(`#${id}`)
    if (!(target instanceof HTMLElement)) {
      releaseProgrammaticScrollLock()
      return
    }
    const container = getHeadingScrollContainer()
    if (container) {
      const containerRect = container.getBoundingClientRect()
      const targetRect = target.getBoundingClientRect()
      const stickyOffset = effectiveMode.value === 'preview' ? toolbarHeight.value + 16 : 16
      const maxTop = Math.max(0, container.scrollHeight - container.clientHeight)
      const rawTop = container.scrollTop + (targetRect.top - containerRect.top) - stickyOffset
      const clampedTop = Math.min(maxTop, Math.max(0, rawTop))
      container.scrollTo({ top: clampedTop, behavior: 'smooth' })
    } else {
      target.scrollIntoView({ behavior: 'smooth', block: 'start' })
    }
  })
}

// 源码与预览双栏同步滚动（单向防回弹锁）
let scrollSyncSource: 'source' | 'preview' | null = null
let scrollSyncTimer: number | null = null

function syncScroll(from: 'source' | 'preview'): void {
  if (effectiveMode.value !== 'split') return
  if (scrollSyncSource && scrollSyncSource !== from) return

  const srcEl = from === 'source' ? textareaRef.value : previewRef.value
  const dstEl = from === 'source' ? previewRef.value : textareaRef.value
  if (!srcEl || !dstEl) return

  const srcMax = srcEl.scrollHeight - srcEl.clientHeight
  const dstMax = dstEl.scrollHeight - dstEl.clientHeight
  if (srcMax <= 0 || dstMax <= 0) return

  scrollSyncSource = from
  const ratio = srcEl.scrollTop / srcMax
  dstEl.scrollTop = ratio * dstMax

  if (scrollSyncTimer) window.clearTimeout(scrollSyncTimer)
  scrollSyncTimer = window.setTimeout(() => {
    scrollSyncSource = null
  }, 60)
}

// 点击预览区交互：待办勾选同步回源码 + 链接安全打开
// 按渲染时注入的源码行号定位任务行（支持引用块前缀、有序列表 1. / 1) 与嵌套缩进）
function toggleMarkdownTaskAtLine(md: string, lineIdx: number): string | null {
  const lines = md.split('\n')
  if (lineIdx < 0 || lineIdx >= lines.length) return null
  const match = /^(\s*(?:>\s*)*\s*(?:[-*+]|\d{1,9}[.)])\s+\[)([ xX])(\](?:\s.*)?)$/.exec(
    lines[lineIdx]
  )
  if (!match) return null
  const nextMark = match[2].toLowerCase() === 'x' ? ' ' : 'x'
  lines[lineIdx] = `${match[1]}${nextMark}${match[3]}`
  return lines.join('\n')
}

function handlePreviewClick(e: MouseEvent): void {
  const target = e.target as HTMLElement | null
  if (!target) return

  if (target instanceof HTMLInputElement && target.type === 'checkbox') {
    // 阻止浏览器先行翻转勾选状态，统一以源码回写后的重渲染为准
    e.preventDefault()
    if (props.editable === false) {
      return
    }
    const lineAttr = target.getAttribute('data-task-line')
    if (lineAttr !== null) {
      const nextMd = toggleMarkdownTaskAtLine(props.modelValue || '', Number(lineAttr))
      if (nextMd !== null) {
        emit('update:modelValue', nextMd)
      }
    }
    return
  }

  const anchor = target.closest('a')
  if (anchor) {
    e.preventDefault()
    const href = (anchor.getAttribute('href') || '').trim()
    if (href) {
      void openPreviewLink(href)
    }
  }
}

const EXECUTABLE_LINK_EXT =
  /\.(exe|bat|cmd|com|scr|msi|ps1|vbs|vbe|js|jse|wsf|wsh|jar|lnk|dll|app|dmg|pkg|sh|bash|zsh|command|scpt|reg|hta|cpl|inf|url)(?:[?#].*)?$/i

// 预览链接分类打开：网页/邮件/电话正常打开；锚点站内滚动；
// UNC 与可执行文件拒绝；本地路径需用户确认。避免文档里的链接
// 一次点击就触发 SMB 访问或启动本地程序。
async function openPreviewLink(href: string): Promise<void> {
  const notify = (message: string, type: 'error' | 'info') => emit('notify', { message, type })

  if (href.startsWith('#')) {
    let id = href.slice(1)
    try {
      id = decodeURIComponent(id)
    } catch {
      // 锚点含非法转义时按原文查找
    }
    const el = id ? previewRef.value?.querySelector(`#${CSS.escape(id)}`) : null
    el?.scrollIntoView({ behavior: 'smooth', block: 'start' })
    return
  }

  if (/^(https?|mailto|tel):/i.test(href)) {
    const res = await window.vaultApi.openLocation(href)
    if (!res.ok) notify(res.message || '无法打开链接', 'error')
    return
  }

  if (/^vault-asset:/i.test(href)) {
    notify('附件链接不支持直接打开，可双击图片放大查看', 'info')
    return
  }

  // UNC / 协议相对地址：可能触发 SMB 凭据泄漏或远程程序启动，直接拒绝
  if (href.startsWith('\\\\') || href.startsWith('//')) {
    notify('出于安全原因，已拒绝打开网络共享（UNC）链接', 'error')
    return
  }

  if (EXECUTABLE_LINK_EXT.test(href)) {
    notify('出于安全原因，已拒绝打开可执行文件链接', 'error')
    return
  }

  // 其余视为本地路径（盘符/绝对/相对/file:）：确认后才交给系统打开
  const localPath = href.replace(/^file:\/\//i, '')
  const confirmed = window.confirm(`该链接指向本地路径：\n${localPath}\n\n确定要打开吗？`)
  if (!confirmed) return
  const res = await window.vaultApi.openLocation(localPath)
  if (!res.ok) notify(res.message || '无法打开该路径', 'error')
}

function handlePreviewDblClick(e: MouseEvent): void {
  const target = e.target as HTMLElement | null
  if (target instanceof HTMLImageElement && target.src) {
    openLightbox(target.src, target.alt || '')
  }
}

// 源码编辑与工具栏快捷插入
function updateSourceText(next: string, selStart?: number, selEnd?: number): void {
  emit('update:modelValue', next)
  if (selStart !== undefined) {
    nextTick(() => {
      const ta = textareaRef.value
      if (!ta) return
      ta.focus()
      ta.setSelectionRange(selStart, selEnd ?? selStart)
    })
  }
}

function ensureEditableSourceView(): boolean {
  if (props.editable === false) return false
  if (viewMode.value === 'preview') {
    viewMode.value = 'split'
  }
  return true
}

function wrapSelection(before: string, after: string, placeholder: string): void {
  if (!ensureEditableSourceView()) return
  nextTick(() => {
    const ta = textareaRef.value
    const value = props.modelValue || ''
    const start = ta ? ta.selectionStart : value.length
    const end = ta ? ta.selectionEnd : value.length
    const selected = value.slice(start, end)
    const content = selected || placeholder
    const next = value.slice(0, start) + before + content + after + value.slice(end)
    const cursorStart = start + before.length
    const cursorEnd = cursorStart + content.length
    updateSourceText(next, cursorStart, cursorEnd)
  })
}

function toggleLinePrefix(prefix: string): void {
  if (!ensureEditableSourceView()) return
  nextTick(() => {
    const ta = textareaRef.value
    const value = props.modelValue || ''
    const start = ta ? ta.selectionStart : value.length
    const end = ta ? ta.selectionEnd : value.length

    const lineStart = value.lastIndexOf('\n', Math.max(0, start - 1)) + 1
    const rawLineEnd = value.indexOf('\n', end)
    const lineEnd = rawLineEnd === -1 ? value.length : rawLineEnd

    const block = value.slice(lineStart, lineEnd)
    const lines = block.split('\n')
    const allHave = lines.every((line) => line.startsWith(prefix))
    const headingRegex = /^#{1,3}\s+/

    const transformed = lines.map((line) => {
      if (allHave) {
        return line.slice(prefix.length)
      }
      if (headingRegex.test(prefix) && headingRegex.test(line)) {
        return prefix + line.replace(headingRegex, '')
      }
      return prefix + line
    })

    const nextBlock = transformed.join('\n')
    const next = value.slice(0, lineStart) + nextBlock + value.slice(lineEnd)
    updateSourceText(next, lineStart, lineStart + nextBlock.length)
  })
}

function insertBlockSnippet(snippet: string): void {
  if (!ensureEditableSourceView()) return
  nextTick(() => {
    const ta = textareaRef.value
    const value = props.modelValue || ''
    const start = ta ? ta.selectionStart : value.length
    const end = ta ? ta.selectionEnd : value.length
    const needLeadingNl = start > 0 && value[start - 1] !== '\n' ? '\n\n' : ''
    const needTrailingNl = end < value.length && value[end] !== '\n' ? '\n\n' : ''
    const inserted = `${needLeadingNl}${snippet}${needTrailingNl}`
    const next = value.slice(0, start) + inserted + value.slice(end)
    const pos = start + inserted.length
    updateSourceText(next, pos, pos)
  })
}

// 链接弹窗
const showLinkPopover = ref(false)
const linkUrlInput = ref('')
const linkLabelInput = ref('')
let pendingLinkRange: { start: number; end: number } | null = null

function openLinkEditor(): void {
  if (!ensureEditableSourceView()) return
  nextTick(() => {
    const ta = textareaRef.value
    const value = props.modelValue || ''
    const start = ta ? ta.selectionStart : value.length
    const end = ta ? ta.selectionEnd : value.length
    pendingLinkRange = { start, end }
    linkLabelInput.value = value.slice(start, end)
    linkUrlInput.value = ''
    showLinkPopover.value = true
  })
}

function applyLink(): void {
  const url = linkUrlInput.value.trim()
  showLinkPopover.value = false
  if (!url) return
  const label = linkLabelInput.value.trim() || url
  const value = props.modelValue || ''
  const range = pendingLinkRange ?? { start: value.length, end: value.length }
  const mdLink = `[${label}](${url})`
  const next = value.slice(0, range.start) + mdLink + value.slice(range.end)
  const pos = range.start + mdLink.length
  updateSourceText(next, pos, pos)
}

// 键盘增强：Tab 缩进、Enter 列表续行、Ctrl+B/I/K 快捷键
function handleSourceKeydown(e: KeyboardEvent): void {
  if (props.editable === false) return
  const ta = textareaRef.value
  if (!ta) return

  if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey) {
    const key = e.key.toLowerCase()
    if (key === 'b') {
      e.preventDefault()
      wrapSelection('**', '**', '加粗文字')
      return
    }
    if (key === 'i') {
      e.preventDefault()
      wrapSelection('*', '*', '斜体文字')
      return
    }
    if (key === 'k') {
      e.preventDefault()
      openLinkEditor()
      return
    }
  }

  if (e.key === 'Tab') {
    e.preventDefault()
    const value = props.modelValue || ''
    const start = ta.selectionStart
    const end = ta.selectionEnd
    if (start === end && !e.shiftKey) {
      const next = value.slice(0, start) + '  ' + value.slice(end)
      updateSourceText(next, start + 2, start + 2)
      return
    }
    const lineStart = value.lastIndexOf('\n', Math.max(0, start - 1)) + 1
    const rawLineEnd = value.indexOf('\n', end)
    const lineEnd = rawLineEnd === -1 ? value.length : rawLineEnd
    const lines = value.slice(lineStart, lineEnd).split('\n')
    const out = lines.map((line) => {
      if (e.shiftKey) {
        return line.startsWith('  ') ? line.slice(2) : line.startsWith('\t') ? line.slice(1) : line
      }
      return '  ' + line
    })
    const block = out.join('\n')
    updateSourceText(value.slice(0, lineStart) + block + value.slice(lineEnd), lineStart, lineStart + block.length)
    return
  }

  if (e.key === 'Enter' && !e.shiftKey && !e.ctrlKey && !e.metaKey) {
    const value = props.modelValue || ''
    const pos = ta.selectionStart
    if (pos !== ta.selectionEnd) return
    const lineStart = value.lastIndexOf('\n', Math.max(0, pos - 1)) + 1
    const lineBeforeCursor = value.slice(lineStart, pos)

    const taskMatch = /^(\s*)([-*+]\s+\[[ xX]\]\s+)(.*)$/.exec(lineBeforeCursor)
    if (taskMatch) {
      e.preventDefault()
      if (!taskMatch[3].trim()) {
        // 空待办项再次回车自动退出列表
        const next = value.slice(0, lineStart) + value.slice(pos)
        updateSourceText(next, lineStart, lineStart)
      } else {
        const prefix = `${taskMatch[1]}- [ ] `
        const next = value.slice(0, pos) + '\n' + prefix + value.slice(pos)
        const nextPos = pos + 1 + prefix.length
        updateSourceText(next, nextPos, nextPos)
      }
      return
    }

    const listMatch = /^(\s*)([-*+]|(\d+)\.)\s+(.*)$/.exec(lineBeforeCursor)
    if (listMatch) {
      e.preventDefault()
      if (!listMatch[4].trim()) {
        const next = value.slice(0, lineStart) + value.slice(pos)
        updateSourceText(next, lineStart, lineStart)
      } else {
        const nextBullet = listMatch[3] ? `${Number(listMatch[3]) + 1}.` : listMatch[2]
        const prefix = `${listMatch[1]}${nextBullet} `
        const next = value.slice(0, pos) + '\n' + prefix + value.slice(pos)
        const nextPos = pos + 1 + prefix.length
        updateSourceText(next, nextPos, nextPos)
      }
      return
    }

    const quoteMatch = /^(\s*>\s*)(.*)$/.exec(lineBeforeCursor)
    if (quoteMatch && quoteMatch[2].trim()) {
      e.preventDefault()
      const prefix = quoteMatch[1]
      const next = value.slice(0, pos) + '\n' + prefix + value.slice(pos)
      const nextPos = pos + 1 + prefix.length
      updateSourceText(next, nextPos, nextPos)
    }
  }
}

// 图片保存与粘贴/拖拽插入
async function saveAndInsertImageFile(file: File): Promise<void> {
  if (props.editable === false) return
  if (!file.type.startsWith('image/')) return

  try {
    const reader = new FileReader()
    const base64 = await new Promise<string>((resolve, reject) => {
      reader.onload = () => {
        const res = String(reader.result || '')
        const idx = res.indexOf(',')
        resolve(idx >= 0 ? res.slice(idx + 1) : res)
      }
      reader.onerror = () => reject(reader.error)
      reader.readAsDataURL(file)
    })

    const assetUrl = await window.vaultApi.saveImage({
      dataBase64: base64,
      mimeType: file.type,
      originalName: file.name
    })

    const alt = (file.name || '截图').replace(/[\[\]]/g, '')
    insertBlockSnippet(`![${alt}](${assetUrl})`)
    emit('notify', { message: '图片已保存到本地档案附件目录', type: 'success' })
  } catch (err) {
    emit('notify', { message: `图片保存失败：${String(err)}`, type: 'error' })
  }
}

async function handleSourcePaste(e: ClipboardEvent): Promise<void> {
  if (props.editable === false) return
  const items = e.clipboardData?.items
  if (!items) return
  const imageFiles: File[] = []
  for (let i = 0; i < items.length; i += 1) {
    const item = items[i]
    if (item.kind === 'file' && item.type.startsWith('image/')) {
      const f = item.getAsFile()
      if (f) imageFiles.push(f)
    }
  }
  if (imageFiles.length > 0) {
    e.preventDefault()
    for (const file of imageFiles) {
      await saveAndInsertImageFile(file)
    }
  }
}

async function handleSourceDrop(e: DragEvent): Promise<void> {
  if (props.editable === false) return
  const files = Array.from(e.dataTransfer?.files || []).filter((f) => f.type.startsWith('image/'))
  if (files.length === 0) return
  e.preventDefault()
  for (const file of files) {
    await saveAndInsertImageFile(file)
  }
}

function triggerImageUpload(): void {
  if (!ensureEditableSourceView()) return
  fileInputRef.value?.click()
}

async function onFileSelected(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement
  const files = input.files
  if (!files) return
  for (let i = 0; i < files.length; i += 1) {
    await saveAndInsertImageFile(files[i])
  }
  input.value = ''
}

// MiniMax AI 优化面板状态与逻辑
const aiPanelOpen = ref(false)
const aiMode = ref<AiOptimizeMode>('structure')
const aiCustomInstruction = ref('')
const aiFastMode = ref(true)
const aiLoading = ref(false)
const aiStage = ref<'connecting' | 'thinking' | 'generating'>('connecting')
const aiThinkingChars = ref(0)
const aiContentChars = ref(0)
const aiScope = ref<'selection' | 'document'>('document')
const aiPreviewMd = ref('')
const aiPreviewMeta = ref<{ model: string; tokens?: number; protectedSecretCount?: number } | null>(null)
const aiErrorMsg = ref('')
const aiCapturedMd = ref('')
const aiCapturedRange = ref<{ from: number; to: number } | null>(null)
// 生成时捕获的文档标识与全文快照，应用前比对，防止结果落到错误/已变更文档
const aiCapturedDocId = ref<string | null>(null)
const aiCapturedFullMd = ref('')
let activeAiRequestId = ''
let unlistenAiProgress: (() => void) | null = null

const aiPreviewHtml = computed(() => {
  if (!aiPreviewMd.value) return ''
  return renderMarkdownWithMetadata(aiPreviewMd.value, {
    assignHeadingIds: false,
    allowTaskToggle: false
  }).html
})

const aiModeOptions: Array<{ key: AiOptimizeMode; label: string; hint: string }> = [
  { key: 'structure', label: '结构化排版', hint: '自动整理标题层级、列表、表格与代码块' },
  { key: 'polish', label: '专业润色', hint: '提升表达清晰度与技术文档可读性' },
  { key: 'summary', label: '提炼摘要与待办', hint: '生成核心要点总结与 - [ ] 待办清单' },
  { key: 'complete', label: '按项目信息补全', hint: '结合项目名称/类型/位置/描述补全说明' },
  { key: 'custom', label: '自定义指令', hint: '按你的特定要求改写或整理' }
]

const aiStatusText = computed(() => {
  if (!aiLoading.value) return ''
  if (aiStage.value === 'connecting') return '正在连接 AI 模型...'
  if (aiStage.value === 'thinking') {
    return aiThinkingChars.value > 0
      ? `AI 正在思考推理（${aiThinkingChars.value} 字）...`
      : 'AI 正在思考...'
  }
  return aiContentChars.value > 0
    ? `AI 正在流式生成（已输出 ${aiContentChars.value} 字）...`
    : 'AI 正在生成优化结果...'
})

function ensureAiProgressListener(): void {
  if (unlistenAiProgress) return
  unlistenAiProgress = window.vaultApi.onAiProgress((progress) => {
    if (!aiLoading.value || progress.requestId !== activeAiRequestId) return
    aiStage.value = progress.stage
    aiThinkingChars.value = progress.thinkingChars
    aiContentChars.value = progress.contentChars
  })
}

function captureCurrentContext(): void {
  const value = props.modelValue || ''
  aiCapturedDocId.value = props.docId ?? null
  aiCapturedFullMd.value = value
  const ta = textareaRef.value
  if (ta && effectiveMode.value !== 'preview' && ta.selectionStart !== ta.selectionEnd) {
    aiScope.value = 'selection'
    aiCapturedRange.value = { from: ta.selectionStart, to: ta.selectionEnd }
    aiCapturedMd.value = value.slice(ta.selectionStart, ta.selectionEnd)
  } else {
    aiScope.value = 'document'
    aiCapturedRange.value = null
    aiCapturedMd.value = value
  }
}

function toggleAiPanel(): void {
  if (aiPanelOpen.value) {
    closeAiPanel()
    return
  }
  aiErrorMsg.value = ''
  aiPreviewMd.value = ''
  aiPreviewMeta.value = null
  captureCurrentContext()
  aiPanelOpen.value = true
}

async function runAiOptimize(modeOverride?: AiOptimizeMode): Promise<void> {
  if (aiLoading.value) return
  if (modeOverride) aiMode.value = modeOverride

  if (aiMode.value === 'custom' && !aiCustomInstruction.value.trim()) {
    aiErrorMsg.value = '请先输入自定义优化指令'
    return
  }

  captureCurrentContext()
  if (!aiCapturedMd.value.trim() && aiMode.value !== 'complete') {
    aiErrorMsg.value = '当前说明为空，可选择「按项目信息补全」从头生成，或先写几句要点。'
    return
  }

  ensureAiProgressListener()
  const requestId = `ai-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
  const requestDocId = props.docId ?? null
  activeAiRequestId = requestId
  aiLoading.value = true
  aiStage.value = 'connecting'
  aiThinkingChars.value = 0
  aiContentChars.value = 0
  aiErrorMsg.value = ''
  aiPreviewMd.value = ''
  aiPreviewMeta.value = null

  try {
    const res = await window.vaultApi.optimizeRichText({
      requestId,
      mode: aiMode.value,
      scope: aiScope.value,
      contentMd: aiCapturedMd.value,
      customInstruction: aiCustomInstruction.value,
      projectContext: props.projectContext,
      fastMode: aiFastMode.value
    })
    // 旧请求（已停止/已被新请求取代/已切换文档）的结果一律丢弃，
    // 不写预览、不报错、不关新请求的 loading
    if (requestId !== activeAiRequestId || requestDocId !== (props.docId ?? null)) {
      return
    }
    if (res.canceled) {
      aiErrorMsg.value = '已取消生成'
      return
    }
    if (!res.ok || !res.data?.markdown) {
      aiErrorMsg.value = res.message || 'AI 优化失败，请检查配置'
      return
    }
    aiPreviewMd.value = res.data.markdown
    aiPreviewMeta.value = {
      model: res.data.model,
      tokens: res.data.usage?.totalTokens,
      protectedSecretCount: res.data.protectedSecretCount
    }
  } catch (err) {
    if (requestId === activeAiRequestId && requestDocId === (props.docId ?? null)) {
      aiErrorMsg.value = `调用失败：${String(err)}`
    }
  } finally {
    if (requestId === activeAiRequestId) {
      aiLoading.value = false
    }
  }
}

async function stopAiOptimize(): Promise<void> {
  const requestId = activeAiRequestId
  // 先作废当前请求：之后旧请求即使 resolve 也会被丢弃，
  // 且用户可立即发起新请求，不会被旧请求的 finally 关掉 loading
  activeAiRequestId = ''
  aiLoading.value = false
  if (requestId) {
    await window.vaultApi.cancelAiOptimize(requestId)
  }
}

function applyAiResult(strategy: 'replace' | 'append'): void {
  if (!aiPreviewMd.value) return
  const value = props.modelValue || ''
  // 文档已切换：结果属于旧文档，禁止应用
  if (aiCapturedDocId.value !== (props.docId ?? null)) {
    aiErrorMsg.value = '文档已切换，AI 结果已失效，请重新生成'
    emit('notify', { message: '文档已切换，AI 结果已失效，请重新生成', type: 'error' })
    return
  }
  if (strategy === 'replace') {
    // 生成期间文档被编辑过：整篇替换会覆盖新编辑，选区偏移也可能失效
    if (aiScope.value === 'selection' && aiCapturedRange.value) {
      const { from, to } = aiCapturedRange.value
      if (
        from < 0 ||
        to > value.length ||
        from > to ||
        value.slice(from, to) !== aiCapturedMd.value
      ) {
        aiErrorMsg.value = '生成期间文档已变更，选区位置失效，请重新生成后再应用'
        emit('notify', { message: '生成期间文档已变更，请重新生成后再应用', type: 'error' })
        return
      }
    } else if (value !== aiCapturedFullMd.value) {
      aiErrorMsg.value = '生成期间文档已变更，整篇替换会覆盖新编辑，请重新生成或改用「追加到文末」'
      emit('notify', { message: '生成期间文档已变更，请重新生成或改用追加', type: 'error' })
      return
    }
  }
  if (strategy === 'append') {
    const joined = value.trim()
      ? `${value.replace(/\s+$/, '')}\n\n---\n\n${aiPreviewMd.value}`
      : aiPreviewMd.value
    emit('update:modelValue', joined)
  } else if (aiScope.value === 'selection' && aiCapturedRange.value) {
    const { from, to } = aiCapturedRange.value
    const next = value.slice(0, from) + aiPreviewMd.value + value.slice(to)
    emit('update:modelValue', next)
  } else {
    emit('update:modelValue', aiPreviewMd.value)
  }
  // 应用 AI 优化结果后自动切换为纯阅读视图 + 大纲目录
  viewMode.value = 'preview'
  tocOpen.value = true
  emit('ai-applied', { scope: aiScope.value })
  closeAiPanel()
}

function closeAiPanel(): void {
  if (aiLoading.value) {
    void stopAiOptimize()
  }
  aiPanelOpen.value = false
  aiPreviewMd.value = ''
  aiErrorMsg.value = ''
}

function applyInitialViewForContent(content: string): void {
  const hasContent = (content || '').trim().length > 0
  if (hasContent) {
    viewMode.value = 'preview'
    tocOpen.value = true
  } else {
    viewMode.value = props.editable === false ? 'preview' : 'source'
    tocOpen.value = false
  }
}

watch(
  () => props.docId,
  () => {
    applyInitialViewForContent(props.modelValue)
    if (aiPanelOpen.value) {
      closeAiPanel()
    }
    showLinkPopover.value = false
  },
  { immediate: true }
)

watch(
  () => props.editable,
  (val) => {
    if (val === false && aiPanelOpen.value) {
      closeAiPanel()
    }
  }
)

watch(
  () => [props.modelValue, effectiveMode.value, props.docId] as const,
  () => {
    nextTick(() => updateActiveHeading())
  }
)

onMounted(() => {
  outerScrollEl = findScrollParent(rootRef.value)
  outerScrollEl?.addEventListener('scroll', handleOuterScroll, { passive: true })
  outerScrollEl?.addEventListener('wheel', releaseProgrammaticScrollLock, { passive: true })
  outerScrollEl?.addEventListener('pointerdown', releaseProgrammaticScrollLock, { passive: true })

  if (toolbarRef.value && typeof ResizeObserver !== 'undefined') {
    const updateToolbarHeight = () => {
      if (toolbarRef.value) {
        toolbarHeight.value = Math.ceil(toolbarRef.value.getBoundingClientRect().height)
      }
    }
    updateToolbarHeight()
    toolbarResizeObserver = new ResizeObserver(updateToolbarHeight)
    toolbarResizeObserver.observe(toolbarRef.value)
  }

  nextTick(() => updateActiveHeading())
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleGlobalKeydown)
  outerScrollEl?.removeEventListener('scroll', handleOuterScroll)
  outerScrollEl?.removeEventListener('wheel', releaseProgrammaticScrollLock)
  outerScrollEl?.removeEventListener('pointerdown', releaseProgrammaticScrollLock)
  toolbarResizeObserver?.disconnect()
  if (scrollSpyLockTimer) window.clearTimeout(scrollSpyLockTimer)
  if (scrollSpyRaf) window.cancelAnimationFrame(scrollSpyRaf)
  if (scrollSyncTimer) window.clearTimeout(scrollSyncTimer)
  if (unlistenAiProgress) {
    unlistenAiProgress()
    unlistenAiProgress = null
  }
  if (activeAiRequestId) {
    const requestId = activeAiRequestId
    activeAiRequestId = ''
    void window.vaultApi.cancelAiOptimize(requestId)
  }
})
</script>

<template>
  <div
    ref="rootRef"
    class="flex flex-col rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-slate-900"
  >
    <!-- 顶部工具栏（吸顶固定，只读态也保留大纲目录入口） -->
    <div
      ref="toolbarRef"
      class="sticky top-0 z-20 rounded-t-[11px] flex flex-wrap items-center gap-0.5 px-2.5 py-2 border-b border-slate-200/80 dark:border-slate-800 bg-slate-50 dark:bg-slate-800"
    >
      <template v-if="editable !== false">
        <button
          type="button"
          class="toolbar-btn"
          title="一级标题 (# )"
          @click="toggleLinePrefix('# ')"
        >
          <Heading1 class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="二级标题 (## )"
          @click="toggleLinePrefix('## ')"
        >
          <Heading2 class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="三级标题 (### )"
          @click="toggleLinePrefix('### ')"
        >
          <Heading3 class="w-4 h-4" />
        </button>

        <div class="toolbar-divider" />

        <button
          type="button"
          class="toolbar-btn"
          title="加粗 (Ctrl+B)"
          @click="wrapSelection('**', '**', '加粗文字')"
        >
          <Bold class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="斜体 (Ctrl+I)"
          @click="wrapSelection('*', '*', '斜体文字')"
        >
          <Italic class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="删除线"
          @click="wrapSelection('~~', '~~', '删除线文字')"
        >
          <Strikethrough class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="高亮重点 (==文字==)"
          @click="wrapSelection('==', '==', '高亮重点')"
        >
          <Highlighter class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="行内代码"
          @click="wrapSelection('`', '`', 'code')"
        >
          <Code class="w-4 h-4" />
        </button>

        <div class="toolbar-divider" />

        <button
          type="button"
          class="toolbar-btn"
          title="无序列表 (- )"
          @click="toggleLinePrefix('- ')"
        >
          <List class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="有序列表 (1. )"
          @click="toggleLinePrefix('1. ')"
        >
          <ListOrdered class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="待办任务清单 (- [ ] )"
          @click="toggleLinePrefix('- [ ] ')"
        >
          <CheckSquare class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="引用块 (> )"
          @click="toggleLinePrefix('> ')"
        >
          <Quote class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="代码块"
          @click="insertBlockSnippet('```bash\n# 在此处输入命令或代码\n```')"
        >
          <FileCode class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="分隔线 (---)"
          @click="insertBlockSnippet('---')"
        >
          <Minus class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="插入 Markdown 表格"
          @click="
            insertBlockSnippet(
              '| 字段 | 说明 | 备注 |\n| --- | --- | --- |\n| 示例项 | 详情 | 无 |'
            )
          "
        >
          <TableIcon class="w-4 h-4" />
        </button>

        <div class="toolbar-divider" />

        <button
          type="button"
          class="toolbar-btn"
          title="插入链接 (Ctrl+K)"
          @click="openLinkEditor"
        >
          <Link2 class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="toolbar-btn"
          title="插入本地图片（或 Ctrl+V 直接粘贴 / 拖拽截图）"
          @click="triggerImageUpload"
        >
          <ImagePlus class="w-4 h-4" />
        </button>
      </template>

      <div class="ml-auto flex items-center gap-1.5">
        <!-- 方案 A：分栏预览 / 纯源码 / 纯阅读 三模式切换 -->
        <div
          v-if="editable !== false"
          class="inline-flex items-center rounded-lg p-0.5 bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-[11px]"
        >
          <button
            type="button"
            class="inline-flex items-center gap-1 px-2 py-1 rounded-md transition-colors"
            :class="
              viewMode === 'split'
                ? 'bg-indigo-600 text-white font-medium shadow-sm'
                : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            title="分栏实时预览（左侧 Markdown 源码，右侧实时渲染）"
            @click="viewMode = 'split'"
          >
            <Columns2 class="w-3.5 h-3.5" />
            <span>分栏</span>
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 px-2 py-1 rounded-md transition-colors"
            :class="
              viewMode === 'source'
                ? 'bg-indigo-600 text-white font-medium shadow-sm'
                : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            title="纯源码专注编写"
            @click="viewMode = 'source'"
          >
            <Code2 class="w-3.5 h-3.5" />
            <span>源码</span>
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 px-2 py-1 rounded-md transition-colors"
            :class="
              viewMode === 'preview'
                ? 'bg-indigo-600 text-white font-medium shadow-sm'
                : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            title="纯阅读视图（可勾选待办、点击链接、双击放大截图）"
            @click="viewMode = 'preview'"
          >
            <Eye class="w-3.5 h-3.5" />
            <span>阅读</span>
          </button>
        </div>

        <button
          type="button"
          class="toolbar-btn inline-flex items-center gap-1 px-2 text-xs font-medium"
          :class="{ active: tocOpen }"
          title="展开/收起标题大纲目录 (H1–H3)"
          @click="tocOpen = !tocOpen"
        >
          <ListTree class="w-3.5 h-3.5" />
          <span class="hidden sm:inline">大纲</span>
        </button>

        <button
          v-if="editable !== false"
          type="button"
          class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium transition-colors"
          :class="
            aiPanelOpen
              ? 'bg-indigo-600 text-white shadow-sm'
              : hasAiKey
                ? 'bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800 hover:bg-indigo-100 dark:hover:bg-indigo-900/60'
                : 'border border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
          "
          title="使用 MiniMax AI 优化 Markdown 说明"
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
        v-if="editable !== false && showLinkPopover"
        class="absolute left-3 top-full mt-1 z-20 flex flex-wrap items-center gap-1.5 p-2 rounded-lg bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 shadow-lg"
      >
        <input
          v-model="linkLabelInput"
          type="text"
          placeholder="链接名称（可选）"
          class="w-36 px-2 py-1 text-xs rounded border border-slate-300 dark:border-slate-600 bg-slate-50 dark:bg-slate-900 focus:outline-none focus:border-indigo-500"
        />
        <input
          v-model="linkUrlInput"
          type="text"
          placeholder="输入 https://..."
          class="w-56 px-2 py-1 text-xs rounded border border-slate-300 dark:border-slate-600 bg-slate-50 dark:bg-slate-900 focus:outline-none focus:border-indigo-500"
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
          v-if="aiMode !== 'custom' && !aiLoading && !aiPreviewMd"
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
        v-if="aiPreviewMd"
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
              @click="aiPreviewMd = ''"
            >
              取消
            </button>
          </div>
        </div>

        <div class="max-h-72 overflow-y-auto" @click="handlePreviewClick">
          <div class="vault-md-preview !py-3" v-html="aiPreviewHtml" />
        </div>
      </div>
    </div>

    <!-- 正文区：左侧吸顶可折叠大纲目录 + 右侧分栏 / 纯源码 / 纯阅读 -->
    <div class="relative flex-1 flex items-start min-h-0 bg-white dark:bg-slate-900 rounded-b-xl">
      <!-- 左侧吸顶大纲目录侧栏 -->
      <aside
        v-if="tocOpen"
        class="w-52 shrink-0 border-r border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/70 flex flex-col self-start sticky rounded-bl-xl"
        :style="{
          top: `${toolbarHeight}px`,
          maxHeight: `calc(100vh - ${toolbarHeight + 92}px)`
        }"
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
        <div ref="tocListRef" class="flex-1 overflow-y-auto p-2 space-y-0.5">
          <button
            v-for="item in tocItems"
            :key="item.id"
            :data-toc-id="item.id"
            type="button"
            class="w-full text-left pr-2 py-1 rounded-r-md text-xs border-l-2 truncate transition-colors"
            :class="[
              activeHeadingId === item.id
                ? 'bg-indigo-50 text-indigo-700 border-indigo-600 dark:bg-indigo-950/70 dark:text-indigo-300 dark:border-indigo-400 font-semibold'
                : 'border-transparent text-slate-600 dark:text-slate-300 hover:bg-indigo-50/60 hover:text-indigo-700 dark:hover:bg-indigo-950/40 dark:hover:text-indigo-300',
              item.level === 1
                ? 'pl-2 font-semibold'
                : item.level === 2
                  ? 'pl-4'
                  : 'pl-6 text-[11px]'
            ]"
            :title="item.text"
            @click="scrollToHeading(item.id)"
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

      <div
        class="flex-1 min-w-0 min-h-0 grid"
        :class="effectiveMode === 'split' ? 'grid-cols-1 lg:grid-cols-2' : 'grid-cols-1'"
      >
        <!-- Markdown 源码区 -->
        <div
          v-show="effectiveMode !== 'preview'"
          class="flex flex-col min-w-0 min-h-[420px]"
          :class="
            effectiveMode === 'split'
              ? 'border-b lg:border-b-0 lg:border-r border-slate-200/80 dark:border-slate-800 h-[calc(100vh-14rem)]'
              : 'h-[calc(100vh-13rem)]'
          "
        >
          <div
            v-if="effectiveMode === 'split'"
            class="px-3.5 py-1.5 border-b border-slate-100 dark:border-slate-800/80 bg-slate-50/50 dark:bg-slate-900/50 text-[11px] font-medium text-slate-400 flex items-center justify-between"
          >
            <span>Markdown 源码</span>
            <span>支持 Ctrl+V 粘贴截图 / Tab 缩进</span>
          </div>
          <textarea
            ref="textareaRef"
            :value="modelValue"
            :readonly="editable === false"
            placeholder="使用 Markdown 记录项目说明、启动命令、架构图（支持 Ctrl+V 粘贴截图）、待办清单 (- [ ] )、==高亮重点== 或表格..."
            class="vault-md-source flex-1 w-full min-h-[380px] p-4 bg-transparent text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none resize-none overflow-y-auto"
            @input="emit('update:modelValue', ($event.target as HTMLTextAreaElement).value)"
            @keydown="handleSourceKeydown"
            @paste="handleSourcePaste"
            @drop="handleSourceDrop"
            @dragover.prevent
            @scroll="syncScroll('source')"
          />
        </div>

        <!-- 实时渲染预览区 -->
        <div
          v-show="effectiveMode !== 'source'"
          class="flex flex-col min-w-0 min-h-[420px]"
          :class="effectiveMode === 'split' ? 'h-[calc(100vh-14rem)]' : ''"
        >
          <div
            v-if="effectiveMode === 'split'"
            class="px-3.5 py-1.5 border-b border-slate-100 dark:border-slate-800/80 bg-slate-50/50 dark:bg-slate-900/50 text-[11px] font-medium text-slate-400 flex items-center justify-between"
          >
            <span>实时预览</span>
            <span>可点击勾选待办 · 双击图片放大</span>
          </div>
          <div
            ref="previewRef"
            class="flex-1 min-h-[380px]"
            :class="effectiveMode === 'split' ? 'overflow-y-auto' : ''"
            @click="handlePreviewClick"
            @dblclick="handlePreviewDblClick"
            @scroll="handlePreviewScroll"
            @wheel.passive="releaseProgrammaticScrollLock"
          >
            <div v-if="renderedHtml" class="vault-md-preview" v-html="renderedHtml" />
            <div
              v-else
              class="h-full min-h-[280px] flex items-center justify-center px-6 text-xs text-slate-400 dark:text-slate-500 select-none"
            >
              暂无 Markdown 正文内容，请在左侧编辑或点击上方工具栏快捷插入
            </div>
          </div>
        </div>
      </div>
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
.toolbar-btn {
  @apply p-1.5 rounded-md text-slate-600 dark:text-slate-300 hover:bg-slate-200/80 dark:hover:bg-slate-700/80 disabled:opacity-35 disabled:pointer-events-none transition-colors;
}
.toolbar-btn.active {
  @apply bg-indigo-100 text-indigo-700 dark:bg-indigo-900/70 dark:text-indigo-300;
}
.toolbar-divider {
  @apply w-px h-4 bg-slate-300/80 dark:bg-slate-700 mx-1;
}
</style>
