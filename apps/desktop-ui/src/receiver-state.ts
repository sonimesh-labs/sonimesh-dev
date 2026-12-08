import type { LabSnapshot } from './types'

export function receiverState(lab: LabSnapshot, unavailable = false) {
  if (unavailable) return { title: 'Connection status unavailable', detail: 'Refresh the connection before continuing.', tone: 'attention' }
  if (!lab.running) {
    if (lab.status !== 'Stopped' && lab.status !== 'Preview') return { title: 'Could not keep the receiver open', detail: 'Check your audio output and try connecting again. If this persists, reopen the desktop app.', tone: 'attention' }
    return { title: 'Connect your phone', detail: 'Listen to your phone through this computer.', tone: 'idle' }
  }
  if (!lab.sessionActive) {
    if (isNegotiating(lab)) return { title: 'Connecting your phone…', detail: 'Finish the sharing request on your phone.', tone: 'idle' }
    if (lab.status.startsWith('Session failed')) return { title: 'Phone connection ended unexpectedly', detail: 'Check the phone’s network and start sharing again.', tone: 'attention' }
    if (lab.status.startsWith('Session ended')) return { title: 'Sharing ended', detail: 'Start sharing again on your phone, or connect another phone.', tone: 'idle' }
    if (lab.status === 'Preview' || invitationPayload(lab)) return { title: 'Ready for your phone', detail: 'Open SoniMesh on your phone and scan this code.', tone: 'idle' }
    return { title: 'Preparing your connection…', detail: 'Starting the audio receiver.', tone: 'idle' }
  }
  if (lab.metrics?.output === 'recovering' || lab.metrics?.output === 'stopped') {
    return { title: 'Check your audio output', detail: 'Reconnect your headphones or choose another output.', tone: 'attention' }
  }
  if (lab.metrics?.media === 'interrupted') return { title: 'Phone audio interrupted', detail: 'Check your phone, then stop and start sharing again.', tone: 'attention' }
  if (lab.muted) return { title: 'Phone audio is muted', detail: lab.volume === 0 ? 'Unmute and turn up phone audio to listen.' : 'Muted · unmute to hear phone audio.', tone: 'quiet' }
  if (lab.volume === 0) return { title: 'Phone audio volume is zero', detail: 'Turn up phone audio to listen.', tone: 'quiet' }
  if (lab.metrics?.media !== 'receiving') return { title: 'Waiting for phone audio', detail: 'Start sharing on your phone, then play something.', tone: 'idle' }
  return { title: 'Receiving phone audio', detail: 'Keep your phone and computer on the same network.', tone: 'active' }
}

export function invitationPayload(lab: LabSnapshot): string | null {
  if (!lab.running || lab.sessionActive || isNegotiating(lab) || !lab.invitation || !lab.mediaPort) return null
  return `SONIMESH-LAB1:${lab.mediaPort}:${lab.invitation}`
}

function isNegotiating(lab: LabSnapshot) {
  return lab.status === 'Android connecting' || lab.status === 'Paired; negotiating session'
}
