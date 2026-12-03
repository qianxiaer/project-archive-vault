<script setup lang="ts">
import {
  Archive,
  Briefcase,
  FolderKanban,
  LayoutDashboard,
  Moon,
  Pin,
  Plus,
  Rocket,
  Settings,
  Sun,
  Tag,
  Trash2
} from 'lucide-vue-next'
import type { ProjectFilter, ProjectStats, ProjectStatus } from '../../shared/types'

const props = defineProps<{
  stats: ProjectStats
  filter: ProjectFilter
  isDark: boolean
  viewMode: 'dashboard' | 'workspace'
}>()

const emit = defineEmits<{
  (e: 'create'): void
  (e: 'select-dashboard'): void
  (e: 'select-scope', scope: ProjectFilter['scope']): void
  (e: 'select-status', status: ProjectStatus | 'all'): void
  (e: 'select-tag', tag: string): void
  (e: 'open-settings'): void
  (e: 'toggle-theme'): void
}>()

const statusItems: Array<{ key: ProjectStatus; label: string; dotClass: string }> = [
  { key: 'active', label: '进行中', dotClass: 'bg-emerald-500' },
  { key: 'maintaining', label: '维护中', dotClass: 'bg-sky-500' },
  { key: 'paused', label: '暂停', dotClass: 'bg-amber-500' },
  { key: 'archived', label: '已归档', dotClass: 'bg-slate-400' }
]
</script>

<template>
  <aside
    class="w-[232px] shrink-0 h-full flex flex-col border-r border-slate-200/80 dark:border-slate-800 bg-slate-100/70 dark:bg-slate-900/80 select-none"
  >
    <!-- 顶部品牌与新建按钮 -->
    <div class="p-3.5 border-b border-slate-200/70 dark:border-slate-800">
      <div class="flex items-center gap-2.5 mb-3 px-1">
        <div
          class="w-8 h-8 rounded-lg bg-gradient-to-br from-indigo-500 to-blue-600 text-white flex items-center justify-center shadow-sm"
        >
          <Archive class="w-4 h-4" />
        </div>
        <div class="min-w-0">
          <div class="text-sm font-bold text-slate-900 dark:text-slate-100 leading-tight">
            项目档案库
          </div>
          <div class="text-[11px] text-slate-500 dark:text-slate-400">本地知识与台账管理</div>
        </div>
      </div>

      <button
        type="button"
        class="w-full flex items-center justify-center gap-1.5 py-2 px-3 rounded-lg bg-indigo-600 hover:bg-indigo-700 active:bg-indigo-800 text-white text-sm font-medium shadow-sm transition-colors"
        title="新建项目档案 (Ctrl+N)"
        @click="emit('create')"
      >
        <Plus class="w-4 h-4" />
        <span>新建档案</span>
      </button>
    </div>

    <!-- 滚动导航区 -->
    <div class="flex-1 overflow-y-auto px-2.5 py-3 space-y-5">
      <!-- 核心视图 -->
      <div>
        <div class="px-2 mb-1.5 text-[11px] font-semibold tracking-wider text-slate-400 uppercase">
          项目视图
        </div>
        <nav class="space-y-0.5">
          <button
            type="button"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
            :class="
              viewMode === 'dashboard'
                ? 'bg-indigo-50 text-indigo-700 font-medium dark:bg-indigo-950/60 dark:text-indigo-300'
                : 'text-slate-700 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800/70'
            "
            @click="emit('select-dashboard')"
          >
            <span class="flex items-center gap-2">
              <LayoutDashboard class="w-4 h-4 shrink-0 text-indigo-500" />
              <span>数据总览</span>
            </span>
          </button>

          <button
            type="button"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
            :class="
              viewMode === 'workspace' &&
              filter.scope === 'all' &&
              (!filter.status || filter.status === 'all') &&
              !filter.tag
                ? 'bg-indigo-50 text-indigo-700 font-medium dark:bg-indigo-950/60 dark:text-indigo-300'
                : 'text-slate-700 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800/70'
            "
            @click="emit('select-scope', 'all')"
          >
            <span class="flex items-center gap-2">
              <FolderKanban class="w-4 h-4 shrink-0" />
              <span>全部在管</span>
            </span>
            <span class="text-xs text-slate-400 dark:text-slate-500">{{ stats.all }}</span>
          </button>

          <button
            type="button"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
            :class="
              viewMode === 'workspace' && filter.scope === 'pinned'
                ? 'bg-indigo-50 text-indigo-700 font-medium dark:bg-indigo-950/60 dark:text-indigo-300'
                : 'text-slate-700 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800/70'
            "
            @click="emit('select-scope', 'pinned')"
          >
            <span class="flex items-center gap-2">
              <Pin class="w-4 h-4 shrink-0 text-amber-500" />
              <span>置顶常用</span>
            </span>
            <span class="text-xs text-slate-400 dark:text-slate-500">{{ stats.pinned }}</span>
          </button>

          <button
            type="button"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
            :class="
              viewMode === 'workspace' && filter.scope === 'work'
                ? 'bg-indigo-50 text-indigo-700 font-medium dark:bg-indigo-950/60 dark:text-indigo-300'
                : 'text-slate-700 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800/70'
            "
            @click="emit('select-scope', 'work')"
          >
            <span class="flex items-center gap-2">
              <Briefcase class="w-4 h-4 shrink-0 text-blue-500" />
              <span>工作项目</span>
            </span>
            <span class="text-xs text-slate-400 dark:text-slate-500">{{ stats.work }}</span>
          </button>

          <button
            type="button"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
            :class="
              viewMode === 'workspace' && filter.scope === 'personal'
                ? 'bg-indigo-50 text-indigo-700 font-medium dark:bg-indigo-950/60 dark:text-indigo-300'
                : 'text-slate-700 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800/70'
            "
            @click="emit('select-scope', 'personal')"
          >
            <span class="flex items-center gap-2">
              <Rocket class="w-4 h-4 shrink-0 text-purple-500" />
              <span>自研项目</span>
            </span>
            <span class="text-xs text-slate-400 dark:text-slate-500">{{ stats.personal }}</span>
          </button>
        </nav>
      </div>

      <!-- 状态筛选 -->
      <div>
        <div class="px-2 mb-1.5 text-[11px] font-semibold tracking-wider text-slate-400 uppercase">
          项目状态
        </div>
        <div class="space-y-0.5">
          <button
            v-for="item in statusItems"
            :key="item.key"
            type="button"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
            :class="
              viewMode === 'workspace' && filter.scope !== 'trash' && filter.status === item.key
                ? 'bg-indigo-50 text-indigo-700 font-medium dark:bg-indigo-950/60 dark:text-indigo-300'
                : 'text-slate-700 hover:bg-slate-200/60 dark:text-slate-300 dark:hover:bg-slate-800/70'
            "
            @click="
              emit(
                'select-status',
                viewMode === 'workspace' && filter.status === item.key ? 'all' : item.key
              )
            "
          >
            <span class="flex items-center gap-2.5">
              <span class="w-2 h-2 rounded-full" :class="item.dotClass" />
              <span>{{ item.label }}</span>
            </span>
            <span class="text-xs text-slate-400 dark:text-slate-500">
              {{ stats.byStatus[item.key] ?? 0 }}
            </span>
          </button>
        </div>
      </div>

      <!-- 标签筛选 -->
      <div>
        <div class="px-2 mb-1.5 flex items-center justify-between">
          <span class="text-[11px] font-semibold tracking-wider text-slate-400 uppercase">
            标签筛选
          </span>
          <button
            v-if="filter.tag"
            type="button"
            class="text-[11px] text-indigo-600 dark:text-indigo-400 hover:underline"
            @click="emit('select-tag', '')"
          >
            清除
          </button>
        </div>
        <div v-if="stats.tags.length === 0" class="px-2.5 py-1 text-xs text-slate-400">
          暂无标签
        </div>
        <div v-else class="flex flex-wrap gap-1.5 px-1.5">
          <button
            v-for="tag in stats.tags"
            :key="tag.name"
            type="button"
            class="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-xs border transition-colors"
            :class="
              viewMode === 'workspace' && filter.tag === tag.name
                ? 'bg-indigo-600 text-white border-indigo-600'
                : 'bg-white/80 dark:bg-slate-800/80 text-slate-600 dark:text-slate-300 border-slate-200 dark:border-slate-700 hover:border-indigo-400'
            "
            @click="
              emit(
                'select-tag',
                viewMode === 'workspace' && filter.tag === tag.name ? '' : tag.name
              )
            "
          >
            <Tag class="w-3 h-3 opacity-70" />
            <span class="truncate max-w-[115px]">{{ tag.name }}</span>
            <span class="opacity-60 text-[11px]">{{ tag.count }}</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 底部操作区 -->
    <div class="p-2.5 border-t border-slate-200/70 dark:border-slate-800 space-y-1">
      <button
        type="button"
        class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-[13px] transition-colors"
        :class="
          viewMode === 'workspace' && filter.scope === 'trash'
            ? 'bg-rose-50 text-rose-700 font-medium dark:bg-rose-950/50 dark:text-rose-300'
            : 'text-slate-600 hover:bg-slate-200/60 dark:text-slate-400 dark:hover:bg-slate-800/70'
        "
        @click="emit('select-scope', 'trash')"
      >
        <span class="flex items-center gap-2">
          <Trash2 class="w-4 h-4 shrink-0" />
          <span>回收站</span>
        </span>
        <span class="text-xs opacity-75">{{ stats.trash }}</span>
      </button>

      <div class="flex items-center gap-1 pt-0.5">
        <button
          type="button"
          class="flex-1 flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-slate-800 transition-colors"
          @click="emit('open-settings')"
        >
          <Settings class="w-3.5 h-3.5" />
          <span>备份与设置</span>
        </button>

        <button
          type="button"
          class="p-1.5 rounded-lg text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-slate-800 transition-colors"
          :title="isDark ? '切换浅色主题' : '切换深色主题'"
          @click="emit('toggle-theme')"
        >
          <Sun v-if="isDark" class="w-4 h-4 text-amber-400" />
          <Moon v-else class="w-4 h-4" />
        </button>
      </div>
    </div>
  </aside>
</template>
