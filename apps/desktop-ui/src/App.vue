<script setup lang="ts">
import { t, percent, userError } from './i18n'
import LanguagePicker from './components/LanguagePicker.vue'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import QRCode from 'qrcode'
import DeviceIcon from './components/DeviceIcon.vue'
import { useDesktopState } from './useDesktopState'
import { invitationPayload, receiverState } from './receiver-state'
import { validateUnicastIpv4 } from './ipv4'
import type { LabSnapshot } from './types'

const { snapshot, busy, snapshotError: error, controlError, outputInventoryError, refresh, refreshOutputDevices, selectOutput, testOutput, outputTestStatus,
  labHosts, labHostsBusy, labHostsError, refreshLabHosts, labStart, labStop, labControl, labSwitchOutput } = useDesktopState()
const host = ref('')
const preparing = ref(false)
const attempted = ref(false)
const help = ref(false)
const connectionOptions = ref(false)
const copyMessage = ref('')
const copyFailed = ref(false)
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
const working = computed(() => busy.value || preparing.value)
const hostValid = computed(() => validateUnicastIpv4(host.value) === null && !host.value.startsWith('127.'))
const payload = computed(() => error.value ? null : invitationPayload(lab.value))
const volume = computed(() => volumeDraft.value ?? lab.value.volume ?? 60)
const outputValue = computed(() => {
  if (preview.value) return previewOutput.value
  if (lab.value.running) return lab.value.outputId ?? ''
  return snapshot.value?.output.followsSystemDefault ? '' : snapshot.value?.selectedOutputId ?? ''
})
const actualOutput = computed(() => {
  const id = outputValue.value
  const devices = snapshot.value?.outputDevices ?? []
  if (lab.value.running && !id) return t('Following Windows default output')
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

async function prepare() {
  if (working.value || !available.value) return
  if (preview.value) { previewState.value = 'waiting'; return }
  preparing.value = true
  try {
    if (!host.value) {
      await refreshLabHosts()
      if (disposed) return
      if (labHosts.value.length !== 1) { connectionOptions.value = true; return }
      host.value = labHosts.value[0]!
    }
    if (!hostValid.value) { connectionOptions.value = true; return }
    await labStart({ host: host.value, startupBufferMs: 60, adaptive: false, mediaPort: 0, controlPort: 0, initialVolume: 60 })
    if (lab.value.running) connectionOptions.value = false
  } finally { preparing.value = false }
}

watch(snapshot, (next) => {
  if (!next || next.previewAdapter || attempted.value) return
  attempted.value = true
  if (next.capabilities?.lab && !next.lab?.running && (!next.lab || next.lab.status === 'Stopped') && next.outputDevices.length) void prepare()
})

async function disconnect() {
  if (preview.value) { previewState.value = 'stopped'; return }
  await labStop()
}
async function changeOutput(event: Event) {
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
    if (restart && !controlError.value) await prepare()
  }
}
async function changeAddress() {
  if (lab.value.running) await labStop()
  if (!lab.value.running) { connectionOptions.value = true; await refreshLabHosts() }
}
async function changeVolume(event: Event) {
  const value = Number((event.target as HTMLInputElement).value)
  volumeDraft.value = null
  if (preview.value) { previewVolume.value = value; return }
  await labControl(value, null)
}
async function toggleMute() {
  if (preview.value) { previewMuted.value = !previewMuted.value; return }
  await labControl(null, !lab.value.muted)
}
async function copyInvitation() {
  if (!payload.value) return
  copyFailed.value = false
  try { await navigator.clipboard.writeText(payload.value); copyMessage.value = 'Invitation copied. Paste it in SoniMesh on your phone.' }
  catch { copyFailed.value = true; copyMessage.value = 'Copy unavailable. Select the invitation below.' }
}
</script>

<template>
  <main class="receiver-shell">
    <header class="receiver-header">
      <div class="receiver-brand"><span class="brand-symbol"><DeviceIcon name="headphones" :size="21" /></span><strong>SoniMesh</strong></div>
      <span class="build-label">{{ t(preview ? 'Interface preview' : 'Experimental') }}</span>
    </header>

    <div v-if="preview" class="preview-banner">{{ t("Interface preview · no audio is sent or played.") }}</div>
    <section v-if="!snapshot" class="receiver-card empty-state">
      <h1>{{ t(error ? 'Could not open the receiver' : 'Getting ready…') }}</h1>
      <p>{{ t(error ? 'Check the desktop app and try again.' : 'Finding your audio output.') }}</p>
      <button v-if="error" class="button primary" @click="refreshOutputDevices">{{ t("Try again") }}</button>
      <LanguagePicker />
    </section>

    <template v-else>
      <div v-if="error" class="inline-alert" role="alert">
        <strong>{{ t("Something needs attention") }}</strong><p>{{ userError(error) }}</p>
        <button class="text-button" :disabled="working" @click="refresh()">{{ t("Refresh connection") }}</button>
      </div>
      <div v-if="controlError" class="inline-alert" role="alert">
        <strong>{{ t("The last action did not complete") }}</strong><p>{{ userError(controlError) }}</p>
        <button class="text-button" @click="controlError = null">{{ t("Dismiss") }}</button>
      </div>
      <section class="receiver-card connection-card" :class="`tone-${state.tone}`">
        <div class="connection-heading" aria-live="polite">
          <span v-if="lab.sessionActive || !lab.running" class="connection-symbol"><DeviceIcon :name="lab.sessionActive ? 'phone' : 'computer'" :size="30" /></span>
          <span class="status-caption"><i></i>{{ t(lab.sessionActive ? 'PHONE → THIS COMPUTER' : 'PHONE AUDIO, ON YOUR COMPUTER') }}</span>
          <h1>{{ t(available ? state.title : 'Receiver unavailable') }}</h1>
          <p>{{ t(available ? state.detail : 'Use the complete desktop package with its audio receiver included.') }}</p>
        </div>

        <template v-if="available && !error">
          <div v-if="lab.running && !lab.sessionActive && (payload || preview)" class="connect-content">
            <div v-if="preview" class="preview-code"><DeviceIcon name="phone" :size="44" /><span>{{ t("Your connection code appears here") }}</span></div>
            <img v-else-if="qr" class="connection-qr" :src="qr" :alt="t('Scan with SoniMesh on your phone to connect')" />
            <p v-else class="connection-progress" role="status">{{ t(qrFailed ? 'Could not display the code. Copy the invitation instead.' : 'Preparing your connection code…') }}</p>
            <p class="connection-instruction">{{ t('On your phone, choose “Connect computer”.') }}</p>
            <div class="invitation-actions">
              <button v-if="payload" class="text-button" :disabled="working" @click="copyInvitation">{{ t("Copy invitation instead") }}</button>
              <button v-if="!preview" class="text-button" :disabled="working" @click="changeAddress">{{ t("Change network") }}</button>
            </div>
            <p v-if="!preview && host" class="small-copy">{{ t("Computer address: {p0}", { p0: host }) }}</p>
            <p v-if="copyMessage" class="small-copy" role="status">{{ t(copyMessage) }}</p>
            <details v-if="payload && copyFailed" class="invitation-fallback">
              <summary>{{ t("Select invitation") }}</summary><textarea readonly :aria-label="t('Connection invitation')" :value="payload" />
            </details>
          </div>
          <div v-else-if="lab.sessionActive" class="connected-content">
            <p class="device-name">{{ t("Connected Android phone") }}</p>
            <p class="small-copy">{{ t("Control sharing from the SoniMesh app on your phone.") }}</p>
          </div>
          <div v-else-if="!lab.running" class="connect-content">
            <button class="button primary" :disabled="working || !snapshot.outputDevices.length" @click="prepare">{{ t(working ? 'Preparing connection…' : 'Connect phone') }}</button>
            <p v-if="!snapshot.outputDevices.length" class="small-copy">{{ t("Connect headphones or speakers, then refresh outputs below.") }}</p>
          </div>
        </template>
        <button v-if="lab.running" class="text-button disconnect" :disabled="working" @click="disconnect">{{ t(lab.sessionActive ? 'Disconnect phone' : 'Stop waiting') }}</button>
      </section>

      <section class="receiver-card output-card" aria-labelledby="output-title">
        <div class="output-row"><span class="output-symbol"><DeviceIcon name="headphones" /></span><div><h2 id="output-title">{{ t("Audio output") }}</h2><p class="actual-output">{{ actualOutput }}</p></div></div>
        <label class="sr-only" for="receiver-output">{{ t("Audio output") }}</label>
        <select id="receiver-output" :value="outputValue" :disabled="working || Boolean(error) || lab.outputSwitch?.status === 'pending'" @change="changeOutput">
          <option value="">{{ t("Follow system default") }}</option>
          <option v-for="device in snapshot.outputDevices" :key="device.id" :value="device.id">{{ device.label }}</option>
          <option v-if="outputValue && !snapshot.outputDevices.some(device => device.id === outputValue)" :value="outputValue">{{ t("Selected output unavailable") }}</option>
        </select>
        <p v-if="lab.running && !lab.sessionActive" class="small-copy">{{ t("Changing the output creates a new connection code.") }}</p>
        <div v-if="outputInventoryError" role="alert"><p class="small-copy">{{ t(outputInventoryError) }}</p><button class="text-button" :disabled="working" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button></div>
        <p v-if="switchMessage" class="small-copy" role="status">{{ t(switchMessage) }}</p>
        <p v-if="!lab.running && snapshot.output.selectionFallback" class="small-copy">{{ t("Your saved output is unavailable. Using {p0}.", { p0: actualOutput }) }}</p>

        <div v-if="lab.sessionActive" class="phone-volume">
          <div class="volume-title"><label for="phone-volume">{{ t("Phone audio") }}</label><output for="phone-volume">{{ percent(volume) }}</output></div>
          <div class="volume-controls">
            <button class="sound-button" :aria-label="t('Mute phone audio')" :aria-pressed="Boolean(lab.muted)" :disabled="working || Boolean(error) || lab.muted == null" @click="toggleMute"><DeviceIcon :name="lab.muted ? 'muted' : 'volume'" /></button>
            <input id="phone-volume" type="range" min="0" max="100" :value="volume" :disabled="working || Boolean(error) || lab.volume == null" @input="volumeDraft = Number(($event.target as HTMLInputElement).value)" @change="changeVolume" />
          </div>
          <p class="small-copy">{{ t(lab.muted ? 'Muted · unmute to hear phone audio.' : 'Only changes phone audio. Other computer sounds stay the same.') }}</p>
        </div>
      </section>

      <footer class="receiver-footer">
        <button class="text-button" :aria-expanded="help" aria-controls="connection-help" @click="help = !help">{{ t("No sound? Get help") }}</button>
        <span>{{ t("Local network") }}</span>
      </footer>
      <section v-if="help" id="connection-help" class="receiver-card help-card">
        <h2>{{ t("Let’s get your audio connected") }}</h2>
        <ol><li>{{ t("Keep both devices on the same local network.") }}</li><li>{{ t("On your phone, allow sharing and play audio in an app that supports capture.") }}</li><li>{{ t("Check phone audio mute, the selected output, and Windows volume.") }}</li></ol>
        <div class="help-actions">
          <button class="button secondary" :disabled="working || preview" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button>
          <button v-if="snapshot.capabilities?.outputTest" class="button secondary" :disabled="working || lab.running || !snapshot.selectedOutputId" @click="testOutput">{{ t("Test output") }}</button>
        </div>
        <p v-if="snapshot.capabilities?.outputTest && lab.running" class="small-copy">{{ t("Disconnect before playing a test tone.") }}</p>
        <p v-if="outputTestStatus" class="small-copy" role="status">{{ t(outputTestStatus) }}</p>
        <p class="small-copy">{{ t("Silence can have several causes. Some apps and protected content do not allow audio capture.") }}</p>
        <button v-if="!preview" class="text-button" :aria-expanded="connectionOptions" @click="connectionOptions = !connectionOptions">{{ t("Connection address") }}</button>
        <p><a class="text-button" href="?tools=1">{{ t("Developer tools") }}</a></p>
        <LanguagePicker />
      </section>
      <section v-if="connectionOptions && !preview" class="receiver-card help-card">
        <h2>{{ t("Choose your computer’s network") }}</h2>
        <p class="small-copy">{{ t("Choose this computer’s address on the phone’s network. Changing it requires a new connection code.") }}</p>
        <label for="connection-address">{{ t("Computer address") }}</label>
        <input id="connection-address" v-model.trim="host" :list="labHosts.length ? 'desktop-addresses' : undefined" inputmode="decimal" :disabled="lab.running || working" placeholder="192.168.1.10" />
        <datalist id="desktop-addresses"><option v-for="address in labHosts" :key="address" :value="address" /></datalist>
        <div class="help-actions"><button v-for="address in labHosts" :key="address" class="button secondary" :disabled="working || lab.running" @click="host = address">{{ address }}</button></div>
        <p v-if="labHostsError" class="small-copy" role="status">{{ t(labHostsError) }}</p>
        <p v-if="host && !hostValid" class="small-copy">{{ t("Use this computer’s local network IPv4 address. Loopback addresses cannot connect a phone.") }}</p>
        <button class="text-button" :disabled="working || labHostsBusy || lab.running" @click="refreshLabHosts">{{ t("Find addresses") }}</button>
        <button v-if="!lab.running" class="button primary" :disabled="working || !hostValid || !snapshot.outputDevices.length" @click="prepare">{{ t("Create connection code") }}</button>
      </section>
      <details v-if="preview" class="preview-controls">
        <summary>{{ t("Preview states") }}</summary>
        <label for="preview-state">{{ t("Screen state") }}</label>
        <select id="preview-state" v-model="previewState"><option value="waiting">{{ t("Waiting for phone") }}</option><option value="receiving">{{ t("Receiving") }}</option><option value="interrupted">{{ t("Interrupted") }}</option><option value="output">{{ t("Output unavailable") }}</option><option value="stopped">{{ t("Stopped") }}</option></select>
      </details>
    </template>
    <p v-if="!preview" class="experiment-note">{{ t("Experimental build · uses a public test identity. Connect only on a controlled test network.") }}</p>
  </main>
</template>
