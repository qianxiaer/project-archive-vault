import fs from 'node:fs'
import path from 'node:path'
import zlib from 'node:zlib'

const outDir = path.resolve(process.cwd(), 'build')
fs.mkdirSync(outDir, { recursive: true })

const size = 256
const rgba = Buffer.alloc(size * size * 4)

function clamp(v, min = 0, max = 255) {
  return Math.max(min, Math.min(max, Math.round(v)))
}

function setPixel(x, y, r, g, b, a = 255) {
  if (x < 0 || x >= size || y < 0 || y >= size || a <= 0) return
  const idx = (y * size + x) * 4
  const alpha = a / 255
  const inv = 1 - alpha
  rgba[idx] = clamp(r * alpha + rgba[idx] * inv)
  rgba[idx + 1] = clamp(g * alpha + rgba[idx + 1] * inv)
  rgba[idx + 2] = clamp(b * alpha + rgba[idx + 2] * inv)
  rgba[idx + 3] = clamp(a + rgba[idx + 3] * inv)
}

function distRoundedRect(px, py, x, y, w, h, r) {
  const cx = Math.max(x + r, Math.min(px, x + w - r))
  const cy = Math.max(y + r, Math.min(py, y + h - r))
  const dx = px - cx
  const dy = py - cy
  if (px >= x + r && px <= x + w - r && py >= y && py <= y + h) return -1
  if (py >= y + r && py <= y + h - r && px >= x && px <= x + w) return -1
  return Math.sqrt(dx * dx + dy * dy) - r
}

function fillRoundedRect(x, y, w, h, r, colorFn) {
  const x0 = Math.max(0, Math.floor(x - 2))
  const x1 = Math.min(size - 1, Math.ceil(x + w + 2))
  const y0 = Math.max(0, Math.floor(y - 2))
  const y1 = Math.min(size - 1, Math.ceil(y + h + 2))
  for (let py = y0; py <= y1; py++) {
    for (let px = x0; px <= x1; px++) {
      const d = distRoundedRect(px + 0.5, py + 0.5, x, y, w, h, r)
      if (d <= 0.7) {
        const cov = d <= -0.7 ? 1 : clamp((0.7 - d) / 1.4 * 255) / 255
        const [cr, cg, cb, ca = 255] = colorFn(px, py)
        setPixel(px, py, cr, cg, cb, Math.round(ca * cov))
      }
    }
  }
}

// 1. 背景圆角矩形（靛蓝渐变）
fillRoundedRect(16, 16, 224, 224, 52, (x, y) => {
  const t = (x + y) / (2 * size)
  return [
    clamp(37 + t * 28),
    clamp(99 - t * 22),
    clamp(235 - t * 12),
    255
  ]
})

// 2. 文件夹后盖标签
fillRoundedRect(46, 62, 74, 34, 10, () => [219, 234, 254, 240])

// 3. 白色档案纸张层（营造文件档案层次感）
fillRoundedRect(54, 78, 148, 96, 12, () => [255, 255, 255, 245])

// 纸张上的三行抽象文字条
fillRoundedRect(74, 96, 72, 8, 4, () => [147, 197, 253, 255])
fillRoundedRect(74, 112, 104, 7, 3, () => [191, 219, 254, 255])

// 4. 文件夹前盖（磨砂玻璃/亮蓝渐变）
fillRoundedRect(46, 98, 164, 96, 16, (x, y) => {
  const t = (y - 98) / 96
  return [
    clamp(96 - t * 38),
    clamp(165 - t * 52),
    clamp(250 - t * 20),
    248
  ]
})

// 5. 前盖中心档案徽标（横线标签槽）
fillRoundedRect(98, 138, 60, 14, 7, () => [239, 246, 255, 245])

// 编码 PNG
function crc32(buf) {
  let c = 0xffffffff
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i]
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0)
    }
  }
  return (c ^ 0xffffffff) >>> 0
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii')
  const len = Buffer.alloc(4)
  len.writeUInt32BE(data.length, 0)
  const crcBuf = Buffer.alloc(4)
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0)
  return Buffer.concat([len, typeBuf, data, crcBuf])
}

const rawRows = Buffer.alloc(size * (size * 4 + 1))
for (let y = 0; y < size; y++) {
  const rowStart = y * (size * 4 + 1)
  rawRows[rowStart] = 0
  rgba.copy(rawRows, rowStart + 1, y * size * 4, (y + 1) * size * 4)
}

const ihdr = Buffer.alloc(13)
ihdr.writeUInt32BE(size, 0)
ihdr.writeUInt32BE(size, 4)
ihdr[8] = 8 // bit depth
ihdr[9] = 6 // RGBA
ihdr[10] = 0
ihdr[11] = 0
ihdr[12] = 0

const idat = zlib.deflateSync(rawRows, { level: 9 })
const pngSig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])
const pngBuf = Buffer.concat([
  pngSig,
  pngChunk('IHDR', ihdr),
  pngChunk('IDAT', idat),
  pngChunk('IEND', Buffer.alloc(0))
])

const pngPath = path.join(outDir, 'icon.png')
fs.writeFileSync(pngPath, pngBuf)

// 封装标准 ICO（嵌入 256x256 PNG，Vista+ 原生支持且 electron-builder/rcedit 可识别）
const icoHeader = Buffer.alloc(6)
icoHeader.writeUInt16LE(0, 0) // reserved
icoHeader.writeUInt16LE(1, 2) // type = 1 (ICO)
icoHeader.writeUInt16LE(1, 4) // image count = 1

const icoEntry = Buffer.alloc(16)
icoEntry[0] = 0 // 0 means 256
icoEntry[1] = 0 // 0 means 256
icoEntry[2] = 0 // color count
icoEntry[3] = 0 // reserved
icoEntry.writeUInt16LE(1, 4) // planes
icoEntry.writeUInt16LE(32, 6) // bitCount
icoEntry.writeUInt32LE(pngBuf.length, 8) // bytesInRes
icoEntry.writeUInt32LE(6 + 16, 12) // imageOffset

const icoPath = path.join(outDir, 'icon.ico')
fs.writeFileSync(icoPath, Buffer.concat([icoHeader, icoEntry, pngBuf]))

console.log(`Generated ${pngPath} (${pngBuf.length} bytes) and ${icoPath} (${pngBuf.length + 22} bytes)`)
