<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import type { BluetoothPlaybackState, BluetoothReceiver, BluetoothSources } from '../bridge-contract'
import { t, userError } from '../i18n'
import DeviceIcon from './DeviceIcon.vue'

const { receiver } = defineProps<{ receiver: BluetoothReceiver }>()
const emit = defineEmits<{ back: []; phaseChange: [phase: BluetoothPlaybackState] }>()
const heading = ref<HTMLElement | null>(null)
const phase = ref<BluetoothPlaybackState>('idle')
const sources = ref<BluetoothSources | null>(null)
const selected = ref('')
const busy = ref(false)
const error = ref<string | null>(null)
const statusError = ref(false)
const status = computed(() => {
  if (statusError.value) return 'Bluetooth status is unavailable. Check the connection or disconnect.'
  if (phase.value === 'waiting') return 'On your phone, connect to this computer in Bluetooth settings. If it keeps waiting, retry here.'
  if (phase.value === 'open') return 'Bluetooth connected. Play media on your phone and adjust the sound in Windows.'
  if (sources.value?.names.length === 0) return 'No paired Bluetooth sources found. Pair your phone in Windows, then refresh.'
  return ''
})
let timer: ReturnType<typeof setTimeout> | undefined
let revision = 0
let disposed = false
let refreshAfterSettings = false
let paused = document.visibilityState === 'hidden'
let pollingStatus = false
let lastSourcesRefresh = 0
const WAITING_POLL_MS = 250
const ACTIVE_POLL_MS = 1000
const SOURCES_REFRESH_INTERVAL_MS = 5000

watch(phase, value => emit('phaseChange', value), { immediate: true })

function scheduleStatus() {
  clearTimeout(timer)
  timer = undefined
  if (!disposed && !paused && phase.value !== 'idle') {
    timer = setTimeout(pollStatus, phase.value === 'waiting' ? WAITING_POLL_MS : ACTIVE_POLL_MS)
  }
}

async function pollStatus() {
  if (pollingStatus) return
  const request = revision
  if (!busy.value) {
    pollingStatus = true
    try {
      const next = await receiver.status()
      if (!disposed && request === revision) {
        phase.value = next
        statusError.value = false
      }
    } catch {
      if (!disposed && request === revision) statusError.value = true
    } finally {
      pollingStatus = false
    }
  }
  scheduleStatus()
}

function pausePolling() {
  paused = true
  clearTimeout(timer)
  timer = undefined
}

function resumePolling() {
  const wasPaused = paused
  paused = false
  if (phase.value === 'idle') {
    scheduleStatus()
    return
  }
  if (wasPaused) void pollStatus()
  else scheduleStatus()
}

async function run(action: () => Promise<void>) {
  if (busy.value) return
  revision += 1
  busy.value = true
  error.value = null
  try { await action() }
  catch (cause) { error.value = String(cause) }
  finally {
    busy.value = false
    scheduleStatus()
  }
}

async function loadSources() {
  const oldId = selected.value === '' ? undefined : sources.value?.ids[Number(selected.value)]
  try {
    sources.value = await receiver.sources()
    lastSourcesRefresh = Date.now()
    const index = oldId === undefined ? -1 : sources.value.ids.indexOf(oldId)
    selected.value = index >= 0 ? String(index) : sources.value.names.length === 1 ? '0' : ''
  } catch (cause) {
    sources.value = null
    selected.value = ''
    throw cause
  }
}

function connect() {
  const list = sources.value
  if (!list || selected.value === '' || phase.value !== 'idle') return
  const index = Number(selected.value)
  return run(async () => {
    phase.value = await receiver.connect(list.generation, index)
    statusError.value = false
  })
}

function disconnect(back = false) {
  return run(async () => {
    if (phase.value !== 'idle') await receiver.disconnect()
    phase.value = 'idle'
    statusError.value = false
    if (back) emit('back')
  })
}

function retry() {
  return run(async () => {
    phase.value = await receiver.retry()
    statusError.value = false
  })
}

function openSettings() {
  return run(async () => {
    await receiver.openSettings()
    refreshAfterSettings = true
  })
}

function refreshSourcesOnFocus() {
  if (busy.value || phase.value !== 'idle') return
  if (refreshAfterSettings) {
    refreshAfterSettings = false
    void run(loadSources)
    return
  }
  if (Date.now() - lastSourcesRefresh < SOURCES_REFRESH_INTERVAL_MS) return
  void run(loadSources)
}

function onFocus() {
  resumePolling()
  refreshSourcesOnFocus()
}

function onBlur() {
  pausePolling()
}

function onVisibilityChange() {
  if (document.visibilityState === 'hidden') {
    pausePolling()
    return
  }
  resumePolling()
  refreshSourcesOnFocus()
}

onMounted(() => {
  heading.value?.focus()
  window.addEventListener('focus', onFocus)
  window.addEventListener('blur', onBlur)
  document.addEventListener('visibilitychange', onVisibilityChange)
  void run(async () => {
    phase.value = await receiver.status()
    if (phase.value === 'idle') await loadSources()
  })
})
onBeforeUnmount(() => {
  disposed = true
  clearTimeout(timer)
  window.removeEventListener('focus', onFocus)
  window.removeEventListener('blur', onBlur)
  document.removeEventListener('visibilitychange', onVisibilityChange)
})

defineExpose({ disconnectToLocal: () => disconnect(true) })
</script>

<template>
  <section class="receiver-card bluetooth-card" aria-labelledby="bluetooth-title" :aria-busy="busy">
    <header class="bluetooth-heading">
      <span class="bluetooth-symbol"><DeviceIcon name="bluetooth" :size="20" /></span>
      <div class="bluetooth-copy">
        <h1 id="bluetooth-title" ref="heading" tabindex="-1">{{ t('Bluetooth system playback') }}</h1>
        <p>{{ t('Pair your phone in Windows Bluetooth settings. No phone app is needed.') }}</p>
      </div>
    </header>

    <div v-if="busy && !sources && phase === 'idle' && !error" class="bluetooth-loading">
      <span class="progress-ring small" aria-hidden="true"></span>{{ t('Getting ready…') }}
    </div>

    <template v-else-if="phase === 'idle' && sources?.names.length">
      <form class="bluetooth-source-form" @submit.prevent="connect">
        <label for="desktop-bluetooth-source">{{ t('Playback source') }}</label>
        <select id="desktop-bluetooth-source" v-model="selected" :disabled="busy">
          <option value="" disabled>{{ t('Select a source') }}</option>
          <option v-for="(name, index) in sources.names" :key="sources.ids[index] || index" :value="String(index)">{{ name }}</option>
        </select>
        <button type="submit" class="button primary bluetooth-primary" :disabled="busy || selected === ''">
          <span v-if="busy" class="progress-ring small" aria-hidden="true"></span>{{ t(busy ? 'Working...' : 'Connect phone') }}
        </button>
      </form>
    </template>

    <div v-else-if="phase === 'idle'" class="bluetooth-empty">
      <p v-if="sources?.names.length === 0" class="small-copy">{{ t('No paired Bluetooth sources found. Pair your phone in Windows, then refresh.') }}</p>
      <button type="button" class="button primary" :disabled="busy" @click="openSettings">{{ t('Open Bluetooth settings') }}</button>
      <button type="button" class="text-button" :disabled="busy" :aria-busy="busy" @click="run(loadSources)">{{ t('Refresh Bluetooth sources') }}</button>
    </div>

    <div v-else-if="phase === 'waiting'" class="bluetooth-waiting">
      <p>{{ t('On your phone, connect to this computer in Bluetooth settings. If it keeps waiting, retry here.') }}</p>
      <div class="bluetooth-actions">
        <button type="button" class="button primary" :disabled="busy" @click="retry">
          <span v-if="busy" class="progress-ring small" aria-hidden="true"></span>{{ t(busy ? 'Working...' : 'Retry Bluetooth connection') }}
        </button>
        <button type="button" class="button secondary" :disabled="busy" @click="disconnect()">{{ t('Disconnect Bluetooth') }}</button>
      </div>
    </div>

    <div v-else-if="phase === 'open'" class="bluetooth-connected">
      <span class="bluetooth-connected-icon"><DeviceIcon name="headphones" :size="18" /></span>
      <div>
        <strong>{{ t('Connected Android phone') }}</strong>
        <p>{{ t('Bluetooth connected. Play media on your phone and adjust the sound in Windows.') }}</p>
      </div>
      <button type="button" class="button secondary" :disabled="busy" @click="disconnect()">{{ t('Disconnect Bluetooth') }}</button>
    </div>

    <div v-if="error" class="bluetooth-error" role="alert">
      <strong>{{ t('The last action did not complete') }}</strong>
      <p>{{ userError(error) }}</p>
    </div>
    <p v-else-if="statusError" class="bluetooth-error" role="alert">{{ t(status) }}</p>

    <div v-if="phase === 'idle' && sources?.names.length" class="bluetooth-utilities">
      <button type="button" class="text-button" :disabled="busy" @click="openSettings">{{ t('Open Bluetooth settings') }}</button>
      <button type="button" class="text-button" :disabled="busy" :aria-busy="busy" @click="run(loadSources)">{{ t('Refresh Bluetooth sources') }}</button>
    </div>
  </section>
</template>
