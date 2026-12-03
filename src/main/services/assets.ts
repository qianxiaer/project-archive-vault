import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import type { SaveImageInput } from '../../shared/types'

const MIME_EXT_MAP: Record<string, string> = {
  'image/png': '.png',
  'image/jpeg': '.jpg',
  'image/jpg': '.jpg',
  'image/gif': '.gif',
  'image/webp': '.webp',
  'image/svg+xml': '.svg'
}

const MAX_IMAGE_BYTES = 20 * 1024 * 1024

export function saveImageAsset(dataDir: string, input: SaveImageInput): string {
  const mime = (input.mimeType || '').toLowerCase().split(';')[0].trim()
  const ext = MIME_EXT_MAP[mime]
  if (!ext) {
    throw new Error(`不支持的图片格式: ${input.mimeType}`)
  }

  let base64Payload = input.dataBase64
  const prefixMatch = base64Payload.match(/^data:[^;]+;base64,(.+)$/i)
  if (prefixMatch) {
    base64Payload = prefixMatch[1]
  }

  const buffer = Buffer.from(base64Payload, 'base64')
  if (buffer.length === 0) {
    throw new Error('图片内容为空')
  }
  if (buffer.length > MAX_IMAGE_BYTES) {
    throw new Error('图片大小超过 20MB 限制')
  }

  const attachmentsDir = path.join(dataDir, 'attachments')
  fs.mkdirSync(attachmentsDir, { recursive: true })

  const stamp = new Date().toISOString().replace(/[-:T.Z]/g, '').slice(0, 14)
  const rand = crypto.randomBytes(4).toString('hex')
  const fileName = `img_${stamp}_${rand}${ext}`
  const targetPath = path.join(attachmentsDir, fileName)
  fs.writeFileSync(targetPath, buffer)

  return `vault-asset://media/${fileName}`
}

export function resolveVaultAssetFilePath(dataDir: string, rawUrl: string): string | null {
  try {
    const parsed = new URL(rawUrl)
    if (parsed.protocol !== 'vault-asset:' || parsed.hostname !== 'media') {
      return null
    }
    const decoded = decodeURIComponent(parsed.pathname)
    const safeName = path.basename(decoded)
    if (!safeName || safeName === '.' || safeName === '..') {
      return null
    }
    const attachmentsDir = path.resolve(dataDir, 'attachments')
    const candidate = path.resolve(attachmentsDir, safeName)
    if (!candidate.startsWith(attachmentsDir + path.sep)) {
      return null
    }
    if (!fs.existsSync(candidate) || !fs.statSync(candidate).isFile()) {
      return null
    }
    return candidate
  } catch {
    return null
  }
}
