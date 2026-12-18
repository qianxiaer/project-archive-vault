export interface InlineSegment {
  kind: 'equal' | 'delete' | 'insert'
  text: string
}

export interface DiffLine {
  kind: 'equal' | 'delete' | 'insert'
  oldLineNo: number | null
  newLineNo: number | null
  text: string
  segments?: InlineSegment[]
}

export interface DiffHunk {
  id: string
  oldStart: number
  oldCount: number
  newStart: number
  newCount: number
  header: string
  lines: DiffLine[]
  collapsedBefore: number
}

export interface DiffResult {
  addedCount: number
  removedCount: number
  hasChanges: boolean
  allLines: DiffLine[]
  hunks: DiffHunk[]
}

export interface SplitDiffRow {
  left: DiffLine | null
  right: DiffLine | null
}

function splitLines(text: string): string[] {
  const normalized = (text || '').replace(/\r\n/g, '\n').replace(/\r/g, '\n')
  if (normalized === '') return []
  return normalized.split('\n')
}

function computeInlineSegments(oldLine: string, newLine: string): {
  oldSegments: InlineSegment[]
  newSegments: InlineSegment[]
} {
  if (oldLine === newLine) {
    return {
      oldSegments: [{ kind: 'equal', text: oldLine }],
      newSegments: [{ kind: 'equal', text: newLine }]
    }
  }
  const oldChars = Array.from(oldLine)
  const newChars = Array.from(newLine)
  const minLen = Math.min(oldChars.length, newChars.length)

  let prefix = 0
  while (prefix < minLen && oldChars[prefix] === newChars[prefix]) {
    prefix++
  }

  let suffix = 0
  while (
    suffix < minLen - prefix &&
    oldChars[oldChars.length - 1 - suffix] === newChars[newChars.length - 1 - suffix]
  ) {
    suffix++
  }

  const head = oldChars.slice(0, prefix).join('')
  const oldMid = oldChars.slice(prefix, oldChars.length - suffix).join('')
  const newMid = newChars.slice(prefix, newChars.length - suffix).join('')
  const tail = suffix > 0 ? oldChars.slice(oldChars.length - suffix).join('') : ''

  const oldSegments: InlineSegment[] = []
  const newSegments: InlineSegment[] = []
  if (head) {
    oldSegments.push({ kind: 'equal', text: head })
    newSegments.push({ kind: 'equal', text: head })
  }
  if (oldMid) oldSegments.push({ kind: 'delete', text: oldMid })
  if (newMid) newSegments.push({ kind: 'insert', text: newMid })
  if (tail) {
    oldSegments.push({ kind: 'equal', text: tail })
    newSegments.push({ kind: 'equal', text: tail })
  }

  return { oldSegments, newSegments }
}

type RawOp = { kind: 'equal'; text: string } | { kind: 'delete'; text: string } | { kind: 'insert'; text: string }

function diffMiddleLcs(oldMid: string[], newMid: string[]): RawOp[] {
  const m = oldMid.length
  const n = newMid.length
  const dp = new Int32Array((m + 1) * (n + 1))
  const stride = n + 1

  for (let i = m - 1; i >= 0; i--) {
    const a = oldMid[i]
    const row = i * stride
    const nextRow = (i + 1) * stride
    for (let j = n - 1; j >= 0; j--) {
      if (a === newMid[j]) {
        dp[row + j] = dp[nextRow + j + 1] + 1
      } else {
        const down = dp[nextRow + j]
        const right = dp[row + j + 1]
        dp[row + j] = down >= right ? down : right
      }
    }
  }

  const ops: RawOp[] = []
  let i = 0
  let j = 0
  while (i < m && j < n) {
    if (oldMid[i] === newMid[j]) {
      ops.push({ kind: 'equal', text: oldMid[i] })
      i++
      j++
    } else if (dp[(i + 1) * stride + j] >= dp[i * stride + j + 1]) {
      ops.push({ kind: 'delete', text: oldMid[i] })
      i++
    } else {
      ops.push({ kind: 'insert', text: newMid[j] })
      j++
    }
  }
  while (i < m) {
    ops.push({ kind: 'delete', text: oldMid[i++] })
  }
  while (j < n) {
    ops.push({ kind: 'insert', text: newMid[j++] })
  }
  return ops
}

function diffMiddleFallback(oldMid: string[], newMid: string[]): RawOp[] {
  // 对超长文档采用唯一行锚点递归切分，避免 O(M*N) 内存暴涨
  const newIndexMap = new Map<string, number>()
  const newFreq = new Map<string, number>()
  for (let j = 0; j < newMid.length; j++) {
    const line = newMid[j]
    newFreq.set(line, (newFreq.get(line) || 0) + 1)
    if (!newIndexMap.has(line)) newIndexMap.set(line, j)
  }

  const oldFreq = new Map<string, number>()
  for (const line of oldMid) {
    oldFreq.set(line, (oldFreq.get(line) || 0) + 1)
  }

  const ops: RawOp[] = []
  let i = 0
  let j = 0
  while (i < oldMid.length && j < newMid.length) {
    if (oldMid[i] === newMid[j]) {
      ops.push({ kind: 'equal', text: oldMid[i] })
      i++
      j++
      continue
    }
    let nextOld = i
    let matchedNew = -1
    while (nextOld < oldMid.length) {
      const line = oldMid[nextOld]
      if (oldFreq.get(line) === 1 && newFreq.get(line) === 1) {
        const candidateJ = newIndexMap.get(line) ?? -1
        if (candidateJ >= j) {
          matchedNew = candidateJ
          break
        }
      }
      nextOld++
    }
    if (matchedNew !== -1) {
      while (i < nextOld) ops.push({ kind: 'delete', text: oldMid[i++] })
      while (j < matchedNew) ops.push({ kind: 'insert', text: newMid[j++] })
    } else {
      break
    }
  }
  while (i < oldMid.length) ops.push({ kind: 'delete', text: oldMid[i++] })
  while (j < newMid.length) ops.push({ kind: 'insert', text: newMid[j++] })
  return ops
}

function attachInlineDiffs(lines: DiffLine[]): void {
  let idx = 0
  while (idx < lines.length) {
    if (lines[idx].kind !== 'delete') {
      idx++
      continue
    }
    const delStart = idx
    while (idx < lines.length && lines[idx].kind === 'delete') idx++
    const delEnd = idx
    const insStart = idx
    while (idx < lines.length && lines[idx].kind === 'insert') idx++
    const insEnd = idx

    const pairCount = Math.min(delEnd - delStart, insEnd - insStart)
    for (let k = 0; k < pairCount; k++) {
      const delLine = lines[delStart + k]
      const insLine = lines[insStart + k]
      const { oldSegments, newSegments } = computeInlineSegments(delLine.text, insLine.text)
      delLine.segments = oldSegments
      insLine.segments = newSegments
    }
  }
}

export function computeLineDiff(
  oldText: string,
  newText: string,
  contextLines = 3
): DiffResult {
  const oldLines = splitLines(oldText)
  const newLines = splitLines(newText)

  if (oldLines.length === newLines.length && oldLines.every((l, i) => l === newLines[i])) {
    const allLines: DiffLine[] = oldLines.map((text, idx) => ({
      kind: 'equal',
      oldLineNo: idx + 1,
      newLineNo: idx + 1,
      text
    }))
    return {
      addedCount: 0,
      removedCount: 0,
      hasChanges: false,
      allLines,
      hunks: []
    }
  }

  let prefix = 0
  const minLen = Math.min(oldLines.length, newLines.length)
  while (prefix < minLen && oldLines[prefix] === newLines[prefix]) {
    prefix++
  }

  let suffix = 0
  while (
    suffix < minLen - prefix &&
    oldLines[oldLines.length - 1 - suffix] === newLines[newLines.length - 1 - suffix]
  ) {
    suffix++
  }

  const oldMid = oldLines.slice(prefix, oldLines.length - suffix)
  const newMid = newLines.slice(prefix, newLines.length - suffix)

  const midOps =
    oldMid.length * newMid.length <= 1_440_000
      ? diffMiddleLcs(oldMid, newMid)
      : diffMiddleFallback(oldMid, newMid)

  const allLines: DiffLine[] = []
  let oldNo = 1
  let newNo = 1

  for (let i = 0; i < prefix; i++) {
    allLines.push({
      kind: 'equal',
      oldLineNo: oldNo++,
      newLineNo: newNo++,
      text: oldLines[i]
    })
  }

  let addedCount = 0
  let removedCount = 0
  for (const op of midOps) {
    if (op.kind === 'equal') {
      allLines.push({
        kind: 'equal',
        oldLineNo: oldNo++,
        newLineNo: newNo++,
        text: op.text
      })
    } else if (op.kind === 'delete') {
      removedCount++
      allLines.push({
        kind: 'delete',
        oldLineNo: oldNo++,
        newLineNo: null,
        text: op.text
      })
    } else {
      addedCount++
      allLines.push({
        kind: 'insert',
        oldLineNo: null,
        newLineNo: newNo++,
        text: op.text
      })
    }
  }

  for (let i = 0; i < suffix; i++) {
    allLines.push({
      kind: 'equal',
      oldLineNo: oldNo++,
      newLineNo: newNo++,
      text: oldLines[oldLines.length - suffix + i]
    })
  }

  attachInlineDiffs(allLines)

  // 聚合为 Git 风格上下文 Hunks
  const changeIndices: number[] = []
  for (let i = 0; i < allLines.length; i++) {
    if (allLines[i].kind !== 'equal') changeIndices.push(i)
  }

  const hunks: DiffHunk[] = []
  if (changeIndices.length > 0) {
    const ranges: Array<{ start: number; end: number }> = []
    for (const ci of changeIndices) {
      const start = Math.max(0, ci - contextLines)
      const end = Math.min(allLines.length - 1, ci + contextLines)
      const last = ranges[ranges.length - 1]
      if (last && start <= last.end + 1) {
        last.end = Math.max(last.end, end)
      } else {
        ranges.push({ start, end })
      }
    }

    let prevEnd = -1
    ranges.forEach((range, idx) => {
      const slice = allLines.slice(range.start, range.end + 1)
      let oldStart = 0
      let oldCount = 0
      let newStart = 0
      let newCount = 0
      for (const line of slice) {
        if (line.oldLineNo !== null) {
          if (oldStart === 0) oldStart = line.oldLineNo
          oldCount++
        }
        if (line.newLineNo !== null) {
          if (newStart === 0) newStart = line.newLineNo
          newCount++
        }
      }
      const header = `@@ -${oldStart},${oldCount} +${newStart},${newCount} @@`
      hunks.push({
        id: `hunk-${idx}`,
        oldStart,
        oldCount,
        newStart,
        newCount,
        header,
        lines: slice,
        collapsedBefore: range.start - (prevEnd + 1)
      })
      prevEnd = range.end
    })
  }

  return {
    addedCount,
    removedCount,
    hasChanges: addedCount > 0 || removedCount > 0,
    allLines,
    hunks
  }
}

export function buildSplitDiffRows(lines: DiffLine[]): SplitDiffRow[] {
  const rows: SplitDiffRow[] = []
  let idx = 0
  while (idx < lines.length) {
    const line = lines[idx]
    if (line.kind === 'equal') {
      rows.push({ left: line, right: line })
      idx++
      continue
    }
    const dels: DiffLine[] = []
    while (idx < lines.length && lines[idx].kind === 'delete') {
      dels.push(lines[idx++])
    }
    const ins: DiffLine[] = []
    while (idx < lines.length && lines[idx].kind === 'insert') {
      ins.push(lines[idx++])
    }
    const maxLen = Math.max(dels.length, ins.length)
    for (let k = 0; k < maxLen; k++) {
      rows.push({
        left: dels[k] ?? null,
        right: ins[k] ?? null
      })
    }
  }
  return rows
}
