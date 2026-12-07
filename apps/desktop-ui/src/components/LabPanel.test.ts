import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import QRCode from 'qrcode'

import LabPanel from './LabPanel.vue'
import type { LabSnapshot, OutputDevice } from '../types'

const devices: OutputDevice[] = [
  { id: 'speakers', label: 'Speakers', sampleRateHz: 48_000, channels: 2, isDefault: true },
]

function labSnapshot(overrides: Partial<LabSnapshot> = {}): LabSnapshot {
  return {
    running: false,
    status: 'Stopped',
    invitation: null,
    sessionActive: false,
    settings: { startupBufferMs: 60, adaptive: false },
    events: ['OUTPUT stopped'],
    metrics: {
      packets: '12',
      rejected: '1',
      decoded: '11',
      peak: '0.250',
      plc: '0',
      decodeErrors: '0',
      buffered: '2',
      output: 'stopped',
      media: 'interrupted',
      playout: 'fixed',
    },
    signal: null,
    signalStale: false,
    volume: null,
    muted: null,
    outputId: null,
    outputSwitch: null,
    ...overrides,
  }
}

function mountPanel(lab: LabSnapshot) {
  return mount(LabPanel, {
    props: {
      lab,
      devices,
      busy: false,
      available: true,
      localHosts: [],
      localHostsBusy: false,
      localHostsError: null,
    },
  })
}

afterEach(() => {
  vi.restoreAllMocks()
  localStorage.clear()
})

describe('LabPanel', () => {
  it('keeps the final metrics and events visible after the listener stops', () => {
    const wrapper = mountPanel(labSnapshot())

    expect(wrapper.get('.lab-session-evidence').text()).toContain('Last session observations')
    expect(wrapper.get('.lab-metrics').text()).toContain('Accepted packets12')
    expect(wrapper.text()).toContain('OUTPUT stopped')
    expect(wrapper.get('button').text()).toBe('Find desktop addresses')
    expect(wrapper.findAll('button').some((button) => button.text() === 'Copy session evidence')).toBe(true)
    expect(wrapper.findAll('button').filter((button) => button.text().includes('Download session evidence'))).toHaveLength(1)
  })

  it('keeps active session controls separate from retained observations', async () => {
    const wrapper = mountPanel(labSnapshot({
      running: true,
      status: 'Receiving media',
      sessionActive: true,
      invitation: 'abcd',
      volume: 70,
      muted: false,
      signal: { decoded: 40, peak: 0.5 },
      metrics: { ...labSnapshot().metrics!, output: 'active', media: 'receiving' },
    }))

    expect(wrapper.text()).toContain('Current session observations')
    expect(wrapper.get('#lab-output')).toBeTruthy()
    expect(wrapper.text()).toContain('Stop lab listener')
    expect(wrapper.text()).toContain('Decoded signal: 40 frames')
    expect(wrapper.find('#lab-host').exists()).toBe(false)

    await wrapper.setProps({ lab: labSnapshot() })
    expect(wrapper.text()).toContain('Last session observations')
    expect(wrapper.find('#lab-output').exists()).toBe(false)
  })

  it('copies retained session evidence without including the invitation', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const wrapper = mountPanel(labSnapshot())

    await wrapper.findAll('button').find((button) => button.text() === 'Copy session evidence')!.trigger('click')

    expect(writeText).toHaveBeenCalledOnce()
    expect(writeText.mock.calls[0][0]).toContain('Accepted packets: 12')
    expect(writeText.mock.calls[0][0]).not.toContain('SONIMESH-LAB1')
    expect(wrapper.text()).toContain('Session evidence copied.')
  })

  it('includes confirmed listener ports in copied session evidence', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const wrapper = mountPanel(labSnapshot({
      running: true,
      status: 'Waiting for Android',
      invitation: 'private-test-invitation',
      mediaPort: 54321,
      controlPort: 54322,
    }))

    await wrapper.findAll('button').find((button) => button.text() === 'Copy session evidence')!.trigger('click')

    expect(writeText.mock.calls[0][0]).toContain('Listener ports: control TCP 54322; media UDP 54321')
    expect(writeText.mock.calls[0][0]).not.toContain('private-test-invitation')
  })

  it('offers port evidence before the first media metrics arrive', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const wrapper = mountPanel(labSnapshot({
      running: true,
      status: 'Waiting for Android',
      invitation: 'abcd',
      mediaPort: 54321,
      controlPort: 54322,
      metrics: null,
      events: [],
      signal: null,
    }))

    expect(wrapper.findAll('button').some((button) => button.text() === 'Copy session evidence')).toBe(true)
    await wrapper.findAll('button').find((button) => button.text() === 'Copy session evidence')!.trigger('click')
    expect(writeText.mock.calls[0][0]).toContain('Listener ports: control TCP 54322; media UDP 54321')
  })

  it('gives an actionable hint while waiting for Android media', () => {
    const wrapper = mountPanel(labSnapshot({
      running: true,
      sessionActive: true,
      metrics: { ...labSnapshot().metrics!, media: 'waiting', output: 'active' },
    }))

    expect(wrapper.text()).toContain('Waiting for Android media. Apply the current invitation in the Android lab.')
  })

  it('explains how to recover after media stops arriving', () => {
    const wrapper = mountPanel(labSnapshot({
      running: true,
      sessionActive: true,
      metrics: { ...labSnapshot().metrics!, media: 'interrupted', output: 'recovering' },
    }))

    expect(wrapper.text()).toContain('No recent Android media. Check capture status and the UDP address, then restart capture if needed.')
  })

  it('downloads retained session evidence without including the invitation', async () => {
    const createObjectUrl = vi.fn(() => 'blob:lab-evidence')
    const revokeObjectUrl = vi.fn()
    vi.stubGlobal('URL', { createObjectURL: createObjectUrl, revokeObjectURL: revokeObjectUrl })
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
    const wrapper = mountPanel(labSnapshot({ invitation: 'private-test-invitation' }))
    const createElement = vi.spyOn(document, 'createElement')

    await wrapper.findAll('button').find((button) => button.text().includes('Download session evidence'))!.trigger('click')

    expect(createObjectUrl).toHaveBeenCalledOnce()
    const blob = (createObjectUrl.mock.calls[0] as unknown as [Blob])[0]
    const text = await blob.text()
    expect(text).toContain('Accepted packets: 12')
    expect(text).not.toContain('private-test-invitation')
    expect(click).toHaveBeenCalledOnce()
    expect((createElement.mock.results[0]?.value as HTMLAnchorElement).download).toBe('sonimesh-lab-session-evidence.txt')
    expect(revokeObjectUrl).toHaveBeenCalledWith('blob:lab-evidence')
    expect(wrapper.text()).toContain('Session evidence downloaded.')
  })

  it('reports when evidence download is unavailable', async () => {
    vi.stubGlobal('URL', {})
    const wrapper = mountPanel(labSnapshot())

    await wrapper.findAll('button').find((button) => button.text().includes('Download session evidence'))!.trigger('click')

    expect(wrapper.text()).toContain('Downloads are unavailable. Copy or share the session evidence instead.')
  })

  it('shows a QR only after the listener confirms its media port and shares the full payload', async () => {
    const share = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'share', { configurable: true, value: share })
    const wrapper = mountPanel(labSnapshot({
      running: true,
      status: 'Waiting for Android',
      invitation: 'aBcD',
      mediaPort: null,
      controlPort: 47610,
      metrics: null,
      events: [],
    }))

    expect(wrapper.find('.lab-invitation-qr').exists()).toBe(false)
    expect((wrapper.get('#lab-invitation').element as HTMLTextAreaElement).value).toBe('')
    expect((wrapper.findAll('button').find((button) => button.text() === 'Share invitation')!.element as HTMLButtonElement).disabled).toBe(true)

    await wrapper.setProps({ lab: labSnapshot({
      running: true,
      status: 'Waiting for Android',
      invitation: 'aBcD',
      mediaPort: 39094,
      controlPort: 47610,
      metrics: null,
      events: [],
    }) })
    await flushPromises()

    const payload = 'SONIMESH-LAB1:39094:aBcD'
    const qr = QRCode.create(payload.toUpperCase(), { errorCorrectionLevel: 'M' })
    expect(qr.modules.size).toBeGreaterThan(0)
    expect(wrapper.get('.lab-invitation-qr').attributes('src')).toMatch(/^data:image\/svg\+xml,/)
    expect((wrapper.get('#lab-invitation').element as HTMLTextAreaElement).value).toBe(payload)
    await wrapper.findAll('button').find((button) => button.text() === 'Share invitation')!.trigger('click')
    expect(share).toHaveBeenCalledWith({ title: 'SoniMesh lab invitation', text: payload })
    expect(wrapper.text()).toContain('Invitation shared.')
  })

  it('shows assigned listener ports after starting with automatic port selection', async () => {
    const wrapper = mountPanel(labSnapshot({
      running: true,
      status: 'Starting listener',
      invitation: 'aBcD',
      mediaPort: null,
      controlPort: null,
      metrics: null,
      events: [],
    }))

    expect(wrapper.get('.lab-listener-ports').text()).toContain('Control TCP portAssigning…')
    expect(wrapper.get('.lab-listener-ports').text()).toContain('Media UDP portAssigning…')

    await wrapper.setProps({ lab: labSnapshot({
      running: true,
      status: 'Waiting for Android',
      invitation: 'aBcD',
      mediaPort: 54321,
      controlPort: 54322,
      metrics: null,
      events: [],
    }) })

    expect(wrapper.get('.lab-listener-ports').text()).toContain('Control TCP port54322')
    expect(wrapper.get('.lab-listener-ports').text()).toContain('Media UDP port54321')
  })

  it('falls back to copying the invitation when system sharing is unavailable', async () => {
    Object.defineProperty(navigator, 'share', { configurable: true, value: undefined })
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const wrapper = mountPanel(labSnapshot({
      running: true,
      invitation: 'abcd',
      mediaPort: 39094,
      controlPort: 47610,
      metrics: null,
      events: [],
    }))

    await wrapper.findAll('button').find((button) => button.text() === 'Share invitation')!.trigger('click')

    expect(writeText).toHaveBeenCalledWith('SONIMESH-LAB1:39094:abcd')
    expect(wrapper.text()).toContain('Sharing is unavailable; invitation copied instead.')
  })

  it('shares session evidence without including the invitation', async () => {
    const share = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'share', { configurable: true, value: share })
    const wrapper = mountPanel(labSnapshot({
      running: true,
      invitation: 'private-test-invitation',
      mediaPort: 39094,
      metrics: labSnapshot().metrics,
    }))

    await wrapper.findAll('button').find((button) => button.text() === 'Share session evidence')!.trigger('click')

    expect(share).toHaveBeenCalledOnce()
    const shareData = share.mock.calls[0][0]
    expect(shareData.title).toBe('SoniMesh session evidence')
    expect(shareData.text).toContain('Accepted packets: 12')
    expect(shareData.text).not.toContain('private-test-invitation')
    expect(wrapper.text()).toContain('Session evidence shared.')
  })

  it('copies session evidence when system sharing is unavailable and leaves status unchanged on cancellation', async () => {
    Object.defineProperty(navigator, 'share', { configurable: true, value: undefined })
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const wrapper = mountPanel(labSnapshot())

    await wrapper.findAll('button').find((button) => button.text() === 'Share session evidence')!.trigger('click')
    expect(writeText).toHaveBeenCalledOnce()
    expect(wrapper.text()).toContain('System sharing is unavailable; session evidence copied instead.')

    const share = vi.fn().mockRejectedValue(new DOMException('Dismissed', 'AbortError'))
    Object.defineProperty(navigator, 'share', { configurable: true, value: share })
    await wrapper.findAll('button').find((button) => button.text() === 'Share session evidence')!.trigger('click')
    expect(wrapper.text()).toContain('System sharing is unavailable; session evidence copied instead.')
  })

  it('falls back to clipboard when the platform share API rejects the payload', async () => {
    const share = vi.fn().mockRejectedValue(new TypeError('Share is not supported in this WebView'))
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'share', { configurable: true, value: share })
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const wrapper = mountPanel(labSnapshot({
      running: true,
      invitation: 'abcd',
      mediaPort: 39094,
    }))

    await wrapper.findAll('button').find((button) => button.text() === 'Share invitation')!.trigger('click')
    await flushPromises()
    expect(writeText).toHaveBeenLastCalledWith('SONIMESH-LAB1:39094:abcd')
    expect(wrapper.text()).toContain('Sharing is unavailable; invitation copied instead.')

    await wrapper.findAll('button').find((button) => button.text() === 'Share session evidence')!.trigger('click')
    await flushPromises()
    expect(writeText.mock.calls[1][0]).toContain('Accepted packets: 12')
    expect(writeText.mock.calls[1][0]).not.toContain('abcd')
    expect(wrapper.text()).toContain('System sharing is unavailable; session evidence copied instead.')
  })

  it('restores validated listener preferences and persists changes without invitation data', async () => {
    localStorage.setItem('sonimesh.desktopLab.settings', JSON.stringify({
      host: '192.168.1.20',
      startupBufferMs: 80,
      adaptive: true,
      mediaPort: 0,
      controlPort: 47611,
      initialVolume: 35,
      invitation: 'must-not-be-persisted',
    }))
    const wrapper = mountPanel(labSnapshot())

    expect((wrapper.get('#lab-host').element as HTMLInputElement).value).toBe('192.168.1.20')
    expect((wrapper.get('#lab-buffer').element as HTMLSelectElement).value).toBe('80')
    expect((wrapper.get('#lab-playout').element as HTMLSelectElement).value).toBe('true')
    expect((wrapper.get('#lab-media-port').element as HTMLInputElement).value).toBe('0')
    expect((wrapper.get('#lab-control-port').element as HTMLInputElement).value).toBe('47611')
    expect((wrapper.get('#lab-initial-volume').element as HTMLInputElement).value).toBe('35')

    await wrapper.get('#lab-host').setValue('192.168.1.44')
    await wrapper.get('#lab-buffer').setValue('100')
    await wrapper.get('#lab-playout').setValue('false')
    await wrapper.get('#lab-media-port').setValue('39096')
    await wrapper.get('#lab-control-port').setValue('47612')
    await wrapper.get('#lab-initial-volume').setValue('41')

    const saved = JSON.parse(localStorage.getItem('sonimesh.desktopLab.settings')!) as Record<string, unknown>
    expect(saved).toEqual({
      host: '192.168.1.44',
      startupBufferMs: 100,
      adaptive: false,
      mediaPort: 39096,
      controlPort: 47612,
      initialVolume: 41,
    })
    expect(JSON.stringify(saved)).not.toContain('must-not-be-persisted')
  })

  it('explains automatically assigned ports', async () => {
    const wrapper = mountPanel(labSnapshot())

    await wrapper.get('#lab-media-port').setValue('0')
    expect(wrapper.text()).toContain('A port set to 0 is assigned automatically by Windows')

    await wrapper.get('#lab-media-port').setValue('39094')
    expect(wrapper.text()).not.toContain('A port set to 0 is assigned automatically by Windows')
  })

  it('ignores malformed or out-of-range saved listener preferences', () => {
    localStorage.setItem('sonimesh.desktopLab.settings', JSON.stringify({
      host: 'x'.repeat(100),
      startupBufferMs: 140,
      adaptive: 'true',
      mediaPort: -1,
      controlPort: 65536,
      initialVolume: 101,
    }))
    const wrapper = mountPanel(labSnapshot())

    expect((wrapper.get('#lab-host').element as HTMLInputElement).value).toBe('127.0.0.1')
    expect((wrapper.get('#lab-buffer').element as HTMLSelectElement).value).toBe('60')
    expect((wrapper.get('#lab-playout').element as HTMLSelectElement).value).toBe('false')
    expect((wrapper.get('#lab-media-port').element as HTMLInputElement).value).toBe('39094')
    expect((wrapper.get('#lab-control-port').element as HTMLInputElement).value).toBe('47610')
    expect((wrapper.get('#lab-initial-volume').element as HTMLInputElement).value).toBe('0')
  })

  it.each(['0.0.0.0', '224.0.0.1', '255.255.255.255'])('rejects non-unicast listener address %s before start', async (address) => {
    const wrapper = mountPanel(labSnapshot())

    await wrapper.get('#lab-host').setValue(address)

    const start = wrapper.findAll('button').find((button) => button.text() === 'Start lab listener')!
    expect((start.element as HTMLButtonElement).disabled).toBe(true)
    expect(wrapper.get('.command-error').text()).toContain('Enter a unicast IPv4 address.')
  })

  it('accepts loopback and private unicast addresses', async () => {
    const wrapper = mountPanel(labSnapshot())
    const start = () => wrapper.findAll('button').find((button) => button.text() === 'Start lab listener')!

    await wrapper.get('#lab-host').setValue('127.0.0.1')
    expect((start().element as HTMLButtonElement).disabled).toBe(false)

    await wrapper.get('#lab-host').setValue('192.168.1.44')
    expect((start().element as HTMLButtonElement).disabled).toBe(false)
  })
})
