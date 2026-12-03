import { createApp } from 'vue'
import { installTauriVaultApi } from './api/tauriVaultApi'
import App from './App.vue'
import './assets/main.css'

installTauriVaultApi()
createApp(App).mount('#app')
