<script setup lang="ts">
import { t, number, percent } from '../i18n'
import LanguagePicker from '../components/LanguagePicker.vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import QRCode from 'qrcode'
import { validateUnicastIpv4 } from '../ipv4'
import BluetoothProbe from './BluetoothProbe.vue'

interface OutputDevice {
  id?: string
  label: string
  sampleRateHz: number | null
  channels: number | null
  isDefault: boolean
}

declare global {
  interface Window {
    __TAURI__?: { core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> } }
  }
}

const devices = ref<OutputDevice[]>([])
const deviceLabels = computed(() => devices.value.map((device, index) => {
  const matches = devices.value.flatMap((candidate, candidateIndex) => candidate.label === device.label ? [candidateIndex] : [])
  if (matches.length < 2) return device.label
  matches.sort((left, right) => {
    const leftId = devices.value[left].id ?? ''
    const rightId = devices.value[right].id ?? ''
    return leftId < rightId ? -1 : leftId > rightId ? 1 : left - right
  })
  return `${device.label} (${matches.indexOf(index) + 1})`
}))
const busy = ref(false)
const error = ref<string | null>(null)
const loaded = ref(false)
const generation = ref(0)
const playing = ref<number | null>(null)
const message = ref<string | null>(null)
interface LabMetrics {
  packets: string; rejected: string; decoded: string; peak: string
  plc: string; decodeErrors: string; buffered: string; output: 'active' | 'recovering' | 'software-check' | 'stopped'
  late: string | null; resyncDropped: string | null
  media?: 'waiting' | 'receiving' | 'interrupted' | null
  playout: 'fixed' | 'adaptive' | null
  adaptive: { target: number; min: number; max: number; jitterMs: number; gated: string; forced: string; resets: string } | null
}
interface LabSnapshot { running: boolean; sessionActive: boolean; status: string; invitation: string | null; events?: string[]; metrics: LabMetrics | null; signal?: { decoded: number; peak: number | null } | null; signalStale?: boolean; volume: number | null; muted: boolean | null; mediaPort?: number | null; controlPort?: number | null; settings?: { startupBufferMs: number; adaptive: boolean } | null; outputId?: string | null; outputSwitch?: { id: string; status: string } | null }
const lab = ref<LabSnapshot>({ running: false, sessionActive: false, status: 'Checking listener…', invitation: null, metrics: null, volume: null, muted: null })
const invitationQr = ref<string | null>(null)
const invitationQrError = ref(false)
const invitationCopyMessage = ref<string | null>(null)
const DIRECT_PORT_KEY = 'sonimesh.outputProbe.directPort'
const RELAY_PORT_KEY = 'sonimesh.outputProbe.relayPort'
function savedDirectPort(): boolean {
  try { return sessionStorage.getItem(DIRECT_PORT_KEY) !== 'false' } catch { return true }
}
const includeDirectPort = ref(savedDirectPort())
const relayPort = ref((() => {
  try { return sessionStorage.getItem(RELAY_PORT_KEY) ?? '' } catch { return '' }
})())
const relayPortValid = computed(() => relayPort.value === '' ||
  (/^\d{1,5}$/.test(relayPort.value) && Number(relayPort.value) >= 1 && Number(relayPort.value) <= 65535))
function rememberRelayPort() {
  try { sessionStorage.setItem(RELAY_PORT_KEY, relayPort.value) } catch { /* Optional window storage. */ }
}
function rememberDirectPort() {
  try { sessionStorage.setItem(DIRECT_PORT_KEY, String(includeDirectPort.value)) } catch { /* Optional window storage. */ }
}
function resetDirectPort() {
  includeDirectPort.value = true
  relayPort.value = ''
  try {
    sessionStorage.removeItem(DIRECT_PORT_KEY)
    sessionStorage.removeItem(RELAY_PORT_KEY)
  } catch { /* Optional window storage. */ }
}
const displayedInvitation = computed(() => {
  const invitation = lab.value.invitation
  if (!invitation) return null
  if (includeDirectPort.value && lab.value.running && lab.value.mediaPort === null) return null
  if (includeDirectPort.value && lab.value.running && lab.value.mediaPort != null) {
    return `SONIMESH-LAB1:${lab.value.mediaPort}:${invitation}`
  }
  if (!includeDirectPort.value && relayPort.value !== '') {
    return relayPortValid.value ? `SONIMESH-LAB1:${Number(relayPort.value)}:${invitation}` : null
  }
  return invitation
})
watch(displayedInvitation, async (invitation, _previous, onCleanup) => {
  let cancelled = false
  onCleanup(() => { cancelled = true })
  invitationQr.value = null
  invitationQrError.value = false
  invitationCopyMessage.value = null
  if (!invitation) return
  try {
    const svg = await QRCode.toString(invitation.toUpperCase(), { type: 'svg', errorCorrectionLevel: 'M', margin: 4 })
    if (!cancelled) invitationQr.value = `data:image/svg+xml,${encodeURIComponent(svg)}`
  } catch {
    if (!cancelled) invitationQrError.value = true
  }
})

async function copyInvitation() {
  const invitation = displayedInvitation.value
  if (!invitation) return
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable')
    await navigator.clipboard.writeText(invitation)
    invitationCopyMessage.value = 'Invitation copied.'
  } catch {
    invitationCopyMessage.value = 'Could not copy the invitation. Select the payload below instead.'
  }
}

async function shareInvitation() {
  const invitation = displayedInvitation.value
  if (!invitation) return
  if (navigator.share) {
    try {
      await navigator.share({ title: t('SoniMesh lab invitation'), text: invitation })
      invitationCopyMessage.value = 'Invitation shared.'
      return
    } catch (cause) {
      if (cause instanceof DOMException && cause.name === 'AbortError') return
    }
  }
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable')
    await navigator.clipboard.writeText(invitation)
    invitationCopyMessage.value = 'System sharing is unavailable; invitation copied instead.'
  } catch {
    invitationCopyMessage.value = 'Could not share the invitation. Select the payload below instead.'
  }
}

function evidenceValue(value: unknown): string {
  const text = value == null ? '-' : String(value)
  return text.length <= 80 ? text : `${text.slice(0, 77)}...`
}

/** Share of played frames the receiver concealed, truncated to 0.1%; empty until frames exist. */
const concealedShare = computed(() => {
  const metrics = lab.value.metrics
  if (!metrics || !/^\d+$/.test(metrics.plc) || !/^\d+$/.test(metrics.decoded)) return null
  const concealed = BigInt(metrics.plc)
  const total = concealed + BigInt(metrics.decoded)
  if (total === 0n) return null
  const perMille = concealed * 1000n / total
  const tenths = perMille >= 10n ? (perMille / 10n).toString() : '0'
  return `${tenths}.${perMille % 10n}% (${metrics.plc} of ${total})`
})

const concealedShareLabel = computed(() => {
  const metrics = lab.value.metrics
  if (!concealedShare.value || !metrics) return null
  const count = BigInt(metrics.plc)
  const total = count + BigInt(metrics.decoded)
  return t('{share} ({count} of {total})', {
    share: number(Number(count * 1000n / total) / 1000, { style: 'percent', minimumFractionDigits: 1, maximumFractionDigits: 1 }),
    count: number(count), total: number(total),
  })
})

function reportedLabel(message: string, previous: boolean) {
  const value = t(message)
  return previous ? t('Last reported: {value}', { value }) : value
}

const LAB_SETTINGS_KEY = 'sonimesh.outputProbe.labSettings'
const LAB_OUTPUT_ID_KEY = 'sonimesh.outputProbe.outputId'
const startupBufferChoices = [0, 20, 40, 60, 80, 100, 120]

function storedLabOutputId() {
  try { return sessionStorage.getItem(LAB_OUTPUT_ID_KEY) || null } catch { return null }
}

let rememberedLabOutputId = storedLabOutputId()

function rememberLabOutputId(id: string | null) {
  rememberedLabOutputId = id
  try {
    if (id) sessionStorage.setItem(LAB_OUTPUT_ID_KEY, id)
    else sessionStorage.removeItem(LAB_OUTPUT_ID_KEY)
  } catch {
    // The output selection remains usable without session storage.
  }
}

function onLabOutputChange() {
  if (lab.value.running) return
  const index = labOutput.value === '' || labOutput.value === 'unavailable' ? -1 : Number(labOutput.value)
  rememberLabOutputId(devices.value[index]?.id ?? null)
}

interface StoredLabSettings {
  labHost?: string
  androidHost?: string
  labOutput?: string
  labOutputDevice?: { label: string; sampleRateHz: number; channels: number }
  startupBufferMs?: number
  adaptive?: boolean
  autoStart?: boolean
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
      labHost: typeof parsed.labHost === 'string' && parsed.labHost.length <= 64 ? parsed.labHost : undefined,
      androidHost: typeof parsed.androidHost === 'string' && parsed.androidHost.length <= 64 ? parsed.androidHost : undefined,
      labOutput: parsed.labOutput === '' || parsed.labOutput === 'unavailable' || (typeof parsed.labOutput === 'string' && /^\d+$/.test(parsed.labOutput)) ? parsed.labOutput as string : undefined,
      labOutputDevice: parsed.labOutputDevice && typeof parsed.labOutputDevice === 'object' &&
        typeof (parsed.labOutputDevice as Record<string, unknown>).label === 'string' &&
        typeof (parsed.labOutputDevice as Record<string, unknown>).sampleRateHz === 'number' &&
        typeof (parsed.labOutputDevice as Record<string, unknown>).channels === 'number'
        ? parsed.labOutputDevice as StoredLabSettings['labOutputDevice'] : undefined,
      startupBufferMs: typeof parsed.startupBufferMs === 'number' && startupBufferChoices.includes(parsed.startupBufferMs) ? parsed.startupBufferMs : undefined,
      adaptive: typeof parsed.adaptive === 'boolean' ? parsed.adaptive : undefined,
      autoStart: parsed.autoStart === true ? true : undefined,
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
    // Browser storage is a convenience; the probe remains usable when unavailable.
  }
}

function clearLabSettings() {
  rememberLabOutputId(null)
  try {
    localStorage.removeItem(LAB_SETTINGS_KEY)
  } catch {
    // Browser storage is a convenience; resetting the visible fields still works.
  }
  labHost.value = '127.0.0.1'
  androidHost.value = ''
  labOutput.value = ''
  labOutputDevice.value = null
  startupBufferMs.value = 60
  adaptive.value = false
  autoStart.value = false
  mediaPort.value = '39093'
  controlPort.value = '47610'
  initialVolume.value = 100
  invalidateHostSuggestion()
}

const storedLabSettings = readLabSettings()
const labOutputDevice = ref(storedLabSettings.labOutput === '' ? null : storedLabSettings.labOutputDevice ?? null)

const labEvidenceMessage = ref<string | null>(null)

function labEvidenceText(): string | null {
  const metrics = lab.value.metrics
  const events = lab.value.events ?? []
  const signal = lab.value.sessionActive ? lab.value.signal : null
  if (!metrics && !signal && events.length === 0) return null
  const lines = [
    'SoniMesh paired audio lab',
    `Status: ${evidenceValue(lab.value.status)}`,
    `Session: ${lab.value.sessionActive ? 'active' : 'last reported'}`,
  ]
  if (lab.value.settings) {
    lines.push(`Listener settings: ${lab.value.settings.startupBufferMs} ms startup buffer; ${lab.value.settings.adaptive ? 'adaptive' : 'fixed'} playout`)
  }
  if (lab.value.running && lab.value.volume != null && lab.value.muted != null) {
    lines.push(`Receiver controls (current): volume ${lab.value.volume}%; mute ${lab.value.muted ? 'on' : 'off'}`)
  }
  if (signal) {
    lines.push(`Last decoded interval${lab.value.signalStale ? ' (stale: no update for at least 3 seconds)' : ''}: ${signal.decoded} frames${signal.peak === null ? '; no peak' : `; peak ${signal.peak.toFixed(6)}`} (before output gain; excludes concealment)`)
  }
  if (metrics) {
    lines.push(`Accepted packets: ${evidenceValue(metrics.packets)}`)
    lines.push(`Packets rejected: ${evidenceValue(metrics.rejected)}`)
    lines.push(`Decoded frames: ${evidenceValue(metrics.decoded)}`)
    lines.push(`Decoded peak: ${evidenceValue(metrics.peak)}`)
    lines.push(`Concealed frames: ${evidenceValue(metrics.plc)}`)
    if (concealedShare.value) lines.push(`Concealed share of decoded and concealed frames: ${concealedShare.value}`)
    lines.push(`Decode errors: ${evidenceValue(metrics.decodeErrors)}`)
    lines.push(`Buffered frames: ${evidenceValue(metrics.buffered)}`)
    lines.push(`Output: ${evidenceValue(metrics.output)}`)
    if (metrics.media) lines.push(`Media arrival: ${evidenceValue(metrics.media)}`)
    if (metrics.late != null) lines.push(`Late packets: ${evidenceValue(metrics.late)}`)
    if (metrics.resyncDropped != null) lines.push(`Frames dropped on resync: ${evidenceValue(metrics.resyncDropped)}`)
    if (metrics.playout) lines.push(`Playout mode: ${evidenceValue(metrics.playout)}`)
    if (metrics.adaptive) {
      lines.push(`Adaptive target: ${evidenceValue(metrics.adaptive.target)}`)
      lines.push(`Adaptive jitter: ${evidenceValue(metrics.adaptive.jitterMs)} ms`)
      lines.push(`Gated ticks: ${evidenceValue(metrics.adaptive.gated)}`)
      lines.push(`Forced playouts: ${evidenceValue(metrics.adaptive.forced)}`)
      lines.push(`Stream resets: ${evidenceValue(metrics.adaptive.resets)}`)
    }
  }
  if (events.length) {
    lines.push('Recent listener events:')
    for (const event of events) lines.push(`- ${evidenceValue(event)}`)
  }
  return lines.join('\n')
}

async function copyLabEvidence() {
  const text = labEvidenceText()
  if (!text) return
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable')
    await navigator.clipboard.writeText(text)
    labEvidenceMessage.value = 'Session evidence copied.'
  } catch {
    labEvidenceMessage.value = 'Could not copy session evidence. Select the visible metrics instead.'
  }
}

async function shareLabEvidence() {
  const text = labEvidenceText()
  if (!text) return
  if (navigator.share) {
    try {
      await navigator.share({ title: t('SoniMesh session evidence'), text })
      labEvidenceMessage.value = 'Session evidence shared.'
      return
    } catch (cause) {
      if (cause instanceof DOMException && cause.name === 'AbortError') return
    }
  }
  try {
    if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable')
    await navigator.clipboard.writeText(text)
    labEvidenceMessage.value = 'System sharing is unavailable; session evidence copied instead.'
  } catch {
    labEvidenceMessage.value = 'Could not share session evidence. Select the visible metrics instead.'
  }
}
const labHost = ref(storedLabSettings.labHost ?? '127.0.0.1')
const androidHost = ref(storedLabSettings.androidHost ?? '')
const suggestedHost = ref<string | null>(null)
const suggestError = ref<string | null>(null)
const suggestBusy = ref(false)
const labOutput = ref(storedLabSettings.labOutput ?? '')
const startupBufferMs = ref(storedLabSettings.startupBufferMs ?? 60)
const adaptive = ref(storedLabSettings.adaptive ?? false)
const autoStart = ref(storedLabSettings.autoStart === true)
const mediaPort = ref(String(storedLabSettings.mediaPort ?? 39093))
const mediaPortValid = computed(() => /^\d{1,5}$/.test(mediaPort.value) && Number(mediaPort.value) <= 65535)
const controlPort = ref(String(storedLabSettings.controlPort ?? 47610))
const initialVolume = ref(storedLabSettings.initialVolume ?? 100)
const controlPortValid = computed(() => /^\d{1,5}$/.test(controlPort.value) && Number(controlPort.value) <= 65535)
const labHostError = computed(() => validateUnicastIpv4(labHost.value))
const labHostValid = computed(() => labHostError.value === null)
const labHostValidationMessage = computed(() => {
  if (labHostError.value === 'invalid') return 'Enter a valid IPv4 address.'
  if (labHostError.value === 'not-unicast') return 'Enter a unicast IPv4 address.'
  return ''
})
const labBusy = ref(true)
let labKnown = false
const restoredLab = ref(false)
const labError = ref<string | null>(null)
const switchError = ref<string | null>(null)
const switchBusy = ref(false)
const currentOutputLabel = computed(() => {
  if (lab.value.outputId == null) return t('System default output')
  const matches = devices.value.flatMap((device, index) => device.id === lab.value.outputId ? [index] : [])
  return matches.length === 1 ? deviceLabels.value[matches[0]] : t('Selected output unavailable in current list')
})
const switchMessage = computed(() => {
  switch (lab.value.outputSwitch?.status) {
    case 'pending': return 'Switching output…'
    case 'applied': return 'Output switched.'
    case 'unavailable': return 'Could not inspect the requested output; the current output remains active.'
    case 'restored': return 'Could not start the requested output; the previous output was restored.'
    case 'recovering': return 'Could not start the requested output; output recovery is in progress.'
    case 'stale': case 'inactive': return 'The session ended before the switch completed.'
    case 'busy': return 'Output is busy. Try again.'
    default: return null
  }
})
const controlError = ref<string | null>(null)
const controlBusy = ref(false)
const volumeSelection = ref<number | null>(null)
watch(() => lab.value.running, (running) => { if (!running) volumeSelection.value = null })
let timer: ReturnType<typeof setTimeout> | undefined
let disposed = false
let labRequest = 0
let reconciling = false
let controlRequest = 0
let controlTimer: ReturnType<typeof setTimeout> | undefined
let pendingControl: { volume: number | null; muted: boolean | null; startupBufferMs: number | null; sent: boolean } | null = null
let suggestRequest = 0
let autoStartPending = false

watch([labHost, androidHost, labOutput, startupBufferMs, adaptive, autoStart, mediaPort, controlPort, initialVolume], () => {
  if (labOutput.value === '') labOutputDevice.value = null
  const selected = !loaded.value || labOutput.value === '' || labOutput.value === 'unavailable'
    ? undefined
    : devices.value[Number(labOutput.value)]
  if (selected?.sampleRateHz != null && selected.channels != null) {
    labOutputDevice.value = {
      label: selected.label,
      sampleRateHz: selected.sampleRateHz,
      channels: selected.channels,
    }
  }
  writeLabSettings({
    labHost: labHost.value,
    androidHost: androidHost.value,
    labOutput: labOutput.value,
    labOutputDevice: labOutputDevice.value ?? undefined,
    startupBufferMs: startupBufferMs.value,
    adaptive: adaptive.value,
    autoStart: autoStart.value,
    mediaPort: mediaPortValid.value ? Number(mediaPort.value) : undefined,
    controlPort: controlPortValid.value ? Number(controlPort.value) : undefined,
    initialVolume: initialVolume.value,
  })
})

watch(labOutputDevice, (device) => {
  const settings = readLabSettings()
  writeLabSettings({ ...settings, labOutputDevice: device ?? undefined })
})

function clearControl() {
  controlRequest++
  clearTimeout(controlTimer)
  pendingControl = null
  controlBusy.value = false
}

function confirmControl(snapshot: LabSnapshot) {
  if (!snapshot.running) {
    clearControl()
    return
  }
  if (pendingControl?.sent &&
      (pendingControl.volume === null || pendingControl.volume === snapshot.volume) &&
      (pendingControl.muted === null || pendingControl.muted === snapshot.muted) &&
      (pendingControl.startupBufferMs === null || snapshot.settings?.startupBufferMs === pendingControl.startupBufferMs)) {
    if (pendingControl.volume !== null) initialVolume.value = pendingControl.volume
    clearControl()
  }
}

/** Sends a startup buffer to the running listener; it applies when playback next starts or recovers. */
function changeStartupBuffer() {
  if (lab.value.running) void controlLab(null, null, startupBufferMs.value)
}

function invalidateHostSuggestion() {
  suggestRequest++
  suggestBusy.value = false
  suggestedHost.value = null
  suggestError.value = null
}

async function suggestHost() {
  if (!window.__TAURI__ || suggestBusy.value) return
  const request = ++suggestRequest
  suggestBusy.value = true
  suggestedHost.value = null
  suggestError.value = null
  try {
    const result = await window.__TAURI__.core.invoke<string>('suggest_lab_host', { androidHost: androidHost.value.trim() })
    if (!disposed && request === suggestRequest) suggestedHost.value = result
  } catch (cause) {
    if (!disposed && request === suggestRequest) suggestError.value = typeof cause === 'string' ? cause : 'Could not suggest a desktop address.'
  } finally {
    if (!disposed && request === suggestRequest) suggestBusy.value = false
  }
}

const localHosts = ref<string[] | null>(null)
const localHostsBusy = ref(false)
const localHostsError = ref<string | null>(null)
async function listLocalHosts() {
  if (!window.__TAURI__ || localHostsBusy.value) return
  localHostsBusy.value = true
  localHosts.value = null
  localHostsError.value = null
  try {
    const addresses = await window.__TAURI__.core.invoke<string[]>('list_lab_hosts')
    if (!disposed) localHosts.value = addresses
  } catch (cause) {
    if (!disposed) localHostsError.value = typeof cause === 'string' ? cause : 'Could not list desktop addresses.'
  } finally {
    if (!disposed) localHostsBusy.value = false
  }
}

async function pollLab(retryUnknown = false) {
  const request = labRequest
  try {
    if (!window.__TAURI__) throw new Error('Desktop probe unavailable')
    const snapshot = await window.__TAURI__.core.invoke<LabSnapshot>('lab_status')
    if (disposed || request !== labRequest) return
    const wasRunning = lab.value.running
    const wasSessionActive = lab.value.sessionActive
    const wasSwitchPending = lab.value.outputSwitch?.status === 'pending'
    const hadMetrics = lab.value.metrics !== null
    lab.value = snapshot
    if (snapshot.outputSwitch?.status === 'applied') rememberLabOutputId(snapshot.outputId ?? null)
    if (!snapshot.running) resetDirectPort()
    if ((snapshot.sessionActive && !wasSessionActive) || (snapshot.metrics === null && hadMetrics)) {
      labEvidenceMessage.value = null
    }
    confirmControl(snapshot)
    labError.value = null
    if (reconciling) {
      reconciling = false
      labBusy.value = false
    }
    if (!labKnown) {
      labKnown = true
      restoredLab.value = snapshot.running
      labBusy.value = false
      if (snapshot.running) {
        rememberLabOutputId(snapshot.outputId ?? null)
        labOutput.value = snapshot.outputId == null ? '' : 'unavailable'
        // The buffer select also adjusts the running listener, so show its live value.
        if (snapshot.settings) startupBufferMs.value = snapshot.settings.startupBufferMs
      } else if (autoStart.value) {
        autoStartPending = true
      }
      void refresh()
    } else if (wasRunning && !snapshot.running) {
      restoredLab.value = false
      if (!loaded.value) void refresh()
    } else if (wasSwitchPending && snapshot.outputSwitch?.status !== 'pending' && !loaded.value) {
      void refresh()
    }
    if (!disposed && lab.value.running) timer = setTimeout(pollLab, 1000)
  } catch {
    if (!disposed && request === labRequest) {
      labError.value = 'Could not check the listener. Retrying…'
      if (retryUnknown || !labKnown || lab.value.running) timer = setTimeout(() => pollLab(retryUnknown), 1000)
    }
  }
}

async function switchLabOutput() {
  if (!window.__TAURI__ || switchBusy.value || busy.value || !lab.value.sessionActive || labOutput.value === 'unavailable') return
  switchBusy.value = true
  switchError.value = null
  const request = ++labRequest
  clearTimeout(timer)
  try {
    const snapshot = await window.__TAURI__.core.invoke<LabSnapshot>('switch_lab_output', {
      generation: generation.value,
      index: labOutput.value === '' ? null : Number(labOutput.value),
    })
    if (!disposed && request === labRequest) lab.value = snapshot
  } catch (cause) {
    if (!disposed && request === labRequest) switchError.value = typeof cause === 'string' ? cause : 'Could not request an output switch.'
  } finally {
    switchBusy.value = false
    if (!disposed && request === labRequest && lab.value.running) timer = setTimeout(pollLab, 1000)
  }
}

async function toggleLab() {
  if (labBusy.value || !window.__TAURI__ || (!lab.value.running && (playing.value !== null || busy.value || labOutput.value === 'unavailable' || !labHostValid.value || !mediaPortValid.value || !controlPortValid.value))) return
  labBusy.value = true
  labError.value = null
  clearControl()
  controlError.value = null
  const starting = !lab.value.running
  labRequest++
  clearTimeout(timer)
  try {
    lab.value = lab.value.running
      ? await window.__TAURI__.core.invoke<LabSnapshot>('stop_lab')
      : await window.__TAURI__.core.invoke<LabSnapshot>('start_lab', { host: labHost.value.trim(), generation: generation.value, index: labOutput.value === '' ? null : Number(labOutput.value), startupBufferMs: startupBufferMs.value, adaptive: adaptive.value, mediaPort: Number(mediaPort.value), controlPort: Number(controlPort.value), initialVolume: initialVolume.value })
    if (!lab.value.running) resetDirectPort()
    if (starting) labEvidenceMessage.value = null
    restoredLab.value = false
    if (!disposed && lab.value.running) timer = setTimeout(pollLab, 1000)
  } catch (cause) {
    reconciling = true
    await pollLab(true)
    if (!reconciling) labError.value = typeof cause === 'string' ? cause : 'Could not change listener state.'
  } finally {
    if (!reconciling) labBusy.value = false
    if (!disposed && labKnown && !lab.value.running && !loaded.value) void refresh()
  }
}

async function controlLab(volume: number | null, muted: boolean | null, startupBufferMs: number | null = null) {
  if (!window.__TAURI__ || controlBusy.value || labBusy.value || !lab.value.running) return
  controlBusy.value = true
  controlError.value = null
  const request = ++controlRequest
  pendingControl = { volume, muted, startupBufferMs, sent: false }
  controlTimer = setTimeout(() => {
    if (request !== controlRequest || disposed) return
    failControl('Listener did not confirm the adjustment. Check the displayed value and try again.')
  }, 5000)
  try {
    await window.__TAURI__.core.invoke('control_lab', { volume, muted, startupBufferMs })
    if (disposed || request !== controlRequest || !pendingControl) return
    pendingControl.sent = true
    confirmControl(lab.value)
  } catch (cause) {
    if (disposed || request !== controlRequest) return
    failControl(typeof cause === 'string' ? cause : 'Could not change audio control.')
  }
}

/** After a failed adjustment, leave the buffer control on the listener's last reported value. */
function failControl(message: string) {
  clearControl()
  if (lab.value.running && lab.value.settings) startupBufferMs.value = lab.value.settings.startupBufferMs
  controlError.value = message
}

function changeLabVolume(event: Event) {
  const input = event.target as HTMLInputElement
  const volume = Number(input.value)
  volumeSelection.value = null
  input.value = String(lab.value.volume)
  void controlLab(volume, null)
}
const playbackErrors = new Set([
  'Could not select output.',
  'Device list changed. Refresh and try again.',
  'Device is no longer available.',
  'A test tone is already playing.',
  'Stop the listener before testing an output.',
  'Could not inspect this output.',
  'This output format is not supported.',
  'Could not start this output.',
  'Output stopped or reported a playback error.',
])

async function refresh() {
  if (busy.value || labBusy.value || switchBusy.value || lab.value.outputSwitch?.status === 'pending') return
  busy.value = true
  error.value = null
  message.value = null
  try {
    if (!window.__TAURI__) throw new Error('Desktop probe unavailable')
    const selectedIndex = loaded.value && labOutput.value !== '' && labOutput.value !== 'unavailable' ? Number(labOutput.value) : null
    const selectedId = selectedIndex === null ? null : devices.value[selectedIndex]?.id
    const snapshot = await window.__TAURI__.core.invoke<{ generation: number; devices: OutputDevice[]; selectedIndex?: number | null }>('probe_outputs', { generation: generation.value, selectedIndex })
    generation.value = snapshot.generation
    devices.value = snapshot.devices
    const rememberedId = lab.value.running && selectedIndex !== null ? selectedId : labOutput.value === '' ? null : rememberedLabOutputId
    if (rememberedId) {
      const matches = snapshot.devices.flatMap((device, index) => device.id === rememberedId ? [index] : [])
      const match = matches.length === 1 ? matches[0] : undefined
      labOutput.value = match !== undefined && snapshot.devices[match]?.sampleRateHz != null ? String(match) : 'unavailable'
    } else if (!loaded.value && labOutputDevice.value) {
      const matches = snapshot.devices.flatMap((device, index) =>
        device.label === labOutputDevice.value?.label &&
        device.sampleRateHz === labOutputDevice.value?.sampleRateHz &&
        device.channels === labOutputDevice.value?.channels &&
        device.sampleRateHz !== null
          ? [index]
          : [],
      )
      if (matches.length === 1) {
        labOutput.value = String(matches[0])
        rememberLabOutputId(snapshot.devices[matches[0]]?.id ?? null)
      } else {
        labOutputDevice.value = null
        labOutput.value = 'unavailable'
      }
    } else if (!loaded.value && labOutput.value !== '' && labOutput.value !== 'unavailable') {
      labOutput.value = 'unavailable'
    } else if (selectedIndex !== null) {
      const restored = snapshot.selectedIndex
      if (restored != null && snapshot.devices[restored]?.sampleRateHz != null) {
        labOutput.value = String(restored)
      } else {
        labOutputDevice.value = null
        labOutput.value = 'unavailable'
      }
    }
    loaded.value = true
  } catch {
    devices.value = []
    loaded.value = false
    if (labOutput.value !== '') {
      if (!rememberedLabOutputId) labOutputDevice.value = null
      labOutput.value = 'unavailable'
    }
    error.value = 'Could not inspect output devices. Try refreshing.'
  } finally {
    busy.value = false
    if (autoStartPending) {
      autoStartPending = false
      if (loaded.value && !lab.value.running && labOutput.value !== 'unavailable' && labHostValid.value && mediaPortValid.value && controlPortValid.value) {
        void toggleLab()
      }
    }
  }
}

async function play(index: number) {
  if (busy.value || playing.value !== null || labBusy.value || lab.value.running) return
  playing.value = index
  error.value = null
  message.value = null
  try {
    if (!window.__TAURI__) throw new Error('Desktop probe unavailable')
    await window.__TAURI__.core.invoke('play_test_tone', { generation: generation.value, index })
    message.value = 'Test tone finished. Did you hear it?'
  } catch (cause) {
    error.value = typeof cause === 'string' && playbackErrors.has(cause)
      ? cause
      : 'Could not play the test tone. Check the device and try again.'
  } finally {
    playing.value = null
  }
}

onMounted(pollLab)
onBeforeUnmount(() => { disposed = true; labRequest++; suggestRequest++; clearTimeout(timer); clearControl() })
</script>

<template>
  <main class="probe-shell">
    <LanguagePicker />
    <section class="panel utility-panel" aria-labelledby="probe-title">
      <div class="panel-heading">
        <div>
          <p class="eyebrow">{{ t("Desktop experiment") }}</p>
          <h1 id="probe-title">{{ t("Output devices") }}</h1>
          <p class="preview-note">{{ t("Inspect outputs and play a short test tone.") }}</p>
        </div>
      </div>
      <button type="button" class="preview-action" :disabled="busy || playing !== null || labBusy || switchBusy || lab.outputSwitch?.status === 'pending'" @click="refresh">
        {{ t(busy ? 'Inspecting…' : 'Refresh devices') }}
      </button>
      <p v-if="error" class="command-error" role="alert">{{ t(error) }}</p>
      <p v-if="loaded && devices.length === 0" role="status">{{ t("No output devices found.") }}</p>
      <ul v-if="devices.length" class="probe-list" :aria-label="t('Available output devices')">
        <li v-for="(device, index) in devices" :key="index" class="selected-device">
          <div>
            <strong>{{ device.isDefault ? t('{device} (default)', { device: deviceLabels[index] }) : deviceLabels[index] }}</strong>
            <span v-if="device.sampleRateHz !== null && device.channels !== null">{{ t("{p0} Hz · {p1} channels", { p0: number(device.sampleRateHz), p1: device.channels }) }}</span>
            <span v-else>{{ t("Default format unavailable") }}</span>
          </div>
          <button type="button" class="preview-action probe-play" :disabled="busy || playing !== null || lab.running || labBusy || device.sampleRateHz === null" :aria-label="t('Play test tone on {device}', { device: deviceLabels[index] })" @click="play(index)">
            {{ t(playing === index ? 'Playing…' : 'Test sound') }}
          </button>
        </li>
      </ul>
      <p v-if="message" role="status">{{ t(message) }}</p>
    </section>
    <BluetoothProbe />
    <section class="panel utility-panel" aria-labelledby="lab-title">
      <p class="eyebrow">{{ t("Controlled network experiment") }}</p>
      <h2 id="lab-title">{{ t("Paired audio lab") }}</h2>
      <p class="preview-note">{{ t("Uses a public test invitation. Use only on a controlled network; this is not product pairing.") }}</p>
      <p v-if="restoredLab" class="preview-note">{{ t("Apart from the startup buffer, the settings below apply to the next start; the running listener may use different settings.") }}</p>
      <p v-if="lab.running && lab.mediaPort != null" class="preview-note">{{ t("Running listener UDP port: {p0}", { p0: String(lab.mediaPort) }) }}</p>
      <p v-if="lab.settings" class="preview-note">{{ t("{p0} settings: {p1} ms startup buffer, {p2} playout.", { p0: t(lab.running ? 'Running listener' : 'Last listener'), p1: lab.settings.startupBufferMs, p2: t(lab.settings.adaptive ? 'adaptive' : 'fixed') }) }}</p>
      <label for="lab-output">{{ t("Playback output") }}</label>
      <select id="lab-output" v-model="labOutput" :disabled="labBusy || busy || switchBusy || lab.outputSwitch?.status === 'pending' || (lab.running && !lab.sessionActive)" @change="onLabOutputChange">
        <option value="">{{ t("System default output") }}</option>
        <option v-if="labOutput === 'unavailable'" value="unavailable" disabled>{{ t("Previously selected output unavailable") }}</option>
        <option v-for="(device, index) in devices" :key="index" :value="String(index)" :disabled="device.sampleRateHz === null">{{ device.isDefault ? t('{device} (default)', { device: deviceLabels[index] }) : deviceLabels[index] }}</option>
      </select>
      <p v-if="lab.running" class="preview-note">{{ t("Current output: {p0}", { p0: currentOutputLabel }) }}</p>
      <button v-if="lab.running" type="button" class="preview-action" :disabled="!lab.sessionActive || labBusy || busy || switchBusy || lab.outputSwitch?.status === 'pending' || labOutput === 'unavailable'" @click="switchLabOutput">{{ t("Apply output") }}</button>
      <p v-if="lab.running && switchMessage" role="status">{{ t(switchMessage) }}</p>
      <p v-if="switchError" class="command-error" role="alert">{{ t(switchError) }}</p>
      <p v-if="labOutput === 'unavailable'" role="status">{{ t(lab.running ? 'Select an available output before applying a switch.' : 'Select an available output before starting the listener.') }}</p>
      <label for="lab-host">{{ t("Desktop address for Android control") }}</label>
      <input id="lab-host" v-model="labHost" :disabled="lab.running || labBusy" autocomplete="off" :aria-invalid="!labHostValid" aria-describedby="lab-host-help" />
      <p class="preview-note">{{ t("For ADB reverse use 127.0.0.1 here; enter the UDP address separately in Android (typically 10.0.2.2 for an emulator).") }}</p>
      <p id="lab-host-help" class="preview-note">{{ t("The listener accepts a unicast IPv4 address. Loopback is valid for ADB-reversed emulator tests.") }}</p>
      <p v-if="!labHostValid" class="command-error" role="alert">{{ t(labHostValidationMessage) }}</p>
      <button type="button" class="preview-action" :disabled="lab.running || labBusy || localHostsBusy" @click="listLocalHosts">{{ t(localHostsBusy ? 'Listing addresses…' : 'List desktop addresses') }}</button>
      <p v-if="localHostsError" class="command-error" role="alert">{{ t(localHostsError) }}</p>
      <p v-if="localHosts && !localHosts.length" role="status">{{ t("No desktop IPv4 addresses found.") }}</p>
      <div v-if="localHosts?.length">
        <p class="preview-note">{{ t("Choose an address reachable from Android. VPN and virtual adapter addresses may appear.") }}</p>
        <button v-for="address in localHosts" :key="address" type="button" class="preview-action" :disabled="lab.running || labBusy" @click="labHost = address">{{ t("Use {p0}", { p0: address }) }}</button>
      </div>
      <label for="android-host">{{ t("Android device IPv4 (optional)") }}</label>
      <input id="android-host" v-model="androidHost" :disabled="lab.running || labBusy || suggestBusy" autocomplete="off" @input="invalidateHostSuggestion" />
      <button type="button" class="preview-action" :disabled="lab.running || labBusy || suggestBusy" @click="suggestHost">{{ t(suggestBusy ? 'Checking route…' : 'Suggest desktop address') }}</button>
      <p v-if="suggestError" class="command-error" role="alert">{{ t(suggestError) }}</p>
      <p v-if="suggestedHost" role="status">{{ t('Suggested desktop address: {address}', { address: suggestedHost }) }} <button type="button" class="preview-action" :disabled="lab.running || labBusy" @click="labHost = suggestedHost">{{ t("Use address") }}</button></p>
      <p class="preview-note">{{ t("The suggestion follows the current route to Android; it does not verify connectivity.") }}</p>
      <label for="lab-control-port">{{ t("Control TCP port") }}</label>
      <input id="lab-control-port" v-model="controlPort" inputmode="numeric" maxlength="5" :disabled="lab.running || labBusy" :aria-invalid="!controlPortValid" aria-describedby="lab-control-port-help" />
      <p id="lab-control-port-help" class="preview-note">{{ lab.running && lab.controlPort != null ? t('Running listener port: {port}. The invitation includes this port.', { port: String(lab.controlPort) }) : t('Enter 0 to choose an available port automatically. For an emulator, configure the matching ADB reverse mapping.') }}</p>
      <p v-if="!controlPortValid" class="command-error" role="alert">{{ t("Enter 0 for automatic selection or a control TCP port from 1 to 65535.") }}</p>
      <label for="lab-media-port">{{ t("Receiver UDP port") }}</label>
      <input id="lab-media-port" v-model="mediaPort" inputmode="numeric" maxlength="5" :disabled="lab.running || labBusy" :aria-invalid="!mediaPortValid" aria-describedby="lab-media-port-help" />
      <p id="lab-media-port-help" class="preview-note">{{ t(lab.running ? "For direct capture, use the running listener UDP port on Android. With a relay, use its listen port on Android." : "Enter 0 to choose an available port automatically. For direct capture, set Android's Desktop UDP port to the running port. With a relay, use the relay's forwarding port here and its listen port on Android.") }}</p>
      <p v-if="!mediaPortValid" class="command-error" role="alert">{{ t("Enter 0 for automatic selection or a receiver UDP port from 1 to 65535.") }}</p>
      <label for="lab-buffer">{{ t("Startup buffer") }}</label>
      <select id="lab-buffer" v-model.number="startupBufferMs" :disabled="labBusy || controlBusy" @change="changeStartupBuffer">
        <option v-for="value in startupBufferChoices" :key="value" :value="value">{{ t(value) }} ms</option>
      </select>
      <p class="preview-note">{{ t("Initial fixed playout wait before playback starts or recovers; 0 ms starts without an extra wait. Adaptive mode can still wait for packets. While the listener runs, a change is sent to it and also becomes the value for its next start; without a confirmation it returns to the reported value.") }}</p>
      <label for="lab-playout">{{ t("Playout mode") }}</label>
      <select id="lab-playout" v-model="adaptive" :disabled="lab.running || labBusy">
        <option :value="false">{{ t("Fixed") }}</option>
        <option :value="true">{{ t("Adaptive (experimental)") }}</option>
      </select>
      <p class="preview-note">{{ t("Adaptive mode may pause audio while buffering; restart the listener to change modes.") }}</p>
      <div v-if="!lab.running">
        <label for="lab-initial-volume">{{ t("Starting receiver volume: {p0}%", { p0: initialVolume }) }}</label>
        <input id="lab-initial-volume" v-model.number="initialVolume" type="range" min="0" max="100" :disabled="labBusy" aria-describedby="lab-initial-volume-help" />
        <p id="lab-initial-volume-help" class="preview-note">{{ t("Applied when the listener starts; system volume is unchanged.") }}</p>
      </div>
      <label for="lab-autostart"><input id="lab-autostart" v-model="autoStart" type="checkbox" />{{ t("Start the listener when this window opens") }}</label>
      <p class="preview-note">{{ t("Uses the settings above once the output list has loaded. A saved output that is missing must be selected again.") }}</p>
      <button type="button" class="preview-action" :disabled="lab.running || labBusy || busy" @click="clearLabSettings">{{ t("Reset lab settings") }}</button>
      <button type="button" class="preview-action" :disabled="labBusy || suggestBusy || (!lab.running && (playing !== null || busy || labOutput === 'unavailable' || !labHostValid || !mediaPortValid || !controlPortValid))" @click="toggleLab">{{ t(lab.running ? 'Stop listener' : 'Start listener') }}</button>
      <p v-if="playing !== null" class="preview-note">{{ t("Wait for the test sound to finish before starting the listener.") }}</p>
      <p v-else-if="lab.running" class="preview-note">{{ t("Stop the listener before testing an output.") }}</p>
      <p role="status">{{ t(lab.status) }}</p>
      <p v-if="labError" class="command-error" role="alert">{{ t(labError) }}</p>
      <div v-if="lab.running && lab.volume != null && lab.muted != null">
        <label for="lab-volume">{{ t("Receiver volume: {p0}%", { p0: lab.volume }) }}</label>
        <input id="lab-volume" type="range" min="0" max="100" :value="volumeSelection ?? lab.volume" :disabled="controlBusy || labBusy" aria-describedby="lab-volume-selection" @input="volumeSelection = Number(($event.target as HTMLInputElement).value)" @change="changeLabVolume" @blur="volumeSelection = null" />
        <p id="lab-volume-selection" class="preview-note">{{ volumeSelection === null ? t('Adjust to select a new volume.') : t('Selected: {volume}', { volume: percent(volumeSelection) }) }}</p>
        <button type="button" class="preview-action" :disabled="controlBusy || labBusy" :aria-pressed="lab.muted" @click="controlLab(null, !lab.muted)">{{ t(lab.muted ? 'Unmute' : 'Mute') }}</button>
        <p v-if="controlBusy" role="status">{{ t("Waiting for the listener to confirm the adjustment…") }}</p>
        <p class="preview-note">{{ t("Receiver volume and mute are confirmed by the listener; system volume is unchanged.") }}</p>
        <p v-if="controlError" class="command-error" role="alert">{{ t(controlError) }}</p>
      </div>
      <section v-if="lab.sessionActive" aria-labelledby="lab-signal-title">
        <h3 id="lab-signal-title">{{ t("Last reported decoded interval") }}</h3>
        <p v-if="lab.muted" role="status">{{ t("Receiver is muted; decoded signal is measured before mute.") }}</p>
        <p v-else-if="lab.volume === 0" role="status">{{ t("Receiver volume is 0%; decoded signal is measured before volume.") }}</p>
        <p v-if="!lab.signal">{{ t("Waiting for a signal observation.") }}</p>
        <p v-else-if="lab.signal.decoded === 0">{{ t("No decoded frames in this interval.") }}</p>
        <p v-else>{{ t("{p0} decoded frames; peak {p1}.", { p0: lab.signal.decoded, p1: lab.signal.peak == null ? '—' : number(lab.signal.peak, { minimumFractionDigits: 6, maximumFractionDigits: 6 }) }) }}</p>
        <p v-if="lab.signal && lab.signalStale" role="status">{{ t("Stale observation: no update for at least 3 seconds.") }}</p>
        <p class="preview-note">{{ t("Approximately one second, before output gain and excluding concealment. This does not confirm audible playback.") }}</p>
      </section>
      <section v-if="lab.metrics || lab.events?.length || (lab.sessionActive && lab.signal)" aria-labelledby="lab-evidence-title">
        <h3 id="lab-evidence-title">{{ t(lab.metrics ? (lab.sessionActive ? 'Session observations' : 'Last session observations') : 'Session evidence') }}</h3>
        <dl v-if="lab.metrics" class="lab-metrics">
          <div><dt>{{ t("Accepted packets") }}</dt><dd>{{ lab.metrics.packets }}</dd></div>
          <div v-if="lab.metrics.media"><dt>{{ t("Media arrival") }}</dt><dd>{{ reportedLabel(lab.metrics.media === 'waiting' ? 'Waiting for first packet' : lab.metrics.media === 'receiving' ? 'Receiving packets' : 'No recent packets', !lab.sessionActive) }}</dd></div>
          <div><dt>{{ t("Packets rejected") }}</dt><dd>{{ lab.metrics.rejected }}</dd></div>
          <div v-if="lab.metrics.late != null"><dt>{{ t("Late packets") }}</dt><dd>{{ lab.metrics.late }}</dd></div>
          <div v-if="lab.metrics.resyncDropped != null"><dt>{{ t("Frames dropped on resync") }}</dt><dd>{{ lab.metrics.resyncDropped }}</dd></div>
          <div><dt>{{ t("Decoded frames") }}</dt><dd>{{ lab.metrics.decoded }}</dd></div>
          <div><dt>{{ t("Decoded peak") }}</dt><dd>{{ lab.metrics.peak }}</dd></div>
          <div><dt>{{ t("Concealed frames") }}</dt><dd>{{ lab.metrics.plc }}</dd></div>
          <div v-if="concealedShareLabel"><dt>{{ t("Concealed share") }}</dt><dd>{{ concealedShareLabel }}</dd></div>
          <div><dt>{{ t("Decode errors") }}</dt><dd>{{ lab.metrics.decodeErrors }}</dd></div>
          <div><dt>{{ t("Buffered frames") }}</dt><dd>{{ lab.metrics.buffered }}</dd></div>
          <div v-if="lab.metrics.playout"><dt>{{ t("Playout mode") }}</dt><dd>{{ t(lab.metrics.playout === 'adaptive' ? 'Adaptive (experimental)' : 'Fixed') }}</dd></div>
          <template v-if="lab.metrics.adaptive">
            <div><dt>{{ t("Adaptive target") }}</dt><dd>{{ lab.metrics.adaptive.target ? t('{target} frames ({min}–{max})', { target: lab.metrics.adaptive.target, min: lab.metrics.adaptive.min, max: lab.metrics.adaptive.max }) : t('Awaiting packet for this epoch') }}</dd></div>
            <div><dt>{{ t("Smoothed arrival jitter") }}</dt><dd>{{ lab.metrics.adaptive.jitterMs }} ms</dd></div>
            <div><dt>{{ t("Gated ticks") }}</dt><dd>{{ lab.metrics.adaptive.gated }}</dd></div>
            <div><dt>{{ t("Forced playouts") }}</dt><dd>{{ lab.metrics.adaptive.forced }}</dd></div>
            <div><dt>{{ t("Stream resets") }}</dt><dd>{{ lab.metrics.adaptive.resets }}</dd></div>
          </template>
          <div><dt>{{ t("Output") }}</dt><dd>{{ reportedLabel(lab.metrics.output === 'recovering' ? 'Recovering' : lab.metrics.output === 'active' ? 'Active' : lab.metrics.output === 'stopped' ? 'Stopped' : 'Software check', !lab.sessionActive && lab.metrics.output !== 'stopped') }}</dd></div>
        </dl>
        <button type="button" class="preview-action" @click="copyLabEvidence">{{ t("Copy session evidence") }}</button>
        <button type="button" class="preview-action" @click="shareLabEvidence">{{ t("Share session evidence") }}</button>
        <p v-if="labEvidenceMessage" role="status">{{ t(labEvidenceMessage) }}</p>
        <p v-if="lab.metrics" class="preview-note">{{ t("{p0} Packet and decode counts and peak are cumulative; they do not confirm audible playback.", { p0: t(lab.sessionActive ? 'Updated at session start, on media or output state changes, and every five seconds.' : lab.metrics.output === 'stopped' ? 'Final update after the stop drain.' : 'Last available update; the session may have ended before its final report.') }) }}</p>
        <p v-if="lab.metrics?.media" class="preview-note">{{ t("Media arrival reports accepted packets within the past two seconds; a gap does not identify its cause.") }}</p>
        <p v-if="lab.metrics?.late != null" class="preview-note">{{ t("Late packets missed their playout deadline; resync drops are buffered frames discarded when the jitter buffer resynchronizes.") }}</p>
        <p v-if="concealedShare" class="preview-note">{{ t("Concealed share is concealed frames divided by decoded and concealed frames; it is not a listening-quality measure.") }}</p>
        <p v-if="lab.metrics?.adaptive" class="preview-note">{{ t("Adaptive target, jitter, gated ticks and forced playouts reset with the stream epoch; stream resets count the session's resets.") }}</p>
      </section>
      <section v-if="lab.events?.length" aria-labelledby="lab-events-title">
        <h3 id="lab-events-title">{{ t("Recent listener events") }}</h3>
        <ol class="lab-events">
          <li v-for="(event, index) in lab.events" :key="`${index}-${event}`"><code>{{ event }}</code></li>
        </ol>
        <p class="preview-note">{{ t("The probe retains the latest 32 lifecycle transitions in arrival order.") }}</p>
      </section>
      <template v-if="lab.invitation">
        <label v-if="lab.running && lab.mediaPort != null"><input id="lab-direct-port" v-model="includeDirectPort" type="checkbox" @change="rememberDirectPort" />{{ t("Include UDP port for direct connection") }}</label>
        <template v-if="!includeDirectPort">
          <label for="lab-relay-port">{{ t("Relay listen port (optional)") }}</label>
          <input id="lab-relay-port" v-model="relayPort" inputmode="numeric" maxlength="5" :aria-invalid="!relayPortValid" aria-describedby="lab-relay-port-help" @input="rememberRelayPort" />
          <p id="lab-relay-port-help" class="preview-note">{{ t("Leave blank to enter the port on Android. If the relay is on another host, turn off “Use invitation address for UDP when scanning or starting” on Android and enter its address.") }}</p>
          <p v-if="!relayPortValid" class="command-error" role="alert">{{ t("Enter a relay listen port from 1 to 65535, or leave it blank.") }}</p>
        </template>
        <p v-else class="preview-note">{{ t("For a relay, clear this option and configure its UDP destination.") }}</p>
        <img v-if="invitationQr" class="lab-invitation-qr" :src="invitationQr" :alt="t('QR code for the public lab invitation')" />
        <p v-if="invitationQrError" class="command-error" role="alert">{{ t("Could not display the QR code. Copy the invitation below instead.") }}</p>
        <label for="lab-invitation">{{ t("Lab invitation payload") }}</label>
        <textarea id="lab-invitation" :value="displayedInvitation" readonly rows="4" @focus="($event.target as HTMLTextAreaElement).select()" />
        <button type="button" class="preview-action" :disabled="!displayedInvitation" @click="copyInvitation">{{ t("Copy invitation") }}</button>
        <button type="button" class="preview-action" :disabled="!displayedInvitation" @click="shareInvitation">{{ t("Share invitation") }}</button>
        <p v-if="invitationCopyMessage" role="status">{{ t(invitationCopyMessage) }}</p>
        <p class="preview-note">{{ t("Scan with the Android audio lab or copy this payload. Check its UDP address before capture.") }}</p>
      </template>
    </section>
  </main>
</template>
