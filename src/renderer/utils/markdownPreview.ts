import { marked } from 'marked'
import DOMPurify from 'dompurify'

const previewMarked = marked.use({
  gfm: true,
  breaks: true,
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

// Markdown 渲染的统一净化白名单：显式列出允许的标签/属性，
// 不使用 DOMPurify 默认白名单（默认放行 form/button/select/textarea 及
// style/class/id/action，导入/AI/同步来的 Markdown 可注入钓鱼表单或全屏遮罩）。
// 标题锚点 id、表格包裹与任务项 class 均由净化后的代码自行注入，不依赖原文属性。
export const MARKDOWN_ALLOWED_TAGS = [
  'a', 'abbr', 'b', 'blockquote', 'br', 'caption', 'cite', 'code', 'dd', 'del',
  'details', 'div', 'dl', 'dt', 'em', 'figcaption', 'figure',
  'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr', 'i', 'img', 'input', 'ins', 'kbd',
  'li', 'mark', 'ol', 'p', 'pre', 'q', 's', 'small', 'span', 'strong', 'sub',
  'summary', 'sup', 'table', 'tbody', 'td', 'tfoot', 'th', 'thead', 'tr', 'u', 'ul'
]

export const MARKDOWN_ALLOWED_ATTR = [
  'href', 'src', 'alt', 'title', 'align', 'start', 'colspan', 'rowspan', 'scope',
  'width', 'height', 'type', 'checked', 'disabled', 'data-task-line'
]

// URI 只允许 http/https/mailto/tel/vault-asset 及站内相对引用（锚点、相对路径）；
// 不放行 file:、javascript:、data: 与协议相对地址（//host）。
// Windows 盘符路径（C:\…）保留 href，交由点击处理分类确认/拒绝，不直接打开。
export const MARKDOWN_ALLOWED_URI_REGEXP =
  /^(?:(?:https?|mailto|tel|vault-asset):[^\s]*|#[^\s]*|\/(?!\/)[^\s]*|\.\.?\/[^\s]*|[a-z]:[\\/][^\s]*|[^\s:\/][^\s:]*)$/i

export function sanitizeMarkdownHtml(rawHtml: string): string {
  return DOMPurify.sanitize(rawHtml, {
    ALLOWED_TAGS: MARKDOWN_ALLOWED_TAGS,
    ALLOWED_ATTR: MARKDOWN_ALLOWED_ATTR,
    ALLOWED_URI_REGEXP: MARKDOWN_ALLOWED_URI_REGEXP,
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false
  })
}

// input 只保留任务清单 checkbox，其余（文本框等原始 HTML 表单控件）一律移除
export function stripNonCheckboxInputs(root: ParentNode): void {
  root.querySelectorAll('input').forEach((input) => {
    if ((input.getAttribute('type') || '').toLowerCase() !== 'checkbox') {
      input.remove()
    }
  })
}

export function renderSafeMarkdownPreview(rawMd: string): string {
  const md = rawMd || ''
  if (!md.trim()) return ''
  const parsedHtml = previewMarked.parse(md, { async: false }) as string
  const sanitized = sanitizeMarkdownHtml(parsedHtml)

  if (typeof DOMParser === 'undefined') {
    return sanitized
  }

  const doc = new DOMParser().parseFromString(sanitized, 'text/html')
  stripNonCheckboxInputs(doc.body)

  // 将表格包裹进可横向滚动容器，避免窄列被挤成竖排单字
  const tables = Array.from(doc.body.querySelectorAll('table'))
  tables.forEach((table) => {
    const parent = table.parentElement
    if (parent && parent.classList.contains('vault-md-table-wrap')) return
    const wrapper = doc.createElement('div')
    wrapper.className = 'vault-md-table-wrap'
    table.replaceWith(wrapper)
    wrapper.appendChild(table)
  })

  // 与主编辑器一致地处理待办任务项样式
  const checkboxes = doc.body.querySelectorAll('input[type="checkbox"]')
  checkboxes.forEach((box) => {
    const inputEl = box as HTMLInputElement
    const li = inputEl.closest('li')
    const checked = inputEl.hasAttribute('checked')
    inputEl.setAttribute('disabled', 'true')
    if (li) {
      li.classList.add('md-task-item')
      if (checked) {
        li.classList.add('md-task-done')
      }
    }
  })

  return doc.body.innerHTML
}
