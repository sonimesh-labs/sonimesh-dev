<script setup lang="ts">
import { locale, percent, t, userError } from './i18n'
import BluetoothReceiver from './components/BluetoothReceiver.vue'
import SettingsPanel from './components/SettingsPanel.vue'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import QRCode from 'qrcode'
import { CircleAlert, CircleCheck, Info, X } from '@lucide/vue'
import DeviceIcon from './components/DeviceIcon.vue'
import { useDesktopState } from './useDesktopState'
import { invitationPayload, receiverState } from './receiver-state'
import { validateUnicastIpv4 } from './ipv4'
import type { LabSnapshot } from './types'
import type { BluetoothPlaybackState, DesktopSettings, StartupContext } from './bridge-contract'
import { desktopBridge } from './bridge'
import { listenForDesktopOpenSettings } from './tauri-bridge'
import brandMarkSmallUrl from './assets/brand-mark-small.svg'

type ToastKind = 'info' | 'success' | 'error'
interface Toast {
  id: number
  kind: ToastKind
  title: string
  message: string
  timer: ReturnType<typeof setTimeout> | null
  remaining: number
  expiresAt: number
  hovered: boolean
  focused: boolean
}

const { snapshot, busy, refreshing, snapshotError, controlError, outputInventoryError, refresh, refreshOutputDevices, selectOutput, testOutput, outputTestStatus,
  labHosts, labHostsBusy, labHostsError, refreshLabHosts, labStart, labStop, labControl, labSwitchOutput } = useDesktopState()
function isUsableHost(value: string) {
  return validateUnicastIpv4(value) === null && !value.startsWith('127.')
}
const HOST_STORAGE_KEY = 'sonimesh.desktop-host'
function savedHost() {
  try {
    const value = localStorage.getItem(HOST_STORAGE_KEY)
    return value && isUsableHost(value) ? value : ''
  } catch { return '' }
}
function saveHost(value: string) {
  try { localStorage.setItem(HOST_STORAGE_KEY, value) } catch { /* Selection still works without storage. */ }
}
const host = ref(savedHost())
const invitationHost = ref('')
const preparing = ref(false)
const attempted = ref(false)
const help = ref(false)
const bluetooth = desktopBridge.bluetooth
const MODE_STORAGE_KEY = 'sonimesh.desktop-mode'
function savedBluetoothMode() {
  try { return localStorage.getItem(MODE_STORAGE_KEY) === 'bluetooth' } catch { return false }
}
function saveBluetoothMode(open: boolean) {
  try { localStorage.setItem(MODE_STORAGE_KEY, open ? 'bluetooth' : 'localNetwork') } catch { /* Selection still works without storage. */ }
}
const bluetoothOpen = ref(savedBluetoothMode())
const bluetoothPhase = ref<BluetoothPlaybackState>('idle')
const switchingBluetooth = ref(false)
const outputOpen = ref(false)
const settingsOpen = ref(false)
const settings = ref<DesktopSettings | null>(null)
const settingsError = ref<string | null>(null)
const settingsLoading = ref(false)
const autostartBusy = ref(false)
const hideOnAutostartBusy = ref(false)
const startupContext = ref<StartupContext | null>(null)
const helpButton = ref<HTMLButtonElement | null>(null)
const outputButton = ref<HTMLButtonElement | null>(null)
const settingsButton = ref<HTMLButtonElement | null>(null)
const localNetworkButton = ref<HTMLButtonElement | null>(null)
const bluetoothView = ref<InstanceType<typeof BluetoothReceiver> | null>(null)
const outputSettings = ref<HTMLElement | null>(null)
const helpDialog = ref<HTMLElement | null>(null)
const helpHeading = ref<HTMLElement | null>(null)
const helpReturnFocus = ref<HTMLElement | null>(null)
const addressInput = ref<HTMLInputElement | null>(null)
const connectionHeading = ref<HTMLElement | null>(null)
const connectionOptions = ref(false)
const copyFailed = ref(false)
const copying = ref(false)
const copyingAddress = ref(false)
const qr = ref<string | null>(null)
const qrFailed = ref(false)
const volumeDraft = ref<number | null>(null)
const previewState = ref('waiting')
const previewVolume = ref(60)
const previewMuted = ref(false)
const previewOutput = ref('')
const toasts = ref<Toast[]>([])
const windowActionBusy = ref(false)
const MAX_TOASTS = 3
let toastSequence = 0
let disposed = false
let unlistenOpenSettings: (() => void) | null = null
let retrySettingsRequest: (() => Promise<void>) | null = null
let settingsLoadGeneration = 0
let settingsMutationGeneration = 0
function hasCustomWindowChrome() {
  if (typeof navigator === 'undefined'
    || typeof desktopBridge.startWindowDrag !== 'function'
    || typeof desktopBridge.hideWindow !== 'function') return false
  try {
    return /Windows/i.test(navigator.userAgent)
  } catch {
    return false
  }
}
const customWindowChrome = hasCustomWindowChrome()

function dismissToast(id: number) {
  const index = toasts.value.findIndex(toast => toast.id === id)
  if (index === -1) return
  const toast = toasts.value[index]!
  if (toast.timer !== null) clearTimeout(toast.timer)
  toasts.value.splice(index, 1)
}

function scheduleToast(toast: Toast) {
  if (toast.timer !== null || toast.hovered || toast.focused) return
  toast.expiresAt = Date.now() + toast.remaining
  toast.timer = setTimeout(() => dismissToast(toast.id), toast.remaining)
}

function pauseToast(id: number) {
  const toast = toasts.value.find(item => item.id === id)
  if (!toast || toast.timer === null) return
  clearTimeout(toast.timer)
  toast.timer = null
  toast.remaining = Math.max(0, toast.expiresAt - Date.now())
}

function setToastHovered(id: number, hovered: boolean) {
  const toast = toasts.value.find(item => item.id === id)
  if (!toast) return
  toast.hovered = hovered
  if (hovered) pauseToast(id)
  else scheduleToast(toast)
}

function setToastFocused(id: number, focused: boolean) {
  const toast = toasts.value.find(item => item.id === id)
  if (!toast) return
  toast.focused = focused
  if (focused) pauseToast(id)
  else scheduleToast(toast)
}

function handleToastFocusOut(id: number, event: FocusEvent) {
  const next = event.relatedTarget
  const container = event.currentTarget
  if (container instanceof Node && next instanceof Node && container.contains(next)) return
  setToastFocused(id, false)
}

function notify(kind: ToastKind, message: string, options: { title?: string, duration?: number } = {}) {
  const id = toastSequence += 1
  const duration = options.duration ?? 5000
  const toast: Toast = {
    id,
    kind,
    title: options.title ?? '',
    message,
    timer: null,
    remaining: duration,
    expiresAt: 0,
    hovered: false,
    focused: false,
  }
  toasts.value.push(toast)
  scheduleToast(toast)
  while (toasts.value.length > MAX_TOASTS) {
    const oldest = toasts.value[0]!
    if (oldest.timer !== null) clearTimeout(oldest.timer)
    toasts.value.shift()
  }
}

async function hideDesktopWindow() {
  const invoke = desktopBridge.hideWindow
  if (!invoke || windowActionBusy.value) return
  windowActionBusy.value = true
  try {
    await invoke.call(desktopBridge)
  } catch {
    notify('error', t('The action could not be completed. Check the connection and audio output, then try again.'))
  } finally {
    windowActionBusy.value = false
  }
}

function startDesktopWindowDrag(event: MouseEvent) {
  if (event.button !== 0 || (event.target as Element | null)?.closest('button')) return
  event.preventDefault()
  void desktopBridge.startWindowDrag?.().catch(() => {
    notify('error', t('The action could not be completed. Check the connection and audio output, then try again.'))
  })
}

onBeforeUnmount(() => {
  disposed = true
  window.removeEventListener('keydown', onGlobalKeydown)
  document.removeEventListener('pointerdown', closeOutputOnOutsidePress)
  unlistenOpenSettings?.()
  for (const toast of toasts.value) {
    if (toast.timer !== null) clearTimeout(toast.timer)
  }
})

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
const state = computed(() => receiverState(lab.value, Boolean(snapshotError.value)))
const toolbarTone = computed(() => {
  if (!bluetoothOpen.value) return state.value.tone
  if (bluetoothPhase.value === 'open') return 'active'
  if (bluetoothPhase.value === 'waiting') return 'attention'
  return 'quiet'
})
const statusLabel = computed(() => {
  if (bluetoothOpen.value) {
    if (bluetoothPhase.value === 'open') return t('Connected Android phone')
    if (bluetoothPhase.value === 'waiting') return t('Waiting for phone')
    return t('Not connected')
  }
  if (!snapshot.value) return t(snapshotError.value ? 'Connection status unavailable' : 'Getting ready…')
  if (!available.value) return t('Receiver unavailable')
  if (state.value.tone === 'active') return t('Receiving phone audio')
  if (state.value.tone === 'quiet') return t('Muted')
  if (state.value.tone === 'attention') return t('Attention')
  if (lab.value.sessionActive) return t('Connected Android phone')
  if (lab.value.running) return t('Waiting for phone')
  return t('Not connected')
})
const working = computed(() => busy.value || preparing.value || switchingBluetooth.value)
const choosingNetwork = computed(() => connectionOptions.value && available.value && !snapshotError.value && !lab.value.sessionActive && !preview.value)
const hostValid = computed(() => isUsableHost(host.value))
const payload = computed(() => snapshotError.value ? null : invitationPayload(lab.value))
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
const outputMenuName = computed(() => bluetoothOpen.value ? t('Bluetooth system playback') : actualOutput.value)
const backgroundHidden = computed(() => settingsOpen.value || help.value)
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
    help.value = false
    outputOpen.value = false
  }
})

watch(bluetoothOpen, saveBluetoothMode)

watch(() => snapshot.value?.capabilities?.bluetooth, supported => {
  if (supported === false && bluetoothOpen.value) bluetoothOpen.value = false
})

watch(outputOpen, open => {
  if (open) document.addEventListener('pointerdown', closeOutputOnOutsidePress)
  else document.removeEventListener('pointerdown', closeOutputOnOutsidePress)
})

watch(locale, value => {
  void desktopBridge.syncTrayLocale(value).catch(() => {
    notify('error', t('Could not update the tray language. The main window language still changed.'), {
      title: t('Settings'),
      duration: 8000,
    })
  })
}, { immediate: true })

watch(controlError, message => {
  if (!message) return
  notify('error', userError(message), { title: t('The last action did not complete'), duration: 8000 })
})

watch(switchMessage, message => {
  if (!message || message === 'Switching output…') return
  const kind: ToastKind = message === 'The previous output was restored.' ? 'success'
    : message === 'Reconnecting the selected output…' ? 'info' : 'error'
  notify(kind, t(message), { title: t('Audio output'), duration: kind === 'error' ? 8000 : 4500 })
})

async function toggleHelp() {
  if (help.value) {
    closeHelp()
    return
  }
  helpReturnFocus.value = helpButton.value
  help.value = true
  outputOpen.value = false
  settingsOpen.value = false
  await nextTick()
  helpHeading.value?.focus()
}

function closeHelp() {
  const returnFocus = helpReturnFocus.value
  help.value = false
  helpReturnFocus.value = null
  void nextTick(() => {
    if (disposed) return
    const fallback = bluetoothOpen.value ? settingsButton.value : helpButton.value
    const target = returnFocus?.isConnected ? returnFocus : fallback
    target?.focus()
  })
}

function closeSettings() {
  settingsOpen.value = false
  void nextTick(() => settingsButton.value?.focus())
}

async function openSettings() {
  outputOpen.value = false
  help.value = false
  settingsOpen.value = true
  settingsError.value = null
  await loadSettings()
}

async function loadSettings() {
  const generation = ++settingsLoadGeneration
  settingsLoading.value = true
  try {
    const next = await desktopBridge.getSettings()
    if (generation !== settingsLoadGeneration) return
    settings.value = next
    settingsError.value = null
    retrySettingsRequest = null
  } catch (error) {
    if (generation !== settingsLoadGeneration) return
    settings.value = null
    settingsError.value = settingsFailureMessage(error, 'Could not load desktop settings. Try again.')
    retrySettingsRequest = loadSettings
  } finally {
    if (generation === settingsLoadGeneration) settingsLoading.value = false
  }
}

function settingsFailureMessage(error: unknown, fallback: string) {
  const message = typeof error === 'string' ? error : error instanceof Error ? error.message : ''
  return userError(message) || t(fallback)
}

async function retrySettings() {
  const retry = retrySettingsRequest ?? loadSettings
  settingsError.value = null
  await retry()
}

async function setAutostart(enabled: boolean) {
  if (autostartBusy.value) return
  const generation = ++settingsMutationGeneration
  settingsLoadGeneration += 1
  settingsLoading.value = false
  autostartBusy.value = true
  settingsError.value = null
  try {
    const next = await desktopBridge.setAutostart(enabled)
    if (generation !== settingsMutationGeneration) return
    settingsLoadGeneration += 1
    settings.value = next
    retrySettingsRequest = null
  } catch (error) {
    if (generation !== settingsMutationGeneration) return
    settingsLoadGeneration += 1
    const message = settingsFailureMessage(error, 'Could not update desktop settings. Try again.')
    settingsError.value = message
    retrySettingsRequest = () => setAutostart(enabled)
    if (!settingsOpen.value) {
      notify('error', message, { title: t('Startup and background'), duration: 8000 })
    }
  } finally {
    settingsLoading.value = false
    autostartBusy.value = false
  }
}

async function setHideOnAutostart(enabled: boolean) {
  if (hideOnAutostartBusy.value) return
  const generation = ++settingsMutationGeneration
  settingsLoadGeneration += 1
  settingsLoading.value = false
  hideOnAutostartBusy.value = true
  settingsError.value = null
  try {
    const next = await desktopBridge.setHideOnAutostart(enabled)
    if (generation !== settingsMutationGeneration) return
    settingsLoadGeneration += 1
    settings.value = next
    retrySettingsRequest = null
  } catch (error) {
    if (generation !== settingsMutationGeneration) return
    settingsLoadGeneration += 1
    const message = settingsFailureMessage(error, 'Could not update desktop settings. Try again.')
    settingsError.value = message
    retrySettingsRequest = () => setHideOnAutostart(enabled)
    if (!settingsOpen.value) {
      notify('error', message, { title: t('Startup and background'), duration: 8000 })
    }
  } finally {
    settingsLoading.value = false
    hideOnAutostartBusy.value = false
  }
}

async function openStartupSettings() {
  try {
    await desktopBridge.openStartupSettings()
  } catch (error) {
    notify('error', settingsFailureMessage(error, 'Could not update desktop settings. Try again.'), { title: t('Startup and background') })
  }
}

async function openHelpFromSettings() {
  helpReturnFocus.value = settingsButton.value
  settingsOpen.value = false
  help.value = true
  await nextTick()
  helpHeading.value?.focus()
}

async function consumePendingOpenSettings() {
  try {
    if (await desktopBridge.takePendingOpenSettings()) await openSettings()
  } catch {
    // Older desktop shells do not expose the pending tray handoff command.
  }
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.defaultPrevented || event.altKey || event.metaKey) return
  if (event.ctrlKey && !event.shiftKey && (event.key === ',' || event.code === 'Comma')) {
    event.preventDefault()
    if (!settingsOpen.value) void openSettings()
    return
  }
  if (event.ctrlKey && event.shiftKey && (event.key.toLowerCase() === 'm' || event.code === 'KeyM')) {
    event.preventDefault()
    if (
      !bluetoothOpen.value
      && available.value
      && snapshot.value
      && !snapshotError.value
      && lab.value.sessionActive
      && !working.value
      && lab.value.muted != null
    ) void toggleMute()
    return
  }
  if (event.key === 'F5') {
    event.preventDefault()
    void refresh()
  }
}

onMounted(() => {
  window.addEventListener('keydown', onGlobalKeydown)
  void desktopBridge.startupContext().then(context => {
    if (!disposed) startupContext.value = context
  }).catch(() => {
    if (!disposed) startupContext.value = { fromAutostart: false }
  })
  void loadSettings()
  void listenForDesktopOpenSettings(() => {
    void consumePendingOpenSettings()
  }).then(unlisten => {
    if (disposed) unlisten()
    else {
      unlistenOpenSettings = unlisten
      void consumePendingOpenSettings()
    }
  }).catch(() => {
    // The tray event is only available in the desktop shell.
  })
})

async function toggleOutput() {
  if (outputOpen.value) { closeOutput(); return }
  settingsOpen.value = false
  outputOpen.value = true
  await nextTick()
  outputSettings.value?.querySelector<HTMLElement>('select, button')?.focus()
}

function closeOutput(restoreFocus = true) {
  outputOpen.value = false
  if (restoreFocus) outputButton.value?.focus()
}

function onOutputKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    closeOutput()
  }
}

function onHelpKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') { event.preventDefault(); closeHelp(); return }
  if (event.key !== 'Tab') return
  const focusable = Array.from(helpDialog.value?.querySelectorAll<HTMLElement>(
    'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
  ) ?? []).filter(element => element.getAttribute('aria-hidden') !== 'true')
  if (!focusable.length) { event.preventDefault(); helpHeading.value?.focus(); return }
  const first = focusable[0]!
  const last = focusable[focusable.length - 1]!
  if (event.shiftKey && (
    document.activeElement === first
    || document.activeElement === helpHeading.value
    || !helpDialog.value?.contains(document.activeElement)
  )) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && (document.activeElement === last || !helpDialog.value?.contains(document.activeElement))) {
    event.preventDefault()
    first.focus()
  }
}

function closeOutputOnOutsidePress(event: Event) {
  const target = event.target
  if (target instanceof Node && (outputSettings.value?.contains(target) || outputButton.value?.contains(target))) return
  closeOutput(false)
}

async function openWindowsSoundSettings() {
  try {
    await desktopBridge.openSoundSettings()
    closeOutput(false)
  } catch (error) {
    notify('error', userError(error instanceof Error ? error.message : String(error)), { title: t('Audio output') })
  }
}

async function openBluetooth() {
  if (working.value || labHostsBusy.value || lab.value.sessionActive) return
  switchingBluetooth.value = true
  try {
    if (lab.value.running) {
      await labStop()
      if (disposed || lab.value.running || controlError.value) return
    }
    help.value = false
    outputOpen.value = false
    connectionOptions.value = false
    bluetoothPhase.value = 'idle'
    bluetoothOpen.value = true
  } finally {
    switchingBluetooth.value = false
  }
}

async function closeBluetooth() {
  outputOpen.value = false
  bluetoothPhase.value = 'idle'
  bluetoothOpen.value = false
  await nextTick()
  localNetworkButton.value?.focus()
}

async function returnToLocalNetwork() {
  if (!bluetoothOpen.value) return
  await bluetoothView.value?.disconnectToLocal()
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
  copyFailed.value = false
  if (!value) return
  try {
    const svg = await QRCode.toString(value.toUpperCase(), { type: 'svg', errorCorrectionLevel: 'M', margin: 4 })
    if (!cancelled) qr.value = `data:image/svg+xml,${encodeURIComponent(svg)}`
  } catch { if (!cancelled) qrFailed.value = true }
}, { immediate: true })

async function prepare(restartHost = '', fromAutostart = false): Promise<boolean> {
  if (working.value || labHostsBusy.value || !available.value || lab.value.sessionActive || !snapshot.value?.outputDevices.length) return false
  if (preview.value) { previewState.value = 'waiting'; return true }
  const previousFocus = document.activeElement as HTMLElement | null
  const focusConnection = previousFocus?.closest('.connection-card') != null
  preparing.value = true
  try {
    if (!restartHost && (!host.value || (!choosingNetwork.value && !lab.value.running))) {
      await refreshLabHosts()
      if (disposed || lab.value.sessionActive || snapshotError.value) return false
      if (fromAutostart) {
        if (labHostsError.value || !labHosts.value.length) return false
        if (!host.value || !labHosts.value.includes(host.value)) host.value = labHosts.value[0]!
      } else if (labHostsError.value || (host.value ? !labHosts.value.includes(host.value) : labHosts.value.length !== 1)) {
        host.value = ''
        connectionOptions.value = true
        return false
      }
      if (!host.value) host.value = labHosts.value[0]!
    }
    if (!restartHost && !hostValid.value) {
      if (!fromAutostart) connectionOptions.value = true
      return false
    }
    if (lab.value.running) {
      await labStop()
      if (disposed || lab.value.running || controlError.value) return false
    }
    const selectedHost = restartHost || host.value
    await labStart({ host: selectedHost, startupBufferMs: 60, adaptive: false, mediaPort: 0, controlPort: 0, initialVolume: 60 })
    const started = lab.value.running && !controlError.value
    if (started) {
      invitationHost.value = selectedHost
      saveHost(selectedHost)
      connectionOptions.value = false
    }
    return started
  } finally {
    preparing.value = false
    await nextTick()
    if (!disposed && focusConnection && !previousFocus?.isConnected && document.activeElement === document.body) {
      if (choosingNetwork.value) addressInput.value?.focus()
      else connectionHeading.value?.focus()
    }
  }
}

watch(() => [snapshot.value, startupContext.value] as const, ([next, context]) => {
  if (!next || !context || next.previewAdapter) return
  if (bluetoothOpen.value) {
    if (next.lab?.running && !busy.value) void labStop()
    return
  }
  if (attempted.value) return
  if (!next.capabilities?.lab || next.lab?.running || (next.lab && next.lab.status !== 'Stopped')) {
    attempted.value = true
    return
  }
  if (!next.outputDevices.length) return
  void prepare('', context.fromAutostart).then(started => {
    if (!disposed && (started || controlError.value || connectionOptions.value)) attempted.value = true
  })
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
  await changeOutputTo((event.target as HTMLSelectElement).value || null)
}

async function changeOutputTo(id: string | null) {
  if (working.value || labHostsBusy.value) return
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
  if (working.value || preview.value || !available.value || snapshotError.value || lab.value.sessionActive) return
  if (choosingNetwork.value) { addressInput.value?.focus(); return }
  if (lab.value.running) host.value = invitationHost.value
  help.value = false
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
  copyFailed.value = false
  try {
    await navigator.clipboard.writeText(invitation)
    if (!disposed && payload.value === invitation) {
      notify('success', t('Invitation copied. Paste it in SoniMesh on your phone.'))
    }
  } catch {
    if (!disposed && payload.value === invitation) {
      copyFailed.value = true
      notify('error', t('Copy unavailable. Select the invitation below.'), { duration: 7000 })
    }
  } finally { copying.value = false }
}

async function copyAddress() {
  const address = invitationHost.value
  if (!address || copyingAddress.value) return
  copyingAddress.value = true
  try {
    await navigator.clipboard.writeText(address)
    if (!disposed && invitationHost.value === address) {
      notify('success', t('Computer address copied.'))
    }
  } catch {
    if (!disposed && invitationHost.value === address) {
      notify('error', t('Copy unavailable. Select the address instead.'), { duration: 7000 })
    }
  } finally { copyingAddress.value = false }
}
</script>

<template>
  <main class="receiver-shell">
    <div
      id="receiver-background"
      class="receiver-background"
      :aria-hidden="backgroundHidden ? 'true' : undefined"
      :inert="backgroundHidden || undefined"
    >
    <header v-if="customWindowChrome" class="window-titlebar" @mousedown="startDesktopWindowDrag">
      <div class="window-brand">
        <img :src="brandMarkSmallUrl" width="16" height="16" alt="" aria-hidden="true" />
        <span>SoniMesh</span>
      </div>
      <div class="window-controls">
        <button class="window-control" :disabled="windowActionBusy" :aria-label="t('Minimize to tray')" :title="t('Minimize to tray')" @click="hideDesktopWindow">
          <DeviceIcon name="minimize" :size="14" />
        </button>
        <button class="window-control close" :disabled="windowActionBusy" :aria-label="t('Close to tray')" :title="t('Close to tray')" @click="hideDesktopWindow">
          <DeviceIcon name="close" :size="14" />
        </button>
      </div>
    </header>
    <header class="app-toolbar">
      <span class="toolbar-status" :class="`tone-${toolbarTone}`" aria-live="polite"><i aria-hidden="true"></i>{{ statusLabel }}</span>
      <div class="header-actions">
        <div v-if="bluetooth && snapshot && snapshot.capabilities?.bluetooth !== false && !preview" class="mode-switch">
          <button ref="localNetworkButton" class="mode-option" :class="{ 'is-selected': !bluetoothOpen }" :aria-label="t('Local network')" :aria-pressed="!bluetoothOpen" :title="t('Local network')" @click="returnToLocalNetwork">
            <DeviceIcon name="computer" :size="14" /><span>{{ t('Local network') }}</span>
          </button>
          <button class="mode-option" :class="{ 'is-selected': bluetoothOpen }" :disabled="!bluetoothOpen && (working || labHostsBusy || lab.sessionActive)" :aria-label="t('Bluetooth')" :aria-pressed="bluetoothOpen" :title="t('Bluetooth')" @click="bluetoothOpen ? returnToLocalNetwork() : openBluetooth()">
            <DeviceIcon name="bluetooth" :size="14" /><span>{{ t('Bluetooth') }}</span>
          </button>
        </div>
        <div v-if="snapshot" class="output-anchor">
          <button ref="outputButton" class="toolbar-action compact" :class="{ 'is-open': outputOpen }" :aria-expanded="outputOpen" aria-haspopup="dialog" aria-controls="output-settings" :aria-label="`${t('Audio output')}: ${outputMenuName}`" :title="t('Audio output')" @click="toggleOutput">
            <DeviceIcon name="headphones" :size="17" />
          </button>
          <div v-show="outputOpen" id="output-settings" ref="outputSettings" class="app-menu output-menu" role="dialog" :aria-label="t('Audio output')" @keydown="onOutputKeydown">
            <div class="output-menu-heading">
              <div>
                <strong>{{ t("Audio output") }}</strong>
                <p class="actual-output">{{ outputMenuName }}</p>
              </div>
              <button v-if="!bluetoothOpen" class="text-button" :disabled="working || preview" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button>
            </div>
            <template v-if="!bluetoothOpen">
              <label class="sr-only" for="receiver-output">{{ t("Audio output") }}</label>
              <select id="receiver-output" :value="outputValue" :disabled="working || labHostsBusy || (choosingNetwork && lab.running) || Boolean(snapshotError) || lab.outputSwitch?.status === 'pending'" @change="changeOutput">
                <option value="">{{ t("Follow system default") }}</option>
                <option v-for="device in snapshot.outputDevices" :key="device.id" :value="device.id">{{ device.label }}</option>
                <option v-if="outputValue && !snapshot.outputDevices.some(device => device.id === outputValue)" :value="outputValue">{{ t("Selected output unavailable") }}</option>
              </select>
              <p v-if="lab.running && !lab.sessionActive" class="small-copy">{{ t("Changing the output creates a new connection code.") }}</p>
              <p v-if="switchMessage === 'Switching output…'" class="small-copy" role="status">{{ t(switchMessage) }}</p>
              <div v-if="outputInventoryError || !snapshot.outputDevices.length" class="output-notice" :role="outputInventoryError ? 'alert' : 'status'">
                <p class="small-copy">{{ t(outputInventoryError || 'No output devices found. Connect an output device, then refresh.') }}</p>
              </div>
              <p v-if="!lab.running && snapshot.output.selectionFallback" class="small-copy">{{ t("Your saved output is unavailable. Using {p0}.", { p0: actualOutput }) }}</p>
            </template>
            <template v-else>
              <p class="small-copy">{{ t("Bluetooth uses the Windows playback device. Choose it in Windows sound settings.") }}</p>
              <button class="button secondary output-settings-button" @click="openWindowsSoundSettings">{{ t("Open Windows sound settings") }}</button>
            </template>
          </div>
        </div>
        <button ref="settingsButton" class="toolbar-action compact" :class="{ 'is-open': settingsOpen }" :aria-expanded="settingsOpen" aria-haspopup="dialog" aria-controls="settings-dialog" :aria-label="t('Settings')" :title="t('Settings')" @click="openSettings">
          <DeviceIcon name="settings" :size="17" />
        </button>
      </div>
    </header>

    <div class="receiver-scroll">
      <div class="receiver-stack">
        <div v-if="preview" class="preview-banner"><Info :size="15" aria-hidden="true" />{{ t("Interface preview · no audio is sent or played.") }}</div>
        <BluetoothReceiver v-if="bluetooth && bluetoothOpen" ref="bluetoothView" :receiver="bluetooth" @phase-change="bluetoothPhase = $event" @back="closeBluetooth" />
        <section v-else-if="!snapshot" class="receiver-card empty-state">
          <span v-if="!snapshotError" class="progress-ring" aria-hidden="true"></span>
          <h1 role="status">{{ t(snapshotError ? 'Could not open the receiver' : 'Getting ready…') }}</h1>
          <p>{{ t(snapshotError ? 'Check the desktop app and try again.' : 'Finding your audio output.') }}</p>
          <button v-if="snapshotError" class="button primary" :disabled="working || refreshing" :aria-busy="refreshing" @click="refresh()"><span v-if="refreshing" class="progress-ring small" aria-hidden="true"></span>{{ t("Try again") }}</button>
        </section>

        <template v-else>
          <div v-if="snapshotError" class="inline-alert" role="alert">
            <CircleAlert :size="18" aria-hidden="true" />
            <div><strong>{{ t("Something needs attention") }}</strong><p>{{ userError(snapshotError) }}</p></div>
            <button class="text-button" :disabled="working || refreshing" :aria-busy="refreshing" @click="refresh()">{{ t("Refresh connection") }}</button>
          </div>
          <section class="receiver-card connection-card" :class="`tone-${state.tone}`" aria-labelledby="connection-title">
            <header class="connection-heading">
              <span class="connection-symbol"><DeviceIcon :name="lab.sessionActive ? 'phone' : 'computer'" :size="22" /></span>
              <div class="connection-copy">
                <h1 id="connection-title" ref="connectionHeading" tabindex="-1">{{ t(!available ? 'Receiver unavailable' : choosingNetwork ? 'Choose your computer’s network' : preparing ? 'Preparing connection…' : state.title) }}</h1>
                <p>{{ t(!available ? 'Use the complete desktop package with its audio receiver included.' : choosingNetwork ? 'Choose this computer’s address on the phone’s network. Changing it requires a new connection code.' : state.detail) }}</p>
              </div>
            </header>

            <template v-if="available && !snapshotError">
              <form v-if="choosingNetwork" id="connection-options" class="network-form" @submit.prevent="prepare()">
                <label for="connection-address">{{ t('Computer address') }}</label>
                <input id="connection-address" ref="addressInput" v-model.trim="host" :list="labHosts.length ? 'desktop-addresses' : undefined" inputmode="decimal" autocomplete="off" spellcheck="false" :disabled="working" :aria-invalid="host ? !hostValid : undefined" :aria-describedby="host && !hostValid ? 'address-error' : undefined" placeholder="192.168.1.10" />
                <datalist id="desktop-addresses"><option v-for="address in labHosts" :key="address" :value="address" /></datalist>
                <div class="address-choices"><button v-for="address in labHosts" :key="address" type="button" class="button secondary" :aria-pressed="host === address" :disabled="working" @click="host = address">{{ address }}</button></div>
                <p v-if="labHostsError" class="small-copy" role="status">{{ t(labHostsError) }}</p>
                <p v-if="host && !hostValid" id="address-error" class="field-error">{{ t('Use this computer’s local network IPv4 address. Loopback addresses cannot connect a phone.') }}</p>
                <div class="network-actions">
                  <button type="button" class="text-button" :disabled="working || labHostsBusy" @click="refreshLabHosts">{{ t('Find addresses') }}</button>
                  <button type="button" class="text-button" :disabled="working" @click="dismissNetwork">{{ t('Cancel') }}</button>
                </div>
                <button type="submit" class="button primary" :disabled="working || labHostsBusy || !hostValid || !snapshot.outputDevices.length">{{ t(preparing ? 'Preparing connection…' : 'Create connection code') }}</button>
                <p v-if="!snapshot.outputDevices.length" class="small-copy">{{ t('Connect headphones or speakers, then refresh outputs below.') }}</p>
              </form>
              <div v-else-if="lab.running && !lab.sessionActive && (payload || preview)" class="connect-content">
                <div class="connection-code">
                  <div v-if="preview" class="preview-code"><DeviceIcon name="phone" :size="36" /><span>{{ t('Your connection code appears here') }}</span></div>
                  <img v-else-if="qr" class="connection-qr" :src="qr" :alt="t('Scan with SoniMesh on your phone to connect')" />
                  <div v-else class="connection-progress" role="status"><span v-if="!qrFailed" class="progress-ring" aria-hidden="true"></span><p>{{ t(qrFailed ? 'Could not display the code. Copy the invitation instead.' : 'Preparing your connection code…') }}</p></div>
                </div>
                <p class="connection-instruction">{{ t('On your phone, choose “Connect computer”.') }}</p>
                <div class="invitation-actions">
                  <button v-if="payload" class="button secondary" :disabled="working || copying" :aria-busy="copying" @click="copyInvitation"><span v-if="copying" class="progress-ring small" aria-hidden="true"></span>{{ t("Copy invitation instead") }}</button>
                  <button v-if="!preview" class="button secondary" :disabled="working" @click="changeAddress">{{ t("Change network") }}</button>
                </div>
                <button v-if="!preview && invitationHost" type="button" class="text-button copy-address" :disabled="working || copyingAddress" :aria-busy="copyingAddress" @click="copyAddress"><span v-if="copyingAddress" class="progress-ring small" aria-hidden="true"></span>{{ t("Computer address: {p0}", { p0: invitationHost }) }}</button>
                <div v-if="payload && copyFailed" class="invitation-fallback">
                  <label for="invitation-text">{{ t('Select invitation') }}</label><textarea id="invitation-text" readonly spellcheck="false" :aria-label="t('Connection invitation')" :value="payload" @focus="($event.target as HTMLTextAreaElement).select()" />
                </div>
              </div>
              <div v-else-if="lab.sessionActive" class="connected-content">
                <div class="connected-source"><DeviceIcon name="phone" :size="18" /><strong>{{ t("Connected Android phone") }}</strong></div>
                <p class="small-copy">{{ t("Control sharing from the SoniMesh app on your phone.") }}</p>
              </div>
              <div v-else-if="!lab.running" class="connect-content">
                <button class="button primary connect-button" :disabled="working || labHostsBusy || !snapshot.outputDevices.length" @click="prepare()">{{ t(preparing ? 'Preparing connection…' : 'Connect phone') }}</button>
                <p v-if="!snapshot.outputDevices.length" class="small-copy">{{ t("Connect headphones or speakers, then refresh outputs below.") }}</p>
              </div>
              <div v-else class="connection-progress" role="status"><span class="progress-ring" aria-hidden="true"></span><span class="sr-only">{{ t(state.title) }}</span></div>
            </template>
            <button v-if="lab.running" class="text-button disconnect" :disabled="working" @click="disconnect">{{ t(lab.sessionActive ? 'Disconnect phone' : 'Stop waiting') }}</button>
          </section>
        </template>
        <section v-if="snapshot && !bluetoothOpen && (lab.sessionActive || outputInventoryError || !snapshot.outputDevices.length || snapshot.output.selectionFallback)" class="receiver-card output-card" :aria-labelledby="outputInventoryError || !snapshot.outputDevices.length ? 'output-title' : undefined" :aria-label="outputInventoryError || !snapshot.outputDevices.length ? undefined : t('Audio output')">
          <div v-if="outputInventoryError || !snapshot.outputDevices.length" class="output-row"><span class="output-symbol"><DeviceIcon name="headphones" :size="18" /></span><div><h2 id="output-title">{{ t("Audio output") }}</h2><p class="actual-output">{{ actualOutput }}</p></div></div>
          <div v-if="outputInventoryError || !snapshot.outputDevices.length" class="output-notice" :role="outputInventoryError ? 'alert' : 'status'"><p class="small-copy">{{ t(outputInventoryError || 'No output devices found. Connect an output device, then refresh.') }}</p><button class="text-button" :disabled="working || preview" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button></div>
          <p v-if="!lab.running && snapshot.output.selectionFallback" class="small-copy">{{ t("Your saved output is unavailable. Using {p0}.", { p0: actualOutput }) }}</p>

          <div v-if="lab.sessionActive" class="active-output">
            <span class="active-output-label">{{ t("Audio output: {p0}", { p0: actualOutput }) }}</span>
            <button type="button" class="text-button" :disabled="working || preview" @click="toggleOutput">{{ t("Change") }}</button>
          </div>
          <div v-if="lab.sessionActive" class="phone-volume">
            <div class="volume-title"><label for="phone-volume">{{ t("Phone audio") }}</label><output for="phone-volume">{{ percent(volume) }}</output></div>
            <div class="volume-controls">
              <button class="sound-button" :aria-label="t('Mute phone audio')" :aria-pressed="Boolean(lab.muted)" :disabled="working || Boolean(snapshotError) || lab.muted == null" @click="toggleMute"><DeviceIcon :name="lab.muted ? 'muted' : 'volume'" :size="19" /></button>
              <input id="phone-volume" type="range" min="0" max="100" :value="volume" :aria-valuetext="percent(volume)" aria-describedby="volume-hint" :disabled="working || Boolean(snapshotError) || lab.volume == null" @input="volumeDraft = Number(($event.target as HTMLInputElement).value)" @change="changeVolume" />
            </div>
            <p id="volume-hint" class="small-copy">{{ t(volumeHint) }}</p>
          </div>
        </section>

        <details v-if="preview && snapshot && !bluetoothOpen" class="receiver-card preview-controls">
          <summary>{{ t("Preview states") }}</summary>
          <label for="preview-state">{{ t("Screen state") }}</label>
          <select id="preview-state" v-model="previewState"><option value="waiting">{{ t("Waiting for phone") }}</option><option value="receiving">{{ t("Receiving") }}</option><option value="interrupted">{{ t("Interrupted") }}</option><option value="output">{{ t("Output unavailable") }}</option><option value="stopped">{{ t("Stopped") }}</option></select>
        </details>
      </div>
    </div>

    <footer v-if="snapshot && !bluetoothOpen" class="receiver-footer">
      <button ref="helpButton" class="text-button" :aria-expanded="help" aria-controls="connection-help" @click="toggleHelp">{{ t("No sound? Get help") }}</button>
      <span class="local-network"><i aria-hidden="true"></i>{{ t("Local network") }}</span>
    </footer>
    </div>

    <div v-if="help && snapshot" class="modal-backdrop" @click.self="closeHelp">
      <section id="connection-help" ref="helpDialog" class="modal-card help-card" role="dialog" aria-modal="true" aria-labelledby="help-title" @keydown="onHelpKeydown">
        <header class="modal-heading">
          <h2 id="help-title" ref="helpHeading" tabindex="-1">{{ t("Let’s get your audio connected") }}</h2>
          <button class="icon-button" :aria-label="t('Close help')" :title="t('Close help')" @click="closeHelp"><X :size="16" aria-hidden="true" /></button>
        </header>
        <ol v-if="bluetoothOpen">
          <li>{{ t("Pair your phone in Windows Bluetooth settings. No phone app is needed.") }}</li>
          <li>{{ t("On your phone, connect to this computer in Bluetooth settings. If it keeps waiting, retry here.") }}</li>
          <li>{{ t("Bluetooth connected. Play media on your phone and adjust the sound in Windows.") }}</li>
        </ol>
        <ol v-else><li>{{ t("Keep both devices on the same local network.") }}</li><li>{{ t("On your phone, allow sharing and play audio in an app that supports capture.") }}</li><li>{{ t("Check phone audio mute, the selected output, and system volume.") }}</li></ol>
        <div v-if="!bluetoothOpen" class="help-actions">
          <button class="button secondary" :disabled="working || preview" @click="refreshOutputDevices">{{ t("Refresh outputs") }}</button>
          <button v-if="snapshot.capabilities?.outputTest" class="button secondary" :disabled="working || lab.running || !snapshot.selectedOutputId" @click="testOutput">{{ t("Test output") }}</button>
        </div>
        <p v-if="snapshot.capabilities?.outputTest && lab.running" class="small-copy">{{ t("Disconnect before playing a test tone.") }}</p>
        <p v-if="outputTestStatus" class="small-copy" role="status">{{ t(outputTestStatus) }}</p>
        <p class="small-copy">{{ t("Silence can have several causes. Some apps and protected content do not allow audio capture.") }}</p>
        <button v-if="available && !snapshotError && !preview && !lab.sessionActive && !bluetoothOpen" class="text-button" :disabled="working" aria-controls="connection-options" :aria-expanded="choosingNetwork" @click="changeAddress">{{ t("Change network") }}</button>
        <p class="small-copy">{{ t('Keyboard shortcuts: Ctrl+, Settings · Ctrl+Shift+M Mute · F5 Refresh') }}</p>
        <p class="developer-link"><a class="text-button" href="?tools=1">{{ t("Developer tools") }}</a></p>
      </section>
    </div>

    <SettingsPanel
      :open="settingsOpen"
      :settings="settings"
      :settings-loading="settingsLoading"
      :snapshot="snapshot"
      :actual-output="actualOutput"
      :output-value="outputValue"
      :bluetooth-open="bluetoothOpen"
      :autostart-busy="autostartBusy"
      :hide-on-autostart-busy="hideOnAutostartBusy"
      :output-busy="working"
      :output-inventory-error="outputInventoryError"
      :output-test-status="outputTestStatus"
      :settings-error="settingsError"
      @close="closeSettings"
      @set-autostart="setAutostart"
      @set-hide-on-autostart="setHideOnAutostart"
      @select-output="changeOutputTo"
      @refresh-outputs="refreshOutputDevices"
      @test-output="testOutput"
      @open-sound-settings="openWindowsSoundSettings"
      @open-startup-settings="openStartupSettings"
      @reload-settings="retrySettings"
      @open-help="openHelpFromSettings"
    />

    <TransitionGroup name="toast" tag="div" class="toast-stack" role="region" :aria-label="t('Notifications')">
      <div
        v-for="toast in toasts"
        :key="toast.id"
        class="toast"
        :class="`toast-${toast.kind}`"
        :role="toast.kind === 'error' ? 'alert' : 'status'"
        :data-toast-id="toast.id"
        @mouseenter="setToastHovered(toast.id, true)"
        @mouseleave="setToastHovered(toast.id, false)"
        @focusin="setToastFocused(toast.id, true)"
        @focusout="handleToastFocusOut(toast.id, $event)"
      >
        <CircleCheck v-if="toast.kind === 'success'" :size="16" aria-hidden="true" />
        <CircleAlert v-else-if="toast.kind === 'error'" :size="16" aria-hidden="true" />
        <Info v-else :size="16" aria-hidden="true" />
        <div class="toast-copy">
          <strong v-if="toast.title">{{ toast.title }}</strong>
          <p>{{ toast.message }}</p>
        </div>
        <button class="toast-close" :aria-label="t('Dismiss notification')" :title="t('Dismiss notification')" @click="dismissToast(toast.id)"><X :size="13" aria-hidden="true" /></button>
      </div>
    </TransitionGroup>
  </main>
</template>

<style scoped>
.receiver-background {
  width: 100%;
  min-height: 0;
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
</style>
