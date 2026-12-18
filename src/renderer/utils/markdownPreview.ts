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

export function renderSafeMarkdownPreview(rawMd: string): string {
  const md = rawMd || ''
  if (!md.trim()) return ''
  const parsedHtml = previewMarked.parse(md, { async: false }) as string
  const sanitized = DOMPurify.sanitize(parsedHtml, {
    ADD_TAGS: ['input', 'mark', 'u'],
    ADD_ATTR: ['type', 'checked', 'disabled'],
    ALLOWED_URI_REGEXP:
      /^(?:(?:https?|mailto|tel|vault-asset|file):|[^a-z]|[a-z+.-]+(?:[^a-z+.-:]|$))/i
  })

  if (typeof DOMParser === 'undefined') {
    return sanitized
  }

  const doc = new DOMParser().parseFromString(sanitized, 'text/html')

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
