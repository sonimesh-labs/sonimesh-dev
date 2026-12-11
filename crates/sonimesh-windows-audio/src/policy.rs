use std::time::{Duration, Instant};

const SILENCE_PEAK: f32 = 0.000_01;
const SAMPLES_BEFORE_KICK: u8 = 3;
const MAX_SILENCE_KICKS: u8 = 3;
const MUTE_HOLD: Duration = Duration::from_secs(1);
const UNMUTE_SETTLE: Duration = Duration::from_millis(1_500);
const SILENCE_KICK_GAPS: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(10)];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct CaptureSample {
    pub(crate) endpoint_found: bool,
    pub(crate) session_found: bool,
    pub(crate) session_active: bool,
    pub(crate) mute_observed: bool,
    pub(crate) session_muted: bool,
    pub(crate) streaming: Option<bool>,
    pub(crate) peak_observed: bool,
    pub(crate) peak: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RecoveryAction {
    None,
    Mute,
    Unmute,
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Observing,
    Muted { since: Instant },
    Settling { since: Instant },
}

pub(crate) struct RecoveryPolicy {
    phase: Phase,
    silent_samples: u8,
    silence_kicks: u8,
    heard_audio_this_episode: bool,
    was_streaming: bool,
    next_silence_kick: Option<Instant>,
}

impl RecoveryPolicy {
    pub(crate) const fn new() -> Self {
        Self {
            phase: Phase::Observing,
            silent_samples: 0,
            silence_kicks: 0,
            heard_audio_this_episode: false,
            was_streaming: false,
            next_silence_kick: None,
        }
    }

    pub(crate) fn step(&mut self, now: Instant, sample: CaptureSample) -> RecoveryAction {
        let streaming = sample.endpoint_found
            && sample.session_found
            && sample.session_active
            && sample.streaming == Some(true);
        if streaming && !self.was_streaming {
            self.silent_samples = 0;
            self.silence_kicks = 0;
            self.heard_audio_this_episode = false;
            self.next_silence_kick = None;
        }
        self.was_streaming = streaming;

        match self.phase {
            Phase::Muted { since } if now.duration_since(since) < MUTE_HOLD => {
                return RecoveryAction::None;
            }
            Phase::Muted { .. } => {
                self.phase = Phase::Settling { since: now };
                return RecoveryAction::Unmute;
            }
            Phase::Settling { since } if now.duration_since(since) < UNMUTE_SETTLE => {
                return RecoveryAction::None;
            }
            Phase::Settling { .. } => {
                self.phase = Phase::Observing;
                self.silent_samples = 0;
                if self.silence_kicks > 0 && self.silence_kicks < MAX_SILENCE_KICKS {
                    let gap_index = usize::from(self.silence_kicks.saturating_sub(1));
                    self.next_silence_kick = Some(now + SILENCE_KICK_GAPS[gap_index]);
                }
            }
            Phase::Observing => {}
        }

        if !sample.endpoint_found
            || !sample.session_found
            || !sample.mute_observed
            || !sample.peak_observed
        {
            self.silent_samples = 0;
            self.was_streaming = false;
            return RecoveryAction::None;
        }

        if sample.session_muted {
            self.silent_samples = 0;
            return RecoveryAction::None;
        }

        if sample.peak > SILENCE_PEAK {
            self.silent_samples = 0;
            self.silence_kicks = 0;
            self.heard_audio_this_episode = true;
            self.next_silence_kick = None;
            return RecoveryAction::None;
        }

        if !streaming || self.heard_audio_this_episode {
            self.silent_samples = 0;
            return RecoveryAction::None;
        }

        self.silent_samples = self.silent_samples.saturating_add(1);
        if self.silent_samples < SAMPLES_BEFORE_KICK {
            return RecoveryAction::None;
        }
        if self.silence_kicks >= MAX_SILENCE_KICKS {
            return RecoveryAction::None;
        }
        if self
            .next_silence_kick
            .is_some_and(|allowed_at| now < allowed_at)
        {
            return RecoveryAction::None;
        }

        self.phase = Phase::Muted { since: now };
        self.silence_kicks += 1;
        self.silent_samples = 0;
        self.next_silence_kick = None;
        RecoveryAction::Mute
    }

    pub(crate) fn note_mute_failed(&mut self, now: Instant) {
        self.phase = Phase::Observing;
        self.silence_kicks = self.silence_kicks.saturating_sub(1);
        self.silent_samples = 0;
        self.next_silence_kick = Some(now + SILENCE_KICK_GAPS[0]);
    }

    pub(crate) fn note_unmute_failed(&mut self, now: Instant) {
        self.phase = Phase::Muted { since: now };
    }

    pub(crate) fn note_session_lost(&mut self) {
        self.phase = Phase::Observing;
        self.silent_samples = 0;
        self.was_streaming = false;
        self.next_silence_kick = None;
    }

    pub(crate) const fn is_muted_by_recovery(&self) -> bool {
        matches!(self.phase, Phase::Muted { .. })
    }
}

impl Default for RecoveryPolicy {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureSample, RecoveryAction, RecoveryPolicy};
    use std::time::{Duration, Instant};

    fn streaming(peak: f32) -> CaptureSample {
        CaptureSample {
            endpoint_found: true,
            session_found: true,
            session_active: true,
            mute_observed: true,
            session_muted: false,
            streaming: Some(true),
            peak_observed: true,
            peak,
        }
    }

    #[test]
    fn mute_requires_three_streaming_silent_samples() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();

        assert_eq!(policy.step(start, streaming(0.0)), RecoveryAction::None);
        assert_eq!(
            policy.step(start + Duration::from_secs(1), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(2), streaming(0.0)),
            RecoveryAction::Mute
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(3), streaming(0.0)),
            RecoveryAction::Unmute
        );
    }

    #[test]
    fn missing_or_inactive_sessions_are_not_recovered() {
        let start = Instant::now();
        for sample in [
            CaptureSample::default(),
            CaptureSample {
                session_found: true,
                streaming: Some(false),
                ..CaptureSample::default()
            },
            CaptureSample {
                endpoint_found: true,
                session_found: true,
                session_active: false,
                streaming: Some(true),
                ..CaptureSample::default()
            },
        ] {
            let mut policy = RecoveryPolicy::new();
            for second in 0..5 {
                assert_eq!(
                    policy.step(start + Duration::from_secs(second), sample),
                    RecoveryAction::None
                );
            }
        }
    }

    #[test]
    fn user_mute_is_never_changed() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        let sample = CaptureSample {
            session_muted: true,
            ..streaming(0.0)
        };
        for second in 0..5 {
            assert_eq!(
                policy.step(start + Duration::from_secs(second), sample),
                RecoveryAction::None
            );
        }
    }

    #[test]
    fn silence_after_audio_is_not_treated_as_a_stall() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        assert_eq!(policy.step(start, streaming(0.1)), RecoveryAction::None);
        for second in 1..8 {
            assert_eq!(
                policy.step(start + Duration::from_secs(second), streaming(0.0)),
                RecoveryAction::None
            );
        }
    }

    #[test]
    fn capture_noise_above_the_silence_threshold_is_not_muted() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        for second in 0..5 {
            assert_eq!(
                policy.step(start + Duration::from_secs(second), streaming(0.01)),
                RecoveryAction::None
            );
        }
    }

    #[test]
    fn a_new_streaming_episode_gets_a_new_attempt_budget() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        assert_eq!(policy.step(start, streaming(0.0)), RecoveryAction::None);
        assert_eq!(
            policy.step(start + Duration::from_secs(1), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(2), streaming(0.0)),
            RecoveryAction::Mute
        );

        let stopped = CaptureSample {
            streaming: Some(false),
            ..streaming(0.0)
        };
        assert_eq!(
            policy.step(start + Duration::from_secs(3), stopped),
            RecoveryAction::Unmute
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(5), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(6), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(7), streaming(0.0)),
            RecoveryAction::Mute
        );
    }

    #[test]
    fn failed_mute_is_not_counted_and_can_retry() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        assert_eq!(policy.step(start, streaming(0.0)), RecoveryAction::None);
        assert_eq!(
            policy.step(start + Duration::from_secs(1), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(2), streaming(0.0)),
            RecoveryAction::Mute
        );
        policy.note_mute_failed(start + Duration::from_secs(2));

        for second in 3..5 {
            assert_eq!(
                policy.step(start + Duration::from_secs(second), streaming(0.0)),
                RecoveryAction::None
            );
        }
        assert_eq!(
            policy.step(start + Duration::from_secs(5), streaming(0.0)),
            RecoveryAction::Mute
        );
    }

    #[test]
    fn failed_unmute_returns_to_recovery_mute() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        assert_eq!(policy.step(start, streaming(0.0)), RecoveryAction::None);
        assert_eq!(
            policy.step(start + Duration::from_secs(1), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(2), streaming(0.0)),
            RecoveryAction::Mute
        );

        let unmute_failed_at = start + Duration::from_secs(3);
        policy.note_unmute_failed(unmute_failed_at);
        assert!(policy.is_muted_by_recovery());
        assert_eq!(
            policy.step(
                unmute_failed_at + Duration::from_millis(500),
                streaming(0.0)
            ),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(unmute_failed_at + Duration::from_secs(1), streaming(0.0)),
            RecoveryAction::Unmute
        );
    }

    #[test]
    fn losing_the_session_ends_the_restore_phase() {
        let start = Instant::now();
        let mut policy = RecoveryPolicy::new();
        assert_eq!(policy.step(start, streaming(0.0)), RecoveryAction::None);
        assert_eq!(
            policy.step(start + Duration::from_secs(1), streaming(0.0)),
            RecoveryAction::None
        );
        assert_eq!(
            policy.step(start + Duration::from_secs(2), streaming(0.0)),
            RecoveryAction::Mute
        );
        policy.note_session_lost();
        assert_eq!(
            policy.step(start + Duration::from_secs(3), streaming(0.0)),
            RecoveryAction::None
        );
    }
}
