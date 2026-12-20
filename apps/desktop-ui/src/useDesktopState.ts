import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

import { desktopBridge } from './bridge'
import type { DesktopSnapshot, LabSnapshot } from './types'
import type { JitterMode } from './types'

const SNAPSHOT_POLL_INTERVAL_MS = 1_000

export function useDesktopState() {
  const snapshot = ref<DesktopSnapshot | null>(null)
  const busy = ref(false)
  const refreshing = ref(false)
  const controlError = ref<string | null>(null)
  const snapshotError = ref<string | null>(null)
  const outputInventoryError = ref<string | null>(null)
  const error = computed(() => snapshotError.value ?? controlError.value ?? outputInventoryError.value)
  const outputTestStatus = ref<string | null>(null)
  const refreshingDevices = ref(false)
  const labHosts = ref<string[]>([])
  const labHostsBusy = ref(false)
  const labHostsError = ref<string | null>(null)
  let snapshotPollTimer: ReturnType<typeof setInterval> | undefined
  let outputRefreshTimer: ReturnType<typeof setTimeout> | undefined
  let outputRefreshPending = false
  let mounted = false
  let snapshotRevision = 0
  let snapshotPollPaused = typeof document !== 'undefined' && document.visibilityState === 'hidden'

  function stopSnapshotPoll() {
    if (snapshotPollTimer !== undefined) {
      clearInterval(snapshotPollTimer)
      snapshotPollTimer = undefined
    }
  }

  function startSnapshotPoll() {
    if (!mounted || snapshotPollPaused || snapshotPollTimer !== undefined) return
    snapshotPollTimer = setInterval(() => {
      void refresh(false)
    }, SNAPSHOT_POLL_INTERVAL_MS)
  }

  function pausePolling() {
    snapshotPollPaused = true
    stopSnapshotPoll()
    if (outputRefreshTimer !== undefined) {
      clearTimeout(outputRefreshTimer)
      outputRefreshTimer = undefined
    }
  }

  function resumePolling() {
    const wasPaused = snapshotPollPaused
    snapshotPollPaused = false
    startSnapshotPoll()
    if (wasPaused) void refresh(false)
  }

  function scheduleOutputRefresh() {
    if (!mounted || !outputRefreshPending || snapshotPollPaused || busy.value || refreshingDevices.value || outputRefreshTimer !== undefined) return
    outputRefreshTimer = setTimeout(() => {
      outputRefreshTimer = undefined
      if (mounted && outputRefreshPending && !snapshotPollPaused && !busy.value && !refreshingDevices.value) void refreshOutputDevicesInBackground()
    }, 0)
  }

  function onWindowFocus() {
    resumePolling()
    if (!snapshot.value || snapshot.value.previewAdapter) return
    outputRefreshPending = true
    scheduleOutputRefresh()
  }

  function onWindowBlur() {
    pausePolling()
  }

  function onVisibilityChange() {
    if (document.visibilityState === 'hidden') {
      pausePolling()
      return
    }
    resumePolling()
    if (outputRefreshPending) scheduleOutputRefresh()
  }

  async function run(
    command: () => Promise<DesktopSnapshot | void>,
    failureMessage = 'The desktop control service did not accept this command.',
    onFailure?: (message: string) => void,
    clearCommandError = true,
  ) {
    if (busy.value) return

    snapshotRevision += 1
    busy.value = true
    if (clearCommandError) controlError.value = null
    try {
      const nextSnapshot = await command()
      if (nextSnapshot !== undefined) {
        snapshot.value = nextSnapshot
        snapshotError.value = null
      }
    } catch {
      if (onFailure) onFailure(failureMessage)
      else controlError.value = failureMessage
    } finally {
      busy.value = false
      scheduleOutputRefresh()
    }
  }

  async function refresh(clearCommandError = true) {
    if (busy.value || refreshing.value) return

    refreshing.value = true
    const requestRevision = snapshotRevision
    try {
      const nextSnapshot = await desktopBridge.snapshot()
      if (nextSnapshot !== undefined && requestRevision === snapshotRevision) {
        snapshot.value = nextSnapshot
        snapshotError.value = null
        if (clearCommandError) controlError.value = null
      }
    } catch {
      if (requestRevision === snapshotRevision) {
        snapshotError.value = 'The desktop control service is unavailable. Try refreshing.'
      }
    } finally {
      refreshing.value = false
    }
  }
  const start = () => run(() => desktopBridge.startStream())
  const stop = () => run(() => desktopBridge.stopStream())
  const selectOutput = (id: string | null) => {
    outputTestStatus.value = null
    return run(
      async () => {
        const nextSnapshot = await desktopBridge.selectOutput(id)
        outputInventoryError.value = null
        return nextSnapshot
      },
      'Could not select this output device. Refresh the device list and try again.',
    )
  }
  async function refreshOutputDevices() {
    await refreshOutputDevicesInternal(false)
  }

  async function refreshOutputDevicesInBackground() {
    await refreshOutputDevicesInternal(true)
  }

  async function refreshOutputDevicesInternal(background: boolean) {
    if (busy.value || refreshingDevices.value) return

    outputRefreshPending = false
    const previousSelectedOutputId = snapshot.value?.selectedOutputId ?? null
    refreshingDevices.value = true
    try {
      if (background) {
        const requestRevision = ++snapshotRevision
        try {
          const nextSnapshot = await desktopBridge.refreshOutputDevices()
          if (requestRevision !== snapshotRevision) return
          snapshotRevision += 1
          snapshot.value = nextSnapshot
          outputInventoryError.value = null
          if (nextSnapshot.selectedOutputId !== previousSelectedOutputId) {
            outputTestStatus.value = null
          }
        } catch {
          if (requestRevision !== snapshotRevision) return
          outputTestStatus.value = null
          outputInventoryError.value = 'Could not refresh output devices. Check the audio service and try again.'
        }
      } else {
        await run(async () => {
          const nextSnapshot = await desktopBridge.refreshOutputDevices()
          outputInventoryError.value = null
          if (nextSnapshot.selectedOutputId !== previousSelectedOutputId) {
            outputTestStatus.value = null
          }
          return nextSnapshot
        }, 'Could not refresh output devices. Check the audio service and try again.', (message) => {
          outputTestStatus.value = null
          outputInventoryError.value = message
        }, false)
      }
    } finally {
      refreshingDevices.value = false
      scheduleOutputRefresh()
    }
  }
  const testOutput = () => {
    outputTestStatus.value = null
    return run(
      async () => {
        const current = await desktopBridge.refreshOutputDevices()
        snapshot.value = current
        outputInventoryError.value = null
        await desktopBridge.testOutput()
        outputTestStatus.value = 'Test tone completed on the selected output.'
      },
      'Could not play a test tone on the selected output. Check the device and try again.',
    )
  }
  const labStart = (options: {
    host: string
    startupBufferMs: number
    adaptive: boolean
    mediaPort: number
    controlPort: number
    initialVolume: number
  }) => runLab(() => desktopBridge.labStart ? desktopBridge.labStart(options) : Promise.resolve(undefined))
  const labStop = () => runLab(() => desktopBridge.labStop ? desktopBridge.labStop() : Promise.resolve(undefined))
  const labControl = (volume: number | null, muted: boolean | null, startupBufferMs?: number | null) => runLab(() => desktopBridge.labControl ? desktopBridge.labControl(volume, muted, startupBufferMs) : Promise.resolve(undefined))
  const labSwitchOutput = (outputId: string | null) => runLab(
    () => desktopBridge.labSwitchOutput ? desktopBridge.labSwitchOutput(outputId) : Promise.resolve(undefined),
    outputId === null ? undefined : refreshOutputDevices,
  )
  async function refreshLabHosts() {
    if (busy.value || labHostsBusy.value) return
    labHostsBusy.value = true
    labHostsError.value = null
    try {
      labHosts.value = desktopBridge.labHosts ? await desktopBridge.labHosts() : []
    } catch {
      labHosts.value = []
      labHostsError.value = 'Could not list desktop addresses. Enter the address manually.'
    } finally {
      labHostsBusy.value = false
    }
  }
  async function runLab(
    command: () => Promise<LabSnapshot | undefined>,
    onFailure?: () => Promise<void>,
  ) {
    if (busy.value) return
    snapshotRevision += 1
    busy.value = true
    controlError.value = null
    let failureMessage: string | null = null
    try {
      const lab = await command()
      if (lab !== undefined && snapshot.value) snapshot.value = { ...snapshot.value, lab }
    } catch (error) {
      const message = errorMessage(error)
      failureMessage = message ?? 'The paired lab listener did not accept this command.'
      controlError.value = failureMessage
    } finally {
      busy.value = false
      scheduleOutputRefresh()
    }
    if (failureMessage) {
      await onFailure?.()
      controlError.value = failureMessage
    }
  }

  function errorMessage(error: unknown): string | null {
    const message = typeof error === 'string' ? error : error instanceof Error ? error.message : ''
    const trimmed = message.trim()
    return trimmed ? trimmed.slice(0, 240) : null
  }
  const setGain = (gain: number) => run(() => desktopBridge.setGain(gain))
  const setMuted = (muted: boolean) => run(() => desktopBridge.setMuted(muted))
  const setJitterMode = (mode: JitterMode) => run(() => desktopBridge.setJitterMode(mode))
  const exportDiagnostics = () => run(() => desktopBridge.exportDiagnostics())
  const createPairing = () => run(() => desktopBridge.createPairing())
  const expirePairing = () => run(() => desktopBridge.expirePairing())
  const revokePairing = () => run(() => desktopBridge.revokePairing())
  const simulateConnectionLost = () => run(() => desktopBridge.simulateConnectionLost())
  const simulateReconnected = () => run(() => desktopBridge.simulateReconnected())
  const simulateSessionExpired = () => run(() => desktopBridge.simulateSessionExpired())
  const simulateOutputLost = () => run(() => desktopBridge.simulateOutputLost())
  const simulateOutputRestored = () => run(() => desktopBridge.simulateOutputRestored())
  const simulatePairingConsumed = () => run(() => desktopBridge.simulatePairingConsumed())
  const simulateMetricsBurst = () => run(() => desktopBridge.simulateMetricsBurst())
  const simulateCommandRejection = () => run(() => desktopBridge.simulateCommandRejection())
  const resetPreview = () => run(() => desktopBridge.resetPreview())

  onMounted(() => {
    mounted = true
    window.addEventListener('focus', onWindowFocus)
    window.addEventListener('blur', onWindowBlur)
    document.addEventListener('visibilitychange', onVisibilityChange)
    if (!snapshotPollPaused) {
      void refresh(false)
      startSnapshotPoll()
    }
  })

  onBeforeUnmount(() => {
    mounted = false
    window.removeEventListener('focus', onWindowFocus)
    window.removeEventListener('blur', onWindowBlur)
    document.removeEventListener('visibilitychange', onVisibilityChange)
    if (outputRefreshTimer !== undefined) {
      clearTimeout(outputRefreshTimer)
      outputRefreshTimer = undefined
    }
    stopSnapshotPoll()
  })

  return {
    snapshot,
    busy,
    refreshing,
    error,
    snapshotError,
    controlError,
    outputInventoryError,
    outputTestStatus,
    refresh,
    start,
    stop,
    selectOutput,
    refreshOutputDevices,
    refreshingDevices,
    testOutput,
    labHosts,
    labHostsBusy,
    labHostsError,
    refreshLabHosts,
    labStart,
    labStop,
    labControl,
    labSwitchOutput,
    setGain,
    setMuted,
    setJitterMode,
    exportDiagnostics,
    createPairing,
    expirePairing,
    revokePairing,
    simulateConnectionLost,
    simulateReconnected,
    simulateSessionExpired,
    simulateOutputLost,
    simulateOutputRestored,
    simulatePairingConsumed,
    simulateMetricsBurst,
    simulateCommandRejection,
    resetPreview,
  }
}
