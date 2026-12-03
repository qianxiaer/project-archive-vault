import typography from '@tailwindcss/typography'

/** @type {import('tailwindcss').Config} */
export default {
  darkMode: 'class',
  content: ['./src/renderer/index.html', './src/renderer/**/*.{vue,js,ts,jsx,tsx}'],
  theme: {
    extend: {
      fontFamily: {
        sans: [
          '"Microsoft YaHei UI"',
          '"PingFang SC"',
          '"Segoe UI"',
          'system-ui',
          'sans-serif'
        ],
        mono: ['"Cascadia Code"', '"Consolas"', 'monospace']
      }
    }
  },
  plugins: [typography]
}
