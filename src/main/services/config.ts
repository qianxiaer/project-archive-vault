import fs from 'node:fs'
import path from 'node:path'
import { app, safeStorage } from 'electron'
import type {
  AiConfigUpdateInput,
  AiPublicConfig,
  AppSettings,
  ThemeMode
} from '../../shared/types'

export const DEFAULT_MINIMAX_BASE_URL = 'https://api.minimaxi.com/v1'
export const DEFAULT_MINIMAX_MODEL = 'MiniMax-M3.1-Flash'

interface StoredAiConfig {
  baseUrl: string
  model: string
  apiKeyEncrypted?: string
  apiKeyPlain?: string
}

interface StoredConfig {
  dataDir: string
  theme: ThemeMode
  ignoredUpdateVersion?: string
  ai?: StoredAiConfig
}

function maskApiKey(key: string): string {
  const clean = key.trim()
  if (!clean) return ''
  if (clean.length <= 8) return '****'
  return `${clean.slice(0, 4)}****${clean.slice(-4)}`
}

export class ConfigService {
  private readonly configPath: string
  private readonly defaultDataDir: string
  private config: StoredConfig

  constructor() {
    const userData = app.getPath('userData')
    this.configPath = path.join(userData, 'vault-config.json')
    this.defaultDataDir = path.join(userData, 'vault-data')
    this.config = this.load()
    this.ensureDataDirs(this.config.dataDir)
  }

  private normalizeAiStored(raw?: Partial<StoredAiConfig>): StoredAiConfig {
    return {
      baseUrl: raw?.baseUrl?.trim() || DEFAULT_MINIMAX_BASE_URL,
      model: raw?.model?.trim() || DEFAULT_MINIMAX_MODEL,
      ...(raw?.apiKeyEncrypted ? { apiKeyEncrypted: raw.apiKeyEncrypted } : {}),
      ...(raw?.apiKeyPlain ? { apiKeyPlain: raw.apiKeyPlain } : {})
    }
  }

  private load(): StoredConfig {
    try {
      if (fs.existsSync(this.configPath)) {
        const raw = fs.readFileSync(this.configPath, 'utf-8')
        const parsed = JSON.parse(raw) as Partial<StoredConfig>
        return {
          dataDir: parsed.dataDir && parsed.dataDir.trim() ? parsed.dataDir : this.defaultDataDir,
          theme:
            parsed.theme === 'dark' || parsed.theme === 'light' || parsed.theme === 'system'
              ? parsed.theme
              : 'light',
          ignoredUpdateVersion:
            typeof parsed.ignoredUpdateVersion === 'string'
              ? parsed.ignoredUpdateVersion.trim()
              : '',
          ai: this.normalizeAiStored(parsed.ai)
        }
      }
    } catch {
      // 配置文件损坏时回退默认值
    }
    const initial: StoredConfig = {
      dataDir: this.defaultDataDir,
      theme: 'light',
      ai: this.normalizeAiStored()
    }
    this.save(initial)
    return initial
  }

  private save(cfg: StoredConfig): void {
    fs.mkdirSync(path.dirname(this.configPath), { recursive: true })
    const tmpPath = `${this.configPath}.tmp`
    fs.writeFileSync(tmpPath, JSON.stringify(cfg, null, 2), 'utf-8')
    fs.renameSync(tmpPath, this.configPath)
  }

  ensureDataDirs(dir: string): void {
    fs.mkdirSync(dir, { recursive: true })
    fs.mkdirSync(path.join(dir, 'attachments'), { recursive: true })
  }

  getDataDir(): string {
    this.ensureDataDirs(this.config.dataDir)
    return this.config.dataDir
  }

  getIgnoredUpdateVersion(): string {
    return (this.config.ignoredUpdateVersion || '').trim()
  }

  setIgnoredUpdateVersion(version: string): string {
    const clean = String(version || '')
      .trim()
      .replace(/^v/i, '')
    this.config = { ...this.config, ignoredUpdateVersion: clean }
    this.save(this.config)
    return clean
  }

  private decryptStoredApiKey(): string {
    const ai = this.config.ai
    if (!ai) return ''
    if (ai.apiKeyEncrypted) {
      try {
        if (safeStorage.isEncryptionAvailable()) {
          return safeStorage.decryptString(Buffer.from(ai.apiKeyEncrypted, 'base64'))
        }
      } catch {
        // 解密失败时回退明文字段（若存在）
      }
    }
    return ai.apiKeyPlain?.trim() || ''
  }

  getAiRuntimeConfig(): { baseUrl: string; model: string; apiKey: string } {
    const ai = this.normalizeAiStored(this.config.ai)
    return {
      baseUrl: ai.baseUrl,
      model: ai.model,
      apiKey: this.decryptStoredApiKey()
    }
  }

  getAiPublicConfig(): AiPublicConfig {
    const runtime = this.getAiRuntimeConfig()
    return {
      baseUrl: runtime.baseUrl,
      model: runtime.model,
      hasApiKey: runtime.apiKey.length > 0,
      apiKeyMasked: maskApiKey(runtime.apiKey)
    }
  }

  getSettings(): AppSettings {
    return {
      dataDir: this.getDataDir(),
      defaultDataDir: this.defaultDataDir,
      theme: this.config.theme,
      ai: this.getAiPublicConfig()
    }
  }

  setTheme(theme: ThemeMode): AppSettings {
    this.config = { ...this.config, theme }
    this.save(this.config)
    return this.getSettings()
  }

  saveAiConfig(input: AiConfigUpdateInput): { ok: boolean; message?: string; settings?: AppSettings } {
    const baseUrl = (input.baseUrl ?? '').trim()
    const model = (input.model ?? '').trim()
    if (!/^https?:\/\/.+/i.test(baseUrl)) {
      return { ok: false, message: '接口地址必须以 http:// 或 https:// 开头' }
    }
    if (!model) {
      return { ok: false, message: '模型名称不能为空' }
    }

    const nextAi: StoredAiConfig = {
      baseUrl,
      model
    }

    if (input.apiKey === undefined) {
      if (this.config.ai?.apiKeyEncrypted) nextAi.apiKeyEncrypted = this.config.ai.apiKeyEncrypted
      if (this.config.ai?.apiKeyPlain) nextAi.apiKeyPlain = this.config.ai.apiKeyPlain
    } else {
      const cleanKey = input.apiKey.trim()
      if (cleanKey) {
        let encrypted = false
        try {
          if (safeStorage.isEncryptionAvailable()) {
            nextAi.apiKeyEncrypted = safeStorage.encryptString(cleanKey).toString('base64')
            encrypted = true
          }
        } catch {
          encrypted = false
        }
        if (!encrypted) {
          nextAi.apiKeyPlain = cleanKey
        }
      }
    }

    this.config = { ...this.config, ai: nextAi }
    this.save(this.config)
    return { ok: true, settings: this.getSettings() }
  }

  changeDataDir(
    newDirRaw: string,
    migrateExisting: boolean
  ): { ok: boolean; message?: string; settings?: AppSettings } {
    const newDir = path.resolve(newDirRaw.trim())
    const oldDir = path.resolve(this.config.dataDir)

    if (!newDir) {
      return { ok: false, message: '目标目录不能为空' }
    }
    if (newDir.toLowerCase() === oldDir.toLowerCase()) {
      return { ok: false, message: '目标目录与当前数据目录相同' }
    }
    const rel = path.relative(oldDir, newDir)
    if (rel && !rel.startsWith('..') && !path.isAbsolute(rel)) {
      return { ok: false, message: '不能将新目录设置在当前数据目录内部' }
    }

    this.ensureDataDirs(newDir)

    if (migrateExisting) {
      const oldDb = path.join(oldDir, 'archive.db')
      const newDb = path.join(newDir, 'archive.db')
      if (fs.existsSync(oldDb)) {
        fs.copyFileSync(oldDb, newDb)
      }

      const oldAtt = path.join(oldDir, 'attachments')
      const newAtt = path.join(newDir, 'attachments')
      if (fs.existsSync(oldAtt)) {
        for (const file of fs.readdirSync(oldAtt)) {
          const srcFile = path.join(oldAtt, file)
          const destFile = path.join(newAtt, file)
          if (fs.statSync(srcFile).isFile()) {
            fs.copyFileSync(srcFile, destFile)
          }
        }
      }
    }

    this.config = { ...this.config, dataDir: newDir }
    this.save(this.config)
    return { ok: true, settings: this.getSettings() }
  }
}
