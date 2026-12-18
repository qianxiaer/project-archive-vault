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
  return DOMPurify.sanitize(parsedHtml, {
    ADD_TAGS: ['input', 'mark', 'u'],
    ADD_ATTR: ['type', 'checked', 'disabled'],
    ALLOWED_URI_REGEXP:
      /^(?:(?:https?|mailto|tel|vault-asset|file):|[^a-z]|[a-z+.-]+(?:[^a-z+.-:]|$))/i
  })
}
