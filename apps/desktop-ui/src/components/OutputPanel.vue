<script setup lang="ts">
import { t, number, percent } from '../i18n'
import { computed } from 'vue'
import { Activity, Check, CircleAlert, Headphones, Play, RefreshCw, Volume2, VolumeX } from '@lucide/vue'

import type { OutputDevice, OutputHealth, OutputSnapshot } from '../types'

const props = withDefaults(defineProps<{
  devices: OutputDevice[]
  selectedId: string | null
  output: OutputSnapshot
  gain: number
  muted: boolean
  busy: boolean
  refreshingDevices?: boolean
  preview?: boolean
  receiverAvailable?: boolean
  streamControlsAvailable?: boolean
  testToneAvailable?: boolean
  testToneStatus?: string | null
}>(), {
  preview: false,
  refreshingDevices: false,
  receiverAvailable: true,
  streamControlsAvailable: true,
  testToneAvailable: false,
  testToneStatus: null,
})

const emit = defineEmits<{
  select: [id: string | null]
  refreshDevices: []
  gain: [gain: number]
  mute: [muted: boolean]
  testTone: []
}>()

const selectedDevice = computed(() => props.devices.find((device) => device.id === props.selectedId) ?? null)
const deviceLabels = computed(() => {
  const labels = new Map<string, string>()
  for (const device of props.devices) {
    const matches = props.devices.filter((candidate) => candidate.label === device.label)
      .map((candidate) => candidate.id).sort()
    labels.set(device.id, matches.length > 1 ? `${device.label} (${matches.indexOf(device.id) + 1})` : device.label)
  }
  return labels
})
const volumeLabel = computed(() => (props.muted ? t('Muted') : percent(props.gain * 100)))

const healthLabels: Record<OutputHealth, string> = {
  healthy: 'Healthy',
  callbackCapacityExceeded: 'Callback capacity exceeded',
  streamError: 'Stream error',
}

const healthDetails: Record<OutputHealth, string> = {
  healthy: 'The output callback is running inside its bounded path.',
  callbackCapacityExceeded: 'A callback exceeded the preallocated safe output bound.',
  streamError: 'The backend reported an asynchronous stream fault.',
}

type DisplayStatus = {
  kind: OutputHealth | 'idle'
  line: string
  detail: string
}

const displayStatus = computed<DisplayStatus>(() => {
  if (!props.output.streamActive && !props.output.faultReported) {
    return {
      kind: 'idle',
      line: 'Stream idle · No active output',
      detail: 'No output stream is currently running.',
    }
  }

  // A reported fault must never receive a healthy presentation, even if an
  // adapter produces an inconsistent low-rate snapshot.
  const health = props.output.faultReported && props.output.health === 'healthy'
    ? 'streamError'
    : props.output.health
  const lifecycle = props.output.streamActive ? 'Stream active' : 'Stream idle'

  return {
    kind: health,
    line: t('{state} · {health}', { state: t(lifecycle), health: t(healthLabels[health]) }),
    detail: healthDetails[health],
  }
})
</script>

<template>
  <section class="panel utility-panel" aria-labelledby="output-heading">
    <div class="panel-heading">
      <div class="panel-icon"><Headphones :size="19" aria-hidden="true" /></div>
      <div>
        <p class="eyebrow">{{ t(preview ? 'Output preview' : receiverAvailable ? 'Listening output' : 'Windows output') }}</p>
        <h2 id="output-heading">{{ t(preview ? 'Simulated output' : receiverAvailable ? 'Where sound lands' : 'Preferred output') }}</h2>
        <p v-if="preview" class="preview-note">{{ t("No hardware is inspected or changed.") }}</p>
        <p v-else-if="!receiverAvailable" class="preview-note">{{ t("Explicit output choices are remembered for this app.") }}</p>
      </div>
    </div>

    <div v-if="selectedDevice" class="selected-device">
      <span class="device-check"><Check :size="16" aria-hidden="true" /></span>
      <div>
        <strong>{{ deviceLabels.get(selectedDevice.id) }}</strong>
        <span>{{ t(preview ? 'Synthetic preview · {rate} Hz · {channels} channels' : '{rate} Hz · {channels} channels', { rate: number(selectedDevice.sampleRateHz), channels: selectedDevice.channels }) }}</span>
      </div>
    </div>
    <p v-if="output.selectionFallback" class="selection-fallback" role="status">{{ t("The saved output is unavailable. Refresh devices to restore it when it returns.") }}</p>

    <div class="output-status" :class="`health-${displayStatus.kind}`" :aria-label="t('Output status')">
      <span class="output-status-icon" aria-hidden="true">
        <CircleAlert v-if="displayStatus.kind === 'streamError'" :size="16" />
        <Activity v-else-if="displayStatus.kind === 'callbackCapacityExceeded'" :size="16" />
        <Check v-else :size="16" />
      </span>
      <div>
        <p class="output-status-line">{{ t(displayStatus.line) }}</p>
        <p class="output-status-detail">{{ t(displayStatus.detail) }}</p>
        <p v-if="output.faultReported" class="output-status-fault">{{ t("A stream fault was reported; reselect or reconnect the output.") }}</p>
      </div>
    </div>

    <label class="field-label" for="output-device">{{ t(preview ? 'Change simulated output' : 'Change output device') }}</label>
    <p v-if="!preview && devices.length === 0" class="preview-note" role="status">{{ t("No output devices found. Connect an output device, then refresh.") }}</p>
    <div class="device-select-row">
      <div class="select-wrap">
        <select id="output-device" class="device-select" :value="selectedId ?? ''" :disabled="busy || devices.length === 0" @change="emit('select', ($event.target as HTMLSelectElement).value)">
          <option v-if="devices.length === 0" value="" disabled>{{ t("No output devices available") }}</option>
          <option v-for="device in devices" :key="device.id" :value="device.id">
            {{ device.isDefault ? t('{device} (default)', { device: deviceLabels.get(device.id) }) : deviceLabels.get(device.id) }}
          </option>
        </select>
      </div>
      <button
        v-if="!preview"
        class="icon-action device-refresh"
        type="button"
        :title="t('Refresh output devices')"
        :aria-label="t('Refresh output devices')"
        :disabled="busy"
        @click="emit('refreshDevices')"
      >
        <RefreshCw :size="16" :class="{ spinning: refreshingDevices }" aria-hidden="true" />
      </button>
    </div>

    <div v-if="output.followsSystemDefault !== undefined" class="output-test-control">
      <button class="secondary-action" type="button" :disabled="busy || output.followsSystemDefault" @click="emit('select', null)">{{ t("Follow system default") }}</button>
      <button v-if="selectedDevice && (output.followsSystemDefault || output.selectionFallback)" class="secondary-action" type="button" :disabled="busy" @click="emit('select', selectedDevice.id)">{{ t("Keep this output") }}</button>
      <p v-if="output.followsSystemDefault" class="preview-note">{{ t("Using the system default when available. Devices refresh when you return to this window.") }}</p>
    </div>

    <div v-if="testToneAvailable" class="output-test-control">
      <button class="secondary-action output-test-button" type="button" :disabled="busy || !selectedId" @click="emit('testTone')">
        <Play :size="16" aria-hidden="true" />{{ t("Test output") }}</button>
      <p v-if="testToneStatus" class="output-test-status" role="status">{{ t(testToneStatus) }}</p>
    </div>

    <div class="volume-block">
      <div class="volume-heading">
        <span class="volume-icon" :class="{ muted }" aria-hidden="true">
          <VolumeX v-if="muted" :size="16" />
          <Volume2 v-else :size="16" />
        </span>
        <label class="field-label volume-label" for="output-volume">{{ t(preview ? 'Simulated volume' : 'Volume') }}</label>
        <span class="volume-value">{{ volumeLabel }}</span>
      </div>
      <input
        id="output-volume"
        class="volume-slider"
        type="range"
        min="0"
        max="1"
        step="0.01"
        :value="gain"
        :disabled="busy || !streamControlsAvailable"
        :aria-label="t('Volume level')"
        @input="emit('gain', Number(($event.target as HTMLInputElement).value))"
      />
      <button
        class="mute-toggle"
        :class="{ muted }"
        type="button"
        :disabled="busy || !streamControlsAvailable"
        :aria-pressed="muted"
        @click="emit('mute', !muted)"
      >
        <VolumeX v-if="muted" :size="14" aria-hidden="true" />
        <Volume2 v-else :size="14" aria-hidden="true" />
        {{ t(muted ? 'Unmute' : 'Mute') }}
      </button>
    </div>
  </section>
</template>
