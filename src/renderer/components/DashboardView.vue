<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  AlertCircle,
  ArrowRight,
  ArrowUpCircle,
  Briefcase,
  CheckCircle2,
  CheckSquare,
  ExternalLink,
  FileText,
  FolderKanban,
  Image as ImageIcon,
  Layers,
  Link2,
  Loader2,
  Pin,
  Plus,
  RefreshCw,
  Rocket,
  Sparkles,
  Tag
} from 'lucide-vue-next'
import type {
  DashboardData,
  ProjectFilter,
  ProjectStatus,
  UpdateState
} from '../../shared/types'

const props = defineProps<{
  data: DashboardData | null
  loading?: boolean
  updateState?: UpdateState | null
}>()

const emit = defineEmits<{
  (e: 'refresh'): void
  (e: 'check-updates'): void
  (e: 'create'): void
  (e: 'enter-workspace'): void
  (e: 'open-project', id: string): void
  (e: 'filter-scope', scope: ProjectFilter['scope']): void
  (e: 'filter-status', status: ProjectStatus): void
  (e: 'filter-tag', tag: string): void
  (e: 'open-location', target: string): void
}>()

const hoveredTrendIdx = ref<number | null>(null)
const rightTab = ref<'tasks' | 'incomplete'>('tasks')

watch(
  () => props.data,
  (val) => {
    if (!val) return
    if (val.pendingTasks.length === 0 && val.incompleteProjects.length > 0) {
      rightTab.value = 'incomplete'
    } else if (val.pendingTasks.length > 0) {
      rightTab.value = 'tasks'
    }
  },
  { immediate: true }
)

const statusConfigs: Array<{
  key: ProjectStatus
  label: string
  barClass: string
  badgeClass: string
  dotClass: string
}> = [
  {
    key: 'active',
    label: '进行中',
    barClass: 'bg-emerald-500',
    badgeClass: 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300',
    dotClass: 'bg-emerald-500'
  },
  {
    key: 'maintaining',
    label: '维护中',
    barClass: 'bg-sky-500',
    badgeClass: 'bg-sky-50 text-sky-700 dark:bg-sky-950/60 dark:text-sky-300',
    dotClass: 'bg-sky-500'
  },
  {
    key: 'paused',
    label: '暂停',
    barClass: 'bg-amber-500',
    badgeClass: 'bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300',
    dotClass: 'bg-amber-500'
  },
  {
    key: 'archived',
    label: '已归档',
    barClass: 'bg-slate-400',
    badgeClass: 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300',
    dotClass: 'bg-slate-400'
  }
]

const statusLookup = Object.fromEntries(statusConfigs.map((s) => [s.key, s])) as Record<
  ProjectStatus,
  (typeof statusConfigs)[number]
>

// 工作 vs 自研环形图参数（半径 48，周长 ~301.59）
const DONUT_R = 48
const DONUT_C = 2 * Math.PI * DONUT_R

const typeRatio = computed(() => {
  const total = props.data?.total ?? 0
  const work = props.data?.workCount ?? 0
  const personal = props.data?.personalCount ?? 0
  const workPct = total > 0 ? Math.round((work / total) * 100) : 0
  const personalPct = total > 0 ? 100 - workPct : 0
  const workDash = total > 0 ? (work / total) * DONUT_C : 0
  const personalDash = total > 0 ? (personal / total) * DONUT_C : 0
  return { total, work, personal, workPct, personalPct, workDash, personalDash }
})

// 待办环形进度（半径 15，周长 ~94.25）
const TODO_R = 15
const TODO_C = 2 * Math.PI * TODO_R

const todoStats = computed(() => {
  const done = props.data?.todoDone ?? 0
  const pending = props.data?.todoPending ?? 0
  const total = done + pending
  const rate = total > 0 ? Math.round((done / total) * 100) : 0
  const dash = total > 0 ? (done / total) * TODO_C : 0
  return { done, pending, total, rate, dash }
})

// 近 14 天趋势图 SVG 坐标（viewBox: 0 0 600 185）
const CHART_W = 600
const CHART_H = 185
const PAD_L = 28
const PAD_R = 16
const PAD_T = 18
const PAD_B = 28

const trendChart = computed(() => {
  const points = props.data?.trend14Days ?? []
  if (points.length === 0) {
    return { items: [], linePath: '', areaPath: '', maxVal: 1 }
  }
  const maxVal = Math.max(
    1,
    ...points.map((p) => Math.max(p.activeCount, p.createdCount))
  )
  const plotW = CHART_W - PAD_L - PAD_R
  const plotH = CHART_H - PAD_T - PAD_B
  const stepX = points.length > 1 ? plotW / (points.length - 1) : plotW

  const items = points.map((p, idx) => {
    const x = PAD_L + idx * stepX
    const y = PAD_T + plotH - (p.activeCount / maxVal) * plotH
    const barH = (p.activeCount / maxVal) * plotH
    return {
      ...p,
      idx,
      x,
      y,
      barH
    }
  })

  const linePath = items
    .map((pt, i) => `${i === 0 ? 'M' : 'L'} ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`)
    .join(' ')

  const baseBottom = PAD_T + plotH
  const areaPath =
    items.length > 0
      ? `${linePath} L ${items[items.length - 1].x.toFixed(1)} ${baseBottom} L ${items[0].x.toFixed(
          1
        )} ${baseBottom} Z`
      : ''

  return { items, linePath, areaPath, maxVal, baseBottom }
})

const activeTrendInfo = computed(() => {
  const items = trendChart.value.items
  if (items.length === 0) return null
  if (hoveredTrendIdx.value !== null && items[hoveredTrendIdx.value]) {
    return items[hoveredTrendIdx.value]
  }
  return items[items.length - 1]
})

const maxTagCount = computed(() => {
  const tags = props.data?.tags ?? []
  return tags.length > 0 ? Math.max(...tags.map((t) => t.count)) : 1
})

function formatNumber(n: number): string {
  if (n >= 10000) {
    return `${(n / 10000).toFixed(1)}万`
  }
  return n.toLocaleString('zh-CN')
}

function formatDateShort(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return ''
  const diffMin = Math.floor((Date.now() - d.getTime()) / 60000)
  if (diffMin < 1) return '刚刚'
  if (diffMin < 60) return `${diffMin}分钟前`
  const diffHour = Math.floor(diffMin / 60)
  if (diffHour < 24) return `${diffHour}小时前`
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${m}-${day}`
}
</script>

<template>
  <main class="flex-1 h-full min-w-0 overflow-y-auto bg-slate-50 dark:bg-slate-950">
    <div class="max-w-[1440px] mx-auto px-6 py-5 space-y-5">
      <!-- 顶部总览栏 -->
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div class="flex items-center gap-2.5">
            <h1 class="text-xl font-bold text-slate-900 dark:text-slate-100">
              项目档案数据总览
            </h1>
            <span
              class="px-2 py-0.5 rounded-full text-[11px] font-medium bg-indigo-50 text-indigo-700 dark:bg-indigo-950/70 dark:text-indigo-300 border border-indigo-200/80 dark:border-indigo-800"
            >
              实时台账
            </span>
          </div>
          <p class="text-xs text-slate-500 dark:text-slate-400 mt-1">
            当前共管理
            <strong class="text-slate-700 dark:text-slate-200">{{ data?.total ?? 0 }}</strong>
            份项目档案 · 近 7 天活跃更新
            <strong class="text-slate-700 dark:text-slate-200">{{ data?.updatedLast7Days ?? 0 }}</strong>
            份 · 累计沉淀约
            <strong class="text-slate-700 dark:text-slate-200">
              {{ formatNumber(data?.totalWords ?? 0) }}
            </strong>
            字文档说明
          </p>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            :disabled="
              updateState?.status === 'checking' ||
              updateState?.status === 'downloading' ||
              updateState?.status === 'applying'
            "
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs transition-colors disabled:opacity-60"
            :class="
              updateState?.status === 'downloaded'
                ? 'border-emerald-300 dark:border-emerald-700 bg-emerald-50 dark:bg-emerald-950/60 text-emerald-700 dark:text-emerald-300 font-medium'
                : updateState?.status === 'available'
                  ? 'border-indigo-300 dark:border-indigo-700 bg-indigo-50 dark:bg-indigo-950/60 text-indigo-700 dark:text-indigo-300 font-medium'
                  : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            @click="emit('check-updates')"
          >
            <Loader2
              v-if="
                updateState?.status === 'checking' ||
                updateState?.status === 'downloading' ||
                updateState?.status === 'applying'
              "
              class="w-3.5 h-3.5 animate-spin text-indigo-500"
            />
            <ArrowUpCircle
              v-else
              class="w-3.5 h-3.5"
              :class="
                updateState?.status === 'downloaded'
                  ? 'text-emerald-500'
                  : updateState?.status === 'available'
                    ? 'text-indigo-500'
                    : 'text-slate-500 dark:text-slate-400'
              "
            />
            <span v-if="updateState?.status === 'checking'">检查中...</span>
            <span v-else-if="updateState?.status === 'downloading' || updateState?.status === 'applying'">
              更新中...
            </span>
            <span v-else-if="updateState?.status === 'downloaded'">
              重启更新 v{{ updateState.latestVersion }}
            </span>
            <span v-else-if="updateState?.status === 'available'" class="inline-flex items-center gap-1.5">
              <span>发现新版 v{{ updateState.latestVersion }}</span>
              <span class="w-1.5 h-1.5 rounded-full bg-indigo-500 animate-pulse" />
            </span>
            <span v-else>检查更新</span>
          </button>

          <button
            type="button"
            :disabled="loading"
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-50"
            @click="emit('refresh')"
          >
            <RefreshCw class="w-3.5 h-3.5" :class="{ 'animate-spin': loading }" />
            <span>刷新数据</span>
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-indigo-400"
            @click="emit('enter-workspace')"
          >
            <FolderKanban class="w-3.5 h-3.5 text-indigo-500" />
            <span>进入档案列表</span>
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium shadow-sm"
            @click="emit('create')"
          >
            <Plus class="w-3.5 h-3.5" />
            <span>新建档案</span>
          </button>
        </div>
      </header>

      <!-- 顶部 5 张 KPI 核心指标卡 -->
      <section class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-3.5">
        <!-- 1. 在管档案总数 -->
        <button
          type="button"
          class="text-left p-4 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 hover:border-indigo-300 dark:hover:border-indigo-700 shadow-sm transition-all group"
          @click="emit('filter-scope', 'all')"
        >
          <div class="flex items-center justify-between mb-2">
            <span class="text-xs font-medium text-slate-500 dark:text-slate-400">在管档案总数</span>
            <div
              class="w-7 h-7 rounded-lg bg-indigo-50 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-400 flex items-center justify-center"
            >
              <Layers class="w-4 h-4" />
            </div>
          </div>
          <div class="text-2xl font-bold text-slate-900 dark:text-slate-100">
            {{ data?.total ?? 0 }}
          </div>
          <div class="flex items-center gap-3 mt-2 text-[11px] text-slate-500 dark:text-slate-400">
            <span class="inline-flex items-center gap-1">
              <Pin class="w-3 h-3 text-amber-500" /> 置顶 {{ data?.pinnedCount ?? 0 }}
            </span>
            <span>近7天更新 {{ data?.updatedLast7Days ?? 0 }}</span>
          </div>
        </button>

        <!-- 2. 工作 vs 自研 -->
        <div
          class="p-4 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-sm flex flex-col justify-between"
        >
          <div class="flex items-center justify-between mb-2">
            <span class="text-xs font-medium text-slate-500 dark:text-slate-400">工作 / 自研对比</span>
            <div class="flex items-center gap-1">
              <Briefcase class="w-3.5 h-3.5 text-blue-500" />
              <Rocket class="w-3.5 h-3.5 text-purple-500" />
            </div>
          </div>
          <div class="flex items-baseline gap-2">
            <button
              type="button"
              class="text-xl font-bold text-blue-600 dark:text-blue-400 hover:underline"
              @click="emit('filter-scope', 'work')"
            >
              {{ typeRatio.work }}
              <span class="text-xs font-normal text-slate-400">工作</span>
            </button>
            <span class="text-slate-300 dark:text-slate-700">/</span>
            <button
              type="button"
              class="text-xl font-bold text-purple-600 dark:text-purple-400 hover:underline"
              @click="emit('filter-scope', 'personal')"
            >
              {{ typeRatio.personal }}
              <span class="text-xs font-normal text-slate-400">自研</span>
            </button>
          </div>
          <div class="mt-2.5">
            <div class="h-1.5 w-full rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden flex">
              <div
                class="h-full bg-blue-500 transition-all duration-500"
                :style="{ width: `${typeRatio.workPct}%` }"
              />
              <div
                class="h-full bg-purple-500 transition-all duration-500"
                :style="{ width: `${typeRatio.personalPct}%` }"
              />
            </div>
          </div>
        </div>

        <!-- 3. 文档沉淀体量 -->
        <div
          class="p-4 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-sm"
        >
          <div class="flex items-center justify-between mb-2">
            <span class="text-xs font-medium text-slate-500 dark:text-slate-400">说明文档字数</span>
            <div
              class="w-7 h-7 rounded-lg bg-sky-50 dark:bg-sky-950/70 text-sky-600 dark:text-sky-400 flex items-center justify-center"
            >
              <FileText class="w-4 h-4" />
            </div>
          </div>
          <div class="text-2xl font-bold text-slate-900 dark:text-slate-100">
            {{ formatNumber(data?.totalWords ?? 0) }}
          </div>
          <div class="flex items-center gap-3 mt-2 text-[11px] text-slate-500 dark:text-slate-400">
            <span>篇均 {{ data?.avgWords ?? 0 }} 字</span>
            <span class="inline-flex items-center gap-1">
              <ImageIcon class="w-3 h-3 text-sky-500" /> 截图 {{ data?.totalImages ?? 0 }}
            </span>
          </div>
        </div>

        <!-- 4. 待办清单进度 -->
        <div
          class="p-4 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-sm flex items-center justify-between gap-2"
        >
          <div class="min-w-0">
            <div class="text-xs font-medium text-slate-500 dark:text-slate-400 mb-2">待办清单进度</div>
            <div class="text-2xl font-bold text-slate-900 dark:text-slate-100">
              {{ todoStats.total > 0 ? `${todoStats.rate}%` : '—' }}
            </div>
            <div class="text-[11px] text-slate-500 dark:text-slate-400 mt-2">
              <template v-if="todoStats.total > 0">
                已完成 {{ todoStats.done }} · 待办 {{ todoStats.pending }}
              </template>
              <template v-else>暂未创建待办事项</template>
            </div>
          </div>

          <svg width="42" height="42" viewBox="0 0 42 42" class="shrink-0 -rotate-90">
            <circle
              cx="21"
              cy="21"
              :r="TODO_R"
              fill="none"
              stroke="currentColor"
              class="text-slate-100 dark:text-slate-800"
              stroke-width="4.5"
            />
            <circle
              cx="21"
              cy="21"
              :r="TODO_R"
              fill="none"
              stroke="currentColor"
              class="text-emerald-500 transition-all duration-500"
              stroke-width="4.5"
              stroke-linecap="round"
              :stroke-dasharray="`${todoStats.dash} ${TODO_C}`"
            />
          </svg>
        </div>

        <!-- 5. 快捷入口 & 台账完整度 -->
        <div
          class="p-4 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-sm"
        >
          <div class="flex items-center justify-between mb-2">
            <span class="text-xs font-medium text-slate-500 dark:text-slate-400">入口 & 台账完整度</span>
            <div
              class="w-7 h-7 rounded-lg bg-emerald-50 dark:bg-emerald-950/70 text-emerald-600 dark:text-emerald-400 flex items-center justify-center"
            >
              <Link2 class="w-4 h-4" />
            </div>
          </div>
          <div class="flex items-baseline gap-2">
            <span class="text-2xl font-bold text-slate-900 dark:text-slate-100">
              {{ data?.completenessRate ?? 0 }}%
            </span>
            <span class="text-[11px] text-slate-400">
              ({{ data?.completeCount ?? 0 }}/{{ data?.total ?? 0 }} 项齐备)
            </span>
          </div>
          <div class="text-[11px] text-slate-500 dark:text-slate-400 mt-2">
            共关联 {{ data?.totalLinks ?? 0 }} 个目录/链接入口
          </div>
        </div>
      </section>

      <!-- 中部核心可视化图表区 -->
      <section class="grid grid-cols-1 xl:grid-cols-12 gap-4">
        <!-- 左：类型环形图 + 状态分布 -->
        <div
          class="xl:col-span-5 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm flex flex-col justify-between gap-5"
        >
          <div>
            <div class="flex items-center justify-between mb-4">
              <h2 class="text-sm font-bold text-slate-800 dark:text-slate-100">
                项目类型与状态分布
              </h2>
              <span class="text-[11px] text-slate-400">点击可直接筛选列表</span>
            </div>

            <!-- 环形占比 -->
            <div class="flex flex-wrap items-center gap-6">
              <div class="relative w-32 h-32 shrink-0">
                <svg viewBox="0 0 120 120" class="w-full h-full -rotate-90">
                  <circle
                    cx="60"
                    cy="60"
                    :r="DONUT_R"
                    fill="none"
                    stroke="currentColor"
                    class="text-slate-100 dark:text-slate-800"
                    stroke-width="14"
                  />
                  <circle
                    v-if="typeRatio.work > 0"
                    cx="60"
                    cy="60"
                    :r="DONUT_R"
                    fill="none"
                    stroke="#3b82f6"
                    stroke-width="14"
                    :stroke-dasharray="`${typeRatio.workDash} ${DONUT_C}`"
                    class="cursor-pointer transition-all duration-500 hover:opacity-85"
                    @click="emit('filter-scope', 'work')"
                  />
                  <circle
                    v-if="typeRatio.personal > 0"
                    cx="60"
                    cy="60"
                    :r="DONUT_R"
                    fill="none"
                    stroke="#a855f7"
                    stroke-width="14"
                    :stroke-dasharray="`${typeRatio.personalDash} ${DONUT_C}`"
                    :stroke-dashoffset="-typeRatio.workDash"
                    class="cursor-pointer transition-all duration-500 hover:opacity-85"
                    @click="emit('filter-scope', 'personal')"
                  />
                </svg>
                <div class="absolute inset-0 flex flex-col items-center justify-center pointer-events-none">
                  <span class="text-xl font-bold text-slate-900 dark:text-slate-100">
                    {{ typeRatio.total }}
                  </span>
                  <span class="text-[11px] text-slate-400">在管项目</span>
                </div>
              </div>

              <div class="flex-1 min-w-[160px] space-y-2.5">
                <button
                  type="button"
                  class="w-full flex items-center justify-between px-3 py-2 rounded-xl bg-blue-50/70 dark:bg-blue-950/30 border border-blue-100 dark:border-blue-900/60 hover:border-blue-400 transition-colors"
                  @click="emit('filter-scope', 'work')"
                >
                  <span class="flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-slate-200">
                    <span class="w-2.5 h-2.5 rounded-full bg-blue-500" />
                    <span>工作项目</span>
                  </span>
                  <span class="text-xs font-semibold text-blue-700 dark:text-blue-300">
                    {{ typeRatio.work }} ({{ typeRatio.workPct }}%)
                  </span>
                </button>

                <button
                  type="button"
                  class="w-full flex items-center justify-between px-3 py-2 rounded-xl bg-purple-50/70 dark:bg-purple-950/30 border border-purple-100 dark:border-purple-900/60 hover:border-purple-400 transition-colors"
                  @click="emit('filter-scope', 'personal')"
                >
                  <span class="flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-slate-200">
                    <span class="w-2.5 h-2.5 rounded-full bg-purple-500" />
                    <span>自研项目</span>
                  </span>
                  <span class="text-xs font-semibold text-purple-700 dark:text-purple-300">
                    {{ typeRatio.personal }} ({{ typeRatio.personalPct }}%)
                  </span>
                </button>
              </div>
            </div>
          </div>

          <!-- 状态横向条 -->
          <div class="space-y-2.5 pt-3 border-t border-slate-100 dark:border-slate-800">
            <button
              v-for="st in statusConfigs"
              :key="st.key"
              type="button"
              class="w-full group text-left"
              @click="emit('filter-status', st.key)"
            >
              <div class="flex items-center justify-between text-xs mb-1">
                <span class="flex items-center gap-2 text-slate-600 dark:text-slate-300 group-hover:text-indigo-600 dark:group-hover:text-indigo-400">
                  <span class="w-2 h-2 rounded-full" :class="st.dotClass" />
                  <span>{{ st.label }}</span>
                </span>
                <span class="text-slate-500 dark:text-slate-400 font-medium">
                  {{ data?.byStatus[st.key] ?? 0 }} 份
                </span>
              </div>
              <div class="h-2 w-full rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
                <div
                  class="h-full rounded-full transition-all duration-500"
                  :class="st.barClass"
                  :style="{
                    width: `${
                      data && data.total > 0 ? Math.round(((data.byStatus[st.key] ?? 0) / data.total) * 100) : 0
                    }%`
                  }"
                />
              </div>
            </button>
          </div>
        </div>

        <!-- 右：近 14 天档案更新活跃趋势 -->
        <div
          class="xl:col-span-7 rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm flex flex-col justify-between"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
            <div>
              <h2 class="text-sm font-bold text-slate-800 dark:text-slate-100">
                近 14 天档案活跃趋势
              </h2>
              <p class="text-[11px] text-slate-400 mt-0.5">
                统计每天新建及维护更新的档案分布
              </p>
            </div>

            <div
              v-if="activeTrendInfo"
              class="px-2.5 py-1 rounded-lg bg-slate-50 dark:bg-slate-800/80 border border-slate-200/70 dark:border-slate-700 text-xs text-slate-600 dark:text-slate-300"
            >
              <span class="font-medium">{{ activeTrendInfo.date }}</span>
              <span class="mx-1.5 text-slate-300 dark:text-slate-600">|</span>
              <span class="text-indigo-600 dark:text-indigo-400 font-medium">
                活跃 {{ activeTrendInfo.activeCount }} 次
              </span>
              <span class="ml-2 text-emerald-600 dark:text-emerald-400">
                新建 {{ activeTrendInfo.createdCount }} 份
              </span>
            </div>
          </div>

          <div class="w-full overflow-hidden">
            <svg :viewBox="`0 0 ${CHART_W} ${CHART_H}`" class="w-full h-56 select-none">
              <defs>
                <linearGradient id="vaultTrendArea" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stop-color="#6366f1" stop-opacity="0.32" />
                  <stop offset="100%" stop-color="#6366f1" stop-opacity="0.02" />
                </linearGradient>
              </defs>

              <!-- 水平参考线 -->
              <line
                v-for="frac in [0, 0.5, 1]"
                :key="frac"
                :x1="PAD_L"
                :x2="CHART_W - PAD_R"
                :y1="PAD_T + (CHART_H - PAD_T - PAD_B) * frac"
                :y2="PAD_T + (CHART_H - PAD_T - PAD_B) * frac"
                stroke="currentColor"
                class="text-slate-200/80 dark:text-slate-800"
                stroke-dasharray="3 3"
              />

              <!-- Y 轴刻度 -->
              <text
                :x="PAD_L - 6"
                :y="PAD_T + 4"
                text-anchor="end"
                class="fill-slate-400 text-[10px]"
              >
                {{ trendChart.maxVal }}
              </text>
              <text
                :x="PAD_L - 6"
                :y="(trendChart.baseBottom ?? CHART_H - PAD_B) + 3"
                text-anchor="end"
                class="fill-slate-400 text-[10px]"
              >
                0
              </text>

              <!-- 面积与折线 -->
              <path v-if="trendChart.areaPath" :d="trendChart.areaPath" fill="url(#vaultTrendArea)" />
              <path
                v-if="trendChart.linePath"
                :d="trendChart.linePath"
                fill="none"
                stroke="#6366f1"
                stroke-width="2.5"
                stroke-linecap="round"
                stroke-linejoin="round"
              />

              <!-- 柔和新建柱形与数据点 -->
              <g v-for="pt in trendChart.items" :key="pt.date">
                <rect
                  v-if="pt.createdCount > 0"
                  :x="pt.x - 5"
                  :y="(trendChart.baseBottom ?? CHART_H - PAD_B) - (pt.createdCount / trendChart.maxVal) * (CHART_H - PAD_T - PAD_B)"
                  width="10"
                  :height="Math.max(3, (pt.createdCount / trendChart.maxVal) * (CHART_H - PAD_T - PAD_B))"
                  rx="3"
                  fill="#10b981"
                  opacity="0.35"
                />

                <circle
                  :cx="pt.x"
                  :cy="pt.y"
                  :r="hoveredTrendIdx === pt.idx ? 5.5 : pt.activeCount > 0 ? 3.8 : 2.5"
                  :fill="hoveredTrendIdx === pt.idx ? '#4f46e5' : pt.activeCount > 0 ? '#6366f1' : '#cbd5e1'"
                  stroke="#fff"
                  stroke-width="1.5"
                />

                <!-- X 轴日期（隔天显示保持整洁） -->
                <text
                  v-if="pt.idx % 2 === 0 || pt.idx === trendChart.items.length - 1"
                  :x="pt.x"
                  :y="CHART_H - 8"
                  text-anchor="middle"
                  class="fill-slate-400 text-[10px]"
                >
                  {{ pt.label }}
                </text>

                <!-- 透明悬停感应条 -->
                <rect
                  :x="pt.x - 16"
                  :y="PAD_T"
                  width="32"
                  :height="CHART_H - PAD_T - PAD_B"
                  fill="transparent"
                  class="cursor-pointer"
                  @mouseenter="hoveredTrendIdx = pt.idx"
                  @mouseleave="hoveredTrendIdx = null"
                />
              </g>
            </svg>
          </div>

          <div class="flex items-center justify-end gap-4 text-[11px] text-slate-400 mt-1">
            <span class="inline-flex items-center gap-1.5">
              <span class="w-3 h-0.5 bg-indigo-500 rounded" /> 档案更新活跃
            </span>
            <span class="inline-flex items-center gap-1.5">
              <span class="w-2.5 h-2.5 rounded-sm bg-emerald-500/40" /> 当日新建项目
            </span>
          </div>
        </div>
      </section>

      <!-- 底部三栏互动看板 -->
      <section class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <!-- 1. 高频标签热度榜 -->
        <div
          class="rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm flex flex-col"
        >
          <div class="flex items-center justify-between mb-3.5">
            <h2 class="text-sm font-bold text-slate-800 dark:text-slate-100 flex items-center gap-1.5">
              <Tag class="w-4 h-4 text-indigo-500" />
              <span>常用标签与技术栈</span>
            </h2>
            <span class="text-[11px] text-slate-400">共 {{ data?.tags.length ?? 0 }} 个</span>
          </div>

          <div
            v-if="!data || data.tags.length === 0"
            class="flex-1 flex flex-col items-center justify-center py-8 text-xs text-slate-400"
          >
            暂无标签，可以在项目详情中添加标签便于分类筛选
          </div>

          <div v-else class="space-y-2.5">
            <button
              v-for="tag in data.tags.slice(0, 10)"
              :key="tag.name"
              type="button"
              class="w-full text-left group"
              @click="emit('filter-tag', tag.name)"
            >
              <div class="flex items-center justify-between text-xs mb-1">
                <span class="text-slate-700 dark:text-slate-200 font-medium group-hover:text-indigo-600 dark:group-hover:text-indigo-400 truncate">
                  #{{ tag.name }}
                </span>
                <span class="text-[11px] text-slate-400 shrink-0 ml-2">{{ tag.count }} 份</span>
              </div>
              <div class="h-1.5 w-full rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
                <div
                  class="h-full rounded-full bg-gradient-to-r from-indigo-500 to-blue-500"
                  :style="{ width: `${Math.round((tag.count / maxTagCount) * 100)}%` }"
                />
              </div>
            </button>
          </div>
        </div>

        <!-- 2. 最近更新档案 -->
        <div
          class="rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm flex flex-col"
        >
          <div class="flex items-center justify-between mb-3.5">
            <h2 class="text-sm font-bold text-slate-800 dark:text-slate-100 flex items-center gap-1.5">
              <Sparkles class="w-4 h-4 text-amber-500" />
              <span>最近更新项目</span>
            </h2>
            <button
              type="button"
              class="text-xs text-indigo-600 dark:text-indigo-400 hover:underline inline-flex items-center gap-0.5"
              @click="emit('enter-workspace')"
            >
              <span>全部</span>
              <ArrowRight class="w-3 h-3" />
            </button>
          </div>

          <div
            v-if="!data || data.recentProjects.length === 0"
            class="flex-1 flex flex-col items-center justify-center py-8 text-xs text-slate-400"
          >
            暂无项目档案，点击右上角「新建档案」开始吧
          </div>

          <div v-else class="space-y-2">
            <div
              v-for="item in data.recentProjects"
              :key="item.id"
              class="p-2.5 rounded-xl border border-slate-100 dark:border-slate-800 hover:border-indigo-300 dark:hover:border-indigo-700 bg-slate-50/50 dark:bg-slate-800/40 flex items-center justify-between gap-2 transition-colors"
            >
              <button
                type="button"
                class="flex-1 min-w-0 text-left"
                @click="emit('open-project', item.id)"
              >
                <div class="flex items-center gap-1.5 mb-1">
                  <Pin v-if="item.isPinned" class="w-3 h-3 text-amber-500 fill-amber-500 shrink-0" />
                  <span class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate">
                    {{ item.name }}
                  </span>
                </div>
                <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
                  <span
                    class="px-1.5 py-0.5 rounded"
                    :class="
                      item.type === 'personal'
                        ? 'bg-purple-50 text-purple-700 dark:bg-purple-950/60 dark:text-purple-300'
                        : 'bg-blue-50 text-blue-700 dark:bg-blue-950/60 dark:text-blue-300'
                    "
                  >
                    {{ item.type === 'personal' ? '自研' : '工作' }}
                  </span>
                  <span class="px-1.5 py-0.5 rounded" :class="statusLookup[item.status].badgeClass">
                    {{ statusLookup[item.status].label }}
                  </span>
                  <span class="text-slate-400">{{ item.wordCount }} 字</span>
                  <span class="text-slate-400">· {{ formatDateShort(item.updatedAt) }}</span>
                </div>
              </button>

              <button
                v-if="item.location.trim()"
                type="button"
                class="p-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-500 hover:text-indigo-600 hover:border-indigo-300 shrink-0"
                :title="`打开主位置：${item.location}`"
                @click="emit('open-location', item.location)"
              >
                <ExternalLink class="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        </div>

        <!-- 3. 待办事项 & 待完善台账 -->
        <div
          class="rounded-2xl border border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 shadow-sm flex flex-col"
        >
          <div class="flex items-center justify-between gap-2 mb-3.5 shrink-0">
            <div class="inline-flex rounded-lg p-0.5 bg-slate-100 dark:bg-slate-800 text-xs">
              <button
                type="button"
                class="px-2.5 py-1 rounded-md transition-colors inline-flex items-center gap-1"
                :class="
                  rightTab === 'tasks'
                    ? 'bg-white dark:bg-slate-700 text-indigo-600 dark:text-indigo-300 font-medium shadow-sm'
                    : 'text-slate-500'
                "
                @click="rightTab = 'tasks'"
              >
                <CheckSquare class="w-3.5 h-3.5" />
                <span>待办 ({{ data?.todoPending ?? 0 }})</span>
              </button>
              <button
                type="button"
                class="px-2.5 py-1 rounded-md transition-colors inline-flex items-center gap-1"
                :class="
                  rightTab === 'incomplete'
                    ? 'bg-white dark:bg-slate-700 text-amber-600 dark:text-amber-300 font-medium shadow-sm'
                    : 'text-slate-500'
                "
                @click="rightTab = 'incomplete'"
              >
                <AlertCircle class="w-3.5 h-3.5" />
                <span>待完善 ({{ data?.incompleteProjects.length ?? 0 }})</span>
              </button>
            </div>
          </div>

          <!-- Tab 1: 未完成待办 -->
          <template v-if="rightTab === 'tasks'">
            <div
              v-if="!data || data.pendingTasks.length === 0"
              class="flex-1 flex flex-col items-center justify-center py-8 text-center text-xs text-slate-400"
            >
              <CheckCircle2 class="w-8 h-8 text-emerald-500/60 mb-2" />
              <span>所有项目待办均已清零，或暂未添加待办清单</span>
            </div>

            <div v-else class="relative flex-1 min-h-[280px]">
              <div class="space-y-2 overflow-y-auto pr-1 max-h-[420px] lg:max-h-none lg:absolute lg:inset-0">
                <button
                  v-for="(task, idx) in data.pendingTasks"
                  :key="`${task.projectId}-${idx}`"
                  type="button"
                  class="w-full text-left p-2.5 rounded-xl border border-slate-100 dark:border-slate-800 hover:border-indigo-300 dark:hover:border-indigo-700 bg-slate-50/50 dark:bg-slate-800/40 transition-colors"
                  @click="emit('open-project', task.projectId)"
                >
                  <div class="text-xs text-slate-800 dark:text-slate-100 line-clamp-2 leading-relaxed">
                    {{ task.text }}
                  </div>
                  <div class="text-[11px] text-indigo-600 dark:text-indigo-400 mt-1 truncate">
                    来自：{{ task.projectName }}
                  </div>
                </button>
              </div>
            </div>
          </template>

          <!-- Tab 2: 资料待补全 -->
          <template v-else>
            <div
              v-if="!data || data.incompleteProjects.length === 0"
              class="flex-1 flex flex-col items-center justify-center py-8 text-center text-xs text-slate-400"
            >
              <CheckCircle2 class="w-8 h-8 text-emerald-500/60 mb-2" />
              <span>太棒了！全部在管档案均已填写描述与位置</span>
            </div>

            <div v-else class="relative flex-1 min-h-[280px]">
              <div class="space-y-2 overflow-y-auto pr-1 max-h-[420px] lg:max-h-none lg:absolute lg:inset-0">
                <button
                  v-for="inc in data.incompleteProjects"
                  :key="inc.id"
                  type="button"
                  class="w-full text-left p-2.5 rounded-xl border border-slate-100 dark:border-slate-800 hover:border-amber-300 dark:hover:border-amber-700 bg-slate-50/50 dark:bg-slate-800/40 flex items-center justify-between gap-2 transition-colors"
                  @click="emit('open-project', inc.id)"
                >
                  <span class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate">
                    {{ inc.name }}
                  </span>
                  <div class="flex items-center gap-1 shrink-0">
                    <span
                      v-for="m in inc.missing"
                      :key="m"
                      class="px-1.5 py-0.5 rounded bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300 text-[11px]"
                    >
                      缺{{ m }}
                    </span>
                  </div>
                </button>
              </div>
            </div>
          </template>
        </div>
      </section>
    </div>
  </main>
</template>
