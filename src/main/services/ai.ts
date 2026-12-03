import type {
  ActionResult,
  AiOptimizeInput,
  AiOptimizeMode,
  AiOptimizeResult,
  AiStreamProgress,
  ProjectStatus
} from '../../shared/types'

const STATUS_LABEL_MAP: Record<ProjectStatus, string> = {
  active: '进行中',
  maintaining: '维护中',
  paused: '暂停',
  archived: '已归档'
}

export function normalizeChatCompletionsUrl(baseUrl: string): string {
  const clean = baseUrl.trim().replace(/\/+$/, '')
  if (/\/chat\/completions$/i.test(clean)) {
    return clean
  }
  return `${clean}/chat/completions`
}

export function protectVaultImages(html: string): { maskedHtml: string; images: string[] } {
  const images: string[] = []
  const maskedHtml = (html || '').replace(/<img\b[^>]*>/gi, (tag) => {
    const idx = images.length
    images.push(tag)
    return `[[VAULT_IMG_${idx}]]`
  })
  return { maskedHtml, images }
}

export function restoreVaultImages(html: string, images: string[]): string {
  if (!images.length) return html
  const used = new Set<number>()
  let result = html.replace(/\[\[VAULT_IMG_(\d+)\]\]/g, (full, idxStr: string) => {
    const idx = Number(idxStr)
    if (Number.isInteger(idx) && idx >= 0 && idx < images.length) {
      used.add(idx)
      return images[idx]
    }
    return full
  })

  const missing: string[] = []
  for (let i = 0; i < images.length; i++) {
    if (!used.has(i)) {
      missing.push(`<p>${images[i]}</p>`)
    }
  }
  if (missing.length > 0) {
    result = `${result.trim()}\n${missing.join('\n')}`
  }
  return result
}

const SECRET_KEYS_PATTERN =
  '(?:登录密码|初始密码|管理员密码|数据库密码|连接密码|访问密码|密码|口令|密钥|秘钥|私钥|访问密钥|secret_key|api_key|apikey|access_key|access_secret|app_secret|client_secret|password|passwd|pwd|secret|token)'

function shouldSkipSecretValue(val: string): boolean {
  const clean = val.trim()
  if (!clean || clean.length < 2) return true
  if (/^https?:\/\//i.test(clean)) return true
  if (clean.includes('[[VAULT_')) return true
  if (/^(?:无|暂无|未设置|略|null|none|n\/a|\*+)$/i.test(clean)) return true
  return false
}

export function protectSensitiveValues(html: string): { maskedHtml: string; secrets: string[] } {
  const secrets: string[] = []
  let maskedHtml = html || ''

  const addSecret = (rawVal: string): string => {
    const idx = secrets.length
    secrets.push(rawVal.trim())
    return `[[VAULT_SECRET_${idx}]]`
  }

  // 1. 表格相邻单元格：<td>密码</td><td>值</td>
  const tableCellSecretRegex = new RegExp(
    `(<(?:th|td)\\b[^>]*>\\s*(?:<(?:p|strong|b|code|span)\\b[^>]*>\\s*)*(?:${SECRET_KEYS_PATTERN})(?:\\s*<\\/(?:p|strong|b|code|span)>)*\\s*<\\/(?:th|td)>\\s*<td\\b[^>]*>\\s*(?:<(?:p|code|strong|b|mark|span)\\b[^>]*>\\s*)*)([^<\\r\\n]{2,128}?)(\\s*(?:<\\/(?:p|code|strong|b|mark|span)>\\s*)*<\\/td>)`,
    'gi'
  )
  maskedHtml = maskedHtml.replace(
    tableCellSecretRegex,
    (full, prefix: string, val: string, suffix: string) => {
      if (shouldSkipSecretValue(val)) return full
      return `${prefix}${addSecret(val)}${suffix}`
    }
  )

  // 2. 行内/段落/列表键值对：密码：xxx / Password: xxx
  const inlineSecretRegex = new RegExp(
    `((?:${SECRET_KEYS_PATTERN})(?:\\s*<\\/(?:strong|b|em|i|u|code|span|mark)>)*\\s*[:：=]\\s*(?:<(?:code|strong|b|em|i|u|mark|span)\\b[^>]*>\\s*)*)([^<\\r\\n]{2,128}?)(\\s*(?:<\\/(?:code|strong|b|em|i|u|mark|span)>\\s*)*(?=$|\\r|\\n|<\\/(?:p|li|td|th|div|blockquote)>|<br\\b))`,
    'gi'
  )
  maskedHtml = maskedHtml.replace(
    inlineSecretRegex,
    (full, prefix: string, val: string, suffix: string) => {
      if (shouldSkipSecretValue(val)) return full
      return `${prefix}${addSecret(val)}${suffix}`
    }
  )

  return { maskedHtml, secrets }
}

export function restoreSensitiveValues(html: string, secrets: string[]): string {
  if (!secrets.length) return html
  const used = new Set<number>()
  let result = html.replace(/\[\[VAULT_SECRET_(\d+)\]\]/g, (full, idxStr: string) => {
    const idx = Number(idxStr)
    if (Number.isInteger(idx) && idx >= 0 && idx < secrets.length) {
      used.add(idx)
      return escapeHtmlBasic(secrets[idx])
    }
    return full
  })

  const missing: string[] = []
  for (let i = 0; i < secrets.length; i++) {
    if (!used.has(i)) {
      missing.push(`<p>保留凭据：<code>${escapeHtmlBasic(secrets[i])}</code></p>`)
    }
  }
  if (missing.length > 0) {
    result = `${result.trim()}${missing.join('')}`
  }
  return result
}

function escapeHtmlBasic(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
}

function normalizeTableBlock(tableInner: string): string {
  let inner = tableInner
    .replace(/<colgroup\b[^>]*>[\s\S]*?<\/colgroup>/gi, '')
    .replace(/<\/?(?:thead|tbody|tfoot)\b[^>]*>/gi, '')
    .replace(/>\s+</g, '><')
    .trim()

  // 确保每个 <th> / <td> 内容具有 <p> 块级包装且移除多余首尾空白
  inner = inner.replace(/<(th|td)\b([^>]*)>([\s\S]*?)<\/\1>/gi, (_m, tag: string, attrs: string, cellRaw: string) => {
    const cell = cellRaw.trim()
    const hasBlock = /<(?:p|ul|ol|h[1-6]|blockquote|pre)\b/i.test(cell)
    const wrapped = cell ? (hasBlock ? cell : `<p>${cell}</p>`) : '<p></p>'
    return `<${tag.toLowerCase()}${attrs}>${wrapped}</${tag.toLowerCase()}>`
  })

  // 过滤掉完全不含任何单元格的空 <tr>
  inner = inner.replace(/<tr\b[^>]*>\s*<\/tr>/gi, '')

  return inner ? `<table><tbody>${inner}</tbody></table>` : ''
}

export function normalizeTiptapHtml(html: string): string {
  if (!html) return ''

  // 1. 暂存 <pre>...</pre> 代码块，保留代码缩进与换行
  const preBlocks: string[] = []
  let out = html.replace(/<pre\b[^>]*>[\s\S]*?<\/pre>/gi, (block) => {
    const idx = preBlocks.length
    preBlocks.push(block)
    return `[[VAULT_PRE_${idx}]]`
  })

  // 2. 规范化所有 <table>...</table>，消除 ProseMirror 解析空白节点导致的额外空白行列
  out = out.replace(/<table\b[^>]*>([\s\S]*?)<\/table>/gi, (_m, inner: string) =>
    normalizeTableBlock(inner)
  )

  // 3. 消除块级结构标签之间的换行缩进（保留 <strong>/<code>/<a> 等行内元素之间的空格）
  out = out.replace(
    /(?<=<\/?(?:ul|ol|li|blockquote|p|h[1-6]|hr|div|table|tbody|tr|th|td)\b[^>]*>)\s+(?=<\/?(?:ul|ol|li|blockquote|p|h[1-6]|hr|div|table|tbody|tr|th|td)\b[^>]*>)/gi,
    ''
  )

  // 4. 还原 <pre> 代码块
  out = out.replace(/\[\[VAULT_PRE_(\d+)\]\]/g, (full, idxStr: string) => {
    const idx = Number(idxStr)
    return Number.isInteger(idx) && idx >= 0 && idx < preBlocks.length ? preBlocks[idx] : full
  })

  return out.trim()
}

export function cleanAiHtmlResponse(raw: string): string {
  let out = (raw || '').trim()
  // 1. 剥离推理模型可能附带的 <think>...</think>
  out = out.replace(/<think>[\s\S]*?<\/think>/gi, '').trim()

  // 2. 剥离首尾 Markdown 代码围栏
  const fenceMatch = out.match(/^```(?:html|xml)?\s*\r?\n([\s\S]*?)\r?\n?```$/i)
  if (fenceMatch) {
    out = fenceMatch[1].trim()
  }

  // 3. 若返回了完整 HTML 文档，提取 body 内部
  const bodyMatch = out.match(/<body[^>]*>([\s\S]*?)<\/body>/i)
  if (bodyMatch) {
    out = bodyMatch[1].trim()
  }

  // 4. 清除危险标签与脚本事件属性
  out = out
    .replace(/<(script|style|iframe|object|embed|noscript)\b[^>]*>[\s\S]*?<\/\1>/gi, '')
    .replace(/<(script|iframe|object|embed)\b[^>]*\/?>/gi, '')
    .replace(/\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '')
    .replace(/(href|src)\s*=\s*(["'])\s*javascript:[^"']*\2/gi, '$1=$2#$2')
    .trim()

  // 5. 若模型未输出任何结构化 HTML 标签，做基础段落包装
  const hasHtmlBlock = /<(?:p|h[1-6]|ul|ol|table|blockquote|pre)\b/i.test(out)
  if (out && !hasHtmlBlock) {
    out = out
      .split(/\n{2,}/)
      .map((para) => `<p>${escapeHtmlBasic(para.trim()).replace(/\n/g, '<br />')}</p>`)
      .join('\n')
  }

  return normalizeTiptapHtml(out)
}

export function buildPrompts(
  input: AiOptimizeInput,
  maskedHtml: string
): { systemPrompt: string; userPrompt: string } {
  const systemPrompt = [
    '你是一名专业的软件项目档案与技术文档整理助手。',
    '请直接输出可直接放入 Tiptap 富文本编辑器的干净语义化 HTML 片段。',
    '严格要求：',
    '1. 只输出 HTML 片段，禁止包含 ```html 代码围栏、<!DOCTYPE>、<html>、<head>、<body> 等外壳，也不要在前后添加解释性开场白或结束语。',
    '2. 仅使用安全常用标签：<h2>, <h3>, <p>, <strong>, <em>, <u>, <s>, <mark>, <code>, <pre><code>...</code></pre>, <ul>, <ol>, <li>, <blockquote>, <table><tbody><tr><th>/<td>, <hr />, <a href="...">。',
    '3. 若输出表格，必须严格写成紧凑单行且不含 <thead>，单元格内用 <p> 包裹（例如：<table><tbody><tr><th><p>列1</p></th><th><p>列2</p></th></tr><tr><td><p>值1</p></td><td><p>值2</p></td></tr></tbody></table>），严禁在表格标签间加换行或缩进，也不要输出空表格行/列。',
    '4. 界面上方表单已经单独展示了项目名称、类型、状态、描述和主位置，不要在“其他说明”中无故重复画一张仅展示项目名称/类型/状态的元信息表；请聚焦正文中实际的链接、环境、命令、架构、账号占位与待办。',
    '5. 若输出待办事项列表，必须使用标准 Tiptap 任务清单格式：<ul data-type="taskList"><li data-type="taskItem" data-checked="false"><p>待办内容</p></li></ul>。',
    '6. 忠实保留原有技术事实、路径、命令、域名、端口号、版本号、链接与账号凭据，不得编造虚假数据。',
    '7. 本软件为用户的个人本地离线档案库，严禁对账号、密码、密钥、内网地址等发表任何安全风险警告、轮换建议或合规说教；严禁自行添加“安全风险”“后续处理”“建议移除明文密码”等原文未提及的段落、高亮警示或待办事项；严禁对 [[VAULT_SECRET_0]] 等脱敏占位符进行截断、打码或删改，必须原样保留。',
    '8. 若原文中出现 [[VAULT_IMG_0]] 等图片占位符，必须原样保留在合理位置，绝不能改写或删除。',
    '9. 始终使用简体中文输出（技术名词与代码保持英文原样）。'
  ].join('\n')

  const ctxLines: string[] = []
  const ctx = input.projectContext
  if (ctx) {
    if (ctx.name) ctxLines.push(`- 项目名称：${ctx.name}`)
    if (ctx.type) ctxLines.push(`- 项目类型：${ctx.type === 'personal' ? '自研项目' : '工作项目'}`)
    if (ctx.status) ctxLines.push(`- 当前状态：${STATUS_LABEL_MAP[ctx.status] ?? ctx.status}`)
    if (ctx.description) ctxLines.push(`- 项目描述：${ctx.description}`)
    if (ctx.location) ctxLines.push(`- 主位置：${ctx.location}`)
  }

  const modeTaskMap: Record<AiOptimizeMode, string> = {
    structure:
      '请对以下内容进行结构化排版：梳理清晰的二级/三级标题层级，把零散要点整理成无序/有序列表、参数表格或代码块；仅对原文明确提到的注意事项适度标注，仅在原文确实包含待办事项时整理待办清单，严禁自行杜撰风险警告或额外后续处理。',
    polish:
      '请对以下内容进行专业润色：修正错别字与口语化表达，增强条理性和技术文档可读性，保留全部技术细节与原有结构。',
    summary:
      '请提炼以下内容的核心摘要，并输出「核心要点总结」与「待办行动清单（taskList）」。',
    complete:
      '请结合上方项目基础信息与现有笔记内容，补全并整理一份实用、精炼的项目档案说明（可涵盖：项目定位、关键位置与环境、核心命令/启动步骤、注意事项与待办清单；已有内容请保留并融入，不要丢弃）。',
    custom: `请严格按照以下用户要求处理内容：${(input.customInstruction || '').trim() || '优化这段内容的可读性与结构'}`
  }

  const scopeHint = input.scope === 'selection' ? '（当前为局部选中片段优化）' : '（当前为整篇说明优化）'
  const parts: string[] = []
  if (ctxLines.length > 0) {
    parts.push(`【所属项目背景】\n${ctxLines.join('\n')}`)
  }
  parts.push(`【优化任务${scopeHint}】\n${modeTaskMap[input.mode]}`)
  parts.push(
    `【待处理内容（HTML）】\n${maskedHtml.trim() ? maskedHtml : '<p>（当前正文为空，请根据项目背景信息生成初始说明文档框架）</p>'}`
  )

  return {
    systemPrompt,
    userPrompt: parts.join('\n\n')
  }
}

interface ChatCompletionsPayload {
  choices?: Array<{
    message?: {
      content?: string | Array<{ type?: string; text?: string }>
    }
    delta?: {
      content?: string | Array<{ type?: string; text?: string }>
      reasoning_content?: string
    }
  }>
  usage?: {
    prompt_tokens?: number
    completion_tokens?: number
    total_tokens?: number
  }
  error?: {
    message?: string
    code?: string | number
  }
  base_resp?: {
    status_code?: number
    status_msg?: string
  }
}

export interface SseDeltaChunk {
  done?: boolean
  content?: string
  reasoning?: string
  usage?: ChatCompletionsPayload['usage']
  errorMsg?: string
}

function normalizeContentField(
  content: string | Array<{ type?: string; text?: string }> | undefined
): string {
  if (typeof content === 'string') return content
  if (Array.isArray(content)) {
    return content
      .filter((part) => typeof part?.text === 'string')
      .map((part) => part.text)
      .join('')
  }
  return ''
}

export function extractSseDelta(line: string): SseDeltaChunk | null {
  const trimmed = line.trim()
  if (!trimmed || trimmed.startsWith(':') || !trimmed.startsWith('data:')) {
    return null
  }
  const payloadStr = trimmed.slice(5).trim()
  if (!payloadStr) return null
  if (payloadStr === '[DONE]') {
    return { done: true }
  }

  let data: ChatCompletionsPayload
  try {
    data = JSON.parse(payloadStr) as ChatCompletionsPayload
  } catch {
    return null
  }

  if (data.error?.message) {
    return { errorMsg: data.error.message }
  }
  if (data.base_resp && typeof data.base_resp.status_code === 'number' && data.base_resp.status_code !== 0) {
    return { errorMsg: data.base_resp.status_msg || `业务错误 (${data.base_resp.status_code})` }
  }

  const choice = data.choices?.[0]
  const delta = choice?.delta
  const content = normalizeContentField(delta?.content ?? choice?.message?.content)
  const reasoning = typeof delta?.reasoning_content === 'string' ? delta.reasoning_content : ''

  return {
    ...(content ? { content } : {}),
    ...(reasoning ? { reasoning } : {}),
    ...(data.usage ? { usage: data.usage } : {})
  }
}

function extractMessageContent(data: ChatCompletionsPayload): string {
  return normalizeContentField(data.choices?.[0]?.message?.content)
}

function parseApiError(status: number, data: ChatCompletionsPayload | null, rawText: string): string {
  const msg =
    data?.error?.message ||
    data?.base_resp?.status_msg ||
    (rawText && rawText.length < 240 ? rawText : '')
  if (status === 401 || status === 403) {
    return `鉴权失败 (${status})：请检查 MiniMax API Key 是否正确或已过期${msg ? `（${msg}）` : ''}`
  }
  if (status === 404) {
    return `接口地址或模型不存在 (404)：请检查 Base URL 与模型名称${msg ? `（${msg}）` : ''}`
  }
  if (status === 429) {
    return `请求触发限流或额度不足 (429)${msg ? `：${msg}` : ''}`
  }
  return `MiniMax 接口返回异常 (${status})${msg ? `：${msg}` : ''}`
}

export class AiService {
  private readonly controllers = new Map<string, AbortController>()

  cancel(requestId: string): void {
    const controller = this.controllers.get(requestId)
    if (controller) {
      controller.abort()
      this.controllers.delete(requestId)
    }
  }

  async testConnection(params: {
    baseUrl: string
    model: string
    apiKey: string
  }): Promise<ActionResult<{ model: string; reply: string }>> {
    if (!params.apiKey.trim()) {
      return { ok: false, message: '请先填写 MiniMax API Key' }
    }
    const url = normalizeChatCompletionsUrl(params.baseUrl)
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 20_000)

    try {
      const res = await fetch(url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${params.apiKey.trim()}`
        },
        body: JSON.stringify({
          model: params.model.trim(),
          messages: [
            { role: 'user', content: '请只回复“连接成功”四个字。' }
          ],
          temperature: 0.1,
          max_tokens: 32
        }),
        signal: controller.signal
      })

      const rawText = await res.text()
      let data: ChatCompletionsPayload | null = null
      try {
        data = JSON.parse(rawText) as ChatCompletionsPayload
      } catch {
        data = null
      }

      if (!res.ok) {
        return { ok: false, message: parseApiError(res.status, data, rawText) }
      }
      if (data?.base_resp && typeof data.base_resp.status_code === 'number' && data.base_resp.status_code !== 0) {
        return {
          ok: false,
          message: `MiniMax 返回业务错误 (${data.base_resp.status_code})：${data.base_resp.status_msg || '未知错误'}`
        }
      }

      const reply = cleanAiHtmlResponse(extractMessageContent(data || {})).replace(/<[^>]+>/g, '').trim()
      return {
        ok: true,
        data: {
          model: params.model.trim(),
          reply: reply || '连接正常'
        }
      }
    } catch (err) {
      if (err instanceof Error && err.name === 'AbortError') {
        return { ok: false, message: '连接超时（20 秒未响应），请检查网络或接口域名（国内站/国际站）' }
      }
      return {
        ok: false,
        message: `网络请求失败：${err instanceof Error ? err.message : String(err)}`
      }
    } finally {
      clearTimeout(timer)
    }
  }

  async optimize(
    config: { baseUrl: string; model: string; apiKey: string },
    input: AiOptimizeInput,
    onProgress?: (progress: AiStreamProgress) => void
  ): Promise<ActionResult<AiOptimizeResult>> {
    if (!config.apiKey.trim()) {
      return { ok: false, message: '尚未配置 MiniMax API Key，请先在「备份与设置」中填写。' }
    }

    const { maskedHtml: imgMaskedHtml, images } = protectVaultImages(input.contentHtml || '')
    const { maskedHtml, secrets } = protectSensitiveValues(imgMaskedHtml)
    const { systemPrompt, userPrompt } = buildPrompts(input, maskedHtml)
    const url = normalizeChatCompletionsUrl(config.baseUrl)
    const modelName = config.model.trim()

    const controller = new AbortController()
    this.controllers.set(input.requestId, controller)

    type AbortReason = 'none' | 'connect_timeout' | 'idle_timeout' | 'total_timeout'
    const abortState: { reason: AbortReason } = { reason: 'none' }
    let firstByteTimer: ReturnType<typeof setTimeout> | null = setTimeout(() => {
      abortState.reason = 'connect_timeout'
      controller.abort()
    }, 60_000)
    let idleTimer: ReturnType<typeof setTimeout> | null = null
    const totalTimer: ReturnType<typeof setTimeout> = setTimeout(() => {
      abortState.reason = 'total_timeout'
      controller.abort()
    }, 180_000)

    const clearTimer = (t: ReturnType<typeof setTimeout> | null): void => {
      if (t) clearTimeout(t)
    }
    const resetIdleTimer = (): void => {
      clearTimer(idleTimer)
      idleTimer = setTimeout(() => {
        abortState.reason = 'idle_timeout'
        controller.abort()
      }, 45_000)
    }

    const requestBody: Record<string, unknown> = {
      model: modelName,
      stream: true,
      messages: [
        { role: 'system', content: systemPrompt },
        { role: 'user', content: userPrompt }
      ],
      temperature: 0.4
    }
    if (/minimax-m3/i.test(modelName)) {
      requestBody.reasoning_effort = input.fastMode === false ? 'medium' : 'low'
    }

    onProgress?.({
      requestId: input.requestId,
      stage: 'connecting',
      thinkingChars: 0,
      contentChars: 0
    })

    try {
      const res = await fetch(url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${config.apiKey.trim()}`
        },
        body: JSON.stringify(requestBody),
        signal: controller.signal
      })

      clearTimer(firstByteTimer)
      firstByteTimer = null

      const contentType = (res.headers.get('content-type') || '').toLowerCase()
      let rawContent = ''
      let usage: ChatCompletionsPayload['usage'] | undefined

      if (!res.ok) {
        const rawText = await res.text()
        let errData: ChatCompletionsPayload | null = null
        try {
          errData = JSON.parse(rawText) as ChatCompletionsPayload
        } catch {
          errData = null
        }
        return { ok: false, message: parseApiError(res.status, errData, rawText) }
      }

      if (contentType.includes('text/event-stream') && res.body) {
        const reader = res.body.getReader()
        const decoder = new TextDecoder('utf-8')
        let sseBuffer = ''
        let reasoningChars = 0
        let lastProgressAt = 0

        const emitProgressThrottled = (force = false): void => {
          if (!onProgress) return
          const now = Date.now()
          if (!force && now - lastProgressAt < 120) return
          lastProgressAt = now

          const openThinkIdx = rawContent.lastIndexOf('<think>')
          const closeThinkIdx = rawContent.lastIndexOf('</think>')
          const insideInlineThink = openThinkIdx >= 0 && openThinkIdx > closeThinkIdx

          let thinkingChars = reasoningChars
          let contentChars = 0
          if (insideInlineThink) {
            thinkingChars += rawContent.length - openThinkIdx - 7
            contentChars = openThinkIdx
          } else {
            const stripped = rawContent.replace(/<think>[\s\S]*?<\/think>/gi, '')
            contentChars = stripped.length
            if (closeThinkIdx > openThinkIdx && openThinkIdx >= 0) {
              thinkingChars += closeThinkIdx - openThinkIdx - 7
            }
          }

          const stage: AiStreamProgress['stage'] =
            contentChars > 0 ? 'generating' : thinkingChars > 0 ? 'thinking' : 'connecting'

          onProgress({
            requestId: input.requestId,
            stage,
            thinkingChars,
            contentChars
          })
        }

        const processLine = (line: string): string | null => {
          const chunk = extractSseDelta(line)
          if (!chunk) return null
          if (chunk.errorMsg) {
            return chunk.errorMsg
          }
          if (chunk.usage) {
            usage = chunk.usage
          }
          if (chunk.reasoning) {
            reasoningChars += chunk.reasoning.length
          }
          if (chunk.content) {
            rawContent += chunk.content
          }
          if (chunk.reasoning || chunk.content) {
            emitProgressThrottled()
          }
          return null
        }

        while (true) {
          resetIdleTimer()
          const { value, done } = await reader.read()
          if (done) break
          sseBuffer += decoder.decode(value, { stream: true })
          const lines = sseBuffer.split(/\r?\n/)
          sseBuffer = lines.pop() ?? ''
          for (const line of lines) {
            const errMsg = processLine(line)
            if (errMsg) {
              return { ok: false, message: `MiniMax 返回异常：${errMsg}` }
            }
          }
        }
        sseBuffer += decoder.decode()
        if (sseBuffer.trim()) {
          const errMsg = processLine(sseBuffer)
          if (errMsg) {
            return { ok: false, message: `MiniMax 返回异常：${errMsg}` }
          }
        }
        emitProgressThrottled(true)
      } else {
        resetIdleTimer()
        const rawText = await res.text()
        let data: ChatCompletionsPayload | null = null
        try {
          data = JSON.parse(rawText) as ChatCompletionsPayload
        } catch {
          data = null
        }
        if (
          data?.base_resp &&
          typeof data.base_resp.status_code === 'number' &&
          data.base_resp.status_code !== 0
        ) {
          return {
            ok: false,
            message: `MiniMax 返回业务错误 (${data.base_resp.status_code})：${data.base_resp.status_msg || '未知错误'}`
          }
        }
        rawContent = extractMessageContent(data || {})
        usage = data?.usage
      }

      if (!rawContent.trim()) {
        return { ok: false, message: 'MiniMax 未返回有效文本内容，请重试。' }
      }

      const cleaned = cleanAiHtmlResponse(rawContent)
      const withImages = restoreVaultImages(cleaned, images)
      const restored = restoreSensitiveValues(withImages, secrets)

      return {
        ok: true,
        data: {
          html: restored,
          model: modelName,
          protectedSecretCount: secrets.length,
          usage: usage
            ? {
                promptTokens: usage.prompt_tokens,
                completionTokens: usage.completion_tokens,
                totalTokens: usage.total_tokens
              }
            : undefined
        }
      }
    } catch (err) {
      if (err instanceof Error && err.name === 'AbortError') {
        if (abortState.reason === 'connect_timeout') {
          return {
            ok: false,
            message: '等待 MiniMax 响应超时（60 秒未收到首包），请检查网络或切换国内/国际站接口。'
          }
        }
        if (abortState.reason === 'idle_timeout') {
          return {
            ok: false,
            message: 'AI 输出中断（45 秒未收到新内容），请稍后重试或改用「快速」模式。'
          }
        }
        if (abortState.reason === 'total_timeout') {
          return {
            ok: false,
            message: 'AI 优化总耗时超过 3 分钟上限，建议分段选中部分内容后再优化。'
          }
        }
        return { ok: false, canceled: true, message: '已取消本次 AI 优化' }
      }
      return {
        ok: false,
        message: `调用 MiniMax 失败：${err instanceof Error ? err.message : String(err)}`
      }
    } finally {
      clearTimer(firstByteTimer)
      clearTimer(idleTimer)
      clearTimer(totalTimer)
      this.controllers.delete(input.requestId)
    }
  }
}
