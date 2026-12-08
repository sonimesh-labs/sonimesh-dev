import { createApp, watchEffect } from 'vue'
import OutputProbe from './OutputProbe.vue'
import '../styles.css'
import { initializeLanguage, t } from '../i18n'

initializeLanguage()
watchEffect(() => { document.title = t('SoniMesh Output Probe') })

createApp(OutputProbe).mount('#app')
