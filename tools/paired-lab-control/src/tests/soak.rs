//! Host-paced soak for the paired lab: report arithmetic and the emulator harness.
use super::*;
use std::fmt::Write;
use std::io::{BufReader, Read};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Cumulative listener counters from one status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SoakSample {
    elapsed: Duration,
    packets: u64,
    decoded: u64,
    plc: u64,
    late: u64,
    resync_dropped: u64,
    buffered: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SoakSenderSample {
    elapsed_seconds: u64,
    packets_sent: u64,
}

impl SoakSample {
    fn parse(metrics: &LabMetrics, elapsed: Duration) -> Option<Self> {
        let number = |value: &str| value.parse::<u64>().ok();
        Some(Self {
            elapsed,
            packets: number(&metrics.packets)?,
            decoded: number(&metrics.decoded)?,
            plc: number(&metrics.plc)?,
            late: number(metrics.late.as_deref()?)?,
            resync_dropped: number(metrics.resync_dropped.as_deref()?)?,
            buffered: number(&metrics.buffered)?,
        })
    }

    fn same_counters(self, other: Self) -> bool {
        self.packets == other.packets
            && self.decoded == other.decoded
            && self.plc == other.plc
            && self.late == other.late
            && self.resync_dropped == other.resync_dropped
            && self.buffered == other.buffered
    }
}

/// One minute of the cumulative counters; the last row may cover less time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SoakMinute {
    second: u64,
    packets: u64,
    decoded: u64,
    plc: u64,
    late: u64,
    resync_dropped: u64,
    buffered_min: u64,
    buffered_max: u64,
}

impl SoakMinute {
    fn between(second: u64, start: SoakSample, end: SoakSample, buffered: [u64; 2]) -> Self {
        Self {
            second,
            packets: end.packets.saturating_sub(start.packets),
            decoded: end.decoded.saturating_sub(start.decoded),
            plc: end.plc.saturating_sub(start.plc),
            late: end.late.saturating_sub(start.late),
            resync_dropped: end.resync_dropped.saturating_sub(start.resync_dropped),
            buffered_min: buffered[0],
            buffered_max: buffered[1],
        }
    }
}

fn per_minute(samples: &[SoakSample]) -> Vec<SoakMinute> {
    let mut rows = Vec::new();
    let Some(&first) = samples.first() else {
        return rows;
    };
    let (mut second, mut start, mut previous) = (0, first, first);
    let mut buffered = [first.buffered; 2];
    for &sample in &samples[1..] {
        let sample_second = sample.elapsed.as_secs() / 60 * 60;
        if sample_second != second {
            rows.push(SoakMinute::between(second, start, previous, buffered));
            (second, start, buffered) = (sample_second, previous, [sample.buffered; 2]);
        } else {
            buffered = [
                buffered[0].min(sample.buffered),
                buffered[1].max(sample.buffered),
            ];
        }
        previous = sample;
    }
    rows.push(SoakMinute::between(second, start, previous, buffered));
    rows
}

/// Occupancy trend over the longest interval without concealment or resynchronization.
#[derive(Debug, PartialEq)]
enum SoakDrift {
    /// Positive: the sender runs ahead of the receiver playout.
    Estimate {
        seconds: u64,
        frames_per_minute: f64,
        ppm: f64,
    },
    Inconclusive {
        seconds: u64,
        frames_per_minute: f64,
    },
    None,
}

fn segment_seconds(segment: &[SoakSample]) -> u64 {
    segment
        .first()
        .zip(segment.last())
        .map_or(0, |(first, last)| {
            last.elapsed.saturating_sub(first.elapsed).as_secs()
        })
}

fn soak_drift(samples: &[SoakSample], frame_ms: u64, min_seconds: u64) -> SoakDrift {
    // Concealment, a late packet, or a resynchronization drop ends a clean interval.
    let disturbed = |before: SoakSample, after: SoakSample| {
        after.plc > before.plc
            || after.late > before.late
            || after.resync_dropped > before.resync_dropped
    };
    let mut segments = Vec::new();
    let mut begin = 0;
    for (index, pair) in samples.windows(2).enumerate() {
        if disturbed(pair[0], pair[1]) {
            segments.push(&samples[begin..=index]);
            begin = index + 1;
        }
    }
    segments.push(&samples[begin..]);
    let Some(segment) = segments
        .iter()
        .copied()
        .max_by_key(|segment| segment_seconds(segment))
        .filter(|segment| segment_seconds(segment) >= min_seconds)
    else {
        return SoakDrift::None;
    };
    let count = segment.len() as f64;
    let mean_minute = segment
        .iter()
        .map(|sample| sample.elapsed.as_secs_f64() / 60.0)
        .sum::<f64>()
        / count;
    let mean_buffered = segment
        .iter()
        .map(|sample| sample.buffered as f64)
        .sum::<f64>()
        / count;
    let (mut cross, mut variance) = (0.0, 0.0);
    for &sample in segment {
        let centered = sample.elapsed.as_secs_f64() / 60.0 - mean_minute;
        cross += centered * (sample.buffered as f64 - mean_buffered);
        variance += centered * centered;
    }
    if variance == 0.0 {
        return SoakDrift::None;
    }
    let frames_per_minute = cross / variance;
    let seconds = segment_seconds(segment);
    // Occupancy is sampled as whole frames; a trend under one frame per interval is noise.
    if frames_per_minute.abs() * (seconds as f64 / 60.0) < 1.0 {
        return SoakDrift::Inconclusive {
            seconds,
            frames_per_minute,
        };
    }
    SoakDrift::Estimate {
        seconds,
        frames_per_minute,
        ppm: frames_per_minute * frame_ms as f64 / 60_000.0 * 1_000_000.0,
    }
}

struct SoakReport<'a> {
    planned_seconds: u64,
    session_seconds: u64,
    startup_buffer_ms: u16,
    adaptive: bool,
    volume: u8,
    android_samples: &'a [SoakSenderSample],
    samples: &'a [SoakSample],
}

fn format_soak_report(report: &SoakReport<'_>, drift: &SoakDrift) -> String {
    let mut text = String::from("# Paired lab soak report\n\n");
    let _ = writeln!(
        text,
        "- Planned capture duration: {} s; listener session observed: {} s",
        report.planned_seconds, report.session_seconds
    );
    let _ = writeln!(
        text,
        "- Listener: {} ms startup buffer, {} playout, receiver volume {} at start",
        report.startup_buffer_ms,
        if report.adaptive { "adaptive" } else { "fixed" },
        report.volume
    );
    let totals = report
        .samples
        .last()
        .map(|last| {
            (
                last.packets,
                last.decoded,
                last.plc,
                last.late,
                last.resync_dropped,
            )
        })
        .unwrap_or_default();
    let _ = writeln!(
        text,
        "- Status lines: {}; totals: accepted {}, decoded {}, concealed {}, late {}, resynchronization-dropped {}",
        report.samples.len(),
        totals.0,
        totals.1,
        totals.2,
        totals.3,
        totals.4
    );
    if let Some(sample) = report.android_samples.last() {
        let _ = writeln!(
            text,
            "- Android reported {} packets sent at {} s of the soak",
            sample.packets_sent, sample.elapsed_seconds
        );
    }
    text.push_str(
        "\n| Minute | Accepted | Decoded | Concealed | Late | Resync-dropped | Buffered frames (min-max) |\n\
         | ---: | ---: | ---: | ---: | ---: | ---: | :--- |\n",
    );
    for row in per_minute(report.samples) {
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {} | {} | {}-{} |",
            row.second / 60,
            row.packets,
            row.decoded,
            row.plc,
            row.late,
            row.resync_dropped,
            row.buffered_min,
            row.buffered_max
        );
    }
    if !report.samples.is_empty() {
        text.push_str(
            "\n| Elapsed (s) | Accepted total | Decoded total | Concealed total | Late total | Resync-dropped total | Buffered frames |\n\
             | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n",
        );
        for sample in report.samples {
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {} | {} | {} |",
                sample.elapsed.as_secs(),
                sample.packets,
                sample.decoded,
                sample.plc,
                sample.late,
                sample.resync_dropped,
                sample.buffered
            );
        }
    }
    if !report.android_samples.is_empty() {
        text.push_str(
            "\n| Android elapsed (s) | Packets sent (total) | Packets sent (since prior sample) |\n\
             | ---: | ---: | ---: |\n",
        );
        let mut previous_packets = 0;
        for sample in report.android_samples {
            let interval_packets = sample.packets_sent.saturating_sub(previous_packets);
            let _ = writeln!(
                text,
                "| {} | {} | {} |",
                sample.elapsed_seconds, sample.packets_sent, interval_packets
            );
            previous_packets = sample.packets_sent;
        }
    }
    text.push('\n');
    match drift {
        SoakDrift::Estimate {
            seconds,
            frames_per_minute,
            ppm,
        } => {
            let _ = writeln!(
                text,
                "Drift estimate: jitter-buffer occupancy changed by {frames_per_minute:+.1} frames/min over the longest clean interval ({seconds} s without concealment, late packets, or resynchronization), about {ppm:+.0} ppm. Positive means the sender runs ahead of the receiver playout."
            );
        }
        SoakDrift::Inconclusive {
            seconds,
            frames_per_minute,
        } => {
            let _ = writeln!(
                text,
                "Drift estimate: inconclusive. The occupancy trend of {frames_per_minute:+.2} frames/min over {seconds} s stays under one frame across that interval."
            );
        }
        SoakDrift::None => text.push_str(
            "Drift estimate: none. No interval of 60 s or more passed without concealment, late packets, or resynchronization.\n",
        ),
    }
    text.push_str(
        "\nThis is one emulator or device on one host. It is not the 8-hour playback or 24-hour drift qualification.\n",
    );
    text
}

fn env_number<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

/// Reads the last `INSTRUMENTATION_STATUS: <key>=<number>` line of instrumentation output.
fn instrumentation_number(text: &str, key: &str) -> Option<u64> {
    let prefix = format!("{key}=");
    text.lines()
        .filter_map(|line| line.trim().rsplit_once("INSTRUMENTATION_STATUS: "))
        .map(|(_, status)| status)
        .filter_map(|status| status.strip_prefix(prefix.as_str()))
        .next_back()
        .and_then(|value| value.trim().parse().ok())
}

fn instrumentation_soak_samples(text: &str) -> Vec<SoakSenderSample> {
    fn finish_sample(
        elapsed_seconds: &mut Option<u64>,
        packets_sent: &mut Option<u64>,
        samples: &mut Vec<SoakSenderSample>,
    ) {
        let (Some(elapsed_seconds), Some(packets_sent)) =
            (elapsed_seconds.take(), packets_sent.take())
        else {
            return;
        };
        if samples
            .last()
            .is_none_or(|sample: &SoakSenderSample| elapsed_seconds > sample.elapsed_seconds)
        {
            samples.push(SoakSenderSample {
                elapsed_seconds,
                packets_sent,
            });
        }
    }

    let (mut elapsed_seconds, mut packets_sent) = (None, None);
    let mut samples = Vec::new();
    for line in text.lines() {
        if let Some((_, status)) = line.trim().rsplit_once("INSTRUMENTATION_STATUS: ") {
            if let Some(value) = status.strip_prefix("soakElapsedSeconds=") {
                elapsed_seconds = value.trim().parse().ok();
            } else if let Some(value) = status.strip_prefix("soakPacketsSent=") {
                packets_sent = value.trim().parse().ok();
            }
        } else if line.contains("INSTRUMENTATION_STATUS_CODE:") {
            finish_sample(&mut elapsed_seconds, &mut packets_sent, &mut samples);
        }
    }
    finish_sample(&mut elapsed_seconds, &mut packets_sent, &mut samples);
    samples
}

fn write_soak_report(path: &Path, report: &str) -> std::io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, report)
}

fn resolve_soak_report_path(value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path)
    }
}

/// Returns a sample only while the session is active and the counters changed.
fn changed_sample(
    previous: Option<SoakSample>,
    snapshot: &LabSnapshot,
    elapsed: Duration,
) -> Option<SoakSample> {
    if !snapshot.session_active {
        return None;
    }
    let sample = SoakSample::parse(snapshot.metrics.as_ref()?, elapsed)?;
    previous
        .is_none_or(|old| !old.same_counters(sample))
        .then_some(sample)
}

struct InstrumentationChild(std::process::Child);

impl Deref for InstrumentationChild {
    type Target = std::process::Child;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for InstrumentationChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for InstrumentationChild {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn assert_estimate(actual: SoakDrift, seconds: u64, frames_per_minute: f64) {
    let SoakDrift::Estimate {
        seconds: actual_seconds,
        frames_per_minute: actual_slope,
        ppm,
    } = actual
    else {
        panic!("expected an estimate, got {actual:?}");
    };
    assert_eq!(actual_seconds, seconds);
    assert!(
        (actual_slope - frames_per_minute).abs() < 1e-9,
        "{actual_slope}"
    );
    assert!(
        (ppm - frames_per_minute * 20.0 / 60_000.0 * 1_000_000.0).abs() < 1e-6,
        "{ppm}"
    );
}

#[test]
fn soak_minutes_are_counter_differences_with_occupancy_range() {
    let sample = |second: u64, packets: u64, buffered: u64| SoakSample {
        elapsed: Duration::from_secs(second),
        packets,
        decoded: packets.saturating_sub(1),
        plc: 1,
        late: 0,
        resync_dropped: 0,
        buffered,
    };
    let row = |second: u64, packets: u64, decoded: u64, buffered: [u64; 2]| SoakMinute {
        second,
        packets,
        decoded,
        plc: 0,
        late: 0,
        resync_dropped: 0,
        buffered_min: buffered[0],
        buffered_max: buffered[1],
    };
    let samples = [
        sample(0, 0, 3),
        sample(5, 250, 2),
        sample(55, 2_750, 4),
        sample(65, 3_250, 1),
        sample(120, 6_000, 3),
    ];
    assert_eq!(
        per_minute(&samples),
        [
            row(0, 2_750, 2_749, [2, 4]),
            row(60, 500, 500, [1, 1]),
            row(120, 2_750, 2_750, [3, 3]),
        ]
    );
    assert!(per_minute(&[]).is_empty());
    assert_eq!(per_minute(&samples[..1]), [row(0, 0, 0, [3, 3])]);
}

#[test]
fn soak_drift_follows_the_longest_clean_interval() {
    let sample = |second: u64, buffered: u64, plc: u64| SoakSample {
        elapsed: Duration::from_secs(second),
        packets: second * 50,
        decoded: second * 50,
        plc,
        late: 0,
        resync_dropped: 0,
        buffered,
    };
    // Occupancy rises three frames per minute for four minutes; concealment then splits the run.
    let rising: Vec<SoakSample> = (0..=12)
        .map(|index| sample(index * 20, 3 + index, 0))
        .chain((13..=24).map(|index| sample(index * 20, 2, 1)))
        .collect();
    assert_estimate(soak_drift(&rising, 20, 60), 240, 3.0);
    let flat: Vec<SoakSample> = (0..=120)
        .map(|index| sample(index * 5, 3 + (index % 3), 0))
        .collect();
    let SoakDrift::Inconclusive {
        seconds,
        frames_per_minute,
    } = soak_drift(&flat, 20, 60)
    else {
        panic!("a level interval must be inconclusive, not an estimate");
    };
    assert_eq!(seconds, 600);
    assert!(frames_per_minute.abs() < 0.1, "{frames_per_minute}");
    // A negative trend means the receiver playout runs ahead of the sender.
    let falling: Vec<SoakSample> = (0..=15)
        .map(|index| sample(index * 20, 20 - index, 0))
        .collect();
    assert_estimate(soak_drift(&falling, 20, 60), 300, -3.0);
    // Without a clean minute there is no estimate.
    let noisy: Vec<SoakSample> = (0..=60).map(|index| sample(index * 5, 3, index)).collect();
    assert_eq!(soak_drift(&noisy, 20, 60), SoakDrift::None);
    assert_eq!(soak_drift(&[], 20, 60), SoakDrift::None);
}

#[test]
fn soak_report_lists_minutes_totals_and_drift_wording() {
    let sample = |second: u64, packets: u64| SoakSample {
        elapsed: Duration::from_secs(second),
        packets,
        decoded: packets,
        plc: 0,
        late: 0,
        resync_dropped: 0,
        buffered: 3,
    };
    let samples: Vec<SoakSample> = (0..=13)
        .map(|index| sample(index * 5, index * 250))
        .collect();
    let android_samples = [
        SoakSenderSample {
            elapsed_seconds: 60,
            packets_sent: 3_000,
        },
        SoakSenderSample {
            elapsed_seconds: 120,
            packets_sent: 6_000,
        },
    ];
    let report = SoakReport {
        planned_seconds: 65,
        session_seconds: 66,
        startup_buffer_ms: 60,
        adaptive: false,
        volume: 0,
        android_samples: &android_samples,
        samples: &samples,
    };
    let text = format_soak_report(&report, &SoakDrift::None);
    assert!(text.contains("Planned capture duration: 65 s; listener session observed: 66 s"));
    assert!(text.contains("60 ms startup buffer, fixed playout, receiver volume 0 at start"));
    assert!(text.contains("Status lines: 14; totals: accepted 3250, decoded 3250"));
    assert!(text.contains("Android reported 6000 packets sent at 120 s of the soak"));
    assert!(text.contains("| 60 | 3000 | 3000 |"));
    assert!(text.contains("| 120 | 6000 | 3000 |"));
    assert!(text.contains("| 0 | 2750 | 2750 | 0 | 0 | 0 | 3-3 |"));
    assert!(text.contains("| 1 | 500 | 500 | 0 | 0 | 0 | 3-3 |"));
    assert!(text.contains("| 0 | 0 | 0 | 0 | 0 | 0 | 3 |"));
    assert!(text.contains("| 65 | 3250 | 3250 | 0 | 0 | 0 | 3 |"));
    assert!(text.contains("Drift estimate: none."));
    let estimate = format_soak_report(
        &SoakReport {
            android_samples: &[],
            ..report
        },
        &SoakDrift::Estimate {
            seconds: 240,
            frames_per_minute: 3.0,
            ppm: 1_000.0,
        },
    );
    assert!(!estimate.contains("Android reported"));
    assert!(
        estimate.contains(
            "occupancy changed by +3.0 frames/min over the longest clean interval (240 s"
        )
    );
    assert!(estimate.contains("about +1000 ppm"));
    let output = "INSTRUMENTATION_STATUS: soakPacketsSent=3000\nINSTRUMENTATION_STATUS_CODE: 1\r\ncom.sonimesh.opusspike.PairedCaptureTest:INSTRUMENTATION_STATUS: soakPacketsSent=6000\r\nINSTRUMENTATION_STATUS: soakElapsedSeconds=120\n";
    assert_eq!(
        instrumentation_number(output, "soakPacketsSent"),
        Some(6_000)
    );
    assert_eq!(
        instrumentation_number(output, "soakElapsedSeconds"),
        Some(120)
    );
    assert_eq!(
        instrumentation_number("OK (1 test)", "soakPacketsSent"),
        None
    );
    let samples = instrumentation_soak_samples(
        "INSTRUMENTATION_STATUS: soakElapsedSeconds=60\nINSTRUMENTATION_STATUS: soakPacketsSent=3000\nINSTRUMENTATION_STATUS_CODE: 1\ncom.sonimesh.PairedCaptureTest:INSTRUMENTATION_STATUS: soakPacketsSent=6000\ncom.sonimesh.PairedCaptureTest:INSTRUMENTATION_STATUS: soakElapsedSeconds=120\ncom.sonimesh.PairedCaptureTest:INSTRUMENTATION_STATUS_CODE: 1\nINSTRUMENTATION_STATUS: soakPacketsSent=7000\nINSTRUMENTATION_STATUS_CODE: 1\n",
    );
    assert_eq!(
        samples,
        [
            SoakSenderSample {
                elapsed_seconds: 60,
                packets_sent: 3_000,
            },
            SoakSenderSample {
                elapsed_seconds: 120,
                packets_sent: 6_000,
            },
        ],
        "incomplete instrumentation blocks must not be paired with stale values"
    );
}

#[test]
fn soak_report_paths_are_relative_to_the_repository_root() {
    let path = resolve_soak_report_path(".dev/report.md");
    assert_eq!(
        path,
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(".dev/report.md")
    );
    let absolute = Path::new(env!("CARGO_MANIFEST_DIR")).join("soak.md");
    assert!(absolute.is_absolute());
    assert_eq!(
        resolve_soak_report_path(absolute.to_str().unwrap()),
        absolute
    );
}

#[test]
fn soak_report_writer_creates_parent_directories() {
    let directory = std::env::temp_dir()
        .join(format!("sonimesh-soak-report-{}", std::process::id()))
        .join("nested");
    let path = directory.join("report.md");
    let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());

    write_soak_report(&path, "soak report\n").unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "soak report\n");
    std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
}

#[test]
fn soak_samples_follow_session_activity_and_new_counters() {
    let metrics = |packets: &str| LabMetrics {
        packets: packets.into(),
        rejected: "0".into(),
        decoded: packets.into(),
        peak: "0.100".into(),
        plc: "0".into(),
        decode_errors: "0".into(),
        buffered: "3".into(),
        output: "active".into(),
        late: Some("0".into()),
        resync_dropped: Some("0".into()),
        media: None,
        playout: None,
        adaptive: None,
    };
    let mut snapshot = LabSnapshot {
        session_active: true,
        ..LabSnapshot::default()
    };
    let first = changed_sample(None, &snapshot, Duration::ZERO);
    assert_eq!(first, None, "no status line yet");
    snapshot.metrics = Some(metrics("100"));
    let first = changed_sample(None, &snapshot, Duration::from_secs(5)).unwrap();
    assert_eq!((first.packets, first.elapsed.as_secs()), (100, 5));
    snapshot.metrics = Some(metrics("100"));
    assert_eq!(
        changed_sample(Some(first), &snapshot, Duration::from_secs(10)),
        None,
        "an unchanged status line is not a new sample"
    );
    snapshot.metrics = Some(metrics("350"));
    assert_eq!(
        changed_sample(Some(first), &snapshot, Duration::from_secs(10))
            .unwrap()
            .packets,
        350
    );
    snapshot.session_active = false;
    assert_eq!(changed_sample(Some(first), &snapshot, Duration::ZERO), None);
}

#[test]
#[ignore = "requires the playback lab binary, Windows output and an installed API 37 emulator test"]
fn emulator_soak_reports_playout_drift() {
    let planned_seconds = env_number("SONIMESH_LAB_SOAK_SECONDS", 300_u64);
    assert!(
        (10..=86_400).contains(&planned_seconds),
        "SONIMESH_LAB_SOAK_SECONDS must be 10 to 86400"
    );
    let startup_buffer_ms = env_number("SONIMESH_LAB_STARTUP_BUFFER_MS", 60_u16);
    assert!(startup_buffer_ms <= 120 && startup_buffer_ms.is_multiple_of(20));
    let adaptive = std::env::var("SONIMESH_LAB_ADAPTIVE").is_ok_and(|value| value.trim() == "1");
    let volume = env_number("SONIMESH_LAB_SOAK_VOLUME", 0_u8);
    assert!(volume <= 100);

    let mut lab = Lab::default();
    lab.start(
        "10.0.2.2",
        None,
        startup_buffer_ms,
        adaptive,
        39094,
        47610,
        volume,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let invitation = loop {
        let snapshot = lab.refresh();
        if let Some(invitation) = snapshot.invitation {
            break invitation;
        }
        assert!(
            snapshot.running && Instant::now() < deadline,
            "{}",
            snapshot.status
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let serial = lab_emulator_serial();
    let seconds_text = planned_seconds.to_string();
    let mut instrumentation = Command::new("adb")
        .args([
            "-s",
            &serial,
            "shell",
            "am",
            "instrument",
            "-w",
            "-e",
            "pairingInvitationHex",
            &format!("SONIMESH-LAB1:39094:{invitation}"),
            "-e",
            "mediaHost",
            "10.0.2.2",
            "-e",
            "expectedMediaPort",
            "39094",
            "-e",
            "soakSeconds",
            &seconds_text,
            "-e",
            "class",
            "com.sonimesh.opusspike.PairedCaptureTest#keeps_paired_capture_for_requested_soak_duration",
            "com.sonimesh.opusspike.test/androidx.test.runner.AndroidJUnitRunner",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map(InstrumentationChild)
        .unwrap();
    // A long run prints one status block per minute; drain it so the pipe never fills.
    let stdout = instrumentation.stdout.take().unwrap();
    let drain = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        BufReader::new(stdout).read_to_end(&mut bytes).ok();
        bytes
    });
    let started = Instant::now();
    let mut session_started = None;
    let mut session_seconds = 0;
    let mut samples: Vec<SoakSample> = Vec::new();
    let mut last_status = String::new();
    let deadline = started + Duration::from_secs(planned_seconds + 120);
    while instrumentation.try_wait().unwrap().is_none() {
        assert!(
            Instant::now() < deadline,
            "the soak exceeded its planned duration by two minutes; {last_status}"
        );
        let snapshot = lab.refresh();
        last_status = snapshot.status.clone();
        if snapshot.session_active && session_started.is_none() {
            session_started = Some(started.elapsed());
        }
        if let Some(sample) = changed_sample(samples.last().copied(), &snapshot, started.elapsed())
        {
            samples.push(sample);
        }
        if let Some(begin) = session_started {
            session_seconds = started.elapsed().saturating_sub(begin).as_secs();
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if instrumentation.try_wait().unwrap().is_none() {
        instrumentation.kill().unwrap();
    }
    instrumentation.wait().unwrap();
    let text = String::from_utf8_lossy(&drain.join().unwrap()).into_owned();
    let failure = format!("instrumentation output:\n{text}\nlistener: {last_status}");
    assert!(
        session_started.is_some() && session_seconds >= planned_seconds,
        "the listener session ended after {session_seconds} s of the planned {planned_seconds} s; {failure}"
    );
    assert!(text.contains("OK (1 test)"), "{failure}");
    let android_samples = instrumentation_soak_samples(&text);
    let android_packets_sent = android_samples
        .last()
        .filter(|sample| sample.packets_sent > 0 && sample.elapsed_seconds >= planned_seconds);
    assert!(
        android_packets_sent.is_some(),
        "Android did not report nonzero packet delivery for the planned duration; {failure}"
    );
    let report = format_soak_report(
        &SoakReport {
            planned_seconds,
            session_seconds,
            startup_buffer_ms,
            adaptive,
            volume,
            android_samples: &android_samples,
            samples: &samples,
        },
        &soak_drift(&samples, 20, 60),
    );
    println!("{report}");
    if let Ok(path) = std::env::var("SONIMESH_LAB_SOAK_REPORT")
        && !path.trim().is_empty()
    {
        let path = resolve_soak_report_path(path.trim());
        write_soak_report(&path, &report)
            .unwrap_or_else(|error| panic!("failed to write soak report to {path:?}: {error}"));
    }
    lab.stop();
}
