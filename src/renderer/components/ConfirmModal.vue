<script setup lang="ts">
import { AlertTriangle } from 'lucide-vue-next'

defineProps<{
  visible: boolean
  title: string
  message: string
  confirmText?: string
  danger?: boolean
}>()

const emit = defineEmits<{
  (e: 'confirm'): void
  (e: 'cancel'): void
}>()
</script>

<template>
  <div
    v-if="visible"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 backdrop-blur-[1px] p-4"
    @click.self="emit('cancel')"
  >
    <div
      class="w-full max-w-md rounded-2xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 shadow-2xl p-5 space-y-4"
    >
      <div class="flex items-start gap-3">
        <div
          class="w-9 h-9 rounded-full flex items-center justify-center shrink-0"
          :class="
            danger
              ? 'bg-rose-100 text-rose-600 dark:bg-rose-950/70 dark:text-rose-400'
              : 'bg-indigo-100 text-indigo-600 dark:bg-indigo-950/70 dark:text-indigo-400'
          "
        >
          <AlertTriangle class="w-5 h-5" />
        </div>
        <div>
          <h3 class="text-base font-semibold text-slate-900 dark:text-slate-100">{{ title }}</h3>
          <p class="text-sm text-slate-600 dark:text-slate-300 mt-1 leading-relaxed">{{ message }}</p>
        </div>
      </div>

      <div class="flex justify-end gap-2 pt-1">
        <button
          type="button"
          class="px-3.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="emit('cancel')"
        >
          取消
        </button>
        <button
          type="button"
          class="px-3.5 py-1.5 rounded-lg text-xs font-medium text-white"
          :class="
            danger ? 'bg-rose-600 hover:bg-rose-700' : 'bg-indigo-600 hover:bg-indigo-700'
          "
          @click="emit('confirm')"
        >
          {{ confirmText || '确认' }}
        </button>
      </div>
    </div>
  </div>
</template>
