<script setup lang="ts">
import { t, percent } from '../i18n'
import QRCode from 'qrcode'
import { computed, ref, watch } from 'vue'
import { Download } from '@lucide/vue'

import { validateUnicastIpv4 } from '../ipv4'
import type { LabSnapshot, OutputDevice } from '../types'

const props = defineProps<{
  lab: LabSnapshot
  devices: OutputDevice[]
  busy: boolean
  available: boolean
  localHosts: string[]
  localHostsBusy: boolean
  localHostsError: string | null
}>()

const emit = defineEmits<{
  start: [options: { host: string; startupBufferMs: number; adaptive: boolean; mediaPort: number; controlPort: number; initialVolume: number }]
  stop: []
  control: [volume: number | null, muted: boolean | null, startupBufferMs?: number | null]
  switchOutput: [outputId: string | null]
  refreshHosts: []
}>()

const LAB_SETTINGS_KEY = 'sonimesh.desktopLab.settings'
const startupBufferChoices = [0, 20, 40, 60, 80, 100, 120]
interface StoredLabSettings {
  host?: string
  startupBufferMs?: number
  adaptive?: boolean
  mediaPort?: number
  controlPort?: number
  initialVolume?: number
}

function readLabSettings(): StoredLabSettings {
  try {
    const raw = localStorage.getItem(LAB_SETTINGS_KEY)
    if (!raw) return {}
    const parsed = JSON.parse(raw) as Record<string, unknown>
    return {
      host: typeof parsed.host === 'string' && parsed.host.length <= 64 ? parsed.host : undefined,
      startupBufferMs: typeof parsed.startupBufferMs === 'number' && startupBufferChoices.includes(parsed.startupBufferMs) ? parsed.startupBufferMs : undefined,
      adaptive: typeof parsed.adaptive === 'boolean' ? parsed.adaptive : undefined,
      mediaPort: typeof parsed.mediaPort === 'number' && Number.isInteger(parsed.mediaPort) && parsed.mediaPort >= 0 && parsed.mediaPort <= 65535 ? parsed.mediaPort : undefined,
      controlPort: typeof parsed.controlPort === 'number' && Number.isInteger(parsed.controlPort) && parsed.controlPort >= 0 && parsed.controlPort <= 65535 ? parsed.controlPort : undefined,
      initialVolume: typeof parsed.initialVolume === 'number' && Number.isInteger(parsed.initialVolume) && parsed.initialVolume >= 0 && parsed.initialVolume <= 100 ? parsed.initialVolume : undefined,
    }
  } catch {
    return {}
  }
}

function writeLabSettings(settings: StoredLabSettings) {
  try {
    localStorage.setItem(LAB_SETTINGS_KEY, JSON.stringify(settings))
  } catch {
    // Browser storage is a convenience; the panel remains usable when unavailable.
  }
}

const storedLabSettings = readLabSettings()
const host = ref(storedLabSettings.host ?? '127.0.0.1')
const startupBufferMs = ref(storedLabSettings.startupBufferMs ?? 60)
const adaptive = ref(storedLabSettings.adaptive ?? false)
const mediaPort = ref(storedLabSettings.mediaPort ?? 39094)
const controlPort = ref(storedLabSettings.controlPort ?? 47610)
const initialVolume = ref(storedLabSettings.initialVolume ?? 0)
const copyStatus = ref('')
const invitationQr = ref<string | null>(null)
const invitationQrError = ref(false)
const evidenceStatus = ref('')
const outputChoice = ref<string | undefined>(undefined)
const validPort = (port: number) => Number.isInteger(port) && port >= 0 && port <= 65535
const hostError = computed(() => validateUnicastIpv4(host.value))
const validHost = computed(() => hostError.value === null)
const hostValidationMessage = computed(() => {
  if (hostError.value === 'invalid') return 'Enter a valid IPv4 address.'
  if (hostError.value === 'not-unicast') return 'Enter a unicast IPv4 address.'
  return ''
})
const canStart = computed(() => validHost.value && validPort(mediaPort.value) && validPort(controlPort.value))
const invitationPayload = computed(() => {
  if (!props.lab.running || !props.lab.invitation || props.lab.mediaPort == null) return null
  return `SONIMESH-LAB1:${props.lab.mediaPort}:${props.lab.invitation}`
})

watch([host, startupBufferMs, adaptive, mediaPort, controlPort, initialVolume], () => {
  writeLabSettings({
    host: host.value,
    startupBufferMs: startupBufferMs.value,
    adaptive: adaptive.value,
    mediaPort: mediaPort.value,
    controlPort: controlPort.value,
    initialVolume: initialVolume.value,
  })
})

watch(invitationPayload, async (invitation, _previous, onCleanup) => {
  let cancelled = false
  onCleanup(() => { cancelled = true })
  invitationQr.value = null
  invitationQrError.value = false
  if (!invitation) return
  try {
    const svg = await QRCode.toString(invitation.toUpperCase(), { type: 'svg', errorCorrectionLevel: 'M', margin: 4 })
    if (!cancelled) invitationQr.value = `data:image/svg+xml,${encodeURIComponent(svg)}`
  } catch {
    if (!cancelled) invitationQrError.value = true
  }
})

async function copyInvitation() {
  if (!invitationPayload.value) return
  try {
    await navigator.clipboard.writeText(invitationPayload.value)
    copyStatus.value = 'Invitation copied.'
  } catch {
    copyStatus.value = 'Could not copy invitation.'
  }
}

async function shareInvitation() {
  if (!invitationPayload.value) return
  const result = await shareTextOrCopy(t('SoniMesh lab invitation'), invitationPayload.value)
  if (result === 'shared') copyStatus.value = 'Invitation shared.'
  else if (result === 'copied') copyStatus.value = 'Sharing is unavailable; invitation copied instead.'
  else if (result === 'failed') copyStatus.value = 'Could not share the invitation. Select the payload below instead.'
}

function labEvidenceText() {
  const { metrics, events = [], signal } = props.lab
  if (!metrics && !signal && events.length === 0 && !props.lab.mediaPort && !props.lab.controlPort) return null
  const lines = [
    'SoniMesh paired audio lab',
    `Status: ${props.lab.status}`,
    `Session: ${props.lab.sessionActive ? 'active' : 'last reported'}`,
  ]
  if (props.lab.settings) {
    lines.push(`Listener settings: ${props.lab.settings.startupBufferMs} ms startup buffer; ${props.lab.settings.adaptive ? 'adaptive' : 'fixed'} playout`)
  }
  if (props.lab.mediaPort || props.lab.controlPort) {
    lines.push(`Listener ports: control TCP ${props.lab.controlPort ?? 'assigning'}; media UDP ${props.lab.mediaPort ?? 'assigning'}`)
  }
  if (props.lab.running && props.lab.volume != null && props.lab.muted != null) {
    lines.push(`Receiver controls (current): volume ${props.lab.volume}%; mute ${props.lab.muted ? 'on' : 'off'}`)
  }
  if (signal && props.lab.sessionActive) {
    lines.push(`Last decoded interval${props.lab.signalStale ? ' (stale)' : ''}: ${signal.decoded} frames${signal.peak === null ? '; no peak' : `; peak ${signal.peak.toFixed(6)}`} (before output gain; excludes concealment)`)
  }
  if (metrics) {
    lines.push(`Accepted packets: ${metrics.packets}`)
    lines.push(`Packets rejected: ${metrics.rejected}`)
    lines.push(`Decoded frames: ${metrics.decoded}`)
    lines.push(`Decoded peak: ${metrics.peak}`)
    lines.push(`Concealed frames: ${metrics.plc}`)
    lines.push(`Decode errors: ${metrics.decodeErrors}`)
    lines.push(`Buffered frames: ${metrics.buffered}`)
    lines.push(`Output: ${metrics.output}`)
    if (metrics.media) lines.push(`Media arrival: ${metrics.media}`)
    if (metrics.late != null) lines.push(`Late packets: ${metrics.late}`)
    if (metrics.resyncDropped != null) lines.push(`Frames dropped on resync: ${metrics.resyncDropped}`)
    if (metrics.playout) lines.push(`Playout mode: ${metrics.playout}`)
    if (metrics.adaptive) {
      lines.push(`Adaptive target: ${metrics.adaptive.target} frames (${metrics.adaptive.min}-${metrics.adaptive.max})`)
      lines.push(`Adaptive jitter: ${metrics.adaptive.jitterMs} ms`)
      lines.push(`Gated ticks: ${metrics.adaptive.gated}`)
      lines.push(`Forced playouts: ${metrics.adaptive.forced}`)
      lines.push(`Stream resets: ${metrics.adaptive.resets}`)
    }
  }
  if (events.length) lines.push('Recent listener events:', ...events.map((event) => `- ${event}`))
  lines.push('These controlled-lab observations do not confirm audible playback.')
  return lines.join('\n')
}

async function copyLabEvidence() {
  const text = labEvidenceText()
  if (!text) return
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable')
    await navigator.clipboard.writeText(text)
    evidenceStatus.value = 'Session evidence copied.'
  } catch {
    evidenceStatus.value = 'Could not copy session evidence. Select the visible metrics instead.'
  }
}

function downloadLabEvidence() {
  const text = labEvidenceText()
  if (!text) return

  const createObjectUrl = URL.createObjectURL
  if (typeof createObjectUrl !== 'function') {
    evidenceStatus.value = 'Downloads are unavailable. Copy or share the session evidence instead.'
    return
  }

  let url: string | null = null
  try {
    url = createObjectUrl.call(URL, new Blob([text], { type: 'text/plain;charset=utf-8' }))
    const link = document.createElement('a')
    link.href = url
    link.download = 'sonimesh-lab-session-evidence.txt'
    link.click()
    evidenceStatus.value = 'Session evidence downloaded.'
  } catch {
    evidenceStatus.value = 'Could not download session evidence. Copy or share it instead.'
  } finally {
    if (url) URL.revokeObjectURL(url)
  }
}

async function shareLabEvidence() {
  const text = labEvidenceText()
  if (!text) return
  const result = await shareTextOrCopy(t('SoniMesh session evidence'), text)
  if (result === 'shared') evidenceStatus.value = 'Session evidence shared.'
  else if (result === 'copied') evidenceStatus.value = 'System sharing is unavailable; session evidence copied instead.'
  else if (result === 'failed') evidenceStatus.value = 'Could not share session evidence. Select the visible metrics instead.'
}

async function shareTextOrCopy(title: string, text: string): Promise<'shared' | 'copied' | 'cancelled' | 'failed'> {
  if (navigator.share) {
    try {
      await navigator.share({ title, text })
      return 'shared'
    } catch (error) {
      if (error instanceof DOMException && error.name === 'AbortError') return 'cancelled'
    }
  }
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable')
    await navigator.clipboard.writeText(text)
    return 'copied'
  } catch {
    return 'failed'
  }
}

const selectedOutputId = computed(() => outputChoice.value ?? props.lab.outputId ?? '')
const selectedOutputLabel = computed(() => {
  if (!props.lab.outputId) return t('system default')
  return props.devices.find((device) => device.id === props.lab.outputId)?.label ?? t('previously selected output')
})
const outputSwitchPending = computed(() => props.lab.outputSwitch?.status === 'pending')
const mediaArrivalHint = computed(() => {
  if (!props.lab.sessionActive) return ''
  if (props.lab.metrics?.media === 'waiting') {
    return 'Waiting for Android media. Apply the current invitation in the Android lab.'
  }
  if (props.lab.metrics?.media === 'interrupted') {
    return 'No recent Android media. Check capture status and the UDP address, then restart capture if needed.'
  }
  return ''
})
const outputSwitchMessage = computed(() => {
  switch (props.lab.outputSwitch?.status) {
    case 'pending': return 'Switching output…'
    case 'applied': return 'Output switched.'
    case 'restored': return 'The previous output was restored.'
    case 'unavailable': return 'The requested output is unavailable; the listener kept the current output.'
    case 'recovering': return 'The listener is recovering the selected output.'
    case 'busy': return 'The listener is busy with another output change.'
    case 'stale': return 'The output change ended with the media session.'
    case 'inactive': return 'The media session ended before the output change completed.'
    default: return ''
  }
})

function applyOutput() {
  emit('switchOutput', selectedOutputId.value || null)
  outputChoice.value = undefined
}
</script>

<template>
  <section class="panel utility-panel lab-panel" aria-labelledby="lab-heading">
    <div class="panel-heading">
      <div>
        <p class="eyebrow">{{ t("Controlled network experiment") }}</p>
        <h2 id="lab-heading">{{ t("Paired audio lab") }}</h2>
        <p class="preview-note">{{ t("Runs the public test listener. This is not production pairing or the product receiver.") }}</p>
      </div>
    </div>

    <template v-if="available">
      <template v-if="!lab.running">
        <label class="field-label" for="lab-host">{{ t("Invitation IPv4 address") }}</label>
        <input id="lab-host" v-model="host" class="device-select" inputmode="decimal" autocomplete="off" :disabled="busy" />
        <div class="lab-host-tools">
          <button class="secondary-action" type="button" :disabled="busy || localHostsBusy" @click="emit('refreshHosts')">{{ t(localHostsBusy ? 'Finding addresses…' : 'Find desktop addresses') }}</button>
          <select v-if="localHosts.length" class="device-select" :aria-label="t('Available desktop IPv4 addresses')" :disabled="busy || localHostsBusy" @change="host = ($event.target as HTMLSelectElement).value">
            <option value="">{{ t("Choose a detected address") }}</option>
            <option v-for="address in localHosts" :key="address" :value="address">{{ address }}</option>
          </select>
        </div>
        <p v-if="localHostsError" class="preview-note" role="status">{{ t(localHostsError) }}</p>
        <p v-else-if="localHosts.length" class="preview-note">{{ t("Choose the address reachable from the phone. Use 127.0.0.1 with ADB reverse for emulator tests; detected addresses are candidates, not a connectivity check.") }}</p>
        <p v-else class="preview-note">{{ t("Use 127.0.0.1 with ADB reverse; for a controlled LAN test, enter a desktop address reachable from the phone.") }}</p>

        <div class="lab-fields">
          <label class="field-label" for="lab-control-port">{{ t("Control TCP port") }}</label>
          <input id="lab-control-port" v-model.number="controlPort" class="device-select" type="number" min="0" max="65535" :disabled="busy" />
          <label class="field-label" for="lab-media-port">{{ t("Media UDP port") }}</label>
          <input id="lab-media-port" v-model.number="mediaPort" class="device-select" type="number" min="0" max="65535" :disabled="busy" />
          <label class="field-label" for="lab-buffer">{{ t("Startup buffer") }}</label>
          <select id="lab-buffer" v-model.number="startupBufferMs" class="device-select" :disabled="busy">
            <option v-for="value in [0, 20, 40, 60, 80, 100, 120]" :key="value" :value="value">{{ t(value) }} ms</option>
          </select>
          <label class="field-label" for="lab-playout">{{ t("Playout") }}</label>
          <select id="lab-playout" v-model="adaptive" class="device-select" :disabled="busy">
            <option :value="false">{{ t("Fixed") }}</option>
            <option :value="true">{{ t("Adaptive (experimental)") }}</option>
          </select>
        </div>
        <p v-if="mediaPort === 0 || controlPort === 0" class="preview-note">{{ t("A port set to 0 is assigned automatically by Windows; the running listener shows the selected port.") }}</p>
        <label class="field-label" for="lab-initial-volume">{{ t("Starting receiver volume: {p0}%", { p0: initialVolume }) }}</label>
        <input id="lab-initial-volume" v-model.number="initialVolume" type="range" min="0" max="100" :disabled="busy" />
        <button class="secondary-action" type="button" :disabled="busy || !canStart" @click="emit('start', { host: host.trim(), startupBufferMs, adaptive, mediaPort, controlPort, initialVolume })">{{ t("Start lab listener") }}</button>
        <p v-if="hostValidationMessage || !validPort(mediaPort) || !validPort(controlPort)" class="command-error" role="alert">
          {{ t(hostValidationMessage || 'Enter ports from 0 to 65535.') }}
        </p>
      </template>

      <template v-else>
        <p class="output-status-line" role="status">{{ t(lab.status) }}</p>
        <dl class="lab-listener-ports" :aria-label="t('Running listener ports')">
          <div><dt>{{ t("Control TCP port") }}</dt><dd>{{ lab.controlPort ?? t('Assigning…') }}</dd></div>
          <div><dt>{{ t("Media UDP port") }}</dt><dd>{{ lab.mediaPort ?? t('Assigning…') }}</dd></div>
        </dl>
        <p v-if="lab.settings" class="preview-note">{{ t("{p0} ms startup buffer · {p1} playout · output {p2}", { p0: lab.settings.startupBufferMs, p1: t(lab.settings.adaptive ? 'adaptive' : 'fixed'), p2: lab.running ? selectedOutputLabel : t('inactive') }) }}</p>
        <p v-if="lab.sessionActive" class="preview-note">{{ t("A paired media session is active.") }}</p>
        <div v-if="lab.sessionActive" class="lab-output-control">
          <label class="field-label" for="lab-output">{{ t("Playback output") }}</label>
          <select id="lab-output" class="device-select" :value="selectedOutputId" :disabled="busy || outputSwitchPending" @change="outputChoice = ($event.target as HTMLSelectElement).value">
            <option value="">{{ t("System default output") }}</option>
            <option v-for="device in devices" :key="device.id" :value="device.id">{{ device.isDefault ? t('{device} (default)', { device: device.label }) : device.label }}</option>
          </select>
          <button class="secondary-action" type="button" :disabled="busy || outputSwitchPending" @click="applyOutput">{{ t("Apply output") }}</button>
          <p v-if="outputSwitchMessage" class="preview-note" role="status">{{ t(outputSwitchMessage) }}</p>
        </div>
        <label v-if="lab.settings" class="field-label" for="lab-running-buffer">{{ t("Startup buffer for next playout: {p0} ms", { p0: lab.settings.startupBufferMs }) }}</label>
        <select v-if="lab.settings" id="lab-running-buffer" class="device-select" :value="lab.settings.startupBufferMs" :disabled="busy" @change="emit('control', null, null, Number(($event.target as HTMLSelectElement).value))">
          <option v-for="value in [0, 20, 40, 60, 80, 100, 120]" :key="value" :value="value">{{ t(value) }} ms</option>
        </select>
        <p v-if="lab.settings" class="preview-note">{{ t("Changes apply when the listener next starts or recovers playout; they do not retime audio already handed to the output.") }}</p>
        <label v-if="lab.volume != null" class="field-label" for="lab-volume">{{ t("Receiver volume: {p0}%", { p0: lab.volume }) }}</label>
        <input v-if="lab.volume != null" id="lab-volume" type="range" min="0" max="100" :value="lab.volume" :disabled="busy || !lab.sessionActive" @change="emit('control', Number(($event.target as HTMLInputElement).value), null)" />
        <button v-if="lab.muted != null" class="secondary-action" type="button" :disabled="busy || !lab.sessionActive" :aria-pressed="lab.muted" @click="emit('control', null, !lab.muted)">{{ t(lab.muted ? 'Unmute lab output' : 'Mute lab output') }}</button>
        <button class="secondary-action" type="button" :disabled="busy" @click="emit('stop')">{{ t("Stop lab listener") }}</button>
      </template>

      <div v-if="lab.metrics || lab.events?.length || (lab.sessionActive && lab.signal) || lab.mediaPort != null || lab.controlPort != null" class="lab-session-evidence">
        <p class="field-label">{{ t(lab.sessionActive ? 'Current session observations' : 'Last session observations') }}</p>
        <dl v-if="lab.metrics" class="lab-metrics" :aria-label="t('Lab session metrics')">
          <div><dt>{{ t("Accepted packets") }}</dt><dd>{{ lab.metrics.packets }}</dd></div>
          <div v-if="lab.metrics.media"><dt>{{ t("Media arrival") }}</dt><dd>{{ t(lab.metrics.media === 'waiting' ? 'Waiting for first packet' : lab.metrics.media === 'receiving' ? 'Receiving packets' : 'No recent packets') }}</dd></div>
          <div><dt>{{ t("Rejected") }}</dt><dd>{{ lab.metrics.rejected }}</dd></div>
          <div v-if="lab.metrics.late != null"><dt>{{ t("Late") }}</dt><dd>{{ lab.metrics.late }}</dd></div>
          <div v-if="lab.metrics.resyncDropped != null"><dt>{{ t("Resync drops") }}</dt><dd>{{ lab.metrics.resyncDropped }}</dd></div>
          <div><dt>{{ t("Decoded frames") }}</dt><dd>{{ lab.metrics.decoded }}</dd></div>
          <div><dt>{{ t("Concealed frames") }}</dt><dd>{{ lab.metrics.plc }}</dd></div>
          <div><dt>{{ t("Decode errors") }}</dt><dd>{{ lab.metrics.decodeErrors }}</dd></div>
          <div><dt>{{ t("Buffered frames") }}</dt><dd>{{ lab.metrics.buffered }}</dd></div>
          <div><dt>{{ t("Output") }}</dt><dd>{{ t(lab.metrics.output === 'active' ? 'Active' : lab.metrics.output === 'recovering' ? 'Recovering' : lab.metrics.output === 'stopped' ? 'Stopped' : 'Software check') }}</dd></div>
          <div v-if="lab.metrics.playout"><dt>{{ t("Playout") }}</dt><dd>{{ t(lab.metrics.playout === 'adaptive' ? 'Adaptive (experimental)' : 'Fixed') }}</dd></div>
          <div v-if="lab.metrics.adaptive"><dt>{{ t("Adaptive target") }}</dt><dd>{{ lab.metrics.adaptive.target ? t('{target} frames ({min}–{max})', { target: lab.metrics.adaptive.target, min: lab.metrics.adaptive.min, max: lab.metrics.adaptive.max }) : t('Awaiting packet for this epoch') }}</dd></div>
          <div v-if="lab.metrics.adaptive"><dt>{{ t("Arrival jitter") }}</dt><dd>{{ lab.metrics.adaptive.jitterMs }} ms</dd></div>
        </dl>
        <p v-if="mediaArrivalHint" class="preview-note" role="status">{{ t(mediaArrivalHint) }}</p>
        <p v-if="lab.metrics" class="preview-note">{{ t(lab.sessionActive ? 'Counts are cumulative for this session. Media arrival covers the last two seconds; decoded peak and packet counts do not confirm audible playback.' : 'Last reported counts are retained after the listener stopped; they may precede its final output. They do not confirm audible playback.') }}</p>
        <p v-if="lab.signal" class="preview-note" role="status">{{ t(lab.signalStale ? 'Last decoded signal (stale): {frames} frames · peak {peak}' : 'Decoded signal: {frames} frames · peak {peak}', { frames: lab.signal.decoded, peak: lab.signal.peak == null ? '—' : percent(lab.signal.peak * 100) }) }}</p>
        <button v-if="labEvidenceText()" class="secondary-action" type="button" :disabled="busy" @click="copyLabEvidence">{{ t("Copy session evidence") }}</button>
        <button v-if="labEvidenceText()" class="secondary-action" type="button" :disabled="busy" @click="shareLabEvidence">{{ t("Share session evidence") }}</button>
        <button v-if="labEvidenceText()" class="secondary-action" type="button" :disabled="busy" @click="downloadLabEvidence"><Download :size="16" aria-hidden="true" />{{ t("Download session evidence") }}</button>
        <p v-if="evidenceStatus" role="status">{{ t(evidenceStatus) }}</p>
        <div v-if="lab.events?.length" class="lab-events-block">
          <p class="field-label">{{ t("Recent listener events") }}</p>
          <ol class="lab-events">
            <li v-for="(event, index) in lab.events" :key="`${index}-${event}`"><code>{{ event }}</code></li>
          </ol>
        </div>
      </div>

      <label v-if="lab.invitation" class="field-label" for="lab-invitation">{{ t("Test invitation") }}</label>
      <div v-if="lab.invitation" class="lab-invitation-row">
        <textarea id="lab-invitation" class="device-select" rows="2" readonly :value="invitationPayload ?? ''" />
        <button class="secondary-action" type="button" :disabled="busy || !invitationPayload" @click="copyInvitation">{{ t("Copy invitation") }}</button>
        <button class="secondary-action" type="button" :disabled="busy || !invitationPayload" @click="shareInvitation">{{ t("Share invitation") }}</button>
      </div>
      <img v-if="invitationQr" class="lab-invitation-qr" :src="invitationQr" :alt="t('QR code for the public lab invitation')" />
      <p v-if="invitationQrError" class="command-error" role="alert">{{ t("Could not display the QR code. Copy the invitation below instead.") }}</p>
      <p v-if="lab.invitation && !invitationPayload" class="preview-note">{{ t("Waiting for the listener to confirm its UDP port before the invitation can be used.") }}</p>
      <p v-if="copyStatus" role="status">{{ t(copyStatus) }}</p>
      <p class="preview-note">{{ t("Only use this fixed public test credential on a controlled network. This listener is a lab fixture.") }}</p>
    </template>
    <p v-else class="preview-note">{{ t("The desktop shell does not include the lab listener in this build.") }}</p>
  </section>
</template>
