import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'

import SettingsPanel from './SettingsPanel.vue'
import type { DesktopSettings } from '../bridge-contract'
import { setLanguage } from '../i18n'
import type { DesktopSnapshot } from '../types'

enableAutoUnmount(afterEach)
afterEach(() => {
  document.body.replaceChildren()
  setLanguage('system')
})

function settings(overrides: Partial<DesktopSettings> = {}): DesktopSettings {
  return {
    autostartEnabled: false,
    autostartRegistered: false,
    autostartUserDisabled: false,
    autostartCommandMatches: false,
    autostartStateValid: true,
    hideOnAutostart: true,
    trayLocale: 'en',
    appVersion: '0.1.0',
    ...overrides,
  }
}

function snapshot(overrides: Record<string, unknown> = {}): DesktopSnapshot {
  return {
    capabilities: { outputTest: true },
    selectedOutputId: 'speakers',
    outputDevices: [
      { id: 'speakers', label: 'Speakers', sampleRateHz: 48_000, channels: 2, isDefault: true },
      { id: 'headphones', label: 'Headphones', sampleRateHz: 48_000, channels: 2, isDefault: false },
    ],
    lab: { running: false },
    ...overrides,
  } as unknown as DesktopSnapshot
}

function mountPanel(overrides: Record<string, unknown> = {}) {
  return mount(SettingsPanel, {
    attachTo: document.body,
    props: {
      open: true,
      settings: settings(),
      settingsLoading: false,
      snapshot: snapshot(),
      actualOutput: 'Speakers',
      outputValue: 'speakers',
      bluetoothOpen: false,
      autostartBusy: false,
      hideOnAutostartBusy: false,
      outputBusy: false,
      outputInventoryError: null,
      outputTestStatus: null,
      settingsError: null,
      ...overrides,
    },
  })
}

describe('SettingsPanel', () => {
  it('keeps the dialog within the 380-pixel narrow-window contract', () => {
    const source = readFileSync(join(import.meta.dirname, 'SettingsPanel.vue'), 'utf8')

    expect(source).toContain('width: min(424px, 100%)')
    expect(source).toContain('max-height: calc(100vh - 20px)')
    expect(source).toContain('overflow-x: hidden')
    expect(source).toContain('@media (max-width: 420px)')
  })

  it('focuses the heading when opened and wraps tab focus inside the dialog', async () => {
    const wrapper = mountPanel()
    await flushPromises()

    const dialog = wrapper.get<HTMLElement>('#settings-dialog')
    const heading = wrapper.get<HTMLElement>('#settings-title')
    expect(document.activeElement).toBe(heading.element)

    const close = wrapper.get<HTMLButtonElement>('button[aria-label="Close settings"]')
    const focusable = dialog.element.querySelectorAll<HTMLElement>('button:not(:disabled), select:not(:disabled)')
    const last = focusable[focusable.length - 1]!

    await heading.trigger('keydown', { key: 'Tab', shiftKey: true })
    expect(document.activeElement).toBe(last)

    last.focus()
    await dialog.trigger('keydown', { key: 'Tab' })
    expect(document.activeElement).toBe(close.element)

    close.element.focus()
    await dialog.trigger('keydown', { key: 'Tab', shiftKey: true })
    expect(document.activeElement).toBe(last)
  })

  it('returns focus to the dialog when another layer tries to take it', async () => {
    const wrapper = mountPanel({ settings: settings({ autostartEnabled: true }) })
    await flushPromises()
    const control = wrapper.get<HTMLButtonElement>('[role="switch"][aria-labelledby="autostart-label"]')
    control.element.focus()
    const outside = document.createElement('button')
    document.body.append(outside)

    outside.focus()
    expect(document.activeElement).toBe(control.element)

    await wrapper.setProps({ autostartBusy: true })
    outside.focus()
    expect(document.activeElement).toBe(wrapper.get('#settings-title').element)

    await wrapper.setProps({ open: false })
    outside.focus()
    expect(document.activeElement).toBe(outside)
  })

  it('closes from Escape, the close button and the backdrop', async () => {
    const wrapper = mountPanel()
    await flushPromises()

    await wrapper.get('#settings-dialog').trigger('keydown', { key: 'Escape' })
    await wrapper.get('button[aria-label="Close settings"]').trigger('click')
    await wrapper.get('.settings-backdrop').trigger('click')

    expect(wrapper.emitted('close')).toHaveLength(3)
  })

  it('exposes switch state and emits the next value', async () => {
    const wrapper = mountPanel({
      settings: settings({ autostartEnabled: true, hideOnAutostart: false }),
    })
    await flushPromises()

    const [autostart, hideOnAutostart] = wrapper.findAll('[role="switch"]')
    expect(autostart!.attributes('aria-checked')).toBe('true')
    expect(autostart!.attributes('aria-describedby')).toBe('autostart-description')
    expect(hideOnAutostart!.attributes('aria-checked')).toBe('false')
    expect(wrapper.get('#autostart-description').text()).toContain('does not restore')
    expect(wrapper.get('#hide-on-autostart-description').text()).toContain('instead of showing the main window')

    await autostart!.trigger('click')
    await hideOnAutostart!.trigger('click')

    expect(wrapper.emitted('setAutostart')).toEqual([[false]])
    expect(wrapper.emitted('setHideOnAutostart')).toEqual([[true]])
  })

  it('visually marks the dependent hide preference as disabled when startup is off', async () => {
    const wrapper = mountPanel()
    await flushPromises()

    const hideOnAutostart = wrapper.get('[role="switch"][aria-labelledby="hide-on-autostart-label"]')
    expect(hideOnAutostart.attributes('disabled')).toBeDefined()
    expect(hideOnAutostart.element.closest('.settings-row')?.classList.contains('is-disabled')).toBe(true)
  })

  it('explains when Windows disabled or invalidated the startup entry', async () => {
    const wrapper = mountPanel({
      settings: settings({
        autostartRegistered: true,
        autostartUserDisabled: true,
      }),
    })
    await flushPromises()
    expect(wrapper.text()).toContain('Windows disabled SoniMesh startup')

    await wrapper.setProps({
      settings: settings({
        autostartRegistered: true,
        autostartCommandMatches: false,
      }),
    })
    expect(wrapper.text()).toContain('points to another copy of SoniMesh')

    await wrapper.setProps({
      settings: settings({ autostartStateValid: false }),
    })
    expect(wrapper.text()).toContain('could not be verified')
  })

  it('disables all switches while either settings mutation is pending', async () => {
    const wrapper = mountPanel({
      settings: settings({ autostartEnabled: true }),
      autostartBusy: true,
    })
    await flushPromises()

    for (const control of wrapper.findAll('[role="switch"]')) {
      expect(control.attributes('disabled')).toBeDefined()
    }
    expect(wrapper.get('#startup-settings-title').element.closest('section')?.getAttribute('aria-busy')).toBe('true')
    expect(wrapper.get('#settings-dialog [role="status"]').text()).toContain('Applying changes')

    await wrapper.setProps({ autostartBusy: false, hideOnAutostartBusy: true })
    for (const control of wrapper.findAll('[role="switch"]')) {
      expect(control.attributes('disabled')).toBeDefined()
    }
  })

  it('disables startup switches while settings are loading', async () => {
    const wrapper = mountPanel({ settingsLoading: true })
    await flushPromises()

    expect(wrapper.get('[role="status"]').text()).toContain('Loading settings')
    for (const control of wrapper.findAll('[role="switch"]')) {
      expect(control.attributes('disabled')).toBeDefined()
    }
  })

  it('keeps the hide preference visible but disabled when autostart is off', async () => {
    const wrapper = mountPanel()
    await flushPromises()

    const hideOnAutostart = wrapper.findAll('[role="switch"]')[1]!
    expect(hideOnAutostart.attributes('aria-checked')).toBe('true')
    expect(hideOnAutostart.attributes('disabled')).toBeDefined()
  })

  it('selects an output device or the system default', async () => {
    const wrapper = mountPanel()
    await flushPromises()
    const select = wrapper.get('.settings-field select')

    await select.setValue('headphones')
    await select.setValue('')

    expect(wrapper.emitted('selectOutput')).toEqual([['headphones'], [null]])
  })

  it('does not present LAN output as current while Bluetooth owns playback', async () => {
    const wrapper = mountPanel({ bluetoothOpen: true })
    await flushPromises()

    expect(wrapper.get('#output-settings-title').element.closest('section')?.textContent).not.toContain('Current output: Speakers')
    expect(wrapper.get('#settings-dialog').text()).toContain('Bluetooth uses the Windows playback device')
  })

  it('disables output actions when inventory or playback state does not permit them', async () => {
    const wrapper = mountPanel({
      outputInventoryError: 'The action could not be completed.',
      outputBusy: true,
    })
    await flushPromises()
    expect(wrapper.get('.settings-field select').attributes('disabled')).toBeDefined()
    expect(wrapper.get('.settings-actions .button').attributes('disabled')).toBeDefined()

    await wrapper.setProps({
      outputInventoryError: null,
      outputBusy: false,
      snapshot: snapshot({ lab: { running: true } }),
    })
    const testOutput = wrapper.findAll('.settings-actions button')
      .find(button => button.text() === 'Test output')!
    expect(testOutput.attributes('disabled')).toBeDefined()
  })

  it('uses Windows-managed output controls in Bluetooth mode', async () => {
    const wrapper = mountPanel({ bluetoothOpen: true })
    await flushPromises()

    expect(wrapper.find('.settings-field select').exists()).toBe(false)
    expect(wrapper.text()).toContain('Bluetooth uses the Windows playback device.')
    expect(wrapper.findAll('.settings-actions button').map(button => button.text())).toEqual([
      'Open Windows sound settings',
    ])
  })

  it('forwards settings support actions and language changes', async () => {
    const wrapper = mountPanel()
    await flushPromises()

    const button = (text: string) => wrapper.findAll('button').find(item => item.text() === text)!
    await button('Check Windows startup apps').trigger('click')
    await button('Open Windows sound settings').trigger('click')
    await button('No sound? Get help').trigger('click')
    await wrapper.get('select[aria-label="Language"]').setValue('ja')

    expect(wrapper.emitted('openStartupSettings')).toHaveLength(1)
    expect(wrapper.emitted('openSoundSettings')).toHaveLength(1)
    expect(wrapper.emitted('openHelp')).toHaveLength(1)
    expect(document.documentElement.lang).toBe('ja')
  })

  it('shows loading failures with a retry action', async () => {
    const wrapper = mountPanel({
      settings: null,
      settingsError: 'Could not load settings.',
    })
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('Could not load settings.')
    const retry = wrapper.findAll('button').find(button => button.text() === 'Try again')!
    await retry.trigger('click')
    expect(wrapper.emitted('reloadSettings')).toHaveLength(1)
  })

  it('does not display a fallback version before settings load', async () => {
    const wrapper = mountPanel({ settings: null, settingsError: null })
    await flushPromises()

    expect(wrapper.text()).not.toContain('SoniMesh version 0.1.0')
  })
})
