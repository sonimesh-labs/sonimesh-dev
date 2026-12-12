import type { DesktopSnapshot, JitterMode, LabSnapshot } from './types'

export type BluetoothPlaybackState = 'idle' | 'waiting' | 'open'

export interface BluetoothSources {
  generation: number
  names: string[]
  ids: string[]
}

export interface BluetoothReceiver {
  openSettings(): Promise<void>
  sources(): Promise<BluetoothSources>
  connect(generation: number, index: number): Promise<BluetoothPlaybackState>
  status(): Promise<BluetoothPlaybackState>
  retry(): Promise<BluetoothPlaybackState>
  disconnect(): Promise<void>
}

export interface StartupContext {
  fromAutostart: boolean
}

export interface DesktopSettings {
  autostartEnabled: boolean
  autostartRegistered: boolean
  autostartUserDisabled: boolean
  autostartCommandMatches: boolean
  autostartStateValid: boolean
  hideOnAutostart: boolean
  trayLocale: string
  appVersion: string
}

export interface DesktopBridge {
  readonly bluetooth?: BluetoothReceiver
  /** Native window controls are exposed only by the Tauri shell. */
  startWindowDrag?(): Promise<void>
  hideWindow?(): Promise<void>
  startupContext(): Promise<StartupContext>
  getSettings(): Promise<DesktopSettings>
  setAutostart(enabled: boolean): Promise<DesktopSettings>
  setHideOnAutostart(enabled: boolean): Promise<DesktopSettings>
  syncTrayLocale(locale: string): Promise<void>
  takePendingOpenSettings(): Promise<boolean>
  openStartupSettings(): Promise<void>
  snapshot(): Promise<DesktopSnapshot>
  startStream(): Promise<DesktopSnapshot>
  stopStream(): Promise<DesktopSnapshot>
  selectOutput(deviceId: string | null): Promise<DesktopSnapshot>
  /** Re-enumerates desktop output devices and returns the updated snapshot. */
  refreshOutputDevices(): Promise<DesktopSnapshot>
  /** Opens the Windows sound settings page used to choose the Bluetooth playback device. */
  openSoundSettings(): Promise<void>
  /** Plays a short test tone through the currently selected desktop output. */
  testOutput(): Promise<void>
  labStart?(options: {
    host: string
    startupBufferMs: number
    adaptive: boolean
    mediaPort: number
    controlPort: number
    initialVolume: number
  }): Promise<LabSnapshot>
  labStop?(): Promise<LabSnapshot>
  labControl?(volume: number | null, muted: boolean | null, startupBufferMs?: number | null): Promise<LabSnapshot>
  labSwitchOutput?(outputId: string | null): Promise<LabSnapshot>
  labHosts?(): Promise<string[]>
  /** Publishes a bounded linear gain target; out-of-range or non-finite values are ignored. */
  setGain(gain: number): Promise<DesktopSnapshot>
  /** Publishes the per-stream mute flag. */
  setMuted(muted: boolean): Promise<DesktopSnapshot>
  /** Selects the bounded latency/jitter target preset. */
  setJitterMode(mode: JitterMode): Promise<DesktopSnapshot>
  /** Issues one bounded diagnostic export and returns the updated snapshot. */
  exportDiagnostics(): Promise<DesktopSnapshot>
  createPairing(): Promise<DesktopSnapshot>
  expirePairing(): Promise<DesktopSnapshot>
  revokePairing(): Promise<DesktopSnapshot>
  /** Preview-only: simulates losing the control connection from a trusted session. */
  simulateConnectionLost(): Promise<DesktopSnapshot>
  /** Preview-only: simulates a reconnected control connection returning to ready. */
  simulateReconnected(): Promise<DesktopSnapshot>
  /** Preview-only: simulates the trusted session expiring (trust or reconnect grace ends). */
  simulateSessionExpired(): Promise<DesktopSnapshot>
  /** Preview-only: simulates the active output device disappearing. */
  simulateOutputLost(): Promise<DesktopSnapshot>
  /** Preview-only: simulates a recreated output device resuming streaming. */
  simulateOutputRestored(): Promise<DesktopSnapshot>
  /** Preview-only: simulates the sender consuming the open pairing invitation. */
  simulatePairingConsumed(): Promise<DesktopSnapshot>
  /** Preview-only: simulates a burst of transport and recovery activity so counters visibly move. */
  simulateMetricsBurst(): Promise<DesktopSnapshot>
  /** Preview-only: rejects like a real bridge command so the error banner is exercisable. */
  simulateCommandRejection(): Promise<DesktopSnapshot>
  /** Preview-only: restores the initial synthetic state after preview simulations. */
  resetPreview(): Promise<DesktopSnapshot>
}

/** Minimal Tauri v2 IPC surface kept injectable for browser and unit tests. */
export type DesktopBridgeInvoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>

export interface TauriGlobalRuntime {
  core: {
    invoke: DesktopBridgeInvoke
  }
  event?: {
    listen(event: string, handler: () => void): Promise<() => void>
  }
}

declare global {
  interface Window {
    __TAURI__?: TauriGlobalRuntime
  }
}
