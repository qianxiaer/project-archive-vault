<script setup lang="ts">
import { ref } from 'vue'
import { FolderOpen, Pin, Plus, Search, Trash2, X } from 'lucide-vue-next'
import type { ProjectFilter, ProjectRecord, ProjectStatus } from '../../shared/types'

const props = defineProps<{
  projects: ProjectRecord[]
  selectedId: string | null
  filter: ProjectFilter
  loading: boolean
}>()

const emit = defineEmits<{
  (e: 'select', id: string): void
  (e: 'update:keyword', value: string): void
  (e: 'update:sortBy', value: 'updatedAt' | 'createdAt' | 'name'): void
  (e: 'create'): void
  (e: 'empty-trash'): void
}>()

const searchInputRef = ref<HTMLInputElement | null>(null)

function focusSearch(): void {
  searchInputRef.value?.focus()
  searchInputRef.value?.select()
}

defineExpose({ focusSearch })

const statusMap: Record<ProjectStatus, { label: string; badge: string }> = {
  active: {
    label: '进行中',
    badge: 'text-emerald-700 bg-emerald-50 dark:text-emerald-300 dark:bg-emerald-950/60'
  },
  maintaining: {
    label: '维护中',
    badge: 'text-sky-700 bg-sky-50 dark:text-sky-300 dark:bg-sky-950/60'
  },
  paused: {
    label: '暂停',
    badge: 'text-amber-700 bg-amber-50 dark:text-amber-300 dark:bg-amber-950/60'
  },
  archived: {
    label: '已归档',
    badge: 'text-slate-600 bg-slate-100 dark:text-slate-400 dark:bg-slate-800'
  }
}

function formatDateShort(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const now = new Date()
  const diffMs = now.getTime() - date.getTime()
  const diffMin = Math.floor(diffMs / 60000)
  if (diffMin < 1) return '刚刚'
  if (diffMin < 60) return `${diffMin}分钟前`
  const diffHour = Math.floor(diffMin / 60)
  if (diffHour < 24) return `${diffHour}小时前`
  const y = date.getFullYear()
  const m = String(date.getMonth() + 1).padStart(2, '0')
  const d = String(date.getDate()).padStart(2, '0')
  return y === now.getFullYear() ? `${m}-${d}` : `${y}-${m}-${d}`
}
</script>

<template>
  <section
    class="w-[320px] shrink-0 h-full flex flex-col border-r border-slate-200/80 dark:border-slate-800 bg-white dark:bg-slate-900"
  >
    <!-- 搜索与排序栏 -->
    <div class="p-3 border-b border-slate-200/70 dark:border-slate-800 space-y-2.5">
      <div class="relative">
        <Search class="w-4 h-4 text-slate-400 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
        <input
          ref="searchInputRef"
          type="text"
          :value="filter.keyword || ''"
          placeholder="搜索名称、描述、位置、说明 (Ctrl+K)"
          class="w-full pl-8 pr-7 py-1.5 text-xs rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/80 text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none focus:ring-2 focus:ring-indigo-500/30 focus:border-indigo-500"
          @input="emit('update:keyword', ($event.target as HTMLInputElement).value)"
        />
        <button
          v-if="filter.keyword"
          type="button"
          class="absolute right-2 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
          @click="emit('update:keyword', '')"
        >
          <X class="w-3.5 h-3.5" />
        </button>
      </div>

      <div class="flex items-center justify-between text-xs text-slate-500 dark:text-slate-400">
        <span>共 {{ projects.length }} 条档案</span>
        <select
          v-if="filter.scope !== 'trash'"
          :value="filter.sortBy || 'updatedAt'"
          class="bg-transparent border border-slate-200 dark:border-slate-700 rounded-md px-1.5 py-0.5 text-xs text-slate-600 dark:text-slate-300 focus:outline-none focus:border-indigo-500"
          @change="
            emit(
              'update:sortBy',
              ($event.target as HTMLSelectElement).value as 'updatedAt' | 'createdAt' | 'name'
            )
          "
        >
          <option value="updatedAt" class="dark:bg-slate-900">按最近更新</option>
          <option value="createdAt" class="dark:bg-slate-900">按创建时间</option>
          <option value="name" class="dark:bg-slate-900">按名称排序</option>
        </select>
      </div>

      <!-- 回收站警示条 -->
      <div
        v-if="filter.scope === 'trash'"
        class="flex items-center justify-between px-2.5 py-1.5 rounded-lg bg-rose-50 dark:bg-rose-950/40 text-rose-700 dark:text-rose-300 text-xs"
      >
        <span>回收站支持恢复或彻底删除</span>
        <button
          v-if="projects.length > 0"
          type="button"
          class="inline-flex items-center gap-1 font-medium hover:underline"
          @click="emit('empty-trash')"
        >
          <Trash2 class="w-3 h-3" />
          <span>清空</span>
        </button>
      </div>
    </div>

    <!-- 列表主体 -->
    <div class="flex-1 overflow-y-auto p-2 space-y-1.5">
      <div v-if="loading" class="py-12 text-center text-xs text-slate-400">正在加载档案...</div>

      <div
        v-else-if="projects.length === 0"
        class="py-16 px-4 text-center flex flex-col items-center justify-center"
      >
        <div
          class="w-11 h-11 rounded-full bg-slate-100 dark:bg-slate-800 flex items-center justify-center text-slate-400 mb-3"
        >
          <FolderOpen class="w-5 h-5" />
        </div>
        <div class="text-sm font-medium text-slate-600 dark:text-slate-300 mb-1">
          {{ filter.scope === 'trash' ? '回收站为空' : '暂无匹配的项目档案' }}
        </div>
        <div class="text-xs text-slate-400 mb-4">
          {{ filter.keyword ? '试试更换搜索关键词或清除筛选条件' : '点击下方按钮创建你的第一条项目档案' }}
        </div>
        <button
          v-if="filter.scope !== 'trash' && !filter.keyword"
          type="button"
          class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium"
          @click="emit('create')"
        >
          <Plus class="w-3.5 h-3.5" />
          <span>新建档案</span>
        </button>
      </div>

      <button
        v-for="item in projects"
        v-else
        :key="item.id"
        type="button"
        class="w-full text-left p-3 rounded-xl border transition-all group"
        :class="
          selectedId === item.id
            ? 'bg-indigo-50/70 dark:bg-indigo-950/40 border-indigo-300 dark:border-indigo-700 shadow-sm'
            : 'bg-white dark:bg-slate-900 border-slate-200/70 dark:border-slate-800 hover:border-slate-300 dark:hover:border-slate-700 hover:bg-slate-50/60 dark:hover:bg-slate-800/40'
        "
        @click="emit('select', item.id)"
      >
        <!-- 第一行：标题与置顶/时间 -->
        <div class="flex items-start justify-between gap-2 mb-1">
          <div class="flex items-center gap-1.5 min-w-0">
            <Pin v-if="item.isPinned" class="w-3.5 h-3.5 text-amber-500 shrink-0 fill-amber-500" />
            <span class="text-[13px] font-semibold text-slate-900 dark:text-slate-100 truncate">
              {{ item.name || '未命名项目' }}
            </span>
          </div>
          <span class="text-[11px] text-slate-400 shrink-0">
            {{ formatDateShort(item.updatedAt) }}
          </span>
        </div>

        <!-- 第二行：类型 + 状态 -->
        <div class="flex items-center gap-1.5 mb-1.5">
          <span
            class="px-1.5 py-0.5 rounded text-[11px] font-medium"
            :class="
              item.type === 'personal'
                ? 'bg-purple-50 text-purple-700 dark:bg-purple-950/60 dark:text-purple-300'
                : 'bg-blue-50 text-blue-700 dark:bg-blue-950/60 dark:text-blue-300'
            "
          >
            {{ item.type === 'personal' ? '自研' : '工作' }}
          </span>
          <span class="px-1.5 py-0.5 rounded text-[11px]" :class="statusMap[item.status].badge">
            {{ statusMap[item.status].label }}
          </span>
        </div>

        <!-- 第三行：描述预览 -->
        <p
          v-if="item.description"
          class="text-xs text-slate-500 dark:text-slate-400 line-clamp-2 mb-1.5 leading-relaxed"
        >
          {{ item.description }}
        </p>

        <!-- 第四行：位置 -->
        <div
          v-if="item.location"
          class="text-[11px] text-slate-400 dark:text-slate-500 truncate font-mono mb-1.5"
        >
          {{ item.location }}
        </div>

        <!-- 第五行：标签 -->
        <div v-if="item.tags.length > 0" class="flex flex-wrap gap-1">
          <span
            v-for="tag in item.tags.slice(0, 3)"
            :key="tag"
            class="px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800 text-[11px] text-slate-600 dark:text-slate-300"
          >
            #{{ tag }}
          </span>
          <span
            v-if="item.tags.length > 3"
            class="px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800 text-[11px] text-slate-400"
          >
            +{{ item.tags.length - 3 }}
          </span>
        </div>
      </button>
    </div>
  </section>
</template>
