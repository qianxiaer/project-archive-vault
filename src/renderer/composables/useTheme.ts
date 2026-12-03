import { ref } from 'vue'
import type { ThemeMode } from '../../shared/types'

const themeMode = ref<ThemeMode>('light')
const isDark = ref(false)
let mediaQuery: MediaQueryList | null = null

function applyTheme(mode: ThemeMode): void {
  const dark =
    mode === 'dark' ||
    (mode === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)
  isDark.value = dark
  document.documentElement.classList.toggle('dark', dark)
}

export function useTheme() {
  function initTheme(mode: ThemeMode): void {
    themeMode.value = mode
    applyTheme(mode)
    if (!mediaQuery) {
      mediaQuery = window.matchMedia('(prefers-color-scheme: dark)')
      mediaQuery.addEventListener('change', () => {
        if (themeMode.value === 'system') {
          applyTheme('system')
        }
      })
    }
  }

  async function setTheme(mode: ThemeMode): Promise<void> {
    themeMode.value = mode
    applyTheme(mode)
    await window.vaultApi.setTheme(mode)
  }

  async function toggleQuickTheme(): Promise<void> {
    const next: ThemeMode = isDark.value ? 'light' : 'dark'
    await setTheme(next)
  }

  return {
    themeMode,
    isDark,
    initTheme,
    setTheme,
    toggleQuickTheme
  }
}
