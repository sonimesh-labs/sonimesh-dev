<script setup lang="ts">
import { t, percent, userError } from './i18n'
import BluetoothReceiver from './components/BluetoothReceiver.vue'
import LanguagePicker from './components/LanguagePicker.vue'
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import QRCode from 'qrcode'
import DeviceIcon from './components/DeviceIcon.vue'
import { useDesktopState } from './useDesktopState'
import { invitationPayload, receiverState } from './receiver-state'
import { validateUnicastIpv4 } from './ipv4'
import type { LabSnapshot } from './types'
import { desktopBridge } from './bridge'

const { snapshot, busy, refreshing, snapshotError: error, controlError, outputInventoryError, refresh, refreshOutputDevices, selectOutput, testOutput, outputTestStatus,
  labHosts, labHostsBusy, labHostsError, refreshLabHosts, labStart, labStop, labControl, labSwitchOutput } = useDesktopState()
const host = ref('')
const invitationHost = ref('')
const preparing = ref(false)
const attempted = ref(false)
const help = ref(false)
const bluetooth = desktopBridge.bluetooth
const bluetoothOpen = ref(false)
const switchingBluetooth = ref(false)
const languageOpen = ref(false)
const helpButton = ref<HTMLButtonElement | null>(null)
const languageButton = ref<HTMLButtonElement | null>(null)
const languageSettings = ref<HTMLElement | null>(null)
const helpHeading = ref<HTMLElement | null>(null)
const addressInput = ref<HTMLInputElement | null>(null)
const connectionHeading = ref<HTMLElement | null>(null)
const connectionOptions = ref(false)
const copyMessage = ref('')
const copyFailed = ref(false)
const copying = ref(false)
const qr = ref<string | null>(null)
const qrFailed = ref(false)
const volumeDraft = ref<number | null>(null)
const previewState = ref('waiting')
const previewVolume = ref(60)
const previewMuted = ref(false)
const previewOutput = ref('')
let disposed = false
onBeforeUnmount(() => { disposed = true })
const preview = computed(() => snapshot.value?.previewAdapter === true)
const available = computed(() => preview.value || snapshot.value?.capabilities?.lab === true)
const previewLab = computed<LabSnapshot>(() => ({
  running: previewState.value !== 'stopped', status: 'Preview', invitation: null,
  sessionActive: ['receiving', 'interrupted', 'output'].includes(previewState.value),
  volume: previewVolume.value, muted: previewMuted.value, outputId: previewOutput.value || null,
  metrics: { packets: '0', rejected: '0', decoded: '0', peak: '0', plc: '0', decodeErrors: '0', buffered: '0',
    output: previewState.value === 'output' ? 'recovering' : 'active',
    media: previewState.value === 'interrupted' ? 'interrupted' : previewState.value === 'receiving' ? 'receiving' : 'waiting' },
}))
const lab = computed(() => preview.value ? previewLab.value : snapshot.value?.lab ?? { running: false, status: 'Stopped', invitation: null })
const state = computed(() => receiverState(lab.value, Boolean(error.value)))
const working = computed(() => busy.value || preparing.value || switchingBluetooth.value)
const choosingNetwork = computed(() => connectionOptions.value && available.value && !error.value && !lab.value.sessionActive && !preview.value)
const hostValid = computed(() => validateUnicastIpv4(host.value) === null && !host.value.startsWith('127.'))
const payload = computed(() => error.value ? null : invitationPayload(lab.value))
const volume = computed(() => volumeDraft.value ?? lab.value.volume ?? 60)
const volumeHint = computed(() => lab.value.muted
  ? volume.value === 0 ? 'Unmute and turn up phone audio to listen.' : 'Muted · unmute to hear phone audio.'
  : volume.value === 0 ? 'Turn up phone audio to listen.' : 'Only changes phone audio. Other computer sounds stay the same.')
const outputValue = computed(() => {
  if (preview.value) return previewOutput.value
  if (lab.value.running) return lab.value.outputId ?? ''
  return snapshot.value?.output.followsSystemDefault ? '' : snapshot.value?.selectedOutputId ?? ''
})
const actualOutput = computed(() => {
  const id = outputValue.value
  const devices = snapshot.value?.outputDevices ?? []
  if (lab.value.running && !id) return t('Following system default output')
  return devices.find(device => device.id === (lab.value.running ? id : snapshot.value?.selectedOutputId))?.label
    ?? t(id ? 'Selected output unavailable' : 'No output connected')
})
const switchMessage = computed(() => {
  const status = lab.value.outputSwitch?.status
  if (status === 'pending') return 'Switching output…'
  if (status === 'unavailable') return 'That output is unavailable. Your previous output is still selected.'
  if (status === 'restored') return 'The previous output was restored.'
  if (status === 'recovering') return 'Reconnecting the selected output…'
  if (status && status !== 'applied') return 'Output change did not complete. Try again.'
  return ''
})

watch(choosingNetwork, async visible => {
  const previousFocus = document.activeElement as HTMLElement | null
  if (!visible && previousFocus?.closest('#connection-options') == null) return
  await nextTick()
  if (disposed) return
  if (visible) {
    if (!working.value && document.activeElement === document.body) addressInput.value?.focus()
  } else if (!previousFocus?.isConnected && document.activeElement === document.body) {
    connectionHeading.value?.focus()
  }
})

watch(() => lab.value.sessionActive, active => {
  volumeDraft.value = null
  if (active) {
    if (connectionOptions.value) host.value = invitationHost.value
    connectionOptions.value = false
  }
})

async function toggleHelp() {
  help.value = !help.value
  if (help.value) { await nextTick(); helpHeading.value?.focus() }
}

async function toggleLanguage() {
  languageOpen.value = !languageOpen.value
  if (languageOpen.value) {
    await nextTick()
    languageSettings.value?.querySelector('select')?.focus()
  }
}

function closeHelp() { help.value = false; helpButton.value?.focus() }
function closeLanguage() { languageOpen.value = false; languageButton.value?.focus() }

async function openBluetooth() {
  if (working.value || labHostsBusy.value || lab.value.sessionActive) return
  switchingBluetooth.value = true
  try {
    if (lab.value.running) {
      await labStop()
      if (disposed || lab.value.running || controlError.value) return
    }
    help.value = false
    connectionOptions.value = false
    bluetoothOpen.value = true
  } finally {
    switchingBluetooth.value = false
  }
}

async function closeBluetooth() {
  bluetoothOpen.value = false
  await nextTick()
  connectionHeading.value?.focus()
}

async function dismissNetwork() {
  if (lab.value.running) host.value = invitationHost.value
  connectionOptions.value = false
  await nextTick()
  connectionHeading.value?.focus()
}

watch(payload, async (value, _previous, onCleanup) => {
  let cancelled = false
  onCleanup(() => { cancelled = true })
  qr.value = null
  qrFailed.value = false
  copyMessage.value = ''
  copyFailed.value = false
  if (!value) return
  try {
    const svg = await QRCode.toString(value.toUpperCase(), { type: 'svg', errorCorrectionLevel: 'M', margin: 4 })
    if (!cancelled) qr.value = `data:image/svg+xml,${encodeURIComponent(svg)}`
  } catch { if (!cancelled) qrFailed.value = true }
}, { immediate: true })

async function prepare(restartHost = '') {
  if (working.value || labHostsBusy.value || !available.value || lab.value.sessionActive || !snapshot.value?.outputDevices.length) return
  if (preview.value) { previewState.value = 'waiting'; return }
  const previousFocus = document.activeElement as HTMLElement | null
  const focusConnection = previousFocus?.closest('.connection-card') != null
  preparing.value = true
  try {
    if (!restartHost && (!host.value || (!choosingNetwork.value && !lab.value.running))) {
      await refreshLabHosts()
      if (disposed || lab.value.sessionActive || error.value) return
      if (labHostsError.value || (host.value ? !labHosts.value.includes(host.value) : labHosts.value.length !== 1)) {
        host.value = ''
        connectionOptions.value = true
        return
      }
      if (!host.value) host.value = labHosts.value[0]!
    }
    if (!restartHost && !hostValid.value) { connectionOptions.value = true; return }
    if (lab.value.running) {
      await labStop()
      if (disposed || lab.value.running || controlError.value) return
    }
    const selectedHost = restartHost || host.value
    await labStart({ host: selectedHost, startupBufferMs: 60, adaptive: false, mediaPort: 0, controlPort: 0, initialVolume: 60 })
    if (lab.value.running && !controlError.value) {
      invitationHost.value = selectedHost
      connectionOptions.value = false
    }
  } finally {
    preparing.value = false
    await nextTick()
    if (!disposed && focusConnection && !previousFocus?.isConnected && document.activeElement === document.body) {
      if (choosingNetwork.value) addressInput.value?.focus()
      else connectionHeading.value?.focus()
    }
  }
}

watch(snapshot, (next) => {
  if (!next || next.previewAdapter || attempted.value || bluetoothOpen.value) return
  attempted.value = true
  if (next.capabilities?.lab && !next.lab?.running && (!next.lab || next.lab.status === 'Stopped') && next.outputDevices.length) void prepare()
})

async function disconnect() {
  const previousFocus = document.activeElement as HTMLElement | null
  const restoreFocus = previousFocus?.matches('.disconnect') === true
  if (preview.value) previewState.value = 'stopped'
  else await labStop()
  await nextTick()
  if (!disposed && restoreFocus && document.activeElement === document.body) {
    if (previousFocus?.isConnected) previousFocus.focus()
    else connectionHeading.value?.focus()
  }
}
async function changeOutput(event: Event) {
  if (working.value || labHostsBusy.value) return
  const id = (event.target as HTMLSelectElement).value || null
  if (preview.value) { previewOutput.value = id ?? ''; return }
  if (lab.value.sessionActive) await labSwitchOutput(id)
  else {
    const restart = lab.value.running
    if (restart) {
      await labStop()
      if (lab.value.running || controlError.value) return
    }
    await selectOutput(id)
    if (restart && !controlError.value) await prepare(invitationHost.value)
  }
}
async function changeAddress() {
  if (working.value || preview.value || !available.value || error.value || lab.value.sessionActive) return
  if (choosingNetwork.value) { addressInput.value?.focus(); return }
  if (lab.value.running) host.value = invitationHost.value
  connectionOptions.value = true
  await nextTick()
  if (disposed) return
  if (choosingNetwork.value) addressInput.value?.focus()
  await refreshLabHosts()
}
async function changeVolume(event: Event) {
  const value = Number((event.target as HTMLInputElement).value)
  volumeDraft.value = value
  try {
    if (preview.value) previewVolume.value = value
    else await labControl(value, null)
  } finally { volumeDraft.value = null }
}
async function toggleMute() {
  if (preview.value) { previewMuted.value = !previewMuted.value; return }
  await labControl(null, !lab.value.muted)
}
async function copyInvitation() {
  const invitation = payload.value
  if (!invitation || copying.value) return
  copying.value = true
  copyMessage.value = ''
  copyFailed.value = false
  try {
    await navigator.clipboard.writeText(invitation)
    if (!disposed && payload.value === invitation) copyMessage.value = 'Invitation copied. Paste it in SoniMesh on your phone.'
  } catch {
    if (!disposed && payload.value === invitation) {
      copyFailed.value = true
      copyMessage.value = 'Copy unavailable. Select the invitation below.'
    }
  } finally { copying.value = false }
}
</script>

<template>
  <main class="receiver-shell">
    <header class="receiver-header">
      <div class="receiver-brand"><span class="brand-symbol"><DeviceIcon name="headphones" :size="21" /></span><strong>SoniMesh</strong></div>
      <div class="header-actions">
        <span class="build-label">{{ t(preview ? 'Interface preview' : 'Experimental') }}</span>
        <button v-if="bluetooth && snapshot && snapshot.capabilities?.bluetooth !== false && !preview && !bluetoothOpen" class="text-button" :disabled="working || labHostsBusy || lab.sessionActive" @click="openBluetooth">{{ t('Bluetooth') }}</button>
        <button ref="languageButton" class="text-button" :aria-expanded="languageOpen" aria-controls="language-settings" @click="toggleLanguage">{{ t('Language') }}</button>
      </div>
    </header>

    <section v-if="languageOpen" id="language-settings" ref="languageSettings" class="receiver-card language-settings" :aria-label="t('Language')" @keydown.esc.stop.prevent="closeLanguage">
      <LanguagePicker />
      <button class="text-button" @click="closeLanguage">{{ t('Dismiss') }}</button>
    </section>

    <div v-if="preview" class="preview-banner">{{ t("Interface preview · no audio is sent or played.") }}</div>
    <BluetoothReceiver v-if="bluetooth && bluetoothOpen" :receiver="bluetooth" @back="closeBluetooth" />
    <section v-else-if="!snapshot" class="receiver-card empty-state">
      <span v-if="!error" class="progress-ring" aria-hidden="true"></span>
      <h1 role="status">{{ t(error ? 'Could not open the receiver' : 'Getting ready…') }}</h1>
      <p>{{ t(error ? 'Check the desktop app and try again.' : 'Finding your audio output.') }}</p>
      <button v-if="error" class="button primary" :disabled="working || refreshing" :aria-busy="refreshing" @click="refresh()"><span v-if="refreshing" class="progress-ring small" aria-hidden="true"></span>{{ t("Try again") }}</button>
    </section>

    <template v-else>
      <div v-if="error" class="inline-alert" role="alert">
        <strong>{{ t("Something needs attention") }}</strong><p>{{ userError(error) }}</p>
        <button class="text-button" :disabled="working || refreshing" :aria-busy="refreshing" @click="refresh()">{{ t("Refresh connection") }}</button>
      </div>
      <div v-if="controlError" class="inline-alert" role="alert">
        <strong>{{ t("The last action did not complete") }}</strong><p>{{ userError(controlError) }}</p>
        <button class="text-button" @click="controlError = null">{{ t("Dismiss") }}</button>
      </div>
      <section class="receiver-card connection-card" :class="`tone-${state.tone}`" aria-labelledby="connection-title">
        <div class="connection-heading" aria-live="polite" aria-atomic="true">
          <span v-if="lab.sessionActive || !lab.running" class="connection-symbol"><DeviceIcon :name="lab.sessionActive ? 'phone' : 'computer'" :size="30" /></span>
          <span class="status-caption"><i></i>{{ t(lab.sessionActive ? 'PHONE → THIS COMPUTER' : 'PHONE AUDIO, ON YOUR COMPUTER') }}</span>
          <h1 id="connection-title" ref="connectionHeading" tabindex="-1">{{ t(!available ? 'Receiver unavailable' : choosingNetwork ? 'Choose your computer’s network' : preparing ? 'Preparing connection…' : state.title) }}</h1>
          <p>{{ t(!available ? 'Use the complete desktop package with its audio receiver included.' : choosingNetwork ? 'Choose this computer’s address on the phone’s network. Changing it requires a new connection code.' : state.detail) }}</p>
        </div>

        <template v-if="available && !error">
          <form v-if="choosingNetwork" id="connection-options" class="network-form" @submit.prevent="prepare()">
            <label for="connection-address">{{ t('Computer address') }}</label>
            <input id="connection-address" ref="addressInput" v-model.trim="host" :list="labHosts.length ? 'desktop-addresses' : undefined" inputmode="decimal" autocomplete="off" spellcheck="false" :disabled="working" :aria-invalid="host ? !hostValid : undefined" :aria-describedby="host && !hostValid ? 'address-error' : undefined" placeholder="192.168.1.10" />
            <datalist id="desktop-addresses"><option v-for="address in labHosts" :key="address" :value="address" /></datalist>
            <div class="address-choices"><button v-for="address in labHosts" :key="address" type="button" class="button secondary" :aria-pressed="host === address" :disabled="working" @click="host = address">{{ address }}</button></div>
            <p v-if="labHostsError" class="small-copy" role="status">{{ t(labHostsError) }}</p>
            <p v-if="host && !hostValid" id="address-error" class="field-error">{{ t('Use this computer’s local network IPv4 address. Loopback addresses cannot connect a phone.') }}</p>
            <div class="network-actions">
              <button type="button" class="text-button" :disabled="working || labHostsBusy" @click="refreshLabHosts">{{ t('Find addresses') }}</button>
              <button type="button" class="text-button" :disabled="working" @click="dismissNetwork">{{ t('Dismiss') }}</button>
            </div>
            <button type="submit" class="button primary" :disabled="working || labHostsBusy || !hostValid || !snapshot.outputDevices.length">{{ t(working ? 'Preparing connection…' : 'Create connection code') }}</button>
            <p v-if="!snapshot.outputDevices.length" class="small-copy">{{ t('Connect headphones or speakers, then refresh outputs below.') }}</p>
          </form>
          <div v-else-if="lab.running && !lab.sessionActive && (payload || preview)" class="connect-content">
            <div class="connection-code">
              <div v-if="preview" class="preview-code"><DeviceIcon name="phone" :size="44" /><span>{{ t('Your connection code appears here') }}</span></div>
              <img v-else-if="qr" class="connection-qr" :src="qr" :alt="t('Scan with SoniMesh on your phone to connect')" />
              <div v-else class="connection-progress" role="status"><span v-if="!qrFailed" class="progress-ring" aria-hidden="true"></span><p>{{ t(qrFailed ? 'Could not display the code. Copy the invitation instead.' : 'Preparing your connection code…') }}</p></div>
            </div>
            <p class="connection-instruction">{{ t('On your phone, choose “Connect computer”.') }}</p>
            <div class="invitation-actions">
              <button v-if="payload" class="text-button" :disabled="working || copying" :aria-busy="copying" @click="copyInvitation"><span v-if="copying" class="progress-ring small" aria-hidden="true"></span>{{ t("Copy invitation instead") }}</button>
              <button v-if="!preview" class="text-button" :disabled="working" @click="changeAddress">{{ t("Change network") }}</button>
            </div>
            <p v-if="!preview && invitationHost" class="small-copy">{{ t("Computer address: {p0}", { p0: invitationHost }) }}</p>
            <p v-if="copyMessage" class="small-copy" role="status">{{ t(copyMessage) }}</p>
            <div v-if="payload && copyFailed" class="invitation-fallback">
              <label for="invitation-text">{{ t('Select invitation') }}</label><textarea id="invitation-text" readonly spellcheck="false" :aria-label="t('Connection invitation')" :value="payload" @focus="($event.target as HTMLTextAreaElement).select()" />
            </div>
          </div>
          <div v-else-if="lab.sessionActive" class="connected-content">
            <p class="device-name">{{ t("Connected Android phone") }}</p>
            <p class="small-copy">{{ t("Control sharing from the SoniMesh app on your phone.") }}</p>
          </div>
          <div v-else-if="!lab.running" class="connect-content">
            <button class="button primary" :disabled="working || labHostsBusy || !snapshot.outputDevices.length" @click="prepare()">{{ t(working ? 'Preparing connection…' : 'Connect phone') }}</button>
            <p v-if="!snapshot.outputDevices.length" class="small-copy">{{ t("Connect headphones or speakers, then refresh outputs below.") }}</p>
          </div>
          <div v-else class="connection-progress" role="status"><span class="progress-ring" aria-hidden="true"></span><span class="sr-only">{{ t(state.title) }}</span></div>
        </template>
        <button v-if="lab.running" class="text-button disconnect" :disabled="working" @click="disconnect">{{ t(lab.sessionActive ? 'Disconnect phone' : 'Stop waiting') }}</button>
      </section>

      <section class="receiver-card output-card" aria-labelledby="output-title">
        <div class="output-row"><span class="output-symbol"><DeviceIcon name="headphones" /></span><div><h2 id="output-title">{{ t("Audio output") }}</h2><p class="actual-output">{{ actualOutput }}</p></div></div>
        <label class="sr-only" for="receiver-output">{{ t("Audio output") }}</label>
        <select id="receiver-output" :value="outputValue" :disabled="working || labHostsBusy || (choosingNetwork && lab.running) || Boolean(error) || lab.outputSwitch?.status === 'pending'" @change="changeOutput">
          <option value="">{{ t("Follow system default") }}</option>
          <option v-for="device in snapshot.outputDevices" :key="device.id" :value="device.id">{{ device.label }}</option>
          <option v-if="outputValue && !snapshot.outputDevices.some(device => device.id === outputValue)" :value="outputValue">{{ t("Selected output unavailable") }}</option>
        </select>
        <p v-if="lab.running && !lab.sessionActive" class="small-copy">{{ t("Changing the output creates a new connection code.") }}</p>
        <div v-if="outputInventoryError || !snapshot.outputDevices.length" :role="outputInventoryError ? 'alert' : 'status'"><p class="small-copy">{{ t(outputInventoryError || 'No output devices found. Connect an output device, then refresh.') }}</p><button class="text-button" :disabled="working || preview" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button></div>
        <p v-if="switchMessage" class="small-copy" role="status">{{ t(switchMessage) }}</p>
        <p v-if="!lab.running && snapshot.output.selectionFallback" class="small-copy">{{ t("Your saved output is unavailable. Using {p0}.", { p0: actualOutput }) }}</p>

        <div v-if="lab.sessionActive" class="phone-volume">
          <div class="volume-title"><label for="phone-volume">{{ t("Phone audio") }}</label><output for="phone-volume">{{ percent(volume) }}</output></div>
          <div class="volume-controls">
            <button class="sound-button" :aria-label="t('Mute phone audio')" :aria-pressed="Boolean(lab.muted)" :disabled="working || Boolean(error) || lab.muted == null" @click="toggleMute"><DeviceIcon :name="lab.muted ? 'muted' : 'volume'" /></button>
            <input id="phone-volume" type="range" min="0" max="100" :value="volume" :aria-valuetext="percent(volume)" aria-describedby="volume-hint" :disabled="working || Boolean(error) || lab.volume == null" @input="volumeDraft = Number(($event.target as HTMLInputElement).value)" @change="changeVolume" />
          </div>
          <p id="volume-hint" class="small-copy">{{ t(volumeHint) }}</p>
        </div>
      </section>

      <footer class="receiver-footer">
        <button ref="helpButton" class="text-button" :aria-expanded="help" aria-controls="connection-help" @click="toggleHelp">{{ t("No sound? Get help") }}</button>
        <span>{{ t("Local network") }}</span>
      </footer>
      <section v-if="help" id="connection-help" class="receiver-card help-card" aria-labelledby="help-title" @keydown.esc.stop.prevent="closeHelp">
        <h2 id="help-title" ref="helpHeading" tabindex="-1">{{ t("Let’s get your audio connected") }}</h2>
        <ol><li>{{ t("Keep both devices on the same local network.") }}</li><li>{{ t("On your phone, allow sharing and play audio in an app that supports capture.") }}</li><li>{{ t("Check phone audio mute, the selected output, and system volume.") }}</li></ol>
        <div class="help-actions">
          <button class="button secondary" :disabled="working || preview" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button>
          <button v-if="snapshot.capabilities?.outputTest" class="button secondary" :disabled="working || lab.running || !snapshot.selectedOutputId" @click="testOutput">{{ t("Test output") }}</button>
        </div>
        <p v-if="snapshot.capabilities?.outputTest && lab.running" class="small-copy">{{ t("Disconnect before playing a test tone.") }}</p>
        <p v-if="outputTestStatus" class="small-copy" role="status">{{ t(outputTestStatus) }}</p>
        <p class="small-copy">{{ t("Silence can have several causes. Some apps and protected content do not allow audio capture.") }}</p>
        <button v-if="available && !error && !preview && !lab.sessionActive" class="text-button" :disabled="working" aria-controls="connection-options" :aria-expanded="choosingNetwork" @click="changeAddress">{{ t("Change network") }}</button>
        <p><a class="text-button" href="?tools=1">{{ t("Developer tools") }}</a></p>
        <button class="text-button" @click="closeHelp">{{ t('Dismiss') }}</button>
      </section>
      <details v-if="preview" class="preview-controls">
        <summary>{{ t("Preview states") }}</summary>
        <label for="preview-state">{{ t("Screen state") }}</label>
        <select id="preview-state" v-model="previewState"><option value="waiting">{{ t("Waiting for phone") }}</option><option value="receiving">{{ t("Receiving") }}</option><option value="interrupted">{{ t("Interrupted") }}</option><option value="output">{{ t("Output unavailable") }}</option><option value="stopped">{{ t("Stopped") }}</option></select>
      </details>
    </template>
    <p v-if="!preview && !bluetoothOpen" class="experiment-note">{{ t("Experimental build · uses a public test identity. Connect only on a controlled test network.") }}</p>
  </main>
</template>
