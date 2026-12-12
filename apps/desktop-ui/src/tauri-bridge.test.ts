import { describe, expect, it, vi } from 'vitest'

import { createDesktopBridge, PreviewDesktopBridge, TauriDesktopBridge } from './bridge'
import type { DesktopBridgeInvoke } from './bridge'
import { listenForDesktopOpenSettings } from './tauri-bridge'
import type { DesktopSnapshot } from './types'

function snapshot(): DesktopSnapshot {
  return {
    session: 'ready',
    outputDevices: [],
    selectedOutputId: null,
    gain: 1,
    muted: false,
    output: {
      selectionRetained: false,
      streamActive: false,
      faultReported: false,
      health: 'healthy',
    },
    pairing: { state: 'inactive', expiresInSeconds: null },
    reconnectRemainingMs: null,
    metrics: {
      authenticatedPackets: '0',
      duplicatePackets: '0',
      rejectedPackets: '0',
      latePackets: '0',
      reorderedPackets: '0',
      jitterResyncDroppedFrames: '0',
      plcFrames: '0',
      decodeErrors: '0',
      pcmUnderflows: '0',
      pcmRefillLimitHits: '0',
      pcmOverflows: '0',
      pcmDiscontinuities: '0',
      queuedPcmBlocks: 0,
      queuedPcmHighWaterBlocks: 0,
      jitterFrames: 0,
      jitterHighWaterFrames: 0,
      targetMinFrames: 1,
      targetMaxFrames: 2,
      targetFrames: 1,
      targetSmoothedJitterMs: 0,
      targetRaisedSteps: 0,
      targetLoweredSteps: 0,
      targetGatedTicks: '0',
      targetForcedPlayouts: '0',
      streamResets: '0',
      nominalInputSampleRateHz: 48_000,
      nominalOutputSampleRateHz: 48_000,
      driftAdjustmentPpm: 0,
      driftHardResyncs: '0',
      currentJitterMs: 0,
      playoutDelayMs: 20,
    },
    replies: [],
    diagnosticExports: [],
    previewAdapter: true,
  }
}

describe('TauriDesktopBridge', () => {
  it('selects the preview bridge when no shell runtime is available', () => {
    expect(createDesktopBridge()).toBeInstanceOf(PreviewDesktopBridge)
  })

  it('selects the production bridge when an invoke function is supplied', () => {
    const invoke: DesktopBridgeInvoke = async <T>() => snapshot() as T

    expect(createDesktopBridge(invoke)).toBeInstanceOf(TauriDesktopBridge)
  })

  it('binds the global Tauri core when selecting the runtime bridge', async () => {
    const previous = window.__TAURI__
    const core = {
      invoke<T>(command: string): Promise<T> {
        expect(this).toBe(core)
        expect(command).toBe('desktop_snapshot')
        return Promise.resolve(snapshot() as T)
      },
    }
    window.__TAURI__ = { core }

    try {
      await expect(createDesktopBridge().snapshot()).resolves.toMatchObject({ previewAdapter: false })
    } finally {
      window.__TAURI__ = previous
    }
  })

  it('maps production commands to low-rate IPC and marks snapshots as live', async () => {
    const calls: Array<[string, Record<string, unknown> | undefined]> = []
    const invoke: DesktopBridgeInvoke = async <T>(command: string, args?: Record<string, unknown>) => {
      calls.push([command, args])
      return snapshot() as T
    }
    const bridge = new TauriDesktopBridge(invoke)

    await bridge.startWindowDrag()
    await bridge.hideWindow()
    await bridge.startupContext()
    await bridge.getSettings()
    await bridge.setAutostart(true)
    await bridge.setHideOnAutostart(false)
    await bridge.syncTrayLocale('ja')
    await bridge.takePendingOpenSettings()
    await bridge.openStartupSettings()
    await bridge.snapshot()
    await bridge.startStream()
    await bridge.selectOutput('speakers')
    await bridge.selectOutput(null)
    await bridge.refreshOutputDevices()
    await bridge.testOutput()
    await bridge.setGain(0.5)
    await bridge.setMuted(true)
    await bridge.setJitterMode('stable')
    await bridge.exportDiagnostics()
    await bridge.createPairing()
    await bridge.expirePairing()
    await bridge.revokePairing()
    await bridge.labStart({ host: '127.0.0.1', startupBufferMs: 60, adaptive: false, mediaPort: 39094, controlPort: 47610, initialVolume: 0 })
    await bridge.labControl(42, null)
    await bridge.labControl(null, null, 80)
    await bridge.labSwitchOutput('wasapi:headphones')
    await bridge.labHosts()
    await bridge.labStop()

    expect(calls).toEqual([
      ['desktop_window_start_drag', undefined],
      ['desktop_window_hide', undefined],
      ['desktop_startup_context', undefined],
      ['desktop_get_settings', undefined],
      ['desktop_set_autostart', { enabled: true }],
      ['desktop_set_hide_on_autostart', { enabled: false }],
      ['desktop_sync_tray_locale', { locale: 'ja' }],
      ['desktop_take_pending_open_settings', undefined],
      ['desktop_open_startup_settings', undefined],
      ['desktop_snapshot', undefined],
      ['desktop_start_stream', undefined],
      ['desktop_select_output', { deviceId: 'speakers' }],
      ['desktop_select_output', { deviceId: null }],
      ['desktop_refresh_output_devices', undefined],
      ['desktop_test_output', undefined],
      ['desktop_set_gain', { gain: 0.5 }],
      ['desktop_set_muted', { muted: true }],
      ['desktop_set_jitter_mode', { mode: 'stable' }],
      ['desktop_export_diagnostics', undefined],
      ['desktop_create_pairing', undefined],
      ['desktop_expire_pairing', undefined],
      ['desktop_revoke_pairing', undefined],
      ['desktop_lab_start', { host: '127.0.0.1', startupBufferMs: 60, adaptive: false, mediaPort: 39094, controlPort: 47610, initialVolume: 0 }],
      ['desktop_lab_control', { volume: 42, muted: null, startupBufferMs: null }],
      ['desktop_lab_control', { volume: null, muted: null, startupBufferMs: 80 }],
      ['desktop_lab_switch_output', { outputId: 'wasapi:headphones' }],
      ['desktop_lab_hosts', undefined],
      ['desktop_lab_stop', undefined],
    ])
    await expect(bridge.snapshot()).resolves.toMatchObject({ previewAdapter: false })
  })

  it('preserves IPC failures for the UI error path', async () => {
    const invoke = vi.fn().mockRejectedValue(new Error('receiver unavailable'))
    const bridge = new TauriDesktopBridge(invoke)

    await expect(bridge.startStream()).rejects.toThrow('receiver unavailable')
  })

  it('does not expose preview-only controls in the production adapter', async () => {
    const bridge = new TauriDesktopBridge(vi.fn())

    await expect(bridge.simulateMetricsBurst()).rejects.toThrow('preview adapter')
    await expect(bridge.resetPreview()).rejects.toThrow('preview adapter')
  })

  it('listens for the tray settings event and returns its unlisten function', async () => {
    const previous = window.__TAURI__
    const unlisten = vi.fn()
    const handler = vi.fn()
    const listen = vi.fn().mockResolvedValue(unlisten)
    window.__TAURI__ = { core: { invoke: vi.fn() }, event: { listen } }

    try {
      await expect(listenForDesktopOpenSettings(handler)).resolves.toBe(unlisten)
      expect(listen).toHaveBeenCalledWith('desktop-open-settings', handler)
    } finally {
      window.__TAURI__ = previous
    }
  })

  it('treats missing Tauri events as a harmless no-op', async () => {
    const previous = window.__TAURI__
    window.__TAURI__ = undefined

    try {
      const unlisten = await listenForDesktopOpenSettings(vi.fn())
      expect(() => unlisten()).not.toThrow()
    } finally {
      window.__TAURI__ = previous
    }
  })
})
