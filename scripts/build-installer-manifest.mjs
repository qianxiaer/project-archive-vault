import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

const tag = process.argv[2] || ''
const version = tag.replace(/^v/i, '').trim()
const dir = path.resolve(process.argv[3] || 'release-installers')
const outFile = path.resolve(process.argv[4] || 'installer-manifest.json')

if (!version) {
  throw new Error('请传入版本号，例如: node scripts/build-installer-manifest.mjs v2.1.0 release-installers')
}

const candidates = {
  'windows-x64': `ProjectArchiveVault-Setup-${version}-x64.exe`,
  'darwin-arm64': `ProjectArchiveVault-${version}-arm64.dmg`,
  'darwin-x64': `ProjectArchiveVault-${version}-x64.dmg`
}

const assets = {}
for (const [key, assetName] of Object.entries(candidates)) {
  const fullPath = path.join(dir, assetName)
  if (!fs.existsSync(fullPath)) continue
  const buf = fs.readFileSync(fullPath)
  assets[key] = {
    assetName,
    sha256: crypto.createHash('sha256').update(buf).digest('hex'),
    size: buf.length
  }
}

const manifest = { version, assets }
fs.writeFileSync(outFile, JSON.stringify(manifest, null, 2), 'utf-8')
console.log(`Generated ${outFile} for v${version}:`, Object.keys(assets).join(', '))
