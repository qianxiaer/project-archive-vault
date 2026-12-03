import { execSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

/**
 * 从 CHANGELOG.md 文本中提取指定版本（兼容带 v 或不带 v 前缀）的更新内容。
 */
export function extractChangelogSection(changelogText, rawTag) {
  const cleanTag = String(rawTag || '').trim()
  if (!cleanTag) return ''
  const withoutV = cleanTag.replace(/^v/i, '')
  const withV = `v${withoutV}`

  const lines = changelogText.replace(/\r\n/g, '\n').split('\n')
  const headerRegex = /^##\s+([^\s#]+)(?:\s+.*)?$/

  let startIdx = -1
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(headerRegex)
    if (!m) continue
    const headingVer = m[1].trim()
    if (
      headingVer.toLowerCase() === cleanTag.toLowerCase() ||
      headingVer.toLowerCase() === withV.toLowerCase() ||
      headingVer.toLowerCase() === withoutV.toLowerCase()
    ) {
      startIdx = i + 1
      break
    }
  }

  if (startIdx < 0) return ''

  let endIdx = lines.length
  for (let i = startIdx; i < lines.length; i++) {
    if (/^##\s+/.test(lines[i])) {
      endIdx = i
      break
    }
  }

  return lines.slice(startIdx, endIdx).join('\n').trim()
}

function fallbackGitNotes(tag) {
  try {
    const prevTag = execSync(`git describe --tags --abbrev=0 "${tag}^"`, {
      encoding: 'utf-8',
      stdio: ['ignore', 'pipe', 'ignore']
    }).trim()
    const range = prevTag ? `${prevTag}..${tag}` : tag
    const rawLog = execSync(`git log ${range} --pretty=format:"- %s"`, {
      encoding: 'utf-8',
      stdio: ['ignore', 'pipe', 'ignore']
    }).trim()
    if (rawLog) {
      return `### 主要更新\n\n${rawLog}`
    }
  } catch {
    // 忽略 git 查询失败并回退默认模板
  }
  return `### 主要更新\n\n- 版本 \`${tag}\` 常规更新与体验优化。`
}

export function buildReleaseNotes(tag, changelogPath = path.resolve(process.cwd(), 'CHANGELOG.md')) {
  const normalizedTag = tag.startsWith('v') ? tag : `v${tag}`
  let section = ''
  if (fs.existsSync(changelogPath)) {
    const content = fs.readFileSync(changelogPath, 'utf-8')
    section = extractChangelogSection(content, normalizedTag)
  }
  if (!section) {
    section = fallbackGitNotes(normalizedTag)
  }
  return `## 项目档案库 ${normalizedTag}\n\n${section}\n`
}

const isCli =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href

if (isCli) {
  const args = process.argv.slice(2)
  const tag = args[0]
  if (!tag) {
    console.error('Usage: node scripts/extract-release-notes.mjs <tag> [--output <file>]')
    process.exit(1)
  }
  const outIdx = args.indexOf('--output')
  const outFile = outIdx >= 0 ? args[outIdx + 1] : ''
  const result = buildReleaseNotes(tag)
  if (outFile) {
    fs.writeFileSync(path.resolve(process.cwd(), outFile), result, 'utf-8')
  } else {
    process.stdout.write(result)
  }
}
