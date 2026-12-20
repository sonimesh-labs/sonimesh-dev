import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DesktopSnapshot, LabSnapshot } from './types'
import { receiverState, invitationPayload } from './receiver-state'
import type { DesktopSettings } from './bridge-contract'

const bridge = vi.hoisted(() => ({
  snapshot: vi.fn(), labHosts: vi.fn(), labStart: vi.fn(), labStop: vi.fn(),
  labControl: vi.fn(), labSwitchOutput: vi.fn(), selectOutput: vi.fn(),
  refreshOutputDevices: vi.fn(), openSoundSettings: vi.fn(), testOutput: vi.fn(),
  startWindowDrag: vi.fn(), hideWindow: vi.fn(),
  startupContext: vi.fn(), getSettings: vi.fn(), setAutostart: vi.fn(),
  setHideOnAutostart: vi.fn(), syncTrayLocale: vi.fn(), takePendingOpenSettings: vi.fn(),
  openStartupSettings: vi.fn(),
  bluetooth: { openSettings: vi.fn(), sources: vi.fn(), connect: vi.fn(), status: vi.fn(), retry: vi.fn(), disconnect: vi.fn() },
}))
vi.mock('./bridge', async importOriginal => ({
  ...await importOriginal<typeof import('./bridge')>(), desktopBridge: bridge,
}))
import { PreviewDesktopBridge } from './bridge'
import App from './App.vue'
import { setLanguage } from './i18n'
enableAutoUnmount(afterEach)
afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  document.body.replaceChildren()
  setLanguage('system')
  localStorage.removeItem('sonimesh.desktop-mode')
  localStorage.removeItem('sonimesh.desktop-host')
})

let snapshot: DesktopSnapshot
const stopped: LabSnapshot = { running: false, status: 'Stopped', invitation: null }
const waiting: LabSnapshot = { running: true, status: 'Listening', invitation: 'aabb', mediaPort: 39094, sessionActive: false, outputId: 'default' }
const receiving: LabSnapshot = { ...waiting, sessionActive: true, volume: 60, muted: false,
  metrics: { packets: '10', rejected: '0', decoded: '10', peak: '0.1', plc: '0', decodeErrors: '0', buffered: '2', output: 'active', media: 'receiving' } }

beforeEach(async () => {
  vi.resetAllMocks()
  snapshot = { ...await new PreviewDesktopBridge().snapshot(), previewAdapter: false,
    capabilities: { receiver: false, pairing: false, streamControls: false, diagnostics: false, outputTest: true, lab: true },
    lab: stopped, output: { selectionRetained: true, streamActive: false, faultReported: false, health: 'healthy', followsSystemDefault: true } }
  bridge.snapshot.mockImplementation(async () => snapshot)
  bridge.labHosts.mockResolvedValue(['192.168.1.5'])
  bridge.labStart.mockResolvedValue(waiting)
  bridge.labStop.mockResolvedValue(stopped)
  bridge.openSoundSettings.mockResolvedValue(undefined)
  bridge.startWindowDrag.mockResolvedValue(undefined)
  bridge.hideWindow.mockResolvedValue(undefined)
  bridge.startupContext.mockResolvedValue({ fromAutostart: false })
  bridge.getSettings.mockResolvedValue({
    autostartEnabled: false, autostartRegistered: false, autostartUserDisabled: false,
    autostartCommandMatches: false, autostartStateValid: true,
    hideOnAutostart: true, trayLocale: 'en', appVersion: '0.1.0',
  })
  bridge.setAutostart.mockImplementation(async (enabled: boolean) => ({
    autostartEnabled: enabled, autostartRegistered: enabled, autostartUserDisabled: false,
    autostartCommandMatches: enabled, autostartStateValid: true,
    hideOnAutostart: true, trayLocale: 'en', appVersion: '0.1.0',
  }))
  bridge.setHideOnAutostart.mockImplementation(async (enabled: boolean) => ({
    autostartEnabled: true, autostartRegistered: true, autostartUserDisabled: false,
    autostartCommandMatches: true, autostartStateValid: true,
    hideOnAutostart: enabled, trayLocale: 'en', appVersion: '0.1.0',
  }))
  bridge.syncTrayLocale.mockResolvedValue(undefined)
  bridge.takePendingOpenSettings.mockResolvedValue(false)
  bridge.openStartupSettings.mockResolvedValue(undefined)
  bridge.bluetooth.sources.mockResolvedValue({ generation: 4, names: ['Test phone'], ids: ['test-id'] })
  bridge.bluetooth.status.mockResolvedValue('idle')
  bridge.bluetooth.connect.mockResolvedValue('waiting')
  bridge.bluetooth.retry.mockResolvedValue('open')
  bridge.bluetooth.disconnect.mockResolvedValue(undefined)
})

describe('receiver app', () => {
  it('starts only the LAN receiver waiting after login autostart', async () => {
    bridge.startupContext.mockResolvedValue({ fromAutostart: true })
    const wrapper = mount(App)
    await flushPromises()

    expect(bridge.labStart).toHaveBeenCalledWith({
      host: '192.168.1.5',
      startupBufferMs: 60,
      adaptive: false,
      mediaPort: 0,
      controlPort: 0,
      initialVolume: 60,
    })
    expect(bridge.bluetooth.sources).not.toHaveBeenCalled()
    expect(bridge.bluetooth.connect).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('Waiting for phone')
    expect(wrapper.text()).toContain('Ready for your phone')
  })

  it('retries the startup receiver after output devices become available', async () => {
    const outputDevices = snapshot.outputDevices
    snapshot.outputDevices = []
    bridge.startupContext.mockResolvedValue({ fromAutostart: true })
    vi.useFakeTimers()
    try {
      const wrapper = mount(App)
      await flushPromises()
      expect(bridge.labStart).not.toHaveBeenCalled()

      snapshot = { ...snapshot, outputDevices }
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()

      expect(bridge.labStart).toHaveBeenCalledTimes(1)
      expect(wrapper.text()).toContain('Waiting for phone')
    } finally {
      vi.useRealTimers()
    }
  })

  it('retries hidden startup waiting after desktop addresses become available', async () => {
    bridge.startupContext.mockResolvedValue({ fromAutostart: true })
    bridge.labHosts.mockRejectedValueOnce(new Error('network is not ready')).mockResolvedValue(['192.168.1.5'])
    vi.useFakeTimers()
    try {
      const wrapper = mount(App)
      await flushPromises()
      expect(bridge.labStart).not.toHaveBeenCalled()

      snapshot = { ...snapshot }
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()

      expect(bridge.labStart).toHaveBeenCalledTimes(1)
      expect(wrapper.text()).toContain('Waiting for phone')
    } finally {
      vi.useRealTimers()
    }
  })

  it('does not repeat automatic preparation while waiting for a network choice', async () => {
    bridge.labHosts.mockResolvedValue(['192.168.1.5', '10.0.0.2'])
    vi.useFakeTimers()
    try {
      const wrapper = mount(App)
      await flushPromises()

      expect(wrapper.find('#connection-options').exists()).toBe(true)
      expect(bridge.labStart).not.toHaveBeenCalled()
      expect(bridge.labHosts).toHaveBeenCalledOnce()
      expect(wrapper.text()).not.toContain('Preparing connection…')

      await vi.advanceTimersByTimeAsync(3000)
      await flushPromises()

      expect(bridge.labHosts).toHaveBeenCalledOnce()
      expect(wrapper.text()).not.toContain('Preparing connection…')
    } finally {
      vi.useRealTimers()
    }
  })

  it('hides Bluetooth when the native platform does not support it', async () => {
    snapshot.capabilities!.bluetooth = false
    const wrapper = mount(App)
    await flushPromises()
    expect(wrapper.findAll('button').some(button => button.text() === 'Bluetooth')).toBe(false)
    expect(bridge.bluetooth.sources).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('Ready for your phone')
  })

  it('opens the audio output switcher from the toolbar', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const outputButton = wrapper.get('.output-anchor .toolbar-action')

    expect(wrapper.get('#output-settings').isVisible()).toBe(false)
    await outputButton.trigger('click')
    expect(wrapper.get('#output-settings').isVisible()).toBe(true)
    expect(wrapper.get('#receiver-output').isVisible()).toBe(true)

    await wrapper.get('#output-settings').trigger('keydown', { key: 'Escape' })
    expect(wrapper.get('#output-settings').isVisible()).toBe(false)
    expect(document.activeElement).toBe(outputButton.element)
  })

  it('uses a custom Windows title bar with only minimize and close controls', async () => {
    vi.stubGlobal('navigator', {
      userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)',
      languages: ['en'],
      language: 'en',
    })
    const wrapper = mount(App)
    await flushPromises()

    const titlebar = wrapper.get('.window-titlebar')
    const controls = titlebar.findAll('.window-control')
    expect(titlebar.text()).toContain('SoniMesh')
    expect(controls).toHaveLength(2)
    expect(controls[0]!.attributes('aria-label')).toBe('Minimize to tray')
    expect(controls[1]!.attributes('aria-label')).toBe('Close to tray')

    await titlebar.trigger('mousedown', { button: 0 })
    await controls[0]!.trigger('click')
    await controls[1]!.trigger('click')
    expect(bridge.startWindowDrag).toHaveBeenCalledOnce()
    expect(bridge.hideWindow).toHaveBeenCalledTimes(2)
  })

  it('opens Windows sound settings for Bluetooth output', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const button = (label: string) => wrapper.findAll('button').find(item => item.text() === label)!

    await button('Bluetooth').trigger('click')
    await flushPromises()
    await wrapper.get('.output-anchor .toolbar-action').trigger('click')

    expect(wrapper.get('#output-settings').text()).toContain('Bluetooth uses the Windows playback device')
    await button('Open Windows sound settings').trigger('click')
    expect(bridge.openSoundSettings).toHaveBeenCalledOnce()

    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('#settings-dialog').text()).not.toContain('Current output:')
    expect(wrapper.get('#settings-dialog').text()).toContain('Bluetooth uses the Windows playback device')
  })

  it('keeps the connect action label stable while focus refreshes output devices', async () => {
    snapshot.lab = waiting
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('.disconnect').trigger('click')
    await flushPromises()

    let finishRefresh!: (value: DesktopSnapshot) => void
    bridge.refreshOutputDevices.mockImplementationOnce(() => new Promise<DesktopSnapshot>(resolve => { finishRefresh = resolve }))
    window.dispatchEvent(new Event('focus'))
    await new Promise(resolve => setTimeout(resolve, 10))
    await flushPromises()

    const connect = wrapper.findAll('button').find(item => item.text() === 'Connect phone')!
    expect(connect.attributes('disabled')).toBeUndefined()
    expect(connect.text()).toBe('Connect phone')

    finishRefresh(snapshot)
    await flushPromises()
    expect(connect.text()).toBe('Connect phone')
  })

  it('stops a pending local-network invitation before enabling Bluetooth and releases Bluetooth before returning', async () => {
    snapshot.lab = waiting
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const button = (label: string) => wrapper.findAll('button').find(item => item.text() === label)!
    await button('Bluetooth').trigger('click')
    await flushPromises()

    expect(bridge.labStop).toHaveBeenCalledOnce()
    expect(bridge.bluetooth.sources).toHaveBeenCalledOnce()
    expect(wrapper.find('.connection-qr').exists()).toBe(false)
    expect(wrapper.find('.bluetooth-state').exists()).toBe(false)
    expect(wrapper.get('form.bluetooth-source-form button').text()).toBe('Connect phone')
    expect(button('Bluetooth').attributes('aria-pressed')).toBe('true')
    expect(button('Local network').attributes('aria-pressed')).toBe('false')
    expect(wrapper.get('.toolbar-status').text()).toBe('Not connected')
    await wrapper.get('form.bluetooth-source-form').trigger('submit')
    await flushPromises()
    expect(bridge.bluetooth.connect).toHaveBeenCalledExactlyOnceWith(4, 0)
    expect(wrapper.text()).toContain('connect to this computer in Bluetooth settings')
    expect(wrapper.get('.toolbar-status').text()).toBe('Waiting for phone')
    await button('Retry Bluetooth connection').trigger('click')
    await flushPromises()
    expect(bridge.bluetooth.retry).toHaveBeenCalledOnce()
    expect(wrapper.text()).toContain('Bluetooth connected.')
    expect(wrapper.get('.toolbar-status').text()).toBe('Connected Android phone')

    bridge.bluetooth.disconnect.mockRejectedValueOnce(new Error('offline'))
    await button('Local network').trigger('click')
    await flushPromises()
    expect(wrapper.find('#bluetooth-title').exists()).toBe(true)
    expect(wrapper.find('[role=alert]').exists()).toBe(true)

    await button('Local network').trigger('click')
    await flushPromises()
    expect(bridge.bluetooth.disconnect).toHaveBeenCalledTimes(2)
    expect(wrapper.find('#bluetooth-title').exists()).toBe(false)
    expect(button('Local network').attributes('aria-pressed')).toBe('true')
    expect(wrapper.get('.toolbar-status').text()).toBe('Not connected')
    expect(document.activeElement).toBe(button('Local network').element)
    expect(bridge.labStart).not.toHaveBeenCalled()
  })

  it('pauses Bluetooth status polling while the window is hidden and refreshes on return', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = mount(App, { attachTo: document.body })
      await flushPromises()
      await wrapper.findAll('button').find(item => item.text() === 'Bluetooth')!.trigger('click')
      await flushPromises()
      await wrapper.get('form.bluetooth-source-form').trigger('submit')
      await flushPromises()
      const callsAfterConnect = bridge.bluetooth.status.mock.calls.length

      window.dispatchEvent(new Event('blur'))
      await vi.advanceTimersByTimeAsync(2_000)
      await flushPromises()
      expect(bridge.bluetooth.status).toHaveBeenCalledTimes(callsAfterConnect)

      window.dispatchEvent(new Event('focus'))
      await flushPromises()
      expect(bridge.bluetooth.status).toHaveBeenCalledTimes(callsAfterConnect + 1)
      wrapper.unmount()
    } finally { vi.useRealTimers() }
  })

  it('refreshes idle Bluetooth sources on focus with throttling', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = mount(App, { attachTo: document.body })
      await flushPromises()
      await wrapper.findAll('button').find(item => item.text() === 'Bluetooth')!.trigger('click')
      await flushPromises()
      expect(bridge.bluetooth.sources).toHaveBeenCalledOnce()

      bridge.bluetooth.sources.mockResolvedValue({ generation: 5, names: ['Test phone', 'Second phone'], ids: ['test-id', 'second-id'] })
      window.dispatchEvent(new Event('focus'))
      await flushPromises()
      expect(bridge.bluetooth.sources).toHaveBeenCalledOnce()

      await vi.advanceTimersByTimeAsync(5_000)
      window.dispatchEvent(new Event('focus'))
      await flushPromises()
      expect(bridge.bluetooth.sources).toHaveBeenCalledTimes(2)
      expect(wrapper.text()).toContain('Second phone')

      window.dispatchEvent(new Event('focus'))
      await flushPromises()
      expect(bridge.bluetooth.sources).toHaveBeenCalledTimes(2)

      await wrapper.findAll('button').find(item => item.text() === 'Open Bluetooth settings')!.trigger('click')
      await flushPromises()
      window.dispatchEvent(new Event('focus'))
      await flushPromises()
      expect(bridge.bluetooth.sources).toHaveBeenCalledTimes(3)
      wrapper.unmount()
    } finally { vi.useRealTimers() }
  })

  it('offers paired-device recovery actions when no Bluetooth sources are found', async () => {
    bridge.bluetooth.sources.mockResolvedValue({ generation: 5, names: [], ids: [] })
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(item => item.text() === 'Bluetooth')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('No paired Bluetooth sources found')
    expect(wrapper.find('.bluetooth-source-form').exists()).toBe(false)
    expect(wrapper.findAll('button').some(item => item.text() === 'Open Bluetooth settings')).toBe(true)
    expect(wrapper.findAll('button').some(item => item.text() === 'Refresh Bluetooth sources')).toBe(true)
    expect(bridge.bluetooth.connect).not.toHaveBeenCalled()
  })

  it('keeps Bluetooth unavailable until an active local-network session is stopped', async () => {
    snapshot.lab = receiving
    const wrapper = mount(App)
    await flushPromises()
    const bluetooth = wrapper.findAll('button').find(item => item.text() === 'Bluetooth')!
    expect(bluetooth.attributes('disabled')).toBeDefined()
    await bluetooth.trigger('click')
    expect(bridge.labStop).not.toHaveBeenCalled()
    expect(bridge.bluetooth.sources).not.toHaveBeenCalled()
  })

  it('reopens on the remembered Bluetooth page and stops a waiting local-network receiver', async () => {
    localStorage.setItem('sonimesh.desktop-mode', 'bluetooth')
    snapshot.lab = waiting
    const wrapper = mount(App)
    await flushPromises()

    expect(wrapper.find('#bluetooth-title').exists()).toBe(true)
    expect(bridge.labStop).toHaveBeenCalledOnce()
    expect(bridge.labStart).not.toHaveBeenCalled()
    expect(bridge.bluetooth.sources).toHaveBeenCalledOnce()
    expect(bridge.bluetooth.connect).not.toHaveBeenCalled()
  })

  it('remembers the selected mode after switching pages', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const button = (label: string) => wrapper.findAll('button').find(item => item.text() === label)!

    await button('Bluetooth').trigger('click')
    await flushPromises()
    expect(localStorage.getItem('sonimesh.desktop-mode')).toBe('bluetooth')

    await button('Local network').trigger('click')
    await flushPromises()
    expect(localStorage.getItem('sonimesh.desktop-mode')).toBe('localNetwork')
  })

  it('retries the initial snapshot without probing output devices and disables duplicate retries', async () => {
    bridge.snapshot.mockRejectedValueOnce(new Error('offline'))
    const wrapper = mount(App)
    await flushPromises()
    let finishRefresh!: (value: DesktopSnapshot) => void
    bridge.snapshot.mockImplementationOnce(() => new Promise<DesktopSnapshot>(resolve => { finishRefresh = resolve }))
    const retry = wrapper.findAll('button').find(button => button.text() === 'Try again')!
    await retry.trigger('click')
    expect(retry.attributes('disabled')).toBeDefined()
    expect(retry.attributes('aria-busy')).toBe('true')
    expect(bridge.refreshOutputDevices).not.toHaveBeenCalled()
    finishRefresh(snapshot)
    await flushPromises()
    expect(wrapper.text()).toContain('Ready for your phone')
    expect(wrapper.find('.empty-state').exists()).toBe(false)
  })
  it.each(['disconnect', 'language'])('keeps %s keyboard focus usable after disconnecting', async focusedControl => {
    snapshot.lab = receiving
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const disconnect = wrapper.get<HTMLButtonElement>('.disconnect')
    disconnect.element.focus()
    let finishStop!: (value: LabSnapshot) => void
    bridge.labStop.mockImplementationOnce(() => new Promise<LabSnapshot>(resolve => { finishStop = resolve }))
    await disconnect.trigger('click')
    const language = wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]').element
    if (focusedControl === 'language') language.focus()
    finishStop(stopped)
    await flushPromises()
    expect(wrapper.find('.disconnect').exists()).toBe(false)
    expect(document.activeElement).toBe(focusedControl === 'disconnect' ? wrapper.get('#connection-title').element : language)
  })
  it('keeps keyboard retry available when disconnect fails', async () => {
    snapshot.lab = receiving
    bridge.labStop.mockRejectedValueOnce(new Error('offline'))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const disconnect = wrapper.get<HTMLButtonElement>('.disconnect')
    disconnect.element.focus()
    await disconnect.trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(disconnect.element)
    expect(disconnect.attributes('disabled')).toBeUndefined()
    expect(wrapper.text()).toContain('The last action did not complete')
    expect(wrapper.get('.toast-error').text()).toContain('The last action did not complete')
    expect(wrapper.find('.connection-card').exists()).toBe(true)
  })
  it('prepares one real invitation with default audio settings and no experiment panels', async () => {
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).toHaveBeenCalledExactlyOnceWith({
      host: '192.168.1.5', startupBufferMs: 60, adaptive: false, mediaPort: 0, controlPort: 0, initialVolume: 60,
    })
    expect(wrapper.text()).toContain('Ready for your phone')
    expect(wrapper.text()).not.toContain('public test identity')
    expect(wrapper.text()).not.toContain('Experimental')
    expect(wrapper.text()).not.toContain('Recent control replies')
    expect(wrapper.text()).not.toContain('Start listening')
    expect(wrapper.findAll('select')).toHaveLength(1)
    expect(wrapper.find('#phone-volume').exists()).toBe(false)
  })
  it('offers address recovery instead of silently choosing localhost when discovery fails', async () => {
    bridge.labHosts.mockRejectedValue(new Error('offline'))
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).not.toHaveBeenCalled()
    expect(wrapper.find('#connection-address').exists()).toBe(true)
    expect(wrapper.text()).toContain('Could not list desktop addresses')
  })
  it('requires a visible network choice when multiple adapters are available', async () => {
    bridge.labHosts.mockResolvedValue(['10.0.0.1', '192.168.1.5'])
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).not.toHaveBeenCalled()
    await wrapper.get('#connection-address').setValue('192.168.1.5')
    expect(wrapper.find('.connection-card #connection-options').exists()).toBe(true)
    await wrapper.get('#connection-options').trigger('submit')
    await flushPromises()
    expect(bridge.labStart).toHaveBeenCalledWith(expect.objectContaining({ host: '192.168.1.5' }))
    expect(wrapper.text()).toContain('Computer address: 192.168.1.5')
  })
  it('reuses the last successful computer address when it is still available', async () => {
    localStorage.setItem('sonimesh.desktop-host', '192.168.1.5')
    bridge.labHosts.mockResolvedValue(['10.0.0.1', '192.168.1.5'])
    const wrapper = mount(App)
    await flushPromises()
    expect(wrapper.find('#connection-options').exists()).toBe(false)
    expect(bridge.labStart).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ host: '192.168.1.5' }))
  })
  it('falls back to the network form when the saved computer address is no longer available', async () => {
    localStorage.setItem('sonimesh.desktop-host', '192.168.1.9')
    bridge.labHosts.mockResolvedValue(['10.0.0.1', '192.168.1.5'])
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).not.toHaveBeenCalled()
    expect(wrapper.find('#connection-options').exists()).toBe(true)
    expect((wrapper.get('#connection-address').element as HTMLInputElement).value).toBe('')
  })
  it('ignores an invalid saved computer address', async () => {
    localStorage.setItem('sonimesh.desktop-host', '127.0.0.1')
    bridge.labHosts.mockResolvedValue(['10.0.0.1', '192.168.1.5'])
    const wrapper = mount(App)
    await flushPromises()
    expect(wrapper.find('#connection-options').exists()).toBe(true)
    expect((wrapper.get('#connection-address').element as HTMLInputElement).value).toBe('')
  })
  it('remembers the computer address after a successful connection', async () => {
    bridge.labHosts.mockResolvedValue(['10.0.0.1', '192.168.1.5'])
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#connection-address').setValue('10.0.0.1')
    await wrapper.get('#connection-options').trigger('submit')
    await flushPromises()
    expect(bridge.labStart).toHaveBeenLastCalledWith(expect.objectContaining({ host: '10.0.0.1' }))
    expect(localStorage.getItem('sonimesh.desktop-host')).toBe('10.0.0.1')
  })
  it('keeps the connection flow working when browser storage is unavailable', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked') })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked') })
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ host: '192.168.1.5' }))
    expect(wrapper.text()).toContain('Ready for your phone')
  })
  it('recreates the invitation after changing output while waiting', async () => {
    bridge.selectOutput.mockResolvedValue({ ...snapshot, lab: stopped, selectedOutputId: 'usb' })
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#receiver-output').setValue('usb')
    await flushPromises()
    expect(bridge.labStop).toHaveBeenCalledOnce()
    expect(bridge.selectOutput).toHaveBeenCalledWith('usb')
    expect(bridge.labStart).toHaveBeenCalledTimes(2)
  })
  it('recreates the invitation with a manually entered address when discovery is unavailable', async () => {
    bridge.labHosts.mockRejectedValue(new Error('offline'))
    bridge.selectOutput.mockResolvedValue({ ...snapshot, lab: stopped, selectedOutputId: 'usb' })
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#connection-address').setValue('192.168.1.5')
    await wrapper.get('#connection-options').trigger('submit')
    await flushPromises()

    await wrapper.get('#receiver-output').setValue('usb')
    await flushPromises()

    expect(wrapper.text()).toContain('Computer address: 192.168.1.5')
    expect(bridge.labStart).toHaveBeenCalledTimes(2)
    expect(bridge.labStart).toHaveBeenLastCalledWith(expect.objectContaining({ host: '192.168.1.5' }))
    expect(bridge.labHosts).toHaveBeenCalledOnce()
  })
  it.each([false, true])('requires a fresh network choice when reconnecting after the address is lost (discovery fails: %s)', async discoveryFails => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('.disconnect').trigger('click')
    await flushPromises()
    if (discoveryFails) bridge.labHosts.mockRejectedValueOnce(new Error('offline'))
    else bridge.labHosts.mockResolvedValueOnce(['192.168.2.8'])
    const reconnect = wrapper.get<HTMLButtonElement>('.connection-card .primary')
    reconnect.element.focus()
    await reconnect.trigger('click')
    await flushPromises()
    expect(bridge.labHosts).toHaveBeenCalledTimes(2)
    expect(bridge.labStart).toHaveBeenCalledOnce()
    const address = wrapper.get<HTMLInputElement>('#connection-address')
    expect(address.element.value).toBe('')
    expect(document.activeElement).toBe(address.element)
    expect(wrapper.find('.connection-qr').exists()).toBe(false)
    expect(wrapper.findAll('.address-choices button').map(button => button.text())).toEqual(discoveryFails ? [] : ['192.168.2.8'])
    await address.setValue('192.168.2.8')
    await wrapper.get('#connection-options').trigger('submit')
    await flushPromises()
    expect(bridge.labStart).toHaveBeenLastCalledWith(expect.objectContaining({ host: '192.168.2.8' }))
    expect(bridge.labStart).toHaveBeenCalledTimes(2)
  })
  it('keeps the selected network on reconnect when its address is still available', async () => {
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('.disconnect').trigger('click')
    await flushPromises()
    bridge.labHosts.mockResolvedValueOnce(['10.0.0.1', '192.168.1.5'])
    await wrapper.get('.connection-card .primary').trigger('click')
    await flushPromises()
    expect(bridge.labHosts).toHaveBeenCalledTimes(2)
    expect(bridge.labStart).toHaveBeenCalledTimes(2)
    expect(bridge.labStart).toHaveBeenLastCalledWith(expect.objectContaining({ host: '192.168.1.5' }))
    expect(wrapper.find('#connection-options').exists()).toBe(false)
  })
  it('waits for address discovery before changing output and recreating the invitation', async () => {
    const wrapper = mount(App)
    await flushPromises()
    let finishDiscovery!: (hosts: string[]) => void
    bridge.labHosts.mockImplementationOnce(() => new Promise<string[]>(resolve => { finishDiscovery = resolve }))
    await wrapper.findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
    await wrapper.get('#connection-options').findAll('button').find(button => button.text() === 'Cancel')!.trigger('click')
    expect(wrapper.find('#connection-options').exists()).toBe(false)
    expect(wrapper.get('#receiver-output').attributes('disabled')).toBeDefined()
    expect(bridge.labStop).not.toHaveBeenCalled()
    finishDiscovery(['192.168.1.5'])
    await flushPromises()
    expect(wrapper.get('#receiver-output').attributes('disabled')).toBeUndefined()
    bridge.selectOutput.mockResolvedValue({ ...snapshot, lab: stopped, selectedOutputId: 'usb' })
    await wrapper.get('#receiver-output').setValue('usb')
    await flushPromises()
    expect(bridge.selectOutput).toHaveBeenCalledWith('usb')
    expect(bridge.labStart).toHaveBeenCalledTimes(2)
    expect(wrapper.text()).toContain('Ready for your phone')
  })
  it('rejects loopback invitations on the everyday screen', async () => {
    bridge.labHosts.mockResolvedValue([])
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#connection-address').setValue('127.0.0.1')
    expect(wrapper.findAll('button').find(button => button.text() === 'Create connection code')!.attributes('disabled')).toBeDefined()
    expect(bridge.labStart).not.toHaveBeenCalled()
  })
  it('keeps the current invitation when network editing is dismissed', async () => {
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
    await flushPromises()
    expect(bridge.labStop).not.toHaveBeenCalled()
    await wrapper.get('#connection-address').setValue('192.168.1.8')
    await wrapper.get('#connection-options').findAll('button').find(button => button.text() === 'Cancel')!.trigger('click')
    await flushPromises()
    expect(wrapper.find('#connection-options').exists()).toBe(false)
    expect(wrapper.text()).toContain('Computer address: 192.168.1.5')
    expect(bridge.labStop).not.toHaveBeenCalled()
    expect(bridge.labStart).toHaveBeenCalledOnce()
  })
  it('replaces the waiting invitation only after a valid network form submission', async () => {
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
    await flushPromises()
    await wrapper.get('#connection-address').setValue('127.0.0.1')
    await wrapper.get('#connection-options').trigger('submit')
    await flushPromises()
    expect(bridge.labStop).not.toHaveBeenCalled()
    expect(wrapper.get('#connection-address').attributes('aria-invalid')).toBe('true')
    await wrapper.get('#connection-address').setValue('192.168.1.8')
    await wrapper.get('#connection-options').trigger('submit')
    await flushPromises()
    expect(bridge.labStop).toHaveBeenCalledOnce()
    expect(bridge.labStart).toHaveBeenLastCalledWith(expect.objectContaining({ host: '192.168.1.8' }))
  })
  it('returns to the open network form without discarding the draft', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
    await flushPromises()
    await wrapper.get('#connection-address').setValue('192.168.1.8')
    await wrapper.findAll('button').find(button => button.text() === 'No sound? Get help')!.trigger('click')
    await wrapper.get('#connection-help').findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
    expect((wrapper.get('#connection-address').element as HTMLInputElement).value).toBe('192.168.1.8')
    expect(document.activeElement).toBe(wrapper.get('#connection-address').element)
    expect(bridge.labStop).not.toHaveBeenCalled()
  })
  it('shows connection failure instead of an unavailable network form after polling fails', async () => {
    vi.useFakeTimers()
    try {
      const wrapper = mount(App, { attachTo: document.body })
      await flushPromises()
      await wrapper.findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
      await flushPromises()
      wrapper.get<HTMLInputElement>('#connection-address').element.focus()
      bridge.snapshot.mockRejectedValue(new Error('offline'))
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      expect(wrapper.find('#connection-options').exists()).toBe(false)
      expect(wrapper.get('#connection-title').text()).toBe('Connection status unavailable')
      expect(document.activeElement).toBe(wrapper.get('#connection-title').element)
      const languageButton = wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]').element
      languageButton.focus()
      snapshot.lab = waiting
      bridge.snapshot.mockResolvedValue(snapshot)
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      expect(wrapper.find('#connection-options').exists()).toBe(true)
      expect(document.activeElement).toBe(languageButton)
      wrapper.unmount()
    } finally { vi.useRealTimers() }
  })
  it('shows output recovery without requiring the help panel when no devices exist', async () => {
    snapshot.outputDevices = []
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).not.toHaveBeenCalled()
    expect(wrapper.get('.output-card').text()).toContain('Connect an output device, then refresh.')
    expect(wrapper.get('.output-card').findAll('button').some(button => button.text() === 'Refresh outputs')).toBe(true)
    expect(wrapper.find('#connection-help').exists()).toBe(false)
  })
  it.each(['network', 'language'])('discards a network draft on connection while preserving %s focus appropriately', async focusedControl => {
    vi.useFakeTimers()
    try {
      const wrapper = mount(App, { attachTo: document.body })
      await flushPromises()
      await wrapper.findAll('button').find(button => button.text() === 'Change network')!.trigger('click')
      await flushPromises()
      await wrapper.get('#connection-address').setValue('192.168.1.8')
      const focusedElement = focusedControl === 'network'
        ? wrapper.get<HTMLInputElement>('#connection-address').element
        : wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]').element
      focusedElement.focus()
      snapshot = { ...snapshot, lab: receiving }
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      expect(wrapper.find('#connection-options').exists()).toBe(false)
      expect(document.activeElement).toBe(focusedControl === 'network' ? wrapper.get('#connection-title').element : focusedElement)
      snapshot = { ...snapshot, lab: { ...waiting, status: 'Session ended; waiting for Android' } }
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      expect(wrapper.text()).toContain('Computer address: 192.168.1.5')
      expect(wrapper.text()).not.toContain('192.168.1.8')
      bridge.selectOutput.mockResolvedValue({ ...snapshot, lab: stopped, selectedOutputId: 'usb' })
      await wrapper.get('#receiver-output').setValue('usb')
      await flushPromises()
      expect(bridge.labStart).toHaveBeenLastCalledWith(expect.objectContaining({ host: '192.168.1.5' }))
      wrapper.unmount()
    } finally { vi.useRealTimers() }
  })
  it('preserves the slider draft until the receiver acknowledges the new volume', async () => {
    snapshot.lab = receiving
    let acknowledge!: (value: LabSnapshot) => void
    bridge.labControl.mockImplementation(() => new Promise<LabSnapshot>(resolve => { acknowledge = resolve }))
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#phone-volume').setValue('40')
    expect((wrapper.get('#phone-volume').element as HTMLInputElement).value).toBe('40')
    expect(wrapper.get('#phone-volume').attributes('aria-valuetext')).toBe('40%')
    acknowledge({ ...receiving, volume: 40 })
    await flushPromises()
    expect((wrapper.get('#phone-volume').element as HTMLInputElement).value).toBe('40')
  })
  it.each([
    [false, 0, 'Phone audio volume is zero', 'Turn up phone audio to listen.'],
    [true, 0, 'Phone audio is muted', 'Unmute and turn up phone audio to listen.'],
    [true, 60, 'Phone audio is muted', 'Muted · unmute to hear phone audio.'],
  ] as const)('explains the required audio recovery for muted=%s and volume=%s', async (muted, volume, title, hint) => {
    snapshot.lab = { ...receiving, muted, volume }
    const wrapper = mount(App)
    await flushPromises()
    expect(wrapper.get('#connection-title').text()).toBe(title)
    expect(wrapper.get('#volume-hint').text()).toBe(hint)
    expect(wrapper.get('.sound-button').attributes('aria-pressed')).toBe(String(muted))
  })
  it('continues to explain zero volume after unmuting', async () => {
    snapshot.lab = { ...receiving, muted: true, volume: 0 }
    bridge.labControl.mockResolvedValue({ ...receiving, muted: false, volume: 0 })
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('.sound-button').trigger('click')
    await flushPromises()
    expect(bridge.labControl).toHaveBeenCalledExactlyOnceWith(null, false, undefined)
    expect(wrapper.get('#connection-title').text()).toBe('Phone audio volume is zero')
    expect(wrapper.get('#volume-hint').text()).toBe('Turn up phone audio to listen.')
    expect(wrapper.get('.sound-button').attributes('aria-pressed')).toBe('false')
  })
  it('reveals selectable invitation text immediately after a clipboard failure', async () => {
    vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText: vi.fn().mockRejectedValue(new Error('denied')) } } }))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Copy invitation instead')!.trigger('click')
    await flushPromises()
    const text = wrapper.get<HTMLTextAreaElement>('#invitation-text').element
    expect(text.value).toBe(invitationPayload(waiting))
    text.focus()
    expect(text.selectionStart).toBe(0)
    expect(text.selectionEnd).toBe(text.value.length)
  })
  it('confirms a successful copy in a dismissable notification', async () => {
    vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText: vi.fn().mockResolvedValue(undefined) } } }))
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Copy invitation instead')!.trigger('click')
    await flushPromises()
    expect(wrapper.get('.toast-success').text()).toContain('Invitation copied.')
    await wrapper.get('.toast-close').trigger('click')
    expect(wrapper.find('.toast').exists()).toBe(false)
  })
  it('copies the computer address from the connection card', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText } } }))
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Computer address: 192.168.1.5')!.trigger('click')
    await flushPromises()
    expect(writeText).toHaveBeenCalledExactlyOnceWith('192.168.1.5')
    expect(wrapper.get('.toast-success').text()).toContain('Computer address copied.')
  })
  it('reports when the computer address cannot be copied', async () => {
    vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText: vi.fn().mockRejectedValue(new Error('denied')) } } }))
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Computer address: 192.168.1.5')!.trigger('click')
    await flushPromises()
    expect(wrapper.get('.toast-error').text()).toContain('Copy unavailable. Select the address instead.')
  })
  it('presents invitation copy and network change as secondary actions', async () => {
    const wrapper = mount(App)
    await flushPromises()
    const actions = wrapper.get('.invitation-actions').findAll('button')
    expect(actions.map(action => action.text())).toEqual(['Copy invitation instead', 'Change network'])
    expect(actions.every(action => action.classes().includes('secondary'))).toBe(true)
  })
  it('opens settings with Ctrl+,', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const event = new KeyboardEvent('keydown', { key: ',', code: 'Comma', ctrlKey: true, cancelable: true })
    window.dispatchEvent(event)
    await flushPromises()
    expect(event.defaultPrevented).toBe(true)
    expect(wrapper.find('#settings-dialog').exists()).toBe(true)
  })
  it('toggles phone audio mute with Ctrl+Shift+M', async () => {
    snapshot.lab = receiving
    bridge.labControl.mockResolvedValue({ ...receiving, muted: true })
    const wrapper = mount(App)
    await flushPromises()
    const event = new KeyboardEvent('keydown', { key: 'M', code: 'KeyM', ctrlKey: true, shiftKey: true, cancelable: true })
    window.dispatchEvent(event)
    await flushPromises()
    expect(event.defaultPrevented).toBe(true)
    expect(bridge.labControl).toHaveBeenCalledExactlyOnceWith(null, true, undefined)
  })
  it('refreshes the connection with F5', async () => {
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.snapshot).toHaveBeenCalledTimes(1)
    const event = new KeyboardEvent('keydown', { key: 'F5', cancelable: true })
    window.dispatchEvent(event)
    await flushPromises()
    expect(event.defaultPrevented).toBe(true)
    expect(bridge.snapshot).toHaveBeenCalledTimes(2)
  })
  it('lists keyboard shortcuts in help', async () => {
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'No sound? Get help')!.trigger('click')
    expect(wrapper.get('#connection-help').text()).toContain('Keyboard shortcuts: Ctrl+, Settings · Ctrl+Shift+M Mute · F5 Refresh')
  })
  it('shows the local-network footer label without a static status dot', async () => {
    const wrapper = mount(App)
    await flushPromises()
    const footer = wrapper.get('.receiver-footer')
    expect(footer.text()).toContain('Local network')
    expect(footer.find('.local-network i').exists()).toBe(false)
  })
  it('pauses notification dismissal while hovered or focused', async () => {
    vi.useFakeTimers()
    try {
      vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText: vi.fn().mockResolvedValue(undefined) } } }))
      const wrapper = mount(App, { attachTo: document.body })
      await flushPromises()
      await wrapper.findAll('button').find(button => button.text() === 'Copy invitation instead')!.trigger('click')
      await flushPromises()
      const toast = wrapper.get('.toast-success')

      await toast.trigger('mouseenter')
      await vi.advanceTimersByTimeAsync(10_000)
      expect(wrapper.find('.toast-success').exists()).toBe(true)

      await toast.trigger('mouseleave')
      toast.get<HTMLButtonElement>('.toast-close').element.focus()
      await toast.trigger('focusin')
      await vi.advanceTimersByTimeAsync(10_000)
      expect(wrapper.find('.toast-success').exists()).toBe(true)

      await toast.trigger('focusout', { relatedTarget: document.body })
      await vi.advanceTimersByTimeAsync(4_999)
      expect(wrapper.find('.toast-success').exists()).toBe(true)
      await vi.advanceTimersByTimeAsync(1)
      expect(wrapper.find('.toast-success').exists()).toBe(false)
    } finally {
      vi.useRealTimers()
    }
  })
  it('ignores a clipboard result for an invitation that has been withdrawn', async () => {
    let finishCopy!: () => void
    vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText: vi.fn(() => new Promise<void>(resolve => { finishCopy = resolve })) } } }))
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'Copy invitation instead')!.trigger('click')
    await wrapper.get('.disconnect').trigger('click')
    await flushPromises()
    finishCopy()
    await flushPromises()
    expect(wrapper.text()).not.toContain('Invitation copied.')
  })
  it('returns keyboard focus to help after dismissing it with Escape', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const helpButton = wrapper.findAll('button').find(button => button.text() === 'No sound? Get help')!
    await helpButton.trigger('click')
    expect(document.activeElement).toBe(wrapper.get('#help-title').element)
    await wrapper.get('#connection-help').trigger('keydown', { key: 'Escape' })
    expect(wrapper.find('#connection-help').exists()).toBe(false)
    expect(document.activeElement).toBe(helpButton.element)
  })
  it('keeps keyboard focus inside the help dialog and wraps at both ends', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'No sound? Get help')!.trigger('click')
    const dialog = wrapper.get('#connection-help')
    const controls = dialog.findAll('button, a[href]')
    const first = controls[0]!
    const last = controls[controls.length - 1]!
    const firstElement = first.element as HTMLElement
    const lastElement = last.element as HTMLElement

    lastElement.focus()
    await last.trigger('keydown', { key: 'Tab' })
    expect(document.activeElement).toBe(firstElement)

    firstElement.focus()
    await first.trigger('keydown', { key: 'Tab', shiftKey: true })
    expect(document.activeElement).toBe(lastElement)
  })
  it('opens the settings panel from the toolbar and restores focus on Escape', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const settings = wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]')
    await settings.trigger('click')
    await flushPromises()
    expect(wrapper.get('#settings-dialog').attributes('role')).toBe('dialog')
    expect(document.activeElement).toBe(wrapper.get('#settings-title').element)
    expect(settings.attributes('aria-expanded')).toBe('true')
    await wrapper.get('#settings-dialog').trigger('keydown', { key: 'Escape' })
    expect(wrapper.find('#settings-dialog').exists()).toBe(false)
    expect(settings.attributes('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(settings.element)
  })

  it('isolates the receiver background from assistive technology while settings is open', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const background = wrapper.get('#receiver-background')
    const settings = wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]')

    expect(background.attributes('aria-hidden')).toBeUndefined()
    expect(background.attributes('inert')).toBeUndefined()

    await settings.trigger('click')
    await flushPromises()

    expect(background.attributes('aria-hidden')).toBe('true')
    expect(background.attributes('inert')).toBeDefined()
    expect(background.find('#settings-dialog').exists()).toBe(false)
    expect(wrapper.get('#settings-dialog').attributes('aria-modal')).toBe('true')

    await wrapper.get('#settings-dialog').trigger('keydown', { key: 'Escape' })
    await flushPromises()

    expect(background.attributes('aria-hidden')).toBeUndefined()
    expect(background.attributes('inert')).toBeUndefined()
  })

  it('selects a language inside settings without closing the panel', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const settings = wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]')
    await settings.trigger('click')
    await flushPromises()
    const language = wrapper.get('#settings-dialog select[aria-label="Language"]')
    await language.setValue('ja')
    expect(wrapper.find('#settings-dialog').exists()).toBe(true)
    expect(document.documentElement.lang).toBe('ja')
    expect((language.element as HTMLSelectElement).value).toBe('ja')
  })

  it('closes settings when pressing the backdrop', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('#settings-dialog').exists()).toBe(true)
    await wrapper.get('.settings-backdrop').trigger('click')
    expect(wrapper.find('#settings-dialog').exists()).toBe(false)
  })

  it('applies an autostart change without closing settings', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()
    const autostart = wrapper.get('[role="switch"][aria-labelledby="autostart-label"]')

    await autostart.trigger('click')
    await flushPromises()

    expect(bridge.setAutostart).toHaveBeenCalledWith(true)
    expect(autostart.attributes('aria-checked')).toBe('true')
    expect(wrapper.find('#settings-dialog').exists()).toBe(true)
  })

  it('ignores a stale settings load after reopening settings', async () => {
    let resolveFirst!: (value: DesktopSettings) => void
    let resolveSecond!: (value: DesktopSettings) => void
    bridge.getSettings
      .mockImplementationOnce(() => new Promise<DesktopSettings>(resolve => { resolveFirst = resolve }))
      .mockImplementationOnce(() => new Promise<DesktopSettings>(resolve => { resolveSecond = resolve }))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()

    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()
    const autostart = wrapper.get('[role="switch"][aria-labelledby="autostart-label"]')
    expect(autostart.attributes('disabled')).toBeDefined()

    resolveSecond({
      autostartEnabled: true, autostartRegistered: true, autostartUserDisabled: false,
      autostartCommandMatches: true, autostartStateValid: true,
      hideOnAutostart: true, trayLocale: 'en', appVersion: '0.1.0',
    })
    await flushPromises()
    expect(autostart.attributes('aria-checked')).toBe('true')

    resolveFirst({
      autostartEnabled: false, autostartRegistered: false, autostartUserDisabled: false,
      autostartCommandMatches: false, autostartStateValid: true,
      hideOnAutostart: true, trayLocale: 'en', appVersion: '0.1.0',
    })
    await flushPromises()
    expect(autostart.attributes('aria-checked')).toBe('true')
  })

  it('lets a pending settings mutation win over a read started while it is closing', async () => {
    let resolveWrite!: (value: DesktopSettings) => void
    let resolveRead!: (value: DesktopSettings) => void
    const initial = {
      autostartEnabled: false, autostartRegistered: false, autostartUserDisabled: false,
      autostartCommandMatches: false, autostartStateValid: true,
      hideOnAutostart: true, trayLocale: 'en' as const, appVersion: '0.1.0',
    }
    bridge.getSettings
      .mockResolvedValueOnce(initial)
      .mockResolvedValueOnce(initial)
      .mockImplementationOnce(() => new Promise<DesktopSettings>(resolve => {
        resolveRead = resolve
      }))
    bridge.setAutostart.mockImplementationOnce(() => new Promise<DesktopSettings>(resolve => {
      resolveWrite = resolve
    }))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()

    await wrapper.get('[role="switch"][aria-labelledby="autostart-label"]').trigger('click')
    await flushPromises()
    await wrapper.get('button[aria-label="Close settings"]').trigger('click')
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()

    const reopened = wrapper.get('[role="switch"][aria-labelledby="autostart-label"]')
    expect(reopened.attributes('aria-checked')).toBe('false')
    expect(reopened.attributes('disabled')).toBeDefined()

    resolveWrite({
      autostartEnabled: true, autostartRegistered: true, autostartUserDisabled: false,
      autostartCommandMatches: true, autostartStateValid: true,
      hideOnAutostart: true, trayLocale: 'en', appVersion: '0.1.0',
    })
    await flushPromises()
    expect(reopened.attributes('aria-checked')).toBe('true')
    expect(reopened.attributes('disabled')).toBeUndefined()
    expect(wrapper.text()).not.toContain('Loading settings')

    resolveRead(initial)
    await flushPromises()
    expect(reopened.attributes('aria-checked')).toBe('true')
  })

  it('keeps the previous autostart value and shows a recoverable error on failure', async () => {
    bridge.setAutostart.mockRejectedValueOnce(new Error('registry unavailable'))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()
    const autostart = wrapper.get('[role="switch"][aria-labelledby="autostart-label"]')

    await autostart.trigger('click')
    await flushPromises()

    expect(autostart.attributes('aria-checked')).toBe('false')
    expect(wrapper.find('#settings-dialog [role="alert"]').exists()).toBe(true)
    expect(wrapper.find('.toast-error').exists()).toBe(false)
    const retry = wrapper.findAll('button').find(button => button.text() === 'Try again')!
    await retry.trigger('click')
    await flushPromises()

    expect(bridge.setAutostart).toHaveBeenCalledTimes(2)
    expect(autostart.attributes('aria-checked')).toBe('true')
    expect(wrapper.find('#settings-dialog [role="alert"]').exists()).toBe(false)
  })

  it('keeps the previous hide-on-autostart value and retries the requested value', async () => {
    bridge.getSettings.mockResolvedValue({
      autostartEnabled: true, autostartRegistered: true, autostartUserDisabled: false,
      autostartCommandMatches: true, autostartStateValid: true,
      hideOnAutostart: true, trayLocale: 'en', appVersion: '0.1.0',
    })
    bridge.setHideOnAutostart.mockRejectedValueOnce(new Error('preferences unavailable'))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()
    const hide = wrapper.get('[role="switch"][aria-labelledby="hide-on-autostart-label"]')

    await hide.trigger('click')
    await flushPromises()

    expect(hide.attributes('aria-checked')).toBe('true')
    expect(wrapper.find('#settings-dialog [role="alert"]').exists()).toBe(true)
    await wrapper.findAll('button').find(button => button.text() === 'Try again')!.trigger('click')
    await flushPromises()

    expect(bridge.setHideOnAutostart).toHaveBeenCalledTimes(2)
    expect(bridge.setHideOnAutostart).toHaveBeenLastCalledWith(false)
    expect(hide.attributes('aria-checked')).toBe('false')
  })

  it('reports a tray localization failure without duplicating live regions', async () => {
    bridge.syncTrayLocale.mockRejectedValueOnce(new Error('tray unavailable'))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()

    expect(wrapper.get('.toast-error').text()).toContain('Could not update the tray language')
    expect(wrapper.get('.toast-stack').attributes('aria-live')).toBeUndefined()
    expect(wrapper.get('.toast-error').attributes('role')).toBe('alert')
  })

  it('reports a settings mutation failure when the panel was closed while it was pending', async () => {
    let rejectWrite!: (reason: Error) => void
    bridge.setAutostart.mockImplementationOnce(() => new Promise<DesktopSettings>((_resolve, reject) => {
      rejectWrite = reject
    }))
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()

    await wrapper.get('[role="switch"][aria-labelledby="autostart-label"]').trigger('click')
    await flushPromises()
    await wrapper.get('button[aria-label="Close settings"]').trigger('click')
    await flushPromises()
    rejectWrite(new Error('registry unavailable'))
    await flushPromises()

    expect(wrapper.find('#settings-dialog').exists()).toBe(false)
    expect(wrapper.get('.toast-error').text()).toContain('Startup and background')
  })

  it('uses the main output selection path from settings', async () => {
    bridge.selectOutput.mockResolvedValue({ ...snapshot, selectedOutputId: 'usb' })
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.get('[aria-controls="settings-dialog"]').trigger('click')
    await flushPromises()

    await wrapper.get('#settings-dialog .settings-field select').setValue('usb')
    await flushPromises()

    expect(bridge.selectOutput).toHaveBeenCalledWith('usb')
  })

  it('opens settings when the tray emits its settings command', async () => {
    const previous = window.__TAURI__
    let openSettings: (() => void) | undefined
    const listen = vi.fn(async (_event: string, handler: () => void) => {
      openSettings = handler
      return vi.fn()
    })
    window.__TAURI__ = { core: { invoke: vi.fn() }, event: { listen } }

    try {
      const wrapper = mount(App, { attachTo: document.body })
      await flushPromises()
      expect(listen).toHaveBeenCalledWith('desktop-open-settings', expect.any(Function))

      bridge.takePendingOpenSettings.mockResolvedValueOnce(true)
      openSettings!()
      await flushPromises()

      expect(wrapper.find('#settings-dialog').exists()).toBe(true)
      expect(bridge.takePendingOpenSettings).toHaveBeenCalled()
    } finally {
      window.__TAURI__ = previous
    }
  })

  it('opens settings when a tray request was queued before the listener mounted', async () => {
    bridge.takePendingOpenSettings.mockResolvedValueOnce(true)
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()

    expect(bridge.takePendingOpenSettings).toHaveBeenCalled()
    expect(wrapper.find('#settings-dialog').exists()).toBe(true)
  })

  it('opens Bluetooth guidance from settings and returns focus to settings', async () => {
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    await wrapper.findAll('button').find(item => item.text() === 'Bluetooth')!.trigger('click')
    await flushPromises()
    const settings = wrapper.get<HTMLButtonElement>('[aria-controls="settings-dialog"]')
    await settings.trigger('click')
    await flushPromises()

    await wrapper.findAll('button').find(item => item.text() === 'No sound? Get help')!.trigger('click')
    await flushPromises()

    expect(wrapper.find('#settings-dialog').exists()).toBe(false)
    expect(wrapper.get('#connection-help').text()).toContain('Pair your phone in Windows Bluetooth settings')
    expect(wrapper.get('#connection-help').text()).not.toContain('Keep both devices on the same local network')
    expect(document.activeElement).toBe(wrapper.get('#help-title').element)

    await wrapper.get('#connection-help').trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(wrapper.find('#connection-help').exists()).toBe(false)
    expect(document.activeElement).toBe(settings.element)
  })

  it('allows retrying output selection after an earlier failure', async () => {
    bridge.labHosts.mockResolvedValue([])
    bridge.selectOutput.mockRejectedValueOnce(new Error('unavailable')).mockResolvedValueOnce(snapshot)
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#receiver-output').setValue('usb')
    await flushPromises()
    await wrapper.get('#receiver-output').setValue('default')
    await flushPromises()
    expect(bridge.selectOutput).toHaveBeenCalledTimes(2)
  })
  it('does not invalidate the stream or lose command feedback on a successful poll', async () => {
    snapshot.lab = receiving
    bridge.labControl.mockRejectedValue(new Error('Control failed'))
    vi.useFakeTimers()
    try {
      const wrapper = mount(App)
      await flushPromises()
      await wrapper.get('[aria-label="Mute phone audio"]').trigger('click')
      await flushPromises()
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      expect(wrapper.text()).toContain('Receiving phone audio')
      expect(wrapper.text()).toContain('The action could not be completed. Check the connection and audio output, then try again.')
      expect(wrapper.get('#phone-volume').attributes('disabled')).toBeUndefined()
      wrapper.unmount()
    } finally { vi.useRealTimers() }
  })
  it('keeps reception and mute available after an output inventory failure', async () => {
    snapshot.lab = receiving
    bridge.refreshOutputDevices.mockRejectedValue(new Error('inventory offline'))
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'No sound? Get help')!.trigger('click')
    await wrapper.findAll('button').find(button => button.text() === 'Refresh outputs')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Receiving phone audio')
    expect(wrapper.text()).toContain('Could not refresh output devices')
    expect(wrapper.get('[aria-label="Mute phone audio"]').attributes('disabled')).toBeUndefined()
  })
  it('controls the active audio stream and disconnects through the real bridge', async () => {
    snapshot.lab = receiving
    bridge.labControl.mockResolvedValue({ ...receiving, muted: true })
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('Receiving phone audio')
    expect(wrapper.find('.connection-qr').exists()).toBe(false)
    await wrapper.get('[aria-label="Mute phone audio"]').trigger('click')
    await flushPromises()
    expect(bridge.labControl).toHaveBeenCalledWith(null, true, undefined)
    expect(wrapper.text()).toContain('Phone audio is muted')
    await wrapper.get('.disconnect').trigger('click')
    await flushPromises()
    expect(bridge.labStop).toHaveBeenCalledOnce()
    expect(wrapper.text()).toContain('Connect your phone')
    expect(bridge.labStart).not.toHaveBeenCalled()
  })
  it('shows the active output device in the session card and opens output selection', async () => {
    snapshot.lab = receiving
    const wrapper = mount(App, { attachTo: document.body })
    await flushPromises()
    const activeOutput = wrapper.get('.output-card .active-output')
    expect(activeOutput.text()).toContain('Audio output: System default output')
    await activeOutput.get('button').trigger('click')
    expect(wrapper.get('#output-settings').isVisible()).toBe(true)
  })
  it('shows only the acknowledged output while a switch is pending', async () => {
    snapshot.lab = receiving
    bridge.labSwitchOutput.mockResolvedValue({ ...receiving, outputSwitch: { id: '1', status: 'pending' } })
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#receiver-output').setValue('usb')
    await flushPromises()
    expect(bridge.labSwitchOutput).toHaveBeenCalledWith('usb')
    expect(wrapper.get('.actual-output').text()).toBe('System default output')
    expect(wrapper.text()).toContain('Switching output')
    expect(wrapper.get('#receiver-output').attributes('disabled')).toBeDefined()
  })
  it('suppresses a stale receiving claim after polling fails and permits disconnect', async () => {
    snapshot.lab = receiving
    vi.useFakeTimers()
    try {
      const wrapper = mount(App)
      await flushPromises()
      bridge.snapshot.mockRejectedValue(new Error('offline'))
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      expect(wrapper.text()).toContain('Connection status unavailable')
      expect(wrapper.text()).not.toContain('Receiving phone audio')
      expect(wrapper.get('#phone-volume').attributes('disabled')).toBeDefined()
      expect(wrapper.get('.disconnect').attributes('disabled')).toBeUndefined()
      wrapper.unmount()
    } finally { vi.useRealTimers() }
  })
  it('keeps browser simulations separate from live commands and real invitations', async () => {
    snapshot.previewAdapter = true
    const wrapper = mount(App)
    await flushPromises()
    expect(wrapper.text()).toContain('no audio is sent or played')
    expect(bridge.labStart).not.toHaveBeenCalled()
    await wrapper.get('#preview-state').setValue('receiving')
    await wrapper.get('#phone-volume').setValue('40')
    await flushPromises()
    expect(wrapper.text()).toContain('40%')
    expect(bridge.labControl).not.toHaveBeenCalled()
    expect(wrapper.find('.connection-qr').exists()).toBe(false)
  })
})

describe('receiver state', () => {
  it('distinguishes listener startup, negotiation, completion and failure', () => {
    expect(receiverState({ ...waiting, invitation: null, status: 'Starting listener…' }).title).toBe('Preparing your connection…')
    for (const status of ['Android connecting', 'Paired; negotiating session']) {
      expect(receiverState({ ...waiting, status }).title).toBe('Connecting your phone…')
      expect(invitationPayload({ ...waiting, status })).toBeNull()
    }
    expect(receiverState({ ...waiting, status: 'Session ended; waiting for Android' }).title).toBe('Sharing ended')
    expect(receiverState({ ...waiting, status: 'Session failed; waiting for Android' }).tone).toBe('attention')
    expect(receiverState({ ...stopped, status: 'Listener exited.' }).title).toBe('Could not keep the receiver open')
  })
  it('prioritizes output loss and media interruption over mute', () => {
    expect(receiverState({ ...receiving, muted: true, metrics: { ...receiving.metrics!, media: 'interrupted' } }).title).toBe('Phone audio interrupted')
    expect(receiverState({ ...receiving, metrics: { ...receiving.metrics!, output: 'recovering' } }).title).toBe('Check your audio output')
  })
  it('never infers current reception from cumulative packet counts', () => {
    expect(receiverState({ ...receiving, metrics: { ...receiving.metrics!, media: 'waiting' } }).title).toBe('Waiting for phone audio')
    expect(receiverState({ ...receiving, running: false, sessionActive: false, status: 'Stopped' }).title).toBe('Connect your phone')
  })
  it('withdraws invitations when stopped or in use', () => {
    expect(invitationPayload(waiting)).toBe('SONIMESH-LAB1:39094:aabb')
    expect(invitationPayload(receiving)).toBeNull()
    expect(invitationPayload({ ...waiting, running: false })).toBeNull()
    expect(invitationPayload({ ...waiting, mediaPort: null })).toBeNull()
  })
})
