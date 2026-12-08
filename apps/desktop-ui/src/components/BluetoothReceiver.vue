<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import type { BluetoothPlaybackState, BluetoothReceiver, BluetoothSources } from '../bridge-contract'
import { t, userError } from '../i18n'

const { receiver } = defineProps<{ receiver: BluetoothReceiver }>()
const emit = defineEmits<{ back: [] }>()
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

function scheduleStatus() {
  clearTimeout(timer)
  if (!disposed && phase.value !== 'idle') timer = setTimeout(pollStatus, 1000)
}

async function pollStatus() {
  const request = revision
  if (!busy.value) {
    try {
      const next = await receiver.status()
      if (!disposed && request === revision) {
        phase.value = next
        statusError.value = false
      }
    } catch {
      if (!disposed && request === revision) statusError.value = true
    }
  }
  scheduleStatus()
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
    await receiver.disconnect()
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

function onFocus() {
  if (!refreshAfterSettings || busy.value || phase.value !== 'idle') return
  refreshAfterSettings = false
  void run(loadSources)
}

onMounted(() => {
  heading.value?.focus()
  window.addEventListener('focus', onFocus)
  void run(async () => {
    phase.value = await receiver.status()
    if (phase.value === 'idle') await loadSources()
  })
})
onBeforeUnmount(() => {
  disposed = true
  clearTimeout(timer)
  window.removeEventListener('focus', onFocus)
})
</script>

<template>
  <section class="receiver-card" aria-labelledby="bluetooth-title" :aria-busy="busy">
    <h1 id="bluetooth-title" ref="heading" tabindex="-1">{{ t('Bluetooth system playback') }}</h1>
    <p>{{ t('Pair your phone in Windows Bluetooth settings. No phone app is needed.') }}</p>
    <div class="network-actions">
      <button type="button" class="text-button" :disabled="busy" @click="openSettings">{{ t('Open Bluetooth settings') }}</button>
      <button type="button" class="text-button" :disabled="busy || phase !== 'idle'" @click="run(loadSources)">{{ t('Refresh Bluetooth sources') }}</button>
    </div>
    <p v-if="status" class="small-copy" role="status">{{ t(status) }}</p>
    <p v-if="error" class="field-error" role="alert">{{ userError(error) }}</p>
    <form v-if="phase === 'idle' && sources?.names.length" class="network-form" @submit.prevent="connect">
      <label for="desktop-bluetooth-source">{{ t('Playback source') }}</label>
      <select id="desktop-bluetooth-source" v-model="selected" :disabled="busy">
        <option value="" disabled>{{ t('Select a source') }}</option>
        <option v-for="(name, index) in sources.names" :key="index" :value="String(index)">{{ name }}</option>
      </select>
      <div class="network-actions">
        <button type="submit" class="button primary" :disabled="busy || selected === ''">{{ t(busy ? 'Working...' : 'Connect or wait for phone') }}</button>
      </div>
    </form>
    <div v-if="phase !== 'idle'" class="help-actions">
      <button v-if="phase === 'waiting'" type="button" class="button primary" :disabled="busy" @click="retry">{{ t('Retry Bluetooth connection') }}</button>
      <button type="button" class="button secondary" :disabled="busy" @click="disconnect()">{{ t('Disconnect Bluetooth') }}</button>
    </div>
    <div class="network-actions">
      <button type="button" class="text-button" :disabled="busy" @click="disconnect(true)">{{ t('Local network') }}</button>
    </div>
  </section>
</template>
