import type {
  BluetoothReceiver,
  DesktopBridge,
  DesktopBridgeInvoke,
  DesktopSettings,
  StartupContext,
  TauriGlobalRuntime,
} from './bridge-contract'
import type { DesktopSnapshot, JitterMode, LabSnapshot } from './types'

/**
 * Low-rate production adapter for the Tauri shell.
 *
 * The adapter owns no state and never carries media frames. The shell owns the
 * receiver session and returns the same redacted snapshot shape used by the
 * preview bridge.
 */
export class TauriDesktopBridge implements DesktopBridge {
  constructor(private readonly invoke: DesktopBridgeInvoke) {}

  startWindowDrag(): Promise<void> {
    return this.invoke<void>('desktop_window_start_drag')
  }

  hideWindow(): Promise<void> {
    return this.invoke<void>('desktop_window_hide')
  }

  startupContext(): Promise<StartupContext> {
    return this.invoke<StartupContext>('desktop_startup_context')
  }

  getSettings(): Promise<DesktopSettings> {
    return this.invoke<DesktopSettings>('desktop_get_settings')
  }

  setAutostart(enabled: boolean): Promise<DesktopSettings> {
    return this.invoke<DesktopSettings>('desktop_set_autostart', { enabled })
  }

  setHideOnAutostart(enabled: boolean): Promise<DesktopSettings> {
    return this.invoke<DesktopSettings>('desktop_set_hide_on_autostart', { enabled })
  }

  syncTrayLocale(locale: string): Promise<void> {
    return this.invoke<void>('desktop_sync_tray_locale', { locale })
  }

  takePendingOpenSettings(): Promise<boolean> {
    return this.invoke<boolean>('desktop_take_pending_open_settings')
  }

  openStartupSettings(): Promise<void> {
    return this.invoke<void>('desktop_open_startup_settings')
  }

  readonly bluetooth: BluetoothReceiver = {
    openSettings: () => this.invoke('desktop_bluetooth_settings'),
    sources: () => this.invoke('desktop_bluetooth_candidates'),
    connect: (generation, index) => this.invoke('desktop_bluetooth_connect', { generation, index }),
    status: () => this.invoke('desktop_bluetooth_status'),
    retry: () => this.invoke('desktop_bluetooth_retry'),
    disconnect: () => this.invoke('desktop_bluetooth_disconnect'),
  }

  snapshot(): Promise<DesktopSnapshot> {
    return this.call('desktop_snapshot')
  }

  startStream(): Promise<DesktopSnapshot> {
    return this.call('desktop_start_stream')
  }

  stopStream(): Promise<DesktopSnapshot> {
    return this.call('desktop_stop_stream')
  }

  selectOutput(deviceId: string | null): Promise<DesktopSnapshot> {
    return this.call('desktop_select_output', { deviceId })
  }

  refreshOutputDevices(): Promise<DesktopSnapshot> {
    return this.call('desktop_refresh_output_devices')
  }

  openSoundSettings(): Promise<void> {
    return this.invoke<void>('desktop_open_sound_settings')
  }

  testOutput(): Promise<void> {
    return this.invoke<void>('desktop_test_output')
  }

  labStart(options: {
    host: string
    startupBufferMs: number
    adaptive: boolean
    mediaPort: number
    controlPort: number
    initialVolume: number
  }): Promise<LabSnapshot> {
    return this.invoke<LabSnapshot>('desktop_lab_start', options)
  }

  labStop(): Promise<LabSnapshot> {
    return this.invoke<LabSnapshot>('desktop_lab_stop')
  }

  labControl(volume: number | null, muted: boolean | null, startupBufferMs: number | null = null): Promise<LabSnapshot> {
    return this.invoke<LabSnapshot>('desktop_lab_control', { volume, muted, startupBufferMs })
  }

  labSwitchOutput(outputId: string | null): Promise<LabSnapshot> {
    return this.invoke<LabSnapshot>('desktop_lab_switch_output', { outputId })
  }

  labHosts(): Promise<string[]> {
    return this.invoke<string[]>('desktop_lab_hosts')
  }

  setGain(gain: number): Promise<DesktopSnapshot> {
    return this.call('desktop_set_gain', { gain })
  }

  setMuted(muted: boolean): Promise<DesktopSnapshot> {
    return this.call('desktop_set_muted', { muted })
  }

  setJitterMode(mode: JitterMode): Promise<DesktopSnapshot> {
    return this.call('desktop_set_jitter_mode', { mode })
  }

  exportDiagnostics(): Promise<DesktopSnapshot> {
    return this.call('desktop_export_diagnostics')
  }

  createPairing(): Promise<DesktopSnapshot> {
    return this.call('desktop_create_pairing')
  }

  expirePairing(): Promise<DesktopSnapshot> {
    return this.call('desktop_expire_pairing')
  }

  revokePairing(): Promise<DesktopSnapshot> {
    return this.call('desktop_revoke_pairing')
  }

  simulateConnectionLost(): Promise<DesktopSnapshot> {
    return this.unsupported('connection-loss simulation')
  }

  simulateReconnected(): Promise<DesktopSnapshot> {
    return this.unsupported('reconnect simulation')
  }

  simulateSessionExpired(): Promise<DesktopSnapshot> {
    return this.unsupported('session-expiry simulation')
  }

  simulateOutputLost(): Promise<DesktopSnapshot> {
    return this.unsupported('output-loss simulation')
  }

  simulateOutputRestored(): Promise<DesktopSnapshot> {
    return this.unsupported('output-restore simulation')
  }

  simulatePairingConsumed(): Promise<DesktopSnapshot> {
    return this.unsupported('pairing-consumption simulation')
  }

  simulateMetricsBurst(): Promise<DesktopSnapshot> {
    return this.unsupported('metrics simulation')
  }

  simulateCommandRejection(): Promise<DesktopSnapshot> {
    return this.unsupported('command-rejection simulation')
  }

  resetPreview(): Promise<DesktopSnapshot> {
    return this.unsupported('preview reset')
  }

  private async call(command: string, args?: Record<string, unknown>): Promise<DesktopSnapshot> {
    const snapshot = await this.invoke<DesktopSnapshot>(command, args)
    return { ...snapshot, previewAdapter: false }
  }

  private unsupported(action: string): Promise<DesktopSnapshot> {
    return Promise.reject(new Error(`${action} is only available in the preview adapter`))
  }
}

/** Returns the shell invoke function with its Tauri core context preserved. */
export function tauriGlobalInvoke(): DesktopBridgeInvoke | undefined {
  if (typeof window === 'undefined') return undefined
  const runtime = window.__TAURI__
  return runtime?.core.invoke.bind(runtime.core)
}

/** Registers a Tauri shell event listener and returns its unlisten function. */
export async function listenForDesktopOpenSettings(handler: () => void): Promise<() => void> {
  if (typeof window === 'undefined') return () => {}
  const event = window.__TAURI__?.event
  if (!event) return () => {}
  return event.listen('desktop-open-settings', handler)
}
