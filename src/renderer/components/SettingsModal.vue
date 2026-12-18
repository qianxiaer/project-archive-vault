<script setup lang="ts">
import { reactive, ref, watch } from 'vue'
import {
  ArrowUpCircle,
  CheckCircle2,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  FolderCog,
  FolderOpen,
  KeyRound,
  Loader2,
  RefreshCw,
  Sparkles,
  Trash2,
  Upload,
  X,
  XCircle
} from 'lucide-vue-next'
import type {
  AiAutoSyncMode,
  AppSettings,
  OrphanAssetsScanResult,
  ThemeMode,
  UpdateState
} from '../../shared/types'

const props = defineProps<{
  visible: boolean
  settings: AppSettings | null
  themeMode: ThemeMode
  updateState: UpdateState | null
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'change-theme', mode: ThemeMode): void
  (e: 'data-changed'): void
  (e: 'settings-updated', settings: AppSettings): void
  (e: 'notify', payload: { message: string; type: 'success' | 'error' | 'info' }): void
  (e: 'request-import-confirm', callback: () => Promise<void>): void
}>()

const migrateExisting = ref(true)
const busy = ref(false)
const orphanScan = ref<OrphanAssetsScanResult | null>(null)
const orphanBusy = ref(false)

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const kb = bytes / 1024
  if (kb < 1024) return `${kb.toFixed(1)} KB`
  return `${(kb / 1024).toFixed(2)} MB`
}

async function handleScanOrphans(): Promise<void> {
  orphanBusy.value = true
  try {
    const res = await window.vaultApi.scanOrphanAssets()
    if (res.ok && res.data) {
      orphanScan.value = res.data
      if (res.data.orphanCount === 0) {
        emit('notify', {
          message: `已扫描 ${res.data.totalFiles} 个附件文件，未发现未引用的多余图片`,
          type: 'success'
        })
      }
    } else {
      emit('notify', { message: res.message || '扫描附件失败', type: 'error' })
    }
  } finally {
    orphanBusy.value = false
  }
}

async function handleCleanupOrphans(): Promise<void> {
  orphanBusy.value = true
  try {
    const res = await window.vaultApi.cleanupOrphanAssets()
    if (res.ok && res.data) {
      orphanScan.value = null
      emit('notify', {
        message: `已清理 ${res.data.deletedCount} 个未引用图片，释放 ${formatBytes(res.data.freedBytes)}`,
        type: 'success'
      })
    } else {
      emit('notify', { message: res.message || '清理附件失败', type: 'error' })
    }
  } finally {
    orphanBusy.value = false
  }
}

const aiForm = reactive({
  baseUrl: 'https://api.minimaxi.com/v1',
  model: 'MiniMax-M3.1-Flash',
  apiKey: ''
})
const showApiKey = ref(false)
const aiTesting = ref(false)
const aiSaving = ref(false)
const aiTestStatus = ref<{ ok: boolean; text: string } | null>(null)

const presetModels = ['MiniMax-M3.1-Flash', 'MiniMax-M3', 'MiniMax-M2.7', 'MiniMax-M2.5']

const aiSyncForm = reactive<{
  detectOnOpen: boolean
  autoMode: AiAutoSyncMode
  cooldownMinutes: number
}>({
  detectOnOpen: true,
  autoMode: 'manual',
  cooldownMinutes: 30
})
const aiSyncSaving = ref(false)

watch(
  () => [props.visible, props.settings],
  () => {
    if (props.visible && props.settings?.ai) {
      aiForm.baseUrl = props.settings.ai.baseUrl
      aiForm.model = props.settings.ai.model
      aiForm.apiKey = ''
      aiTestStatus.value = null
    }
    if (props.visible && props.settings?.aiSync) {
      aiSyncForm.detectOnOpen = props.settings.aiSync.detectOnOpen
      aiSyncForm.autoMode = props.settings.aiSync.autoMode
      aiSyncForm.cooldownMinutes = props.settings.aiSync.cooldownMinutes
    }
  },
  { immediate: true }
)

async function saveAiSyncSettings(): Promise<void> {
  aiSyncSaving.value = true
  try {
    const res = await window.vaultApi.saveAiSyncConfig({
      detectOnOpen: aiSyncForm.detectOnOpen,
      autoMode: aiSyncForm.autoMode,
      cooldownMinutes: Math.min(1440, Math.max(5, Number(aiSyncForm.cooldownMinutes) || 30))
    })
    if (res.ok && res.data) {
      aiSyncForm.cooldownMinutes = res.data.aiSync.cooldownMinutes
      emit('settings-updated', res.data)
      emit('notify', { message: '档案说明同步策略已保存', type: 'success' })
    } else {
      emit('notify', { message: res.message || '保存同步策略失败', type: 'error' })
    }
  } finally {
    aiSyncSaving.value = false
  }
}

async function saveAiSettings(clearKey = false): Promise<void> {
  aiSaving.value = true
  try {
    const res = await window.vaultApi.saveAiConfig({
      baseUrl: aiForm.baseUrl,
      model: aiForm.model,
      apiKey: clearKey ? '' : aiForm.apiKey.trim() ? aiForm.apiKey.trim() : undefined
    })
    if (res.ok && res.data) {
      aiForm.apiKey = ''
      emit('settings-updated', res.data)
      emit('notify', {
        message: clearKey ? '已清除 MiniMax API Key' : 'MiniMax AI 配置已加密保存',
        type: 'success'
      })
    } else {
      emit('notify', { message: res.message || '保存 AI 配置失败', type: 'error' })
    }
  } catch (err) {
    emit('notify', {
      message: err instanceof Error ? err.message : '保存 AI 配置异常',
      type: 'error'
    })
  } finally {
    aiSaving.value = false
  }
}

async function testAiConnection(): Promise<void> {
  aiTesting.value = true
  aiTestStatus.value = null
  try {
    const res = await window.vaultApi.testAiConnection({
      baseUrl: aiForm.baseUrl,
      model: aiForm.model,
      apiKey: aiForm.apiKey.trim() || undefined
    })
    if (res.ok && res.data) {
      aiTestStatus.value = {
        ok: true,
        text: `连接成功 (${res.data.model})：${res.data.reply}`
      }
    } else {
      aiTestStatus.value = {
        ok: false,
        text: res.message || '连接测试失败'
      }
    }
  } finally {
    aiTesting.value = false
  }
}

async function openDataDir(): Promise<void> {
  const res = await window.vaultApi.openDataDir()
  if (!res.ok) {
    emit('notify', { message: res.message || '打开目录失败', type: 'error' })
  }
}

const updateActionBusy = ref(false)

async function checkUpdates(): Promise<void> {
  updateActionBusy.value = true
  try {
    const res = await window.vaultApi.checkForUpdates()
    if (!res.ok && res.message) {
      emit('notify', { message: res.message, type: 'error' })
    } else if (res.data?.status === 'not-available') {
      emit('notify', { message: '当前已是最新版本', type: 'success' })
    }
  } finally {
    updateActionBusy.value = false
  }
}

async function startDownloadUpdate(): Promise<void> {
  updateActionBusy.value = true
  try {
    const res = await window.vaultApi.downloadUpdate()
    if (!res.ok && res.message) {
      emit('notify', { message: res.message, type: 'error' })
    }
  } finally {
    updateActionBusy.value = false
  }
}

async function restartAndInstallUpdate(): Promise<void> {
  const res = await window.vaultApi.installUpdate()
  if (!res.ok && res.message) {
    emit('notify', { message: res.message, type: 'error' })
  }
}

async function openUpdateReleasePage(): Promise<void> {
  await window.vaultApi.openReleasePage(props.updateState?.releaseUrl)
}

async function clearIgnoredUpdate(): Promise<void> {
  await window.vaultApi.clearIgnoredUpdateVersion()
  emit('notify', { message: '已清除忽略记录，有新版本时将重新提示', type: 'info' })
}

async function pickNewDataDir(): Promise<void> {
  const picked = await window.vaultApi.selectDirectory(props.settings?.dataDir)
  if (!picked) return
  busy.value = true
  try {
    const res = await window.vaultApi.changeDataDir(picked, migrateExisting.value)
    if (res.ok && res.data) {
      emit('settings-updated', res.data)
      emit('data-changed')
      emit('notify', { message: '数据存储目录已更新', type: 'success' })
    } else {
      emit('notify', { message: res.message || '更换目录失败', type: 'error' })
    }
  } finally {
    busy.value = false
  }
}

async function handleExportBackup(): Promise<void> {
  busy.value = true
  try {
    const res = await window.vaultApi.exportBackupZip()
    if (res.canceled) return
    if (res.ok) {
      emit('notify', { message: `备份已导出至：${res.data?.filePath}`, type: 'success' })
    } else {
      emit('notify', { message: res.message || '备份导出失败', type: 'error' })
    }
  } finally {
    busy.value = false
  }
}

function handleImportBackup(): void {
  emit('request-import-confirm', async () => {
    busy.value = true
    try {
      const res = await window.vaultApi.importBackupZip()
      if (res.canceled) return
      if (res.ok) {
        emit('data-changed')
        emit('notify', {
          message: `恢复成功！共导入 ${res.data?.count ?? 0} 条在管档案（原数据库已自动备份）`,
          type: 'success'
        })
      } else {
        emit('notify', { message: res.message || '备份恢复失败', type: 'error' })
      }
    } finally {
      busy.value = false
    }
  })
}
</script>

<template>
  <div
    v-if="visible"
    class="fixed inset-0 z-40 flex items-center justify-center bg-slate-900/45 backdrop-blur-[1px] p-4"
    @click.self="emit('close')"
  >
    <div
      class="w-full max-w-xl rounded-2xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 shadow-2xl overflow-hidden"
    >
      <!-- 头部 -->
      <div
        class="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between"
      >
        <h2 class="text-base font-bold text-slate-900 dark:text-slate-100">备份与系统设置</h2>
        <button
          type="button"
          class="p-1 rounded-lg text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="emit('close')"
        >
          <X class="w-4 h-4" />
        </button>
      </div>

      <div class="p-5 space-y-5 max-h-[76vh] overflow-y-auto text-sm">
        <!-- 数据存储目录 -->
        <section class="space-y-2.5">
          <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-400">
            本地数据存储目录
          </h3>
          <div
            class="p-3 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700 space-y-2.5"
          >
            <div class="text-xs text-slate-500 dark:text-slate-400">
              所有档案数据库（archive.db）与粘贴的图片附件（attachments）均保存在本地：
            </div>
            <div
              class="px-2.5 py-2 rounded-lg bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 font-mono text-xs text-slate-700 dark:text-slate-200 break-all"
            >
              {{ settings?.dataDir || '加载中...' }}
            </div>

            <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
              <label class="inline-flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300 cursor-pointer">
                <input v-model="migrateExisting" type="checkbox" class="accent-indigo-600 rounded" />
                <span>更换目录时自动迁移现有档案与图片</span>
              </label>

              <div class="flex items-center gap-2">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs hover:bg-slate-100 dark:hover:bg-slate-800"
                  @click="openDataDir"
                >
                  <FolderOpen class="w-3.5 h-3.5" />
                  <span>打开文件夹</span>
                </button>
                <button
                  type="button"
                  :disabled="busy"
                  class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium disabled:opacity-50"
                  @click="pickNewDataDir"
                >
                  <FolderCog class="w-3.5 h-3.5" />
                  <span>更换数据目录</span>
                </button>
              </div>
            </div>
          </div>
        </section>

        <!-- 全量备份与恢复 -->
        <section class="space-y-2.5">
          <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-400">
            全量备份与迁移 (.zip)
          </h3>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <button
              type="button"
              :disabled="busy"
              class="flex items-center gap-3 p-3.5 rounded-xl border border-slate-200 dark:border-slate-700 hover:border-indigo-400 hover:bg-indigo-50/40 dark:hover:bg-indigo-950/30 text-left transition-colors disabled:opacity-50"
              @click="handleExportBackup"
            >
              <div
                class="w-9 h-9 rounded-lg bg-indigo-100 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-400 flex items-center justify-center shrink-0"
              >
                <Download class="w-4 h-4" />
              </div>
              <div>
                <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">导出备份包</div>
                <div class="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                  打包数据库与全部图片附件
                </div>
              </div>
            </button>

            <button
              type="button"
              :disabled="busy"
              class="flex items-center gap-3 p-3.5 rounded-xl border border-slate-200 dark:border-slate-700 hover:border-amber-400 hover:bg-amber-50/40 dark:hover:bg-amber-950/30 text-left transition-colors disabled:opacity-50"
              @click="handleImportBackup"
            >
              <div
                class="w-9 h-9 rounded-lg bg-amber-100 dark:bg-amber-950/70 text-amber-600 dark:text-amber-400 flex items-center justify-center shrink-0"
              >
                <Upload class="w-4 h-4" />
              </div>
              <div>
                <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">从备份包恢复</div>
                <div class="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                  自动备份旧库并导入压缩包
                </div>
              </div>
            </button>
          </div>

          <!-- 孤儿图片附件扫描与清理 -->
          <div
            class="p-3 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700 flex flex-wrap items-center justify-between gap-2.5"
          >
            <div class="min-w-0">
              <div class="text-xs font-medium text-slate-700 dark:text-slate-200">
                附件空间维护（清理未引用图片）
              </div>
              <div class="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                <template v-if="orphanScan && orphanScan.orphanCount > 0">
                  发现
                  <span class="font-semibold text-amber-600 dark:text-amber-400">
                    {{ orphanScan.orphanCount }}
                  </span>
                  个未被任何档案（含回收站）引用的图片，可释放 {{ formatBytes(orphanScan.orphanBytes) }}
                </template>
                <template v-else>
                  扫描 attachments 目录中已被正文删除且未在回收站保留的冗余图片
                </template>
              </div>
            </div>
            <div class="flex items-center gap-2 shrink-0">
              <button
                type="button"
                :disabled="orphanBusy"
                class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
                @click="handleScanOrphans"
              >
                <Loader2 v-if="orphanBusy" class="w-3.5 h-3.5 animate-spin" />
                <span>{{ orphanScan ? '重新扫描' : '扫描多余图片' }}</span>
              </button>
              <button
                v-if="orphanScan && orphanScan.orphanCount > 0"
                type="button"
                :disabled="orphanBusy"
                class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-700 text-white text-xs font-medium disabled:opacity-50"
                @click="handleCleanupOrphans"
              >
                <Trash2 class="w-3.5 h-3.5" />
                <span>立即清理</span>
              </button>
            </div>
          </div>
        </section>

        <!-- MiniMax AI 配置 -->
        <section class="space-y-2.5">
          <div class="flex items-center justify-between">
            <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-400 flex items-center gap-1.5">
              <Sparkles class="w-3.5 h-3.5 text-indigo-500" />
              <span>MiniMax AI 配置（Markdown 优化）</span>
            </h3>
            <span
              v-if="settings?.ai?.hasApiKey"
              class="text-[11px] px-2 py-0.5 rounded-full bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
            >
              已配置密钥 ({{ settings.ai.apiKeyMasked }})
            </span>
            <span
              v-else
              class="text-[11px] px-2 py-0.5 rounded-full bg-slate-100 text-slate-500 dark:bg-slate-800 dark:text-slate-400"
            >
              未配置密钥
            </span>
          </div>

          <div
            class="p-3.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700 space-y-3"
          >
            <!-- 接口地址 -->
            <div class="space-y-1.5">
              <div class="flex items-center justify-between">
                <label class="text-xs font-medium text-slate-600 dark:text-slate-300">
                  接口地址 (Base URL)
                </label>
                <div class="flex items-center gap-1">
                  <button
                    type="button"
                    class="px-2 py-0.5 rounded text-[11px] border transition-colors"
                    :class="
                      aiForm.baseUrl.includes('minimaxi.com')
                        ? 'border-indigo-400 bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300'
                        : 'border-slate-200 dark:border-slate-700 text-slate-500 hover:text-slate-700'
                    "
                    @click="aiForm.baseUrl = 'https://api.minimaxi.com/v1'"
                  >
                    国内站
                  </button>
                  <button
                    type="button"
                    class="px-2 py-0.5 rounded text-[11px] border transition-colors"
                    :class="
                      aiForm.baseUrl.includes('minimax.io')
                        ? 'border-indigo-400 bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300'
                        : 'border-slate-200 dark:border-slate-700 text-slate-500 hover:text-slate-700'
                    "
                    @click="aiForm.baseUrl = 'https://api.minimax.io/v1'"
                  >
                    国际站
                  </button>
                </div>
              </div>
              <input
                v-model="aiForm.baseUrl"
                type="text"
                placeholder="https://api.minimaxi.com/v1"
                class="w-full px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs focus:outline-none focus:border-indigo-500"
              />
            </div>

            <!-- 模型选择 -->
            <div class="space-y-1.5">
              <label class="block text-xs font-medium text-slate-600 dark:text-slate-300">
                模型名称
              </label>
              <input
                v-model="aiForm.model"
                type="text"
                placeholder="例如：MiniMax-M3.1-Flash"
                class="w-full px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs focus:outline-none focus:border-indigo-500"
              />
              <div class="flex flex-wrap gap-1">
                <button
                  v-for="m in presetModels"
                  :key="m"
                  type="button"
                  class="px-2 py-0.5 rounded text-[11px] border transition-colors"
                  :class="
                    aiForm.model === m
                      ? 'border-indigo-400 bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300'
                      : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-500 hover:border-indigo-300'
                  "
                  @click="aiForm.model = m"
                >
                  {{ m }}
                </button>
              </div>
            </div>

            <!-- API Key -->
            <div class="space-y-1.5">
              <div class="flex items-center justify-between">
                <label class="text-xs font-medium text-slate-600 dark:text-slate-300">
                  API Key（通过本机系统加密存储，不写入备份包）
                </label>
                <button
                  v-if="settings?.ai?.hasApiKey"
                  type="button"
                  class="text-[11px] text-rose-600 dark:text-rose-400 hover:underline"
                  @click="saveAiSettings(true)"
                >
                  清除已存密钥
                </button>
              </div>
              <div class="relative flex items-center">
                <KeyRound class="w-3.5 h-3.5 text-slate-400 absolute left-2.5 pointer-events-none" />
                <input
                  v-model="aiForm.apiKey"
                  :type="showApiKey ? 'text' : 'password'"
                  :placeholder="
                    settings?.ai?.hasApiKey
                      ? `已配置：${settings.ai.apiKeyMasked}（留空保持不变，输入则覆盖）`
                      : '粘贴 MiniMax 开放平台 API Key'
                  "
                  class="w-full pl-8 pr-8 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs focus:outline-none focus:border-indigo-500"
                />
                <button
                  type="button"
                  class="absolute right-2 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                  @click="showApiKey = !showApiKey"
                >
                  <EyeOff v-if="showApiKey" class="w-3.5 h-3.5" />
                  <Eye v-else class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            <!-- 连接状态反馈 -->
            <div
              v-if="aiTestStatus"
              class="flex items-start gap-1.5 px-2.5 py-2 rounded-lg text-xs"
              :class="
                aiTestStatus.ok
                  ? 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300'
                  : 'bg-rose-50 text-rose-700 dark:bg-rose-950/60 dark:text-rose-300'
              "
            >
              <CheckCircle2 v-if="aiTestStatus.ok" class="w-4 h-4 shrink-0 mt-0.5" />
              <XCircle v-else class="w-4 h-4 shrink-0 mt-0.5" />
              <span class="break-all">{{ aiTestStatus.text }}</span>
            </div>

            <div class="flex items-center justify-end gap-2 pt-0.5">
              <button
                type="button"
                :disabled="aiTesting || aiSaving"
                class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
                @click="testAiConnection"
              >
                <Loader2 v-if="aiTesting" class="w-3.5 h-3.5 animate-spin" />
                <span>{{ aiTesting ? '测试中...' : '测试连接' }}</span>
              </button>
              <button
                type="button"
                :disabled="aiTesting || aiSaving"
                class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium disabled:opacity-50"
                @click="saveAiSettings(false)"
              >
                <span>{{ aiSaving ? '保存中...' : '保存 AI 配置' }}</span>
              </button>
            </div>
          </div>

          <!-- 档案说明自动同步策略 -->
          <div
            class="p-3.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700 space-y-3"
          >
            <div class="flex items-center justify-between">
              <span class="text-xs font-semibold text-slate-700 dark:text-slate-200">
                档案「其他说明」本地变更感知与自动同步
              </span>
              <span class="text-[11px] text-slate-400">仅扫描白名单文档与 Git 历史</span>
            </div>

            <label class="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300 cursor-pointer">
              <input v-model="aiSyncForm.detectOnOpen" type="checkbox" class="accent-indigo-600 rounded" />
              <span>打开本地项目档案时自动检测变更（纯本地指纹比对，不消耗额度）</span>
            </label>

            <div class="space-y-1.5">
              <div class="text-xs font-medium text-slate-600 dark:text-slate-300">触发同步策略</div>
              <div class="space-y-1.5 text-xs">
                <label class="flex items-start gap-2 cursor-pointer text-slate-600 dark:text-slate-300">
                  <input
                    v-model="aiSyncForm.autoMode"
                    type="radio"
                    value="manual"
                    class="accent-indigo-600 mt-0.5"
                  />
                  <span>
                    <strong class="text-slate-800 dark:text-slate-100">仅检测提醒，手动点击同步（推荐）</strong>
                    <span class="block text-[11px] text-slate-400">检测到代码或配置变化时显示提示条，点一下再调用 MiniMax</span>
                  </span>
                </label>
                <label class="flex items-start gap-2 cursor-pointer text-slate-600 dark:text-slate-300">
                  <input
                    v-model="aiSyncForm.autoMode"
                    type="radio"
                    value="draft"
                    class="accent-indigo-600 mt-0.5"
                  />
                  <span>
                    <strong class="text-slate-800 dark:text-slate-100">检测到变更时自动生成待确认草稿</strong>
                    <span class="block text-[11px] text-slate-400">打开即自动在后台融合生成新草稿，确认后一键写入并备份旧版</span>
                  </span>
                </label>
                <label class="flex items-start gap-2 cursor-pointer text-slate-600 dark:text-slate-300">
                  <input
                    v-model="aiSyncForm.autoMode"
                    type="radio"
                    value="apply"
                    class="accent-indigo-600 mt-0.5"
                  />
                  <span>
                    <strong class="text-slate-800 dark:text-slate-100">检测到变更时静默更新正文（自动留快照可回滚）</strong>
                    <span class="block text-[11px] text-slate-400">自动融合写回正文；若检测到你正在编辑冲突会自动降级为草稿</span>
                  </span>
                </label>
              </div>
            </div>

            <div
              v-if="aiSyncForm.autoMode !== 'manual'"
              class="flex items-center justify-between gap-2 pt-1 border-t border-slate-200/70 dark:border-slate-700/70"
            >
              <span class="text-xs text-slate-600 dark:text-slate-300">
                单项目自动同步冷却间隔（防频繁修改刷额度）
              </span>
              <div class="flex items-center gap-1.5">
                <input
                  v-model.number="aiSyncForm.cooldownMinutes"
                  type="number"
                  min="5"
                  max="1440"
                  class="w-20 px-2 py-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs font-mono text-right focus:outline-none focus:border-indigo-500"
                />
                <span class="text-xs text-slate-500">分钟</span>
              </div>
            </div>

            <div class="flex items-center justify-end">
              <button
                type="button"
                :disabled="aiSyncSaving"
                class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-indigo-200 dark:border-indigo-800 bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-100 text-xs font-medium disabled:opacity-50"
                @click="saveAiSyncSettings"
              >
                <span>{{ aiSyncSaving ? '保存中...' : '保存同步策略' }}</span>
              </button>
            </div>
          </div>
        </section>

        <!-- 版本与更新 -->
        <section class="space-y-3">
          <div class="flex items-center justify-between">
            <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-400">
              版本与更新
            </h3>
            <span class="text-[11px] font-mono text-slate-500 dark:text-slate-400">
              v{{ updateState?.currentVersion || '2.0.0' }}
              <template v-if="updateState?.isHotUpdated">（已热更新，壳 v{{ updateState.shellVersion }}）</template>
              <template v-else-if="updateState?.isPortable">（便携版）</template>
              <template v-else-if="updateState?.platform === 'darwin'">（macOS）</template>
            </span>
          </div>

          <div
            class="p-3.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200/80 dark:border-slate-700 space-y-2.5"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="text-xs text-slate-600 dark:text-slate-300 min-w-0">
                <span v-if="!updateState || updateState.status === 'idle'">
                  点击右侧按钮可检查 GitHub 最新版本。
                </span>
                <span v-else-if="updateState.status === 'checking'" class="inline-flex items-center gap-1.5">
                  <Loader2 class="w-3.5 h-3.5 animate-spin text-indigo-500" />
                  <span>{{ updateState.message || '正在检查更新...' }}</span>
                </span>
                <span
                  v-else-if="updateState.status === 'not-available'"
                  class="inline-flex items-center gap-1.5 text-emerald-600 dark:text-emerald-400"
                >
                  <CheckCircle2 class="w-3.5 h-3.5" />
                  <span>{{ updateState.message || '当前已是最新版本' }}</span>
                </span>
                <span
                  v-else-if="updateState.status === 'available'"
                  class="inline-flex items-center gap-1.5 font-medium text-indigo-600 dark:text-indigo-400"
                >
                  <ArrowUpCircle class="w-3.5 h-3.5" />
                  <span>{{ updateState.message }}</span>
                </span>
                <span
                  v-else-if="updateState.status === 'downloading' || updateState.status === 'applying'"
                  class="inline-flex items-center gap-1.5 text-indigo-600 dark:text-indigo-400"
                >
                  <Loader2 class="w-3.5 h-3.5 animate-spin" />
                  <span>{{ updateState.message }}</span>
                </span>
                <span
                  v-else-if="updateState.status === 'downloaded'"
                  class="inline-flex items-center gap-1.5 font-medium text-emerald-600 dark:text-emerald-400"
                >
                  <CheckCircle2 class="w-3.5 h-3.5" />
                  <span>{{ updateState.message }}</span>
                </span>
                <span
                  v-else
                  class="inline-flex items-center gap-1.5 text-rose-600 dark:text-rose-400 break-all"
                >
                  <XCircle class="w-3.5 h-3.5 shrink-0" />
                  <span>{{ updateState.message || '检查更新失败' }}</span>
                </span>
              </div>

              <div class="flex items-center gap-2 shrink-0">
                <button
                  v-if="updateState?.status === 'available' && updateState.updateMode === 'hot'"
                  type="button"
                  :disabled="updateActionBusy"
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium disabled:opacity-50"
                  @click="startDownloadUpdate"
                >
                  <Sparkles class="w-3.5 h-3.5" />
                  <span>一键热更新</span>
                </button>
                <button
                  v-else-if="updateState?.status === 'available' && updateState.canAutoInstall"
                  type="button"
                  :disabled="updateActionBusy"
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium disabled:opacity-50"
                  @click="startDownloadUpdate"
                >
                  <Download class="w-3.5 h-3.5" />
                  <span>一键下载更新</span>
                </button>
                <button
                  v-else-if="updateState?.status === 'available'"
                  type="button"
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium"
                  @click="openUpdateReleasePage"
                >
                  <ExternalLink class="w-3.5 h-3.5" />
                  <span>前往下载新版</span>
                </button>
                <button
                  v-else-if="updateState?.status === 'downloaded'"
                  type="button"
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white text-xs font-medium"
                  @click="restartAndInstallUpdate"
                >
                  <RefreshCw class="w-3.5 h-3.5" />
                  <span>{{ updateState.platform === 'darwin' ? '打开安装镜像' : '立即重启并更新' }}</span>
                </button>

                <button
                  type="button"
                  :disabled="
                    updateActionBusy ||
                    updateState?.status === 'checking' ||
                    updateState?.status === 'downloading' ||
                    updateState?.status === 'applying'
                  "
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
                  @click="checkUpdates"
                >
                  <RefreshCw
                    class="w-3.5 h-3.5"
                    :class="updateState?.status === 'checking' ? 'animate-spin' : ''"
                  />
                  <span>检查更新</span>
                </button>
              </div>
            </div>

            <!-- 已忽略版本恢复提示 -->
            <div
              v-if="updateState?.ignoredVersion"
              class="flex items-center justify-between text-[11px] text-slate-500 dark:text-slate-400"
            >
              <span>已忽略版本 v{{ updateState.ignoredVersion }} 的自动弹窗</span>
              <button
                type="button"
                class="text-indigo-600 dark:text-indigo-400 hover:underline"
                @click="clearIgnoredUpdate"
              >
                恢复提醒
              </button>
            </div>

            <!-- 下载进度条 -->
            <div
              v-if="updateState?.status === 'downloading' || updateState?.status === 'applying'"
              class="w-full h-1.5 rounded-full bg-slate-200 dark:bg-slate-700 overflow-hidden"
            >
              <div
                class="h-full bg-indigo-600 transition-all duration-200"
                :style="{ width: `${updateState.progress}%` }"
              />
            </div>

            <!-- 新版更新日志预览 -->
            <div
              v-if="
                (updateState?.status === 'available' || updateState?.status === 'downloaded') &&
                updateState.releaseNotes
              "
              class="max-h-36 overflow-y-auto rounded-lg bg-white dark:bg-slate-900 border border-slate-200/80 dark:border-slate-700 p-2.5 text-[11px] leading-relaxed text-slate-600 dark:text-slate-300 whitespace-pre-wrap"
            >
              {{ updateState.releaseNotes }}
            </div>
          </div>
        </section>

        <!-- 外观主题 -->
        <section class="space-y-2.5">
          <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-400">外观主题</h3>
          <div class="inline-flex rounded-xl p-1 bg-slate-100 dark:bg-slate-800 border border-slate-200 dark:border-slate-700">
            <button
              v-for="opt in [
                { key: 'light', label: '浅色模式' },
                { key: 'dark', label: '深色模式' },
                { key: 'system', label: '跟随系统' }
              ]"
              :key="opt.key"
              type="button"
              class="px-3.5 py-1.5 rounded-lg text-xs font-medium transition-colors"
              :class="
                themeMode === opt.key
                  ? 'bg-white dark:bg-slate-700 text-indigo-600 dark:text-indigo-300 shadow-sm'
                  : 'text-slate-600 dark:text-slate-300 hover:text-slate-900'
              "
              @click="emit('change-theme', opt.key as ThemeMode)"
            >
              {{ opt.label }}
            </button>
          </div>
        </section>

        <!-- 快捷键说明 -->
        <section class="space-y-2">
          <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-400">常用快捷键</h3>
          <div class="grid grid-cols-3 gap-2 text-xs text-slate-600 dark:text-slate-300">
            <div class="px-2.5 py-1.5 rounded-lg bg-slate-50 dark:bg-slate-800/60">
              <kbd class="font-mono font-semibold">Ctrl+N</kbd> 新建档案
            </div>
            <div class="px-2.5 py-1.5 rounded-lg bg-slate-50 dark:bg-slate-800/60">
              <kbd class="font-mono font-semibold">Ctrl+K</kbd> 全局搜索
            </div>
            <div class="px-2.5 py-1.5 rounded-lg bg-slate-50 dark:bg-slate-800/60">
              <kbd class="font-mono font-semibold">Ctrl+S</kbd> 立即保存
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>
