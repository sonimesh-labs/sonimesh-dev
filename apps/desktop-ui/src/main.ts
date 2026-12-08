import { createApp } from 'vue'

import App from './App.vue'
import './receiver.css'
import { initializeLanguage } from './i18n'

initializeLanguage()

if (new URLSearchParams(window.location.search).get('tools') === '1') {
  void import('./DeveloperApp.vue').then(({ default: DeveloperApp }) => createApp(DeveloperApp).mount('#app'))
} else {
  createApp(App).mount('#app')
}
