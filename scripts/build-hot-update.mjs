import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import AdmZip from 'adm-zip'

/**
 * 将构建好的渲染层目录打包为轻量热更压缩包，并生成带 SHA-256 校验的 hot-update.json 清单。
 */
export function buildHotUpdateBundle(options) {
  const {
    rendererDir = path.resolve(process.cwd(), 'out/renderer'),
    outDir = path.resolve(process.cwd(), 'release'),
    version,
    minShellVersion
  } = options

  if (!version) {
    throw new Error('buildHotUpdateBundle: version 不能为空')
  }
  const indexHtml = path.join(rendererDir, 'index.html')
  if (!fs.existsSync(indexHtml)) {
    throw new Error(`未找到渲染层构建入口：${indexHtml}，请先运行 npm run build`)
  }

  fs.mkdirSync(outDir, { recursive: true })
  const cleanVer = String(version).replace(/^v/i, '')
  const cleanMinShell = String(minShellVersion || cleanVer).replace(/^v/i, '')
  const assetName = `renderer-hotfix-${cleanVer}.zip`
  const zipPath = path.join(outDir, assetName)
  const manifestPath = path.join(outDir, 'hot-update.json')

  const zip = new AdmZip()
  zip.addLocalFolder(rendererDir, '')
  zip.writeZip(zipPath)

  const zipBuf = fs.readFileSync(zipPath)
  const sha256 = crypto.createHash('sha256').update(zipBuf).digest('hex')

  const manifest = {
    version: cleanVer,
    minShellVersion: cleanMinShell,
    assetName,
    sha256,
    size: zipBuf.length,
    publishedAt: new Date().toISOString()
  }

  fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2) + '\n', 'utf-8')
  return { zipPath, manifestPath, manifest }
}

const isCli =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href

if (isCli) {
  const pkgPath = path.resolve(process.cwd(), 'package.json')
  const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf-8'))
  const { zipPath, manifestPath, manifest } = buildHotUpdateBundle({
    version: pkg.version,
    minShellVersion: pkg.minShellVersion || pkg.version
  })
  console.log(
    `Built hot-update bundle: ${zipPath} (${manifest.size} bytes, sha256=${manifest.sha256}) & ${manifestPath}`
  )
}
