import { resolve } from 'node:path'
import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vite'

export default defineConfig({
  root: resolve(__dirname, 'src/renderer'),
  base: './',
  css: {
    postcss: resolve(__dirname)
  },
  server: {
    port: 5173,
    strictPort: true
  },
  build: {
    outDir: resolve(__dirname, 'dist'),
    emptyOutDir: true,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes('node_modules')) return
          if (
            id.includes('@tiptap') ||
            id.includes('prosemirror') ||
            id.includes('@lezer')
          ) {
            return 'vendor-tiptap'
          }
          if (id.includes('lucide-vue-next')) {
            return 'vendor-icons'
          }
          if (id.includes('@tauri-apps')) {
            return 'vendor-tauri'
          }
          if (id.includes('/vue/') || id.includes('\\vue\\') || id.includes('@vue')) {
            return 'vendor-vue'
          }
        }
      }
    }
  },
  resolve: {
    alias: {
      '@': resolve(__dirname, 'src/renderer'),
      '@shared': resolve(__dirname, 'src/shared')
    }
  },
  plugins: [vue()]
})
