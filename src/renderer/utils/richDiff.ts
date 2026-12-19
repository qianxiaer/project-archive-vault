import DOMPurify from 'dompurify'
import {
  MARKDOWN_ALLOWED_ATTR,
  MARKDOWN_ALLOWED_TAGS,
  MARKDOWN_ALLOWED_URI_REGEXP,
  renderSafeMarkdownPreview
} from './markdownPreview'
import { computeLineDiff } from './textDiff'

export interface RichDiffResult {
  html: string
  fullHtml: string
  hasChanges: boolean
  addedBlocks: number
  removedBlocks: number
  modifiedBlocks: number
  collapsedCount: number
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function sanitizeDiffHtml(rawHtml: string): string {
  // 与 Markdown 预览共用收紧后的白名单。额外放行的 class / data-rich-expand
  // 只来自 diff 代码自身生成的标记：用户内容在进入 diff 前已由
  // renderSafeMarkdownPreview 净化并剥掉 class，不会被原文借道注入。
  return DOMPurify.sanitize(rawHtml, {
    ALLOWED_TAGS: MARKDOWN_ALLOWED_TAGS,
    ALLOWED_ATTR: [...MARKDOWN_ALLOWED_ATTR, 'class', 'data-rich-expand'],
    ALLOWED_URI_REGEXP: MARKDOWN_ALLOWED_URI_REGEXP,
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false
  })
}

function normalizeText(text: string): string {
  return (text || '').replace(/\s+/g, ' ').trim()
}

function textSimilarity(aRaw: string, bRaw: string): number {
  const a = normalizeText(aRaw)
  const b = normalizeText(bRaw)
  if (!a && !b) return 1
  if (!a || !b) return 0
  if (a === b) return 1

  const tokPat = /[A-Za-z0-9_.:/-]+|[\u4e00-\u9fa5]/g
  const aTokens = a.match(tokPat) || Array.from(a)
  const bTokens = b.match(tokPat) || Array.from(b)
  const setA = new Set(aTokens)
  const setB = new Set(bTokens)
  let inter = 0
  setA.forEach((t) => {
    if (setB.has(t)) inter++
  })
  const union = setA.size + setB.size - inter
  const jaccard = union > 0 ? inter / union : 0

  // 兼顾公共前缀（适合编号或固定前缀条目）
  const charsA = Array.from(a)
  const charsB = Array.from(b)
  let prefix = 0
  const minLen = Math.min(charsA.length, charsB.length)
  while (prefix < minLen && charsA[prefix] === charsB[prefix]) prefix++
  const prefixRatio = minLen > 0 ? prefix / Math.max(charsA.length, charsB.length) : 0

  return Math.max(jaccard, prefixRatio * 0.9)
}

type SeqOp<T> =
  | { kind: 'equal'; oldItem: T; newItem: T }
  | { kind: 'delete'; oldItem: T }
  | { kind: 'insert'; newItem: T }

// LCS 的 DP 表格规模上限（格数）。超过后改走唯一锚点分段，避免大文档
// （如 3000 段 vs 3000 段）分配数百万格并长时间占用主线程。
const LCS_MAX_CELLS = 250_000

function lcsSeq<T>(
  oldArr: T[],
  newArr: T[],
  isEqual: (a: T, b: T) => boolean,
  keyFn?: (item: T) => string
): SeqOp<T>[] {
  // 有 keyFn 时先把判等键算好，避免 DP 内反复序列化 outerHTML
  const oldKeys = keyFn ? oldArr.map(keyFn) : null
  const newKeys = keyFn ? newArr.map(keyFn) : null
  const equalAt = (i: number, j: number): boolean =>
    oldKeys && newKeys ? oldKeys[i] === newKeys[j] : isEqual(oldArr[i], newArr[j])

  return lcsRange(oldArr, newArr, equalAt, oldKeys, newKeys, 0, oldArr.length, 0, newArr.length, 0)
}

function lcsRange<T>(
  oldArr: T[],
  newArr: T[],
  equalAt: (i: number, j: number) => boolean,
  oldKeys: string[] | null,
  newKeys: string[] | null,
  oStart: number,
  oEnd: number,
  nStart: number,
  nEnd: number,
  depth: number
): SeqOp<T>[] {
  // 公共前后缀裁剪：大文档通常只有局部变更，先把两端相同部分摘掉
  let prefix = 0
  while (
    oStart + prefix < oEnd &&
    nStart + prefix < nEnd &&
    equalAt(oStart + prefix, nStart + prefix)
  ) {
    prefix++
  }
  let suffix = 0
  while (
    suffix < oEnd - oStart - prefix &&
    suffix < nEnd - nStart - prefix &&
    equalAt(oEnd - 1 - suffix, nEnd - 1 - suffix)
  ) {
    suffix++
  }

  const head: SeqOp<T>[] = []
  for (let k = 0; k < prefix; k++) {
    head.push({ kind: 'equal', oldItem: oldArr[oStart + k], newItem: newArr[nStart + k] })
  }
  const tail: SeqOp<T>[] = []
  for (let k = 0; k < suffix; k++) {
    tail.push({
      kind: 'equal',
      oldItem: oldArr[oEnd - suffix + k],
      newItem: newArr[nEnd - suffix + k]
    })
  }

  const oMidStart = oStart + prefix
  const oMidEnd = oEnd - suffix
  const nMidStart = nStart + prefix
  const nMidEnd = nEnd - suffix
  const m = oMidEnd - oMidStart
  const n = nMidEnd - nMidStart

  if (m === 0 || n === 0) {
    const mid: SeqOp<T>[] = []
    for (let i = oMidStart; i < oMidEnd; i++) mid.push({ kind: 'delete', oldItem: oldArr[i] })
    for (let j = nMidStart; j < nMidEnd; j++) mid.push({ kind: 'insert', newItem: newArr[j] })
    return [...head, ...mid, ...tail]
  }

  if (m * n <= LCS_MAX_CELLS) {
    return [...head, ...lcsDp(oldArr, newArr, equalAt, oMidStart, oMidEnd, nMidStart, nMidEnd), ...tail]
  }

  // 超限：用两边都只出现一次的相同项作锚点分段，段内递归；
  // 找不到锚点（或递归过深）时整段降级为删除+新增，交给后续相似配对处理，
  // 保证不分配巨型 DP 表、不长时间卡死。
  const anchors =
    oldKeys && newKeys && depth < 8
      ? findUniqueAnchors(oldKeys, newKeys, oMidStart, oMidEnd, nMidStart, nMidEnd)
      : []
  if (anchors.length === 0) {
    const mid: SeqOp<T>[] = []
    for (let i = oMidStart; i < oMidEnd; i++) mid.push({ kind: 'delete', oldItem: oldArr[i] })
    for (let j = nMidStart; j < nMidEnd; j++) mid.push({ kind: 'insert', newItem: newArr[j] })
    return [...head, ...mid, ...tail]
  }

  const mid: SeqOp<T>[] = []
  let oCursor = oMidStart
  let nCursor = nMidStart
  for (const anchor of anchors) {
    mid.push(
      ...lcsRange(oldArr, newArr, equalAt, oldKeys, newKeys, oCursor, anchor.oldIdx, nCursor, anchor.newIdx, depth + 1)
    )
    mid.push({ kind: 'equal', oldItem: oldArr[anchor.oldIdx], newItem: newArr[anchor.newIdx] })
    oCursor = anchor.oldIdx + 1
    nCursor = anchor.newIdx + 1
  }
  mid.push(
    ...lcsRange(oldArr, newArr, equalAt, oldKeys, newKeys, oCursor, oMidEnd, nCursor, nMidEnd, depth + 1)
  )
  return [...head, ...mid, ...tail]
}

// 在区间内找两边各只出现一次、且顺序一致的相同键作为锚点
function findUniqueAnchors(
  oldKeys: string[],
  newKeys: string[],
  oStart: number,
  oEnd: number,
  nStart: number,
  nEnd: number
): Array<{ oldIdx: number; newIdx: number }> {
  const oldCount = new Map<string, number>()
  for (let i = oStart; i < oEnd; i++) oldCount.set(oldKeys[i], (oldCount.get(oldKeys[i]) || 0) + 1)
  const newPos = new Map<string, number>()
  const newCount = new Map<string, number>()
  for (let j = nStart; j < nEnd; j++) {
    newCount.set(newKeys[j], (newCount.get(newKeys[j]) || 0) + 1)
    if (!newPos.has(newKeys[j])) newPos.set(newKeys[j], j)
  }

  const anchors: Array<{ oldIdx: number; newIdx: number }> = []
  let lastNewIdx = nStart - 1
  for (let i = oStart; i < oEnd; i++) {
    const key = oldKeys[i]
    if (oldCount.get(key) !== 1 || newCount.get(key) !== 1) continue
    const newIdx = newPos.get(key)
    if (newIdx === undefined || newIdx <= lastNewIdx) continue
    anchors.push({ oldIdx: i, newIdx })
    lastNewIdx = newIdx
  }
  return anchors
}

function lcsDp<T>(
  oldArr: T[],
  newArr: T[],
  equalAt: (i: number, j: number) => boolean,
  oStart: number,
  oEnd: number,
  nStart: number,
  nEnd: number
): SeqOp<T>[] {
  const m = oEnd - oStart
  const n = nEnd - nStart
  const dp = new Int32Array((m + 1) * (n + 1))
  const stride = n + 1
  for (let i = m - 1; i >= 0; i--) {
    const row = i * stride
    const nextRow = (i + 1) * stride
    for (let j = n - 1; j >= 0; j--) {
      if (equalAt(oStart + i, nStart + j)) {
        dp[row + j] = dp[nextRow + j + 1] + 1
      } else {
        const down = dp[nextRow + j]
        const right = dp[row + j + 1]
        dp[row + j] = down >= right ? down : right
      }
    }
  }

  const ops: SeqOp<T>[] = []
  let i = 0
  let j = 0
  while (i < m && j < n) {
    if (equalAt(oStart + i, nStart + j)) {
      ops.push({ kind: 'equal', oldItem: oldArr[oStart + i], newItem: newArr[nStart + j] })
      i++
      j++
    } else if (dp[(i + 1) * stride + j] >= dp[i * stride + j + 1]) {
      ops.push({ kind: 'delete', oldItem: oldArr[oStart + i++] })
    } else {
      ops.push({ kind: 'insert', newItem: newArr[nStart + j++] })
    }
  }
  while (i < m) ops.push({ kind: 'delete', oldItem: oldArr[oStart + i++] })
  while (j < n) ops.push({ kind: 'insert', newItem: newArr[nStart + j++] })
  return ops
}

type PairedOp<T> =
  | { kind: 'equal'; oldItem: T; newItem: T }
  | { kind: 'delete'; oldItem: T }
  | { kind: 'insert'; newItem: T }
  | { kind: 'modify'; oldItem: T; newItem: T }

function pairSimilarItems<T>(
  ops: SeqOp<T>[],
  scoreFn: (a: T, b: T) => number,
  threshold = 0.38
): PairedOp<T>[] {
  const out: PairedOp<T>[] = []
  let idx = 0
  while (idx < ops.length) {
    if (ops[idx].kind === 'equal') {
      const op = ops[idx] as { kind: 'equal'; oldItem: T; newItem: T }
      out.push(op)
      idx++
      continue
    }

    const dels: T[] = []
    const ins: T[] = []
    while (idx < ops.length && ops[idx].kind !== 'equal') {
      const op = ops[idx++]
      if (op.kind === 'delete') dels.push(op.oldItem)
      else if (op.kind === 'insert') ins.push(op.newItem)
    }

    if (dels.length === 0) {
      ins.forEach((newItem) => out.push({ kind: 'insert', newItem }))
      continue
    }
    if (ins.length === 0) {
      dels.forEach((oldItem) => out.push({ kind: 'delete', oldItem }))
      continue
    }

    // 保序贪心/局部最优匹配：在窗口内为每个删除项寻找相似度最高的后续新增项
    const pairs: Array<{ dIdx: number; iIdx: number }> = []
    let nextInsStart = 0
    for (let d = 0; d < dels.length; d++) {
      let bestI = -1
      let bestScore = threshold
      const windowEnd = Math.min(ins.length, nextInsStart + 8)
      for (let j = nextInsStart; j < windowEnd; j++) {
        const sc = scoreFn(dels[d], ins[j])
        if (sc >= bestScore) {
          bestScore = sc
          bestI = j
        }
      }
      if (bestI !== -1) {
        pairs.push({ dIdx: d, iIdx: bestI })
        nextInsStart = bestI + 1
      }
    }

    let dCursor = 0
    let iCursor = 0
    for (const p of pairs) {
      while (dCursor < p.dIdx) out.push({ kind: 'delete', oldItem: dels[dCursor++] })
      while (iCursor < p.iIdx) out.push({ kind: 'insert', newItem: ins[iCursor++] })
      out.push({ kind: 'modify', oldItem: dels[p.dIdx], newItem: ins[p.iIdx] })
      dCursor = p.dIdx + 1
      iCursor = p.iIdx + 1
    }
    while (dCursor < dels.length) out.push({ kind: 'delete', oldItem: dels[dCursor++] })
    while (iCursor < ins.length) out.push({ kind: 'insert', newItem: ins[iCursor++] })
  }
  return out
}

interface InlineStyle {
  bold: boolean
  italic: boolean
  code: boolean
  strike: boolean
  mark: boolean
  underline: boolean
  href: string | null
}

interface InlineToken {
  text: string
  key: string
  style: InlineStyle
  imgHtml?: string
}

const DEFAULT_STYLE: InlineStyle = {
  bold: false,
  italic: false,
  code: false,
  strike: false,
  mark: false,
  underline: false,
  href: null
}

function sameInlineStyle(a: InlineStyle, b: InlineStyle): boolean {
  return (
    a.bold === b.bold &&
    a.italic === b.italic &&
    a.code === b.code &&
    a.strike === b.strike &&
    a.mark === b.mark &&
    a.underline === b.underline &&
    a.href === b.href
  )
}

function extractInlineTokens(root: Element): InlineToken[] {
  const tokens: InlineToken[] = []

  function walk(node: Node, style: InlineStyle): void {
    if (node.nodeType === Node.TEXT_NODE) {
      const val = node.textContent || ''
      if (!val) return
      const parts = val.match(/[A-Za-z0-9_.:/-]+|\s+|[\u4e00-\u9fa5]|./g) || [val]
      for (const part of parts) {
        tokens.push({
          text: part,
          key: `t:${part}`,
          style: { ...style }
        })
      }
      return
    }

    if (node.nodeType !== Node.ELEMENT_NODE) return
    const el = node as Element
    const tag = el.tagName.toLowerCase()

    if (tag === 'input') return
    if (tag === 'br') {
      tokens.push({ text: '\n', key: 'br', style: { ...style } })
      return
    }
    if (tag === 'img') {
      const src = el.getAttribute('src') || ''
      const alt = el.getAttribute('alt') || ''
      const imgHtml = `<img src="${escapeHtml(src)}" alt="${escapeHtml(alt)}" />`
      tokens.push({
        text: alt || '[图片]',
        key: `img:${src}`,
        style: { ...style },
        imgHtml
      })
      return
    }

    const nextStyle: InlineStyle = { ...style }
    if (tag === 'strong' || tag === 'b') nextStyle.bold = true
    else if (tag === 'em' || tag === 'i') nextStyle.italic = true
    else if (tag === 'code') nextStyle.code = true
    else if (tag === 'del' || tag === 's') nextStyle.strike = true
    else if (tag === 'mark') nextStyle.mark = true
    else if (tag === 'u') nextStyle.underline = true
    else if (tag === 'a') {
      const href = el.getAttribute('href')
      if (href) nextStyle.href = href
    }

    el.childNodes.forEach((child) => walk(child, nextStyle))
  }

  root.childNodes.forEach((child) => walk(child, DEFAULT_STYLE))
  return tokens
}

function renderStyledToken(token: InlineToken): string {
  if (token.imgHtml) return token.imgHtml
  if (token.key === 'br') return '<br />'
  let html = escapeHtml(token.text)
  if (token.style.code) html = `<code>${html}</code>`
  if (token.style.bold) html = `<strong>${html}</strong>`
  if (token.style.italic) html = `<em>${html}</em>`
  if (token.style.strike) html = `<del>${html}</del>`
  if (token.style.mark) html = `<mark>${html}</mark>`
  if (token.style.underline) html = `<u>${html}</u>`
  if (token.style.href) {
    html = `<a href="${escapeHtml(token.style.href)}" target="_blank" rel="noopener noreferrer">${html}</a>`
  }
  return html
}

function renderTokenSlice(tokens: InlineToken[]): string {
  // 合并相邻样式完全相同的文本 token，避免出现大量零碎标签
  const merged: InlineToken[] = []
  for (const tok of tokens) {
    const prev = merged[merged.length - 1]
    if (
      prev &&
      !prev.imgHtml &&
      !tok.imgHtml &&
      prev.key !== 'br' &&
      tok.key !== 'br' &&
      sameInlineStyle(prev.style, tok.style)
    ) {
      prev.text += tok.text
    } else {
      merged.push({ ...tok, style: { ...tok.style } })
    }
  }
  return merged.map(renderStyledToken).join('')
}

function diffInlineDom(oldEl: Element, newEl: Element): string {
  const oldTokens = extractInlineTokens(oldEl)
  const newTokens = extractInlineTokens(newEl)

  if (oldTokens.length === 0 && newTokens.length === 0) return ''

  // 对极长内联段落按公共前后缀快速处理，避免内存抖动
  let ops: SeqOp<InlineToken>[]
  if (oldTokens.length * newTokens.length <= 160_000) {
    ops = lcsSeq(oldTokens, newTokens, (a, b) => a.key === b.key, (t) => t.key)
  } else {
    let prefix = 0
    const minLen = Math.min(oldTokens.length, newTokens.length)
    while (prefix < minLen && oldTokens[prefix].key === newTokens[prefix].key) prefix++
    let suffix = 0
    while (
      suffix < minLen - prefix &&
      oldTokens[oldTokens.length - 1 - suffix].key ===
        newTokens[newTokens.length - 1 - suffix].key
    ) {
      suffix++
    }
    ops = []
    for (let i = 0; i < prefix; i++) {
      ops.push({ kind: 'equal', oldItem: oldTokens[i], newItem: newTokens[i] })
    }
    for (let i = prefix; i < oldTokens.length - suffix; i++) {
      ops.push({ kind: 'delete', oldItem: oldTokens[i] })
    }
    for (let j = prefix; j < newTokens.length - suffix; j++) {
      ops.push({ kind: 'insert', newItem: newTokens[j] })
    }
    for (let i = 0; i < suffix; i++) {
      ops.push({
        kind: 'equal',
        oldItem: oldTokens[oldTokens.length - suffix + i],
        newItem: newTokens[newTokens.length - suffix + i]
      })
    }
  }

  // 把连续相同状态的 token 打包，再分别包裹 <del> / <ins>
  const out: string[] = []
  let idx = 0
  while (idx < ops.length) {
    const kind = ops[idx].kind
    if (kind === 'equal') {
      const batch: InlineToken[] = []
      while (idx < ops.length && ops[idx].kind === 'equal') {
        batch.push((ops[idx] as { kind: 'equal'; oldItem: InlineToken; newItem: InlineToken }).newItem)
        idx++
      }
      out.push(renderTokenSlice(batch))
    } else if (kind === 'delete') {
      const batch: InlineToken[] = []
      while (idx < ops.length && ops[idx].kind === 'delete') {
        batch.push((ops[idx] as { kind: 'delete'; oldItem: InlineToken }).oldItem)
        idx++
      }
      const rendered = renderTokenSlice(batch)
      if (rendered) out.push(`<del class="vault-rich-del">${rendered}</del>`)
    } else {
      const batch: InlineToken[] = []
      while (idx < ops.length && ops[idx].kind === 'insert') {
        batch.push((ops[idx] as { kind: 'insert'; newItem: InlineToken }).newItem)
        idx++
      }
      const rendered = renderTokenSlice(batch)
      if (rendered) out.push(`<ins class="vault-rich-ins">${rendered}</ins>`)
    }
  }
  return out.join('')
}

function buildInlineListItemHtml(li: Element, diffInnerHtml: string, cls: string): string {
  const isTask = li.classList.contains('md-task-item')
  const classes = [isTask ? 'md-task-item' : '', cls].filter(Boolean).join(' ')
  const checkbox = li.querySelector('input[type="checkbox"]') as HTMLInputElement | null
  const checkboxHtml = checkbox
    ? `<input type="checkbox" disabled="true"${checkbox.hasAttribute('checked') ? ' checked=""' : ''} />`
    : ''
  if (isTask) {
    return `<li class="${classes}">${checkboxHtml}<span>${diffInnerHtml}</span></li>`
  }
  return `<li class="${classes}">${diffInnerHtml}</li>`
}

function buildModifiedListItemHtml(oldLi: Element, newLi: Element): string {
  // 提取除嵌套 ul/ol 之外的内容做内联 diff，嵌套子列表递归 diff
  const oldClone = oldLi.cloneNode(true) as Element
  const newClone = newLi.cloneNode(true) as Element
  const oldSubLists = Array.from(oldClone.querySelectorAll(':scope > ul, :scope > ol'))
  const newSubLists = Array.from(newClone.querySelectorAll(':scope > ul, :scope > ol'))
  oldSubLists.forEach((s) => s.remove())
  newSubLists.forEach((s) => s.remove())

  const isTask = newLi.classList.contains('md-task-item') || oldLi.classList.contains('md-task-item')
  const oldChecked = oldLi.querySelector('input[type="checkbox"]')?.hasAttribute('checked') ?? false
  const newChecked = newLi.querySelector('input[type="checkbox"]')?.hasAttribute('checked') ?? false

  const inlineDiff = diffInlineDom(oldClone, newClone)
  let subHtml = ''
  if (oldSubLists.length > 0 || newSubLists.length > 0) {
    if (oldSubLists[0] && newSubLists[0]) {
      subHtml = diffListElement(oldSubLists[0], newSubLists[0], false)
    } else if (oldSubLists[0]) {
      subHtml = `<div class="vault-rich-block-del">${oldSubLists[0].outerHTML}</div>`
    } else if (newSubLists[0]) {
      subHtml = `<div class="vault-rich-block-ins">${newSubLists[0].outerHTML}</div>`
    }
  }

  const classes = [
    isTask ? 'md-task-item' : '',
    isTask && newChecked ? 'md-task-done' : '',
    'vault-rich-li-mod'
  ]
    .filter(Boolean)
    .join(' ')

  if (isTask) {
    const stateBadge =
      oldChecked !== newChecked
        ? `<span class="vault-rich-badge">${newChecked ? '已完成' : '取消完成'}</span>`
        : ''
    const chk = `<input type="checkbox" disabled="true"${newChecked ? ' checked=""' : ''} />`
    return `<li class="${classes}">${chk}<span>${stateBadge}${inlineDiff}${subHtml}</span></li>`
  }

  return `<li class="${classes}">${inlineDiff}${subHtml}</li>`
}

function diffListElement(oldList: Element, newList: Element, compact: boolean): string {
  const both = diffListElementBoth(oldList, newList)
  return compact ? both.compact : both.full
}

// 一次计算同时产出紧凑/全文两版，避免 compact 与 full 各跑一遍 LCS 与渲染
function diffListElementBoth(
  oldList: Element,
  newList: Element
): { compact: string; full: string } {
  const tag = newList.tagName.toLowerCase() === 'ol' ? 'ol' : 'ul'
  const oldItems = Array.from(oldList.children).filter((c) => c.tagName.toLowerCase() === 'li')
  const newItems = Array.from(newList.children).filter((c) => c.tagName.toLowerCase() === 'li')

  const ops = lcsSeq(oldItems, newItems, (a, b) => a.outerHTML === b.outerHTML, (el) => el.outerHTML)
  const paired = pairSimilarItems(ops, (a, b) => textSimilarity(a.textContent || '', b.textContent || ''), 0.36)

  const rendered: Array<{ changed: boolean; html: string }> = paired.map((p) => {
    if (p.kind === 'equal') {
      const cls = p.newItem.className ? `${p.newItem.className} vault-rich-li-eq` : 'vault-rich-li-eq'
      const clone = p.newItem.cloneNode(true) as Element
      clone.className = cls
      return { changed: false, html: clone.outerHTML }
    }
    if (p.kind === 'delete') {
      return {
        changed: true,
        html: buildInlineListItemHtml(
          p.oldItem,
          `<del class="vault-rich-del">${p.oldItem.innerHTML}</del>`,
          'vault-rich-li-del'
        )
      }
    }
    if (p.kind === 'insert') {
      return {
        changed: true,
        html: buildInlineListItemHtml(
          p.newItem,
          `<ins class="vault-rich-ins">${p.newItem.innerHTML}</ins>`,
          'vault-rich-li-ins'
        )
      }
    }
    return {
      changed: true,
      html: buildModifiedListItemHtml(p.oldItem, p.newItem)
    }
  })

  const full = `<${tag}>${rendered.map((r) => r.html).join('')}</${tag}>`
  if (rendered.length <= 8) {
    return { compact: full, full }
  }

  // 紧凑模式仅保留变更项及其前后 1 条上下文
  const keep = new Array(rendered.length).fill(false)
  rendered.forEach((r, idx) => {
    if (r.changed) {
      keep[idx] = true
      if (idx > 0) keep[idx - 1] = true
      if (idx + 1 < rendered.length) keep[idx + 1] = true
    }
  })

  const pieces: string[] = []
  let i = 0
  while (i < rendered.length) {
    if (keep[i]) {
      pieces.push(rendered[i].html)
      i++
    } else {
      let skipped = 0
      while (i < rendered.length && !keep[i]) {
        skipped++
        i++
      }
      pieces.push(
        `<li class="vault-rich-li-collapsed" data-rich-expand="1">··· 折叠了 ${skipped} 条未变更列表项（点击显示全文）</li>`
      )
    }
  }
  return { compact: `<${tag}>${pieces.join('')}</${tag}>`, full }
}

function diffTableRowCells(oldRow: Element, newRow: Element): string {
  const oldCells = Array.from(oldRow.children)
  const newCells = Array.from(newRow.children)
  const colCount = Math.max(oldCells.length, newCells.length)
  const cellsHtml: string[] = []
  for (let c = 0; c < colCount; c++) {
    const oc = oldCells[c]
    const nc = newCells[c]
    if (oc && nc) {
      if (oc.innerHTML === nc.innerHTML) {
        cellsHtml.push(`<td>${nc.innerHTML}</td>`)
      } else {
        cellsHtml.push(`<td>${diffInlineDom(oc, nc)}</td>`)
      }
    } else if (oc) {
      cellsHtml.push(`<td><del class="vault-rich-del">${oc.innerHTML}</del></td>`)
    } else if (nc) {
      cellsHtml.push(`<td><ins class="vault-rich-ins">${nc.innerHTML}</ins></td>`)
    }
  }
  return `<tr class="vault-rich-tr-mod">${cellsHtml.join('')}</tr>`
}

function tableRowSimilarity(a: Element, b: Element): number {
  const aFirst = normalizeText(a.children[0]?.textContent || '')
  const bFirst = normalizeText(b.children[0]?.textContent || '')
  if (aFirst && bFirst && aFirst === bFirst) {
    return 0.85
  }
  return textSimilarity(a.textContent || '', b.textContent || '')
}

function diffTableElement(oldWrap: Element, newWrap: Element, compact: boolean): string {
  const both = diffTableElementBoth(oldWrap, newWrap)
  return compact ? both.compact : both.full
}

function diffTableElementBoth(
  oldWrap: Element,
  newWrap: Element
): { compact: string; full: string } {
  const oldTable = oldWrap.querySelector('table') || oldWrap
  const newTable = newWrap.querySelector('table') || newWrap

  const oldHead = oldTable.querySelector('thead')
  const newHead = newTable.querySelector('thead')
  let theadHtml = newHead ? newHead.outerHTML : oldHead ? oldHead.outerHTML : ''
  if (oldHead && newHead && oldHead.outerHTML !== newHead.outerHTML) {
    const oldHeadRow = oldHead.querySelector('tr')
    const newHeadRow = newHead.querySelector('tr')
    if (oldHeadRow && newHeadRow) {
      const oldThs = Array.from(oldHeadRow.children)
      const newThs = Array.from(newHeadRow.children)
      const cols = Math.max(oldThs.length, newThs.length)
      const ths: string[] = []
      for (let c = 0; c < cols; c++) {
        if (oldThs[c] && newThs[c]) {
          ths.push(
            oldThs[c].innerHTML === newThs[c].innerHTML
              ? `<th>${newThs[c].innerHTML}</th>`
              : `<th>${diffInlineDom(oldThs[c], newThs[c])}</th>`
          )
        } else if (oldThs[c]) {
          ths.push(`<th><del class="vault-rich-del">${oldThs[c].innerHTML}</del></th>`)
        } else if (newThs[c]) {
          ths.push(`<th><ins class="vault-rich-ins">${newThs[c].innerHTML}</ins></th>`)
        }
      }
      theadHtml = `<thead><tr class="vault-rich-tr-mod">${ths.join('')}</tr></thead>`
    }
  }

  const oldRows = Array.from(oldTable.querySelectorAll('tbody > tr'))
  const newRows = Array.from(newTable.querySelectorAll('tbody > tr'))
  const ops = lcsSeq(oldRows, newRows, (a, b) => a.outerHTML === b.outerHTML, (el) => el.outerHTML)
  const paired = pairSimilarItems(ops, tableRowSimilarity, 0.38)

  const colCount = Math.max(
    newHead?.querySelectorAll('th').length || 0,
    oldRows[0]?.children.length || 0,
    newRows[0]?.children.length || 0,
    2
  )

  const renderedRows: Array<{ changed: boolean; html: string }> = paired.map((p) => {
    if (p.kind === 'equal') {
      return { changed: false, html: p.newItem.outerHTML }
    }
    if (p.kind === 'delete') {
      const cells = Array.from(p.oldItem.children)
        .map((td) => `<td><del class="vault-rich-del">${td.innerHTML}</del></td>`)
        .join('')
      return { changed: true, html: `<tr class="vault-rich-tr-del">${cells}</tr>` }
    }
    if (p.kind === 'insert') {
      const cells = Array.from(p.newItem.children)
        .map((td) => `<td><ins class="vault-rich-ins">${td.innerHTML}</ins></td>`)
        .join('')
      return { changed: true, html: `<tr class="vault-rich-tr-ins">${cells}</tr>` }
    }
    return { changed: true, html: diffTableRowCells(p.oldItem, p.newItem) }
  })

  const full = `<div class="vault-md-table-wrap"><table>${theadHtml}<tbody>${renderedRows
    .map((r) => r.html)
    .join('')}</tbody></table></div>`
  if (renderedRows.length <= 8) {
    return { compact: full, full }
  }

  const keep = new Array(renderedRows.length).fill(false)
  renderedRows.forEach((r, idx) => {
    if (r.changed) {
      keep[idx] = true
      if (idx > 0) keep[idx - 1] = true
      if (idx + 1 < renderedRows.length) keep[idx + 1] = true
    }
  })

  const rowsOut: string[] = []
  let i = 0
  while (i < renderedRows.length) {
    if (keep[i]) {
      rowsOut.push(renderedRows[i].html)
      i++
    } else {
      let skipped = 0
      while (i < renderedRows.length && !keep[i]) {
        skipped++
        i++
      }
      rowsOut.push(
        `<tr class="vault-rich-tr-collapsed" data-rich-expand="1"><td colspan="${colCount}">··· 折叠了 ${skipped} 行未变更表格数据（点击显示全文）</td></tr>`
      )
    }
  }

  return {
    compact: `<div class="vault-md-table-wrap"><table>${theadHtml}<tbody>${rowsOut.join('')}</tbody></table></div>`,
    full
  }
}

function diffCodeBlock(oldPre: Element, newPre: Element): string {
  const oldCode = oldPre.textContent || ''
  const newCode = newPre.textContent || ''
  const diff = computeLineDiff(oldCode, newCode, 3)
  if (!diff.hasChanges) return newPre.outerHTML

  const linesHtml = diff.allLines
    .map((line) => {
      const cls =
        line.kind === 'insert'
          ? 'vault-rich-code-ins'
          : line.kind === 'delete'
            ? 'vault-rich-code-del'
            : 'vault-rich-code-eq'
      const sign = line.kind === 'insert' ? '+' : line.kind === 'delete' ? '-' : ' '
      const content = line.segments?.length
        ? line.segments
            .map((seg) => {
              const esc = escapeHtml(seg.text)
              if (seg.kind === 'insert') return `<ins class="vault-rich-del-ins-inline vault-rich-ins">${esc}</ins>`
              if (seg.kind === 'delete') return `<del class="vault-rich-del">${esc}</del>`
              return esc
            })
            .join('')
        : escapeHtml(line.text)
      return `<div class="vault-rich-code-line ${cls}"><span class="vault-rich-code-sign">${sign}</span><span>${content || ' '}</span></div>`
    })
    .join('')

  return `<div class="vault-rich-code-diff">${linesHtml}</div>`
}

interface TopBlock {
  kind: 'heading' | 'paragraph' | 'blockquote' | 'list' | 'table' | 'code' | 'hr' | 'other'
  tag: string
  text: string
  outerHtml: string
  el: Element
}

function classifyBlock(el: Element): TopBlock {
  const tag = el.tagName.toLowerCase()
  let kind: TopBlock['kind'] = 'other'
  if (/^h[1-6]$/.test(tag)) kind = 'heading'
  else if (tag === 'p') kind = 'paragraph'
  else if (tag === 'blockquote') kind = 'blockquote'
  else if (tag === 'ul' || tag === 'ol') kind = 'list'
  else if (tag === 'div' && el.classList.contains('vault-md-table-wrap')) kind = 'table'
  else if (tag === 'table') kind = 'table'
  else if (tag === 'pre') kind = 'code'
  else if (tag === 'hr') kind = 'hr'

  return {
    kind,
    tag,
    text: el.textContent || '',
    outerHtml: el.outerHTML,
    el
  }
}

function blockSimilarity(a: TopBlock, b: TopBlock): number {
  if (a.kind !== b.kind) return 0
  if (a.kind === 'heading' && a.tag !== b.tag) return 0
  if (a.kind === 'list' || a.kind === 'table' || a.kind === 'code') return 0.9
  if (a.kind === 'hr') return 1
  return textSimilarity(a.text, b.text)
}

interface RenderedTopBlock {
  changed: boolean
  isHeading: boolean
  headingLevel: number
  compactHtml: string
  fullHtml: string
}

function renderPairedBlock(op: PairedOp<TopBlock>): RenderedTopBlock {
  if (op.kind === 'equal') {
    const level = op.newItem.kind === 'heading' ? Number(op.newItem.tag.slice(1)) : 0
    return {
      changed: false,
      isHeading: op.newItem.kind === 'heading',
      headingLevel: level,
      compactHtml: op.newItem.outerHtml,
      fullHtml: op.newItem.outerHtml
    }
  }

  if (op.kind === 'delete') {
    return {
      changed: true,
      isHeading: false,
      headingLevel: 0,
      compactHtml: `<div class="vault-rich-block-del">${op.oldItem.outerHtml}</div>`,
      fullHtml: `<div class="vault-rich-block-del">${op.oldItem.outerHtml}</div>`
    }
  }

  if (op.kind === 'insert') {
    return {
      changed: true,
      isHeading: false,
      headingLevel: 0,
      compactHtml: `<div class="vault-rich-block-ins">${op.newItem.outerHtml}</div>`,
      fullHtml: `<div class="vault-rich-block-ins">${op.newItem.outerHtml}</div>`
    }
  }

  const oldB = op.oldItem
  const newB = op.newItem
  if (oldB.kind === 'list' && newB.kind === 'list') {
    const both = diffListElementBoth(oldB.el, newB.el)
    return {
      changed: true,
      isHeading: false,
      headingLevel: 0,
      compactHtml: both.compact,
      fullHtml: both.full
    }
  }
  if (oldB.kind === 'table' && newB.kind === 'table') {
    const both = diffTableElementBoth(oldB.el, newB.el)
    return {
      changed: true,
      isHeading: false,
      headingLevel: 0,
      compactHtml: both.compact,
      fullHtml: both.full
    }
  }
  if (oldB.kind === 'code' && newB.kind === 'code') {
    const codeDiff = diffCodeBlock(oldB.el, newB.el)
    return {
      changed: true,
      isHeading: false,
      headingLevel: 0,
      compactHtml: codeDiff,
      fullHtml: codeDiff
    }
  }
  if (oldB.kind === 'blockquote' && newB.kind === 'blockquote') {
    const inner = diffInlineDom(oldB.el, newB.el)
    const html = `<blockquote class="vault-rich-block-mod">${inner}</blockquote>`
    return {
      changed: true,
      isHeading: false,
      headingLevel: 0,
      compactHtml: html,
      fullHtml: html
    }
  }

  const tag = newB.tag
  const inner = diffInlineDom(oldB.el, newB.el)
  const html = `<${tag} class="vault-rich-block-mod">${inner}</${tag}>`
  return {
    changed: true,
    isHeading: newB.kind === 'heading',
    headingLevel: newB.kind === 'heading' ? Number(tag.slice(1)) : 0,
    compactHtml: html,
    fullHtml: html
  }
}

export function computeRichMarkdownDiff(oldMd: string, newMd: string): RichDiffResult {
  const oldHtml = renderSafeMarkdownPreview(oldMd || '')
  const newHtml = renderSafeMarkdownPreview(newMd || '')

  if (oldHtml === newHtml) {
    return {
      html: newHtml,
      fullHtml: newHtml,
      hasChanges: false,
      addedBlocks: 0,
      removedBlocks: 0,
      modifiedBlocks: 0,
      collapsedCount: 0
    }
  }

  if (typeof DOMParser === 'undefined') {
    return {
      html: newHtml,
      fullHtml: newHtml,
      hasChanges: true,
      addedBlocks: 1,
      removedBlocks: 0,
      modifiedBlocks: 0,
      collapsedCount: 0
    }
  }

  const parser = new DOMParser()
  const oldDoc = parser.parseFromString(oldHtml, 'text/html')
  const newDoc = parser.parseFromString(newHtml, 'text/html')

  const oldBlocks = Array.from(oldDoc.body.children).map(classifyBlock)
  const newBlocks = Array.from(newDoc.body.children).map(classifyBlock)

  const seqOps = lcsSeq(oldBlocks, newBlocks, (a, b) => a.outerHtml === b.outerHtml, (b) => b.outerHtml)
  const paired = pairSimilarItems(seqOps, blockSimilarity, 0.38)

  let addedBlocks = 0
  let removedBlocks = 0
  let modifiedBlocks = 0
  paired.forEach((p) => {
    if (p.kind === 'insert') addedBlocks++
    else if (p.kind === 'delete') removedBlocks++
    else if (p.kind === 'modify') modifiedBlocks++
  })

  const rendered = paired.map(renderPairedBlock)
  const fullHtmlRaw = rendered.map((r) => r.fullHtml).join('\n')

  // 计算紧凑模式可见块：保留变更块、前后各 1 个上下文块以及所属上级标题
  const keep = new Array(rendered.length).fill(false)
  let lastH1 = -1
  let lastH2 = -1
  let lastH3 = -1
  rendered.forEach((r, idx) => {
    if (r.isHeading) {
      if (r.headingLevel === 1) {
        lastH1 = idx
        lastH2 = -1
        lastH3 = -1
      } else if (r.headingLevel === 2) {
        lastH2 = idx
        lastH3 = -1
      } else if (r.headingLevel === 3) {
        lastH3 = idx
      }
    }
    if (r.changed) {
      keep[idx] = true
      if (idx > 0) keep[idx - 1] = true
      if (idx + 1 < rendered.length) keep[idx + 1] = true
      if (lastH1 >= 0) keep[lastH1] = true
      if (lastH2 >= 0) keep[lastH2] = true
      if (lastH3 >= 0) keep[lastH3] = true
    }
  })

  const compactParts: string[] = []
  let collapsedCount = 0
  let i = 0
  while (i < rendered.length) {
    if (keep[i]) {
      compactParts.push(rendered[i].compactHtml)
      i++
    } else {
      let skipped = 0
      while (i < rendered.length && !keep[i]) {
        skipped++
        i++
      }
      collapsedCount += skipped
      compactParts.push(
        `<div class="vault-rich-collapsed" data-rich-expand="1">··· 已折叠 ${skipped} 处未变更段落（点击展开全文）</div>`
      )
    }
  }

  return {
    html: sanitizeDiffHtml(compactParts.join('\n')),
    fullHtml: sanitizeDiffHtml(fullHtmlRaw),
    hasChanges: addedBlocks + removedBlocks + modifiedBlocks > 0,
    addedBlocks,
    removedBlocks,
    modifiedBlocks,
    collapsedCount
  }
}
