<script setup lang="ts">
import { t, number } from '../i18n'
import { computed, ref } from 'vue'
import { Activity, Clipboard, FileDown, Gauge, Layers, RefreshCcwDot, ShieldCheck, Target, Waves } from '@lucide/vue'

import type { DiagnosticExportReceipt, JitterMode, StreamMetrics } from '../types'

const props = withDefaults(defineProps<{
  metrics: StreamMetrics
  diagnosticExports?: DiagnosticExportReceipt[]
  preview?: boolean
  busy?: boolean
}>(), {
  diagnosticExports: () => [],
})

const emit = defineEmits<{
  setJitterMode: [mode: JitterMode]
  simulateMetricsBurst: []
  exportDiagnostics: []
}>()

const downloadMessage = ref<string | null>(null)

function formatRate(sampleRateHz: number) {
  return `${number(sampleRateHz / 1_000, { maximumFractionDigits: 1 })} kHz`
}

function formatRatio() {
  const { nominalInputSampleRateHz, nominalOutputSampleRateHz, driftAdjustmentPpm } = props.metrics
  if (nominalInputSampleRateHz === 0 || nominalOutputSampleRateHz === 0) return 'Unavailable'
  const nominal = nominalInputSampleRateHz / nominalOutputSampleRateHz
  return number(nominal * (1 + driftAdjustmentPpm / 1_000_000), { minimumFractionDigits: 6, maximumFractionDigits: 6 })
}

function formatPpm(ppm: number) {
  return `${number(ppm, { signDisplay: 'always' })} ppm`
}

function formatCounter(counter: string) {
  if (!/^\d+$/.test(counter)) return 'Unavailable'
  return number(BigInt(counter))
}

function formatBytes(bytes: string) {
  if (!/^\d+$/.test(bytes)) return 'Unavailable'
  const value = Number(bytes)
  if (value >= 1024) return `${number(value / 1024, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} KiB`
  return `${number(value)} B`
}

function modeForMetrics(metrics: StreamMetrics): JitterMode {
  if (metrics.targetMinFrames === 1 && metrics.targetMaxFrames === 2) return 'lowLatency'
  if (metrics.targetMinFrames === 4 && metrics.targetMaxFrames === 6) return 'stable'
  return 'balanced'
}

const jitterMode = computed(() => modeForMetrics(props.metrics))

function downloadPreviewDiagnostics() {
  const createObjectUrl = URL.createObjectURL
  if (typeof createObjectUrl !== 'function') {
    downloadMessage.value = 'Downloads are unavailable in this preview.'
    return
  }

  const bundle = previewDiagnosticsBundle()
  const url = createObjectUrl.call(URL, new Blob([bundle], { type: 'application/json' }))
  const link = document.createElement('a')
  link.href = url
  link.download = 'sonimesh-preview-diagnostics.json'
  link.click()
  link.remove()
  URL.revokeObjectURL(url)
  downloadMessage.value = 'Preview diagnostics downloaded.'
}

function previewDiagnosticsBundle() {
  return JSON.stringify({
    format: 'sonimesh-preview-diagnostics/v1',
    metrics: props.metrics,
    exports: props.diagnosticExports,
  }, null, 2)
}

async function copyPreviewDiagnostics() {
  if (!navigator.clipboard?.writeText) {
    downloadMessage.value = 'Clipboard access is unavailable in this preview.'
    return
  }
  try {
    await navigator.clipboard.writeText(previewDiagnosticsBundle())
    downloadMessage.value = 'Preview diagnostics copied.'
  } catch {
    downloadMessage.value = 'Clipboard access was denied in this preview.'
  }
}
</script>

<template>
  <section class="diagnostics panel" aria-labelledby="diagnostics-heading">
    <div class="diagnostics-heading">
      <div>
        <p class="eyebrow">{{ t(preview ? 'Preview observability' : 'Signal observability') }}</p>
        <h2 id="diagnostics-heading">{{ t(preview ? 'Simulated stream state' : 'A calm view of stream health') }}</h2>
        <p>{{ t(preview ? 'Synthetic preview values; not transport, audio, or hardware measurements.' : 'Transport, recovery, queue and clock data from the current bounded session.') }}</p>
      </div>
      <span class="telemetry-mark"><Activity :size="21" aria-hidden="true" /></span>
    </div>

    <div class="health-grid">
      <article class="health-card health-primary">
        <span>{{ t("Jitter buffer") }}</span>
        <strong>{{ t(metrics.currentJitterMs) }}<small>ms</small></strong>
        <p>{{ t("Current network smoothing window") }}</p>
      </article>
      <article class="health-card">
        <span>{{ t("Playout delay") }}</span>
        <strong>{{ t(metrics.playoutDelayMs) }}<small>ms</small></strong>
        <p>{{ t("Buffered before the output callback") }}</p>
      </article>
      <article class="health-card">
        <span>{{ t("PCM queue") }}</span>
        <strong>{{ t(metrics.queuedPcmBlocks) }}<small>/ {{ t(metrics.queuedPcmHighWaterBlocks) }}</small></strong>
        <p>{{ t("Blocks queued / observed high water") }}</p>
      </article>
      <article class="health-card">
        <span>{{ t("Clock drift") }}</span>
        <strong>{{ t(formatPpm(metrics.driftAdjustmentPpm)) }}</strong>
        <p>{{ t("Adaptive resampling correction") }}</p>
      </article>
    </div>

    <div class="diagnostic-groups">
      <section class="metric-group" aria-labelledby="transport-heading">
        <div class="group-heading">
          <span class="group-icon"><ShieldCheck :size="18" aria-hidden="true" /></span>
          <div><h3 id="transport-heading">{{ t("Packet integrity") }}</h3><p>{{ t("Authenticated transport counters") }}</p></div>
        </div>
        <dl class="metric-list">
          <div><dt>{{ t("Authenticated") }}</dt><dd>{{ t(formatCounter(metrics.authenticatedPackets)) }}</dd></div>
          <div><dt>{{ t("Duplicates") }}</dt><dd>{{ t(formatCounter(metrics.duplicatePackets)) }}</dd></div>
          <div><dt>{{ t("Rejected") }}</dt><dd>{{ t(formatCounter(metrics.rejectedPackets)) }}</dd></div>
          <div><dt>{{ t("Late packets") }}</dt><dd>{{ t(formatCounter(metrics.latePackets)) }}</dd></div>
          <div><dt>{{ t("Reordered") }}</dt><dd>{{ t(formatCounter(metrics.reorderedPackets)) }}</dd></div>
        </dl>
      </section>

      <section class="metric-group" aria-labelledby="recovery-heading">
        <div class="group-heading">
          <span class="group-icon"><Waves :size="18" aria-hidden="true" /></span>
          <div><h3 id="recovery-heading">{{ t("Audio recovery") }}</h3><p>{{ t("Bounded decode and PCM events") }}</p></div>
        </div>
        <dl class="metric-list metric-list-wide">
          <div><dt>{{ t("Jitter drops") }}</dt><dd>{{ t(formatCounter(metrics.jitterResyncDroppedFrames)) }}</dd></div>
          <div><dt>{{ t("PLC frames") }}</dt><dd>{{ t(formatCounter(metrics.plcFrames)) }}</dd></div>
          <div><dt>{{ t("Decode errors") }}</dt><dd>{{ t(formatCounter(metrics.decodeErrors)) }}</dd></div>
          <div><dt>{{ t("Underflows") }}</dt><dd>{{ t(formatCounter(metrics.pcmUnderflows)) }}</dd></div>
          <div><dt>{{ t("Refill limit hits") }}</dt><dd>{{ t(formatCounter(metrics.pcmRefillLimitHits)) }}</dd></div>
          <div><dt>{{ t("Overflows") }}</dt><dd>{{ t(formatCounter(metrics.pcmOverflows)) }}</dd></div>
          <div><dt>{{ t("Discontinuities") }}</dt><dd>{{ t(formatCounter(metrics.pcmDiscontinuities)) }}</dd></div>
          <div><dt>{{ t("Hard resyncs") }}</dt><dd>{{ t(formatCounter(metrics.driftHardResyncs)) }}</dd></div>
          <div><dt>{{ t("Stream resets") }}</dt><dd>{{ t(formatCounter(metrics.streamResets)) }}</dd></div>
        </dl>
      </section>

      <section class="metric-group metric-group-wide" aria-labelledby="jitter-target-heading">
        <div class="group-heading">
          <span class="group-icon"><Target :size="18" aria-hidden="true" /></span>
          <div><h3 id="jitter-target-heading">{{ t("Jitter scheduling") }}</h3><p>{{ t("Bounded adaptive target water levels") }}</p></div>
        </div>
        <dl class="metric-list metric-list-wide">
          <div><dt>{{ t("Buffered frames") }}</dt><dd>{{ t(metrics.jitterFrames) }}</dd></div>
          <div><dt>{{ t("High water") }}</dt><dd>{{ t(metrics.jitterHighWaterFrames) }}</dd></div>
          <div><dt>{{ t("Target window") }}</dt><dd>{{ t(metrics.targetMinFrames) }}–{{ t(metrics.targetMaxFrames) }}</dd></div>
          <div><dt>{{ t("Current target") }}</dt><dd>{{ t(metrics.targetFrames) }}</dd></div>
          <div><dt>{{ t("Smoothed jitter") }}</dt><dd>{{ t(metrics.targetSmoothedJitterMs) }} ms</dd></div>
          <div><dt>{{ t("Target raised") }}</dt><dd>{{ t(metrics.targetRaisedSteps) }}</dd></div>
          <div><dt>{{ t("Target lowered") }}</dt><dd>{{ t(metrics.targetLoweredSteps) }}</dd></div>
          <div><dt>{{ t("Gated ticks") }}</dt><dd>{{ t(formatCounter(metrics.targetGatedTicks)) }}</dd></div>
          <div><dt>{{ t("Forced playouts") }}</dt><dd>{{ t(formatCounter(metrics.targetForcedPlayouts)) }}</dd></div>
        </dl>
      </section>
    </div>

    <div class="resampling-bar" :aria-label="t('Resampling state')">
      <div><Gauge :size="17" aria-hidden="true" /><span>{{ t("Resampling") }}</span><strong>{{ t(formatRate(metrics.nominalInputSampleRateHz)) }} → {{ t(formatRate(metrics.nominalOutputSampleRateHz)) }}</strong></div>
      <div><RefreshCcwDot :size="17" aria-hidden="true" /><span>{{ t("Effective ratio") }}</span><strong>{{ t(formatRatio()) }}</strong></div>
      <div><Layers :size="17" aria-hidden="true" /><span>{{ t("Queue policy") }}</span><strong>{{ t("Bounded") }}</strong></div>
    </div>

    <div class="jitter-mode-control" :aria-label="t('Latency target mode')">
      <div>
        <span class="field-label">{{ t("Latency target") }}</span>
        <strong>{{ t(jitterMode === 'lowLatency' ? 'Low latency · 20–40 ms' : jitterMode === 'stable' ? 'Stable · 80–120 ms' : 'Balanced · 40–70 ms') }}</strong>
      </div>
      <label class="field-label" for="jitter-mode">{{ t("Mode") }}</label>
      <select id="jitter-mode" class="device-select" :value="jitterMode" :disabled="busy" @change="emit('setJitterMode', ($event.target as HTMLSelectElement).value as JitterMode)">
        <option value="lowLatency">{{ t("Low latency · 20–40 ms") }}</option>
        <option value="balanced">{{ t("Balanced · 40–70 ms") }}</option>
        <option value="stable">{{ t("Stable · 80–120 ms") }}</option>
      </select>
    </div>

    <div v-if="preview" class="export-section" :aria-label="t('Preview diagnostic export')">
      <button class="preview-action" :disabled="busy" @click="emit('exportDiagnostics')">
        <FileDown :size="17" aria-hidden="true" />{{ t("Export diagnostics") }}</button>
      <button class="preview-action" :disabled="busy" @click="downloadPreviewDiagnostics">
        <FileDown :size="17" aria-hidden="true" />{{ t("Download preview JSON") }}</button>
      <button class="preview-action" :disabled="busy" @click="copyPreviewDiagnostics">
        <Clipboard :size="17" aria-hidden="true" />{{ t("Copy preview JSON") }}</button>
      <p v-if="downloadMessage" role="status">{{ t(downloadMessage) }}</p>
      <ul v-if="diagnosticExports.length > 0" class="export-receipts">
        <li v-for="receipt in diagnosticExports" :key="receipt.sequence">
          <span>{{ t("Export #{p0} · {p1}", { p0: receipt.sequence, p1: formatBytes(receipt.bytes) }) }}</span>
        </li>
      </ul>
      <p v-else class="export-empty">{{ t("No diagnostic exports issued in this preview session.") }}</p>
    </div>

    <div v-if="preview" class="simulate-actions diagnostics-simulate" :aria-label="t('Preview metrics simulation')">
      <button class="preview-action" :disabled="busy" @click="emit('simulateMetricsBurst')">{{ t("Simulate metrics burst") }}</button>
    </div>
  </section>
</template>
