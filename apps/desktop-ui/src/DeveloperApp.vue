<script setup lang="ts">
import { t } from './i18n'
import LanguagePicker from './components/LanguagePicker.vue'
import './styles.css'
import { Activity, AudioLines, RefreshCw, SlidersHorizontal } from '@lucide/vue'

import DiagnosticsPanel from './components/DiagnosticsPanel.vue'
import LabPanel from './components/LabPanel.vue'
import OutputPanel from './components/OutputPanel.vue'
import PairingPanel from './components/PairingPanel.vue'
import RepliesPanel from './components/RepliesPanel.vue'
import SessionPanel from './components/SessionPanel.vue'
import { useDesktopState } from './useDesktopState'
import type { SessionState } from './types'

const sessionLabels: Record<SessionState, string> = {
  idle: 'Standing by', pairing: 'Pairing sender', ready: 'Ready to listen',
  streaming: 'Now streaming', reconnecting: 'Reconnecting', outputUnavailable: 'Output unavailable',
}
const previewLabels: Record<SessionState, string> = {
  idle: 'Preview standing by', pairing: 'Preview pairing state', ready: 'Preview ready',
  streaming: 'Preview streaming', reconnecting: 'Preview reconnecting', outputUnavailable: 'Preview output unavailable',
}

const { busy, createPairing, error, expirePairing, labControl, labHosts, labHostsBusy, labHostsError, labStart, labStop, labSwitchOutput, outputTestStatus, refresh, refreshLabHosts, refreshing, refreshOutputDevices, refreshingDevices, resetPreview, revokePairing, selectOutput, setGain, setJitterMode, setMuted, simulateCommandRejection, simulateConnectionLost, simulateMetricsBurst, simulateOutputLost, simulateOutputRestored, simulatePairingConsumed, simulateReconnected, simulateSessionExpired, snapshot, start, stop, testOutput, exportDiagnostics } = useDesktopState()
</script>

<template>
  <a class="text-button" href="?">{{ t("Back to receiver") }}</a>
  <LanguagePicker />
  <main class="app-shell">
    <aside class="sidebar">
      <div class="brand-block">
        <span class="brand-mark"><AudioLines :size="20" aria-hidden="true" /></span>
        <div>
          <strong>SoniMesh</strong>
          <span>{{ t("Local audio bridge") }}</span>
        </div>
      </div>

      <nav :aria-label="t('Application sections')">
        <p class="nav-label">{{ t("Workspace") }}</p>
        <a class="nav-item nav-active" href="#session">
          <SlidersHorizontal :size="18" aria-hidden="true" />
          <span>{{ t("Receiver") }}</span>
          <span class="nav-index">01</span>
        </a>
        <a v-if="snapshot?.capabilities?.diagnostics !== false" class="nav-item" href="#diagnostics">
          <Activity :size="18" aria-hidden="true" />
          <span>{{ t("Diagnostics") }}</span>
          <span class="nav-index">02</span>
        </a>
      </nav>

      <div class="sidebar-footer">
        <span class="sidebar-signal" aria-hidden="true"><i></i></span>
        <div>
          <strong>{{ t(snapshot === null ? 'Connecting control service' : snapshot.previewAdapter ? 'Preview adapter active' : 'Control plane online') }}</strong>
          <span>{{ t(snapshot === null ? 'State pending' : snapshot.previewAdapter ? 'Preview adapter' : 'Desktop bridge') }}</span>
        </div>
      </div>
    </aside>

    <div class="content-shell">
      <header class="topbar">
        <div class="title-block">
          <p class="eyebrow">{{ t(snapshot === null ? 'Desktop control' : snapshot.capabilities?.receiver === false ? 'Desktop output setup' : snapshot.previewAdapter ? 'Desktop receiver preview' : 'Desktop receiver') }}</p>
          <h1 v-if="snapshot === null">{{ t('Connecting to desktop control service') }}</h1>
          <h1 v-else-if="snapshot.capabilities?.receiver === false">{{ t('Choose an output and prepare the receiver.') }}</h1>
          <h1 v-else-if="snapshot.previewAdapter">{{ t('Preview the receiver without real audio.') }}</h1>
          <h1 v-else>{{ t('Route your phone audio without the cloud.') }}</h1>
          <p class="topbar-copy">{{ t(snapshot === null ? 'Waiting for authoritative desktop state.' : snapshot.capabilities?.receiver === false ? 'Live Windows output inventory. Receiver networking is not connected yet.' : snapshot.previewAdapter ? 'Preview adapter only — no audio is captured, transported, or played.' : 'A private, bounded listening session on the output device you choose.') }}</p>
        </div>
        <div class="topbar-actions">
          <span v-if="snapshot" class="session-chip" :class="`chip-${snapshot.session}`" role="status" aria-live="polite">
            <span class="chip-dot" aria-hidden="true"></span>{{ t(snapshot.previewAdapter ? previewLabels[snapshot.session] : sessionLabels[snapshot.session]) }}
          </span>
          <button class="icon-action refresh" :title="t('Refresh state')" :aria-label="t('Refresh state')" :disabled="busy || refreshing" @click="refresh()">
            <RefreshCw :size="18" :class="{ spinning: busy || refreshing }" aria-hidden="true" />
          </button>
          <button v-if="snapshot?.previewAdapter" class="preview-action" :disabled="busy" @click="resetPreview">{{ t("Reset preview") }}</button>
        </div>
      </header>

      <p v-if="error" class="command-error" role="alert">{{ t(error) }}</p>
      <template v-if="snapshot">
        <div id="session" class="control-grid">
          <SessionPanel
            :state="snapshot.session"
            :pairing-state="snapshot.pairing.state"
            :preview="snapshot.previewAdapter"
            :available="snapshot.capabilities?.receiver !== false"
            :busy="busy"
            :reconnect-remaining-ms="snapshot.reconnectRemainingMs"
            @start="start"
            @stop="stop"
            @simulate-connection-lost="simulateConnectionLost"
            @simulate-reconnected="simulateReconnected"
            @simulate-session-expired="simulateSessionExpired"
            @simulate-output-lost="simulateOutputLost"
            @simulate-output-restored="simulateOutputRestored"
            @simulate-command-rejection="simulateCommandRejection"
          />
          <div class="secondary-stack">
            <OutputPanel :devices="snapshot.outputDevices" :selected-id="snapshot.selectedOutputId" :output="snapshot.output" :gain="snapshot.gain" :muted="snapshot.muted" :busy="busy" :refreshing-devices="refreshingDevices" :preview="snapshot.previewAdapter" :receiver-available="snapshot.capabilities?.receiver !== false" :stream-controls-available="snapshot.capabilities?.streamControls !== false" :test-tone-available="snapshot.capabilities?.outputTest === true" :test-tone-status="outputTestStatus" @select="selectOutput" @refresh-devices="refreshOutputDevices" @gain="setGain" @mute="setMuted" @test-tone="testOutput" />
            <LabPanel v-if="!snapshot.previewAdapter" :lab="snapshot.lab ?? { running: false, status: 'Stopped', invitation: null }" :devices="snapshot.outputDevices" :busy="busy" :available="Boolean(snapshot.capabilities?.lab)" :local-hosts="labHosts" :local-hosts-busy="labHostsBusy" :local-hosts-error="labHostsError" @start="labStart" @stop="labStop" @control="labControl" @switch-output="labSwitchOutput" @refresh-hosts="refreshLabHosts" />
            <PairingPanel :pairing="snapshot.pairing" :busy="busy" :preview="snapshot.previewAdapter" :available="snapshot.capabilities?.pairing !== false" @create="createPairing" @expire="expirePairing" @refresh="refresh" @revoke="revokePairing" @simulate-pairing-consumed="simulatePairingConsumed" />
          </div>
        </div>
        <RepliesPanel :replies="snapshot.replies" :preview="snapshot.previewAdapter" />
        <DiagnosticsPanel v-if="snapshot.capabilities?.diagnostics !== false" id="diagnostics" :metrics="snapshot.metrics" :diagnostic-exports="snapshot.diagnosticExports" :preview="snapshot.previewAdapter" :busy="busy" @set-jitter-mode="setJitterMode" @simulate-metrics-burst="simulateMetricsBurst" @export-diagnostics="exportDiagnostics" />
      </template>
      <div v-else class="loading-state">
        <span v-if="!error" class="loading-orbit" aria-hidden="true"></span>
        <p>{{ t(error ? 'Unable to load desktop state. Retry output devices or refresh state.' : 'Connecting to desktop control service') }}</p>
        <button v-if="error" type="button" class="preview-action" :disabled="busy" @click="refreshOutputDevices">{{ t("Retry output devices") }}</button>
      </div>
    </div>
  </main>
</template>
