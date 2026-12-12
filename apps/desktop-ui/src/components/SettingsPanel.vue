<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import type { DesktopSettings } from '../bridge-contract'
import type { DesktopSnapshot } from '../types'
import { t } from '../i18n'
import DeviceIcon from './DeviceIcon.vue'
import LanguagePicker from './LanguagePicker.vue'

const props = defineProps<{
  open: boolean
  settings: DesktopSettings | null
  settingsLoading: boolean
  snapshot: DesktopSnapshot | null
  actualOutput: string
  outputValue: string
  bluetoothOpen: boolean
  autostartBusy: boolean
  hideOnAutostartBusy: boolean
  outputBusy: boolean
  outputInventoryError: string | null
  outputTestStatus: string | null
  settingsError: string | null
}>()

const emit = defineEmits<{
  close: []
  setAutostart: [enabled: boolean]
  setHideOnAutostart: [enabled: boolean]
  selectOutput: [deviceId: string | null]
  refreshOutputs: []
  testOutput: []
  openSoundSettings: []
  openStartupSettings: []
  reloadSettings: []
  openHelp: []
}>()

const dialog = ref<HTMLElement | null>(null)
const heading = ref<HTMLElement | null>(null)
let lastFocusedInside: HTMLElement | null = null

const canTestOutput = computed(() => Boolean(
  props.snapshot?.capabilities?.outputTest
  && props.snapshot.selectedOutputId
  && !props.snapshot.lab?.running,
))
const settingsBusy = computed(() => props.settingsLoading || props.autostartBusy || props.hideOnAutostartBusy)
const hideOnAutostartDisabled = computed(() => settingsBusy.value || !props.settings?.autostartEnabled)
const autostartWarning = computed(() => {
  const settings = props.settings
  if (!settings || settings.autostartEnabled) return null
  if (!settings.autostartStateValid) {
    return t('The Windows startup setting could not be verified. Check Windows startup apps.')
  }
  if (settings.autostartUserDisabled) {
    return t('Windows disabled SoniMesh startup. Check Windows startup apps or turn the switch off and on.')
  }
  if (settings.autostartRegistered && !settings.autostartCommandMatches) {
    return t('The Windows startup entry points to another copy of SoniMesh. Turn the switch off and on to repair it.')
  }
  return null
})

function focusableElements() {
  return Array.from(dialog.value?.querySelectorAll<HTMLElement>(
    'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
  ) ?? []).filter(element => element.getAttribute('aria-hidden') !== 'true')
}

function close() {
  emit('close')
}

function focusLast() {
  const focusable = focusableElements()
  if (!focusable.length) {
    heading.value?.focus()
    return
  }
  focusable[focusable.length - 1]!.focus()
}

function onHeadingKeydown(event: KeyboardEvent) {
  if (event.key !== 'Tab' || !event.shiftKey) return
  event.preventDefault()
  event.stopPropagation()
  focusLast()
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    close()
    return
  }
  if (event.key !== 'Tab') return
  const focusable = focusableElements()
  if (!focusable.length) {
    event.preventDefault()
    heading.value?.focus()
    return
  }
  const first = focusable[0]!
  const last = focusable[focusable.length - 1]!
  if (event.shiftKey && (
    document.activeElement === first
    || document.activeElement === heading.value
    || !dialog.value?.contains(document.activeElement)
  )) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && (document.activeElement === last || !dialog.value?.contains(document.activeElement))) {
    event.preventDefault()
    first.focus()
  }
}

function onDocumentFocusIn(event: FocusEvent) {
  if (!props.open || !dialog.value) return
  if (event.target instanceof HTMLElement && dialog.value.contains(event.target)) {
    lastFocusedInside = event.target
    return
  }
  const restore = lastFocusedInside?.isConnected
    && dialog.value.contains(lastFocusedInside)
    && focusableElements().includes(lastFocusedInside)
    ? lastFocusedInside
    : heading.value
  restore?.focus({ preventScroll: true })
}

function changeOutput(event: Event) {
  emit('selectOutput', (event.target as HTMLSelectElement).value || null)
}

watch(() => props.open, async open => {
  if (open) document.addEventListener('focusin', onDocumentFocusIn, true)
  else document.removeEventListener('focusin', onDocumentFocusIn, true)
  if (!open) return
  await nextTick()
  heading.value?.focus()
}, { immediate: true })

onBeforeUnmount(() => {
  document.removeEventListener('focusin', onDocumentFocusIn, true)
})
</script>

<template>
  <div v-if="open" class="modal-backdrop settings-backdrop" @click.self="close">
    <section
      id="settings-dialog"
      ref="dialog"
      class="modal-card settings-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-title"
      @keydown="onKeydown"
    >
      <header class="modal-heading settings-heading">
        <div>
          <h2 id="settings-title" ref="heading" tabindex="-1" @keydown="onHeadingKeydown">{{ t('Settings') }}</h2>
          <p>{{ t('Changes apply immediately.') }}</p>
        </div>
        <button class="icon-button" type="button" :aria-label="t('Close settings')" :title="t('Close settings')" @click="close">
          <DeviceIcon name="close" :size="14" />
        </button>
      </header>

      <div class="settings-body">
        <div v-if="settingsError" class="settings-error" role="alert">
          <span>{{ settingsError }}</span>
          <button class="text-button" type="button" @click="emit('reloadSettings')">{{ t('Try again') }}</button>
        </div>
        <p v-if="!settingsError && (settingsLoading || !settings)" class="settings-note" role="status">{{ t('Loading settings…') }}</p>

        <section class="settings-section" aria-labelledby="startup-settings-title" :aria-busy="settingsBusy">
          <div class="settings-section-heading">
            <h3 id="startup-settings-title">{{ t('Startup and background') }}</h3>
            <p>{{ t('Sign-in startup launches SoniMesh and prepares it to wait for a new connection. Windows may disable startup apps.') }}</p>
          </div>

          <div class="settings-row">
            <div class="settings-row-copy">
              <span id="autostart-label">{{ t('Launch SoniMesh when you sign in to Windows') }}</span>
              <p id="autostart-description">{{ t('Starts SoniMesh after you sign in. It does not restore the previous phone, Bluetooth device, or playback session.') }}</p>
            </div>
            <button
              class="settings-switch"
              type="button"
              role="switch"
              :aria-checked="Boolean(settings?.autostartEnabled)"
              aria-labelledby="autostart-label"
              aria-describedby="autostart-description"
              :disabled="settingsBusy || !settings"
              @click="emit('setAutostart', !settings?.autostartEnabled)"
            >
              <span class="switch-track" aria-hidden="true"><span /></span>
            </button>
          </div>
          <p v-if="autostartWarning" class="settings-warning" role="status">{{ autostartWarning }}</p>

          <div class="settings-row" :class="{ 'is-disabled': hideOnAutostartDisabled }">
            <div class="settings-row-copy">
              <span id="hide-on-autostart-label">{{ t('Hide to tray after startup') }}</span>
              <p id="hide-on-autostart-description">{{ t('When enabled, sign-in startup keeps SoniMesh in the tray instead of showing the main window. Closing the window always hides it to the tray.') }}</p>
            </div>
            <button
              class="settings-switch"
              type="button"
              role="switch"
              :aria-checked="Boolean(settings?.hideOnAutostart)"
              aria-labelledby="hide-on-autostart-label"
              aria-describedby="hide-on-autostart-description"
              :disabled="hideOnAutostartDisabled"
              @click="emit('setHideOnAutostart', !settings?.hideOnAutostart)"
            >
              <span class="switch-track" aria-hidden="true"><span /></span>
            </button>
          </div>

          <p v-if="autostartBusy || hideOnAutostartBusy" class="settings-note" role="status">{{ t('Applying changes…') }}</p>
          <p class="settings-note">{{ t('Choose “Exit SoniMesh” from the tray menu to stop receiving and close the app.') }}</p>
          <div class="settings-inline-action">
            <button class="text-button" type="button" @click="emit('openStartupSettings')">{{ t('Check Windows startup apps') }}</button>
            <span>{{ t('Windows can disable startup apps outside SoniMesh.') }}</span>
          </div>
        </section>

        <section class="settings-section" aria-labelledby="output-settings-title">
          <div class="settings-section-heading">
            <h3 id="output-settings-title">{{ t('Audio output') }}</h3>
            <p v-if="!bluetoothOpen">{{ t('Current output: {p0}', { p0: actualOutput }) }}</p>
          </div>

          <p v-if="bluetoothOpen" class="settings-note">{{ t('Bluetooth uses the Windows playback device. Choose it in Windows sound settings.') }}</p>
          <label v-else class="settings-field">
            <span>{{ t('Playback device') }}</span>
            <select
              :value="outputValue"
              :disabled="outputBusy || Boolean(outputInventoryError) || !snapshot"
              @change="changeOutput"
            >
              <option value="">{{ t('Follow system default') }}</option>
              <option v-for="device in snapshot?.outputDevices ?? []" :key="device.id" :value="device.id">{{ device.label }}</option>
              <option
                v-if="outputValue && !snapshot?.outputDevices.some(device => device.id === outputValue)"
                :value="outputValue"
              >
                {{ t('Selected output unavailable') }}
              </option>
            </select>
          </label>
          <p v-if="outputInventoryError" class="settings-error" role="alert">{{ t(outputInventoryError) }}</p>

          <div class="settings-actions">
            <template v-if="!bluetoothOpen">
              <button class="button secondary" type="button" :disabled="outputBusy" @click="emit('refreshOutputs')">{{ t('Refresh outputs') }}</button>
              <button class="button secondary" type="button" :disabled="outputBusy || !canTestOutput" @click="emit('testOutput')">{{ t('Test output') }}</button>
            </template>
            <button class="button secondary" type="button" @click="emit('openSoundSettings')">{{ t('Open Windows sound settings') }}</button>
          </div>
          <p v-if="outputTestStatus" class="small-copy settings-status" role="status">{{ t(outputTestStatus) }}</p>
        </section>

        <section class="settings-section" aria-labelledby="language-settings-title">
          <div class="settings-section-heading">
            <h3 id="language-settings-title">{{ t('Language') }}</h3>
          </div>
          <LanguagePicker hide-label />
        </section>

        <section class="settings-section settings-about" aria-labelledby="about-settings-title">
          <div>
            <h3 id="about-settings-title">{{ t('About') }}</h3>
            <p v-if="settings">{{ t('SoniMesh version {p0}', { p0: settings.appVersion }) }}</p>
          </div>
          <button class="text-button" type="button" @click="emit('openHelp')">{{ t('No sound? Get help') }}</button>
        </section>
      </div>
    </section>
  </div>
</template>

<style scoped>
.settings-backdrop { padding: 10px; }
.settings-card { width: min(424px, 100%); max-height: calc(100vh - 20px); padding: 0; overflow: hidden; display: flex; flex-direction: column; }
.settings-heading { flex: 0 0 auto; align-items: center; margin: 0; padding: 14px 16px 12px; border-bottom: 1px solid var(--line); }
.settings-heading h2 { font-size: 16px; }
.settings-heading p { margin-top: 2px; color: var(--muted); font-size: 11px; line-height: 1.4; }
.settings-body { min-height: 0; overflow-x: hidden; overflow-y: auto; overscroll-behavior: contain; }
.settings-section { display: grid; gap: 11px; padding: 14px 16px; border-bottom: 1px solid var(--line); }
.settings-section:last-child { border-bottom: 0; }
.settings-section-heading h3, .settings-about h3 { color: var(--ink); font-size: 12.5px; font-weight: 700; }
.settings-section-heading p, .settings-about p { margin-top: 2px; color: var(--muted); font-size: 11px; line-height: 1.45; overflow-wrap: anywhere; }
.settings-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 12px; }
.settings-row.is-disabled .settings-row-copy { opacity: 0.62; }
.settings-row-copy { min-width: 0; }
.settings-row-copy > span { color: var(--ink-soft); font-size: 12px; font-weight: 650; line-height: 1.35; }
.settings-row-copy p, .settings-note, .settings-inline-action span { margin-top: 2px; color: var(--muted); font-size: 10.5px; line-height: 1.45; }
.settings-note { padding: 9px 10px; border-radius: 7px; background: var(--surface-soft); }
.settings-warning { padding: 8px 10px; border: 1px solid color-mix(in srgb, var(--attention) 30%, var(--line)); border-radius: 7px; color: var(--ink-soft); background: color-mix(in srgb, var(--attention) 9%, var(--surface)); font-size: 10.5px; line-height: 1.45; }
.settings-inline-action { display: flex; flex-wrap: wrap; align-items: baseline; gap: 3px 8px; }
.settings-inline-action .text-button { padding: 0; }
.settings-switch { width: 38px; min-width: 38px; height: 24px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 999px; background: transparent; }
.switch-track { width: 34px; height: 20px; display: block; padding: 2px; border: 1px solid var(--line-strong); border-radius: 999px; background: var(--surface-soft); transition: background-color 140ms ease, border-color 140ms ease; }
.switch-track span { width: 14px; height: 14px; display: block; border-radius: 50%; background: var(--muted); transition: transform 140ms ease, background-color 140ms ease; }
.settings-switch[aria-checked="true"] .switch-track { border-color: var(--accent); background: var(--accent); }
.settings-switch[aria-checked="true"] .switch-track span { background: #fff; transform: translateX(14px); }
.settings-switch:focus-visible { outline: 3px solid rgba(54, 200, 182, 0.32); outline-offset: 2px; }
.settings-switch:disabled { cursor: not-allowed; opacity: 0.5; }
.settings-field { display: grid; gap: 5px; color: var(--ink-soft); font-size: 11.5px; font-weight: 650; }
.settings-field select { width: 100%; min-height: 38px; padding: 7px 10px; border: 1px solid var(--line); border-radius: 8px; color: var(--ink); background: var(--surface); }
.settings-actions { display: flex; flex-wrap: wrap; gap: 7px; }
.settings-actions .button { min-width: 0; min-height: 32px; }
.settings-error { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 4px 10px; padding: 8px 10px; border: 1px solid color-mix(in srgb, var(--danger) 28%, var(--line)); border-radius: 7px; color: var(--danger); background: var(--danger-soft); font-size: 11px; line-height: 1.45; }
.settings-error .text-button { color: inherit; }
.settings-status { margin-top: -3px; }
.settings-about { grid-template-columns: minmax(0, 1fr) auto; align-items: center; }
@media (max-width: 420px) {
  .settings-section { padding: 12px 13px; }
  .settings-actions .button { flex: 1 1 calc(50% - 7px); }
  .settings-actions .button:last-child { flex-basis: 100%; }
  .settings-about { grid-template-columns: minmax(0, 1fr); align-items: start; }
}
</style>
