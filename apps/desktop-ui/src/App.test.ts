import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DesktopSnapshot, LabSnapshot } from './types'
import { receiverState, invitationPayload } from './receiver-state'

const bridge = vi.hoisted(() => ({
  snapshot: vi.fn(), labHosts: vi.fn(), labStart: vi.fn(), labStop: vi.fn(),
  labControl: vi.fn(), labSwitchOutput: vi.fn(), selectOutput: vi.fn(),
  refreshOutputDevices: vi.fn(), testOutput: vi.fn(),
}))
vi.mock('./bridge', async importOriginal => ({
  ...await importOriginal<typeof import('./bridge')>(), desktopBridge: bridge,
}))
import { PreviewDesktopBridge } from './bridge'
import App from './App.vue'
enableAutoUnmount(afterEach)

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
})

describe('receiver app', () => {
  it('prepares one real invitation with default audio settings and no experiment panels', async () => {
    const wrapper = mount(App)
    await flushPromises()
    expect(bridge.labStart).toHaveBeenCalledExactlyOnceWith({
      host: '192.168.1.5', startupBufferMs: 60, adaptive: false, mediaPort: 0, controlPort: 0, initialVolume: 60,
    })
    expect(wrapper.text()).toContain('Ready for your phone')
    expect(wrapper.text()).toContain('public test identity')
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
    await wrapper.findAll('button').find(button => button.text() === 'Create connection code')!.trigger('click')
    await flushPromises()
    expect(bridge.labStart).toHaveBeenCalledWith(expect.objectContaining({ host: '192.168.1.5' }))
    expect(wrapper.text()).toContain('Computer address: 192.168.1.5')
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
  it('rejects loopback invitations on the everyday screen', async () => {
    bridge.labHosts.mockResolvedValue([])
    const wrapper = mount(App)
    await flushPromises()
    await wrapper.get('#connection-address').setValue('127.0.0.1')
    expect(wrapper.findAll('button').find(button => button.text() === 'Create connection code')!.attributes('disabled')).toBeDefined()
    expect(bridge.labStart).not.toHaveBeenCalled()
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
