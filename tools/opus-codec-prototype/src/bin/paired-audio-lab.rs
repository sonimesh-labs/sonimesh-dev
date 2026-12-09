//! Paired Android-to-desktop UDP audio lab.
//! The fixed ID and secret are public test data, never product credentials.
#[cfg(feature = "playback")]
#[allow(dead_code)]
mod common;
#[cfg(any(test, feature = "playback"))]
mod default_output_probe;
#[cfg(any(test, feature = "playback"))]
mod lab_control;
mod lab_decoder;
mod lab_probe;

use std::fmt::Write;
use std::io::Write as IoWrite;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rcgen::{CertificateParams, CertifiedKey};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use sonimesh_app::{
    AdaptiveTargetConfig, ControlReply, ControlStreamAction, ControlStreamCoordinator,
    InvitationInputs, MediaSessionAllocator, MediaStreamIdentity, PairingId,
    PairingInvitationController, PairingListener, PairingQrInvitation, PairingSource,
    ReceiverPipelineError, SessionState, UdpPollOutcome, UdpReceiverError, UdpReceiverPipeline,
    accept_pairing_stream, begin_from_rendered_payload,
};
use sonimesh_audio::{
    DecodeStep, DecodeWorkerError, FrameDecoder, InsertOutcome, JitterMode, OpusFrameConfig,
    RealtimePcmConsumer, StreamDecodeWorker, TargetGatedPlayoutConfig, realtime_pcm_queue,
};
use sonimesh_diagnostics::{StreamCounters, StreamMetricsSnapshot};
use sonimesh_network::{
    IngressError, UdpReceiveError, UntrustedControlPoll, UntrustedControlStream,
    UntrustedControlWrite, server_config,
};
use sonimesh_protocol::{
    Capability, Envelope, Hello, MAX_QR_PAYLOAD_LEN, MediaDirection, PairingQrPayload,
    SessionSecret, StreamState, envelope,
};
use zeroize::{Zeroize, Zeroizing};

const LAB_ID: [u8; 16] = [0x71; 16];
const LAB_SECRET: [u8; 32] = [0x42; 32];
type LabResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
const LISTENER_STACK_BYTES: usize = 4 * 1024 * 1024;

macro_rules! lab_println {
    ($($argument:tt)*) => {{
        println!($($argument)*);
        let _ = std::io::stdout().flush();
    }};
}

fn main() {
    let result = std::thread::Builder::new()
        .name("paired-audio-lab".into())
        .stack_size(LISTENER_STACK_BYTES)
        .spawn(run)
        .map_err(|error| error.to_string())
        .and_then(|thread| {
            thread
                .join()
                .map_err(|_| "listener thread panicked".to_owned())?
                .map_err(|error| error.to_string())
        });
    if let Err(error) = result {
        eprintln!("pairing-lab: {error}");
        std::process::exit(1);
    }
}

fn run() -> LabResult<()> {
    let mut options = Options::parse(std::env::args().skip(1))?;
    let mut disconnects_remaining = options
        .disconnect_count
        .unwrap_or(u8::from(options.disconnect_after_ms.is_some()));
    let mut disconnect_injected = false;
    let mut rejected_starts = options.reject_starts;
    let mut session_number = 0_u64;
    let mut playback = Playback::prepare(&options)?;
    if options.control {
        playback.start_controls(&options.startup_buffer_ms)?;
    }
    let listener = PairingListener::bind(SocketAddrV4::new(options.bind, options.control_port))
        .inspect_err(|error| {
            if error.kind() == std::io::ErrorKind::AddrInUse {
                lab_println!("STARTUP control-port-in-use");
            }
        })?;
    options.media_socket = Some(Arc::new(
        UdpSocket::bind(SocketAddrV4::new(options.bind, options.media_port)).inspect_err(
            |error| {
                if error.kind() == std::io::ErrorKind::AddrInUse {
                    lab_println!("STARTUP media-port-in-use");
                }
            },
        )?,
    ));
    options.media_port = options
        .media_socket
        .as_ref()
        .expect("media socket just bound")
        .local_addr()?
        .port();
    let address = listener.local_addr()?;
    options.control_port = address.port();
    let key = lab_identity()?;
    let pin = key.key_pair.public_key_der();
    let mut private = Zeroizing::new(key.key_pair.serialize_der());
    let tls = Arc::new(server_config(
        key.cert.der().clone(),
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(private.to_vec())),
    )?);
    private.zeroize();
    let mut pin_hex = String::with_capacity(pin.len() * 2);
    for byte in &pin {
        write!(pin_hex, "{byte:02x}")?;
    }
    let invitation = render_lab_invitation(pin.as_ref(), options.host, options.control_port)?;
    lab_println!("CONTROL-PORT {}", options.control_port);
    lab_println!("MEDIA-PORT {}", options.media_port);
    lab_println!("SPKI_HEX {pin_hex}");
    lab_println!("INVITATION_HEX {}", bytes_to_hex(&invitation));
    lab_println!("LISTENING {address}");
    lab_println!("INVITATION_HOST {}", options.host);
    std::io::stdout().flush()?;
    loop {
        lab_println!("READY");
        let started = Instant::now();
        let stream = loop {
            if let Some(stream) = listener.try_accept()? {
                break stream;
            }
            if !options.keep_listening && started.elapsed() >= Duration::from_secs(90) {
                return Err("client connection timed out".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        session_number = session_number.saturating_add(1);
        lab_println!(
            "RESULT client connected session {session_number} local={} peer={}",
            stream.local_addr()?,
            stream.peer_addr()?
        );
        let result = run_session(
            session_number,
            stream,
            Arc::clone(&tls),
            &pin,
            &options,
            &mut playback,
            &mut disconnects_remaining,
            &mut disconnect_injected,
            &mut rejected_starts,
        );
        playback.abort();
        if !options.keep_listening {
            return result;
        }
        match result {
            Ok(()) => lab_println!("RESULT session complete"),
            Err(error) => {
                lab_println!("RESULT session failed");
                eprintln!("Session ended: {error}");
            }
        }
    }
}

/// The lab's public TLS identity in PKCS#8 form: the secp256r1 test key pair
/// published in RFC 6979 Appendix A.2.5.
///
/// Every listener launch therefore presents the same SPKI, and a lab invitation
/// saved on Android keeps working after the desktop listener restarts. The key
/// is public test data like `LAB_SECRET` and must never stand in for a product
/// identity. It stays ECDSA P-256 because the Android lab client did not
/// complete TLS 1.3 with an Ed25519 certificate.
const LAB_IDENTITY_PKCS8_HEX: &str = "308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b0201010420c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721a1440342000460fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb67903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299";

fn lab_identity() -> LabResult<CertifiedKey> {
    let pkcs8 = LAB_IDENTITY_PKCS8_HEX
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| -> LabResult<u8> { Ok(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?) })
        .collect::<LabResult<Vec<_>>>()?;
    let key_pair = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(
        &PrivatePkcs8KeyDer::from(pkcs8),
        &rcgen::PKCS_ECDSA_P256_SHA256,
    )?;
    let cert = CertificateParams::new(vec!["localhost".to_owned()])?.self_signed(&key_pair)?;
    Ok(CertifiedKey { cert, key_pair })
}

fn render_lab_invitation(pin: &[u8], host: Ipv4Addr, control_port: u16) -> LabResult<Vec<u8>> {
    let host = host.to_string();
    let payload = PairingQrPayload {
        protocol_version: u8::try_from(sonimesh_protocol::CONTROL_PROTOCOL_VERSION)?,
        pairing_id: LAB_ID,
        pairing_secret: LAB_SECRET,
        control_host: &host,
        control_port,
        desktop_tls_spki: pin,
        expires_at_ms: 120_100,
    };
    let mut encoded = vec![0_u8; MAX_QR_PAYLOAD_LEN];
    let length = payload.encode_into(&mut encoded)?;
    encoded.truncate(length);
    Ok(encoded)
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

#[allow(clippy::too_many_arguments)] // Lab injection state spans successive sessions.
fn run_session(
    session_number: u64,
    stream: std::net::TcpStream,
    tls: Arc<rustls::ServerConfig>,
    pin: &[u8],
    options: &Options,
    playback: &mut Playback,
    disconnects_remaining: &mut u8,
    disconnect_injected: &mut bool,
    rejected_starts: &mut u8,
) -> LabResult<()> {
    let id = PairingId::new(LAB_ID);
    let mut pairing = PairingInvitationController::<4>::new();
    let mut session = SessionState::IDLE;
    let mut payload = vec![0; MAX_QR_PAYLOAD_LEN];
    let length = begin_from_rendered_payload(
        &mut pairing,
        &mut session,
        100,
        120_000,
        2,
        PairingQrInvitation {
            id,
            pairing_secret: LAB_SECRET,
            control_host: &options.host.to_string(),
            control_port: options.control_port,
            desktop_tls_spki: pin,
            expires_at_ms: 120_100,
        },
        &mut payload,
    )?;
    payload.truncate(length);
    let (channel, root) = accept_pairing_stream(
        stream,
        tls,
        &mut pairing,
        &mut session,
        100,
        PairingSource::new([0x72; 16]),
        &InvitationInputs {
            invitation: id,
            pairing_secret: LAB_SECRET,
            scanned_payload: &payload,
        },
    )?;
    lab_println!("RESULT pairing verified");
    negotiate_hello(
        session_number,
        channel,
        session,
        root,
        options,
        playback,
        disconnects_remaining,
        disconnect_injected,
        rejected_starts,
    )
}

#[allow(clippy::struct_excessive_bools)] // Independent command-line switches.
struct Options {
    require_tone: bool,
    check_probe: bool,
    play: bool,
    select_output: bool,
    output_id_stdin: bool,
    output_id_framed: bool,
    keep_listening: bool,
    control: bool,
    status: bool,
    signal_status: bool,
    adaptive: bool,
    initial_volume: Option<u8>,
    startup_buffer_ms: Arc<AtomicU64>,
    disconnect_after_ms: Option<u64>,
    disconnect_count: Option<u8>,
    reject_starts: u8,
    bind: Ipv4Addr,
    host: Ipv4Addr,
    control_port: u16,
    media_port: u16,
    media_socket: Option<Arc<UdpSocket>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            require_tone: false,
            check_probe: false,
            play: false,
            select_output: false,
            output_id_stdin: false,
            output_id_framed: false,
            keep_listening: false,
            control: false,
            status: false,
            signal_status: false,
            adaptive: false,
            initial_volume: None,
            startup_buffer_ms: Arc::new(AtomicU64::new(60)),
            disconnect_after_ms: None,
            disconnect_count: None,
            reject_starts: 0,
            bind: Ipv4Addr::LOCALHOST,
            host: Ipv4Addr::LOCALHOST,
            control_port: 47610,
            media_port: 39093,
            media_socket: None,
        }
    }
}

impl Options {
    /// The live startup buffer; the console `buffer` command may change it between playout starts.
    fn startup_buffer(&self) -> Duration {
        Duration::from_millis(self.startup_buffer_ms.load(Ordering::Relaxed))
    }

    #[allow(clippy::too_many_lines)] // Keep CLI validation alongside its option parsing.
    fn parse(args: impl IntoIterator<Item = String>) -> LabResult<Self> {
        let mut result = Self::default();
        let mut args = args.into_iter();
        let mut bind_set = false;
        let mut host_set = false;
        let mut startup_buffer_set = false;
        let mut control_port_set = false;
        let mut media_port_set = false;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--require-tone" if !result.require_tone => result.require_tone = true,
                "--check-probe" if !result.check_probe => result.check_probe = true,
                "--play" if !result.play => result.play = true,
                "--select-output" if !result.select_output => result.select_output = true,
                "--output-id-stdin" if !result.output_id_stdin => result.output_id_stdin = true,
                "--output-id-framed" if !result.output_id_framed => result.output_id_framed = true,
                "--keep-listening" if !result.keep_listening => result.keep_listening = true,
                "--control" if !result.control => result.control = true,
                "--status" if !result.status => result.status = true,
                "--signal-status" if !result.signal_status => result.signal_status = true,
                "--adaptive" if !result.adaptive => result.adaptive = true,
                "--initial-volume" if result.initial_volume.is_none() => {
                    let value = args
                        .next()
                        .ok_or("--initial-volume requires a value")?
                        .parse::<u8>()
                        .map_err(|_| "initial volume must be 0 to 100")?;
                    if value > 100 {
                        return Err("initial volume must be 0 to 100".into());
                    }
                    result.initial_volume = Some(value);
                }
                "--disconnect-after-ms" if result.disconnect_after_ms.is_none() => {
                    let value = args
                        .next()
                        .ok_or("--disconnect-after-ms requires a value")?
                        .parse::<u64>()
                        .map_err(|_| "disconnect delay must be 100 to 120000 ms")?;
                    if !(100..=120_000).contains(&value) {
                        return Err("disconnect delay must be 100 to 120000 ms".into());
                    }
                    result.disconnect_after_ms = Some(value);
                }
                "--disconnect-count" if result.disconnect_count.is_none() => {
                    let value = args
                        .next()
                        .ok_or("--disconnect-count requires a value")?
                        .parse::<u8>()
                        .map_err(|_| "disconnect count must be 1 to 20")?;
                    if !(1..=20).contains(&value) {
                        return Err("disconnect count must be 1 to 20".into());
                    }
                    result.disconnect_count = Some(value);
                }
                "--reject-starts" if result.reject_starts == 0 => {
                    let value = args
                        .next()
                        .ok_or("--reject-starts requires a value")?
                        .parse::<u8>()
                        .map_err(|_| "rejected start count must be 1 to 36")?;
                    if !(1..=36).contains(&value) {
                        return Err("rejected start count must be 1 to 36".into());
                    }
                    result.reject_starts = value;
                }
                "--control-port" if !control_port_set => {
                    result.control_port = args
                        .next()
                        .ok_or("--control-port requires a port")?
                        .parse()?;
                    control_port_set = true;
                }
                "--media-port" if !media_port_set => {
                    result.media_port =
                        args.next().ok_or("--media-port requires a port")?.parse()?;
                    media_port_set = true;
                }
                "--startup-buffer-ms" if !startup_buffer_set => {
                    let value = args
                        .next()
                        .ok_or("--startup-buffer-ms requires a value")?
                        .parse::<u64>()
                        .map_err(|_| "startup buffer must be 0 to 120 ms in 20 ms steps")?;
                    if value > 120 || value % 20 != 0 {
                        return Err("startup buffer must be 0 to 120 ms in 20 ms steps".into());
                    }
                    result.startup_buffer_ms = Arc::new(AtomicU64::new(value));
                    startup_buffer_set = true;
                }
                "--bind" if !bind_set => {
                    result.bind = args
                        .next()
                        .ok_or("--bind requires an IPv4 address")?
                        .parse()?;
                    bind_set = true;
                }
                "--host" if !host_set => {
                    result.host = args
                        .next()
                        .ok_or("--host requires an IPv4 address")?
                        .parse()?;
                    host_set = true;
                }
                _ => {
                    return Err(
                        "usage: paired-audio-lab [--require-tone] [--check-probe] [--play [--select-output | --output-id-stdin | --output-id-framed] [--control] [--initial-volume 0-100]] [--status] [--signal-status] [--adaptive] [--startup-buffer-ms 0-120] [--keep-listening [--disconnect-after-ms 100-120000 [--disconnect-count 1-20]] [--reject-starts 1-36]] [--control-port PORT] [--media-port PORT] [--bind IPv4 --host IPv4]"
                            .into(),
                    );
                }
            }
        }
        if result.check_probe && result.keep_listening {
            return Err("--check-probe requires a single session".into());
        }
        if (result.select_output || result.output_id_stdin || result.output_id_framed)
            && !result.play
        {
            return Err("output selection requires --play".into());
        }
        if u8::from(result.select_output)
            + u8::from(result.output_id_stdin)
            + u8::from(result.output_id_framed)
            > 1
        {
            return Err("choose one output selection method".into());
        }
        if result.output_id_stdin && result.control {
            return Err("--output-id-stdin cannot be combined with --control".into());
        }
        if result.control && !result.play {
            return Err("--control requires --play".into());
        }
        if result.initial_volume.is_some() && !result.play {
            return Err("--initial-volume requires --play".into());
        }
        if result.disconnect_after_ms.is_some() && !result.keep_listening {
            return Err("--disconnect-after-ms requires --keep-listening".into());
        }
        if result.disconnect_count.is_some() && result.disconnect_after_ms.is_none() {
            return Err("--disconnect-count requires --disconnect-after-ms".into());
        }
        if result.reject_starts > 0 && !result.keep_listening {
            return Err("--reject-starts requires --keep-listening".into());
        }
        if result.reject_starts > 0 && result.disconnect_after_ms.is_none() {
            return Err("--reject-starts requires --disconnect-after-ms".into());
        }
        if bind_set != host_set
            || result.host.is_unspecified()
            || result.host.is_multicast()
            || result.host.is_broadcast()
        {
            return Err("provide both --bind and a unicast --host IPv4 address".into());
        }
        Ok(result)
    }
}

#[allow(clippy::too_many_arguments)] // Pass the session and lab injection state to the receiver.
fn negotiate_hello(
    session_number: u64,
    channel: sonimesh_app::TrustedControlChannel,
    session: SessionState,
    root: SessionSecret,
    options: &Options,
    playback: &mut Playback,
    disconnects_remaining: &mut u8,
    disconnect_injected: &mut bool,
    rejected_starts: &mut u8,
) -> LabResult<()> {
    let (channel, _exporter) = channel.into_parts();
    let socket = channel.sock.try_clone()?;
    channel
        .sock
        .set_read_timeout(Some(Duration::from_secs(30)))?;
    channel
        .sock
        .set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut framed = UntrustedControlStream::from_io(channel);
    let mut coordinator = ControlStreamCoordinator::new(
        session,
        &[Capability::FrameDuration10Ms, Capability::FrameDuration20Ms],
    )?;
    let token = coordinator.install_authenticated_control_session()?;
    let request = loop {
        match framed.poll()? {
            UntrustedControlPoll::Frame(envelope) => break envelope,
            UntrustedControlPoll::Empty => continue,
            UntrustedControlPoll::Closed => {
                return Err("control channel closed before hello".into());
            }
        }
    };
    if !matches!(
        coordinator.accept(token, &request)?,
        ControlStreamAction::Negotiated(_)
    ) {
        return Err("expected a valid hello".into());
    }
    let reply = Envelope {
        protocol_version: 1,
        request_id: request.request_id,
        payload: Some(envelope::Payload::Hello(Hello {
            supported_versions: vec![1],
            capabilities: vec![
                Capability::FrameDuration10Ms as i32,
                Capability::FrameDuration20Ms as i32,
            ],
            display_name: "desktop lab".to_owned(),
        })),
    };
    let mut state = framed.send(&reply)?;
    while state == UntrustedControlWrite::Pending {
        state = framed.flush_write()?;
    }
    if state != UntrustedControlWrite::Complete {
        return Err("control channel closed during hello reply".into());
    }
    lab_println!("RESULT hello negotiated");
    socket.set_read_timeout(None)?;
    socket.set_write_timeout(None)?;
    socket.set_nonblocking(true)?;
    receive_audio(
        session_number,
        &mut framed,
        &mut coordinator,
        token,
        root,
        options,
        playback,
        disconnects_remaining,
        disconnect_injected,
        rejected_starts,
    )
}

const SAMPLES: usize = 1_920;
const JITTER_FRAMES: usize = 16;
const PLAYOUT_PERIOD: Duration = Duration::from_millis(20);
const STATUS_PERIOD: Duration = Duration::from_secs(5);
const STOP_DRAIN_QUIET: Duration = Duration::from_millis(160);
const STOP_DRAIN_LIMIT: Duration = Duration::from_millis(500);
const MAX_CONSECUTIVE_PLC: u8 = 3;
const MAX_MEDIA_POLLS: usize = 32;
const PLAYOUT_STALL: Duration = Duration::from_millis(160);
const MEDIA_IDLE: Duration = Duration::from_secs(2);

type Receiver = UdpReceiverPipeline<ObservedDecoder, JITTER_FRAMES, 1_148, SAMPLES>;
type PreparedReceiver = (Receiver, RealtimePcmConsumer<SAMPLES>, Arc<StreamCounters>);

fn take_injected_start_rejection(disconnect_injected: bool, rejected_starts: &mut u8) -> bool {
    if disconnect_injected && *rejected_starts > 0 {
        *rejected_starts -= 1;
        true
    } else {
        false
    }
}

fn start_prepared<T, E>(
    pending: &mut Option<(MediaStreamIdentity, T)>,
    identity: MediaStreamIdentity,
    prepare: impl FnOnce() -> Result<T, E>,
    start: impl FnOnce(&mut T) -> Result<bool, E>,
) -> Result<Result<(T, bool), E>, E> {
    let mut prepared = match pending.take() {
        Some((previous, prepared)) if previous == identity => prepared,
        _ => prepare()?,
    };
    match start(&mut prepared) {
        Ok(playing) => Ok(Ok((prepared, playing))),
        Err(error) => {
            *pending = Some((identity, prepared));
            Ok(Err(error))
        }
    }
}

#[derive(Default)]
struct ScheduleObservations {
    decisions: u64,
    frame_late: u64,
    max_lateness_us: u64,
}

#[derive(Default)]
struct MediaActivity {
    packets: u64,
    last_packet: Option<Instant>,
    last_reported: Option<&'static str>,
    gaps: u64,
    longest_gap: Duration,
}

impl MediaActivity {
    fn observe(&mut self, now: Instant, packets: u64) {
        if packets > self.packets {
            if let Some(last) = self.last_packet {
                let gap = now.duration_since(last);
                if gap >= MEDIA_IDLE {
                    self.gaps = self.gaps.saturating_add(1);
                    self.longest_gap = self.longest_gap.max(gap);
                }
            }
            self.last_packet = Some(now);
        }
        self.packets = packets;
    }

    fn gap_summary(&self, now: Instant) -> (u64, Duration) {
        let trailing = self.last_packet.map(|last| now.duration_since(last));
        match trailing.filter(|gap| *gap >= MEDIA_IDLE) {
            Some(gap) => (self.gaps.saturating_add(1), self.longest_gap.max(gap)),
            None => (self.gaps, self.longest_gap),
        }
    }

    fn status(&self, now: Instant) -> &'static str {
        match self.last_packet {
            None => "waiting",
            Some(last) if now.duration_since(last) < MEDIA_IDLE => "receiving",
            Some(_) => "interrupted",
        }
    }

    fn changed(&mut self, now: Instant) -> Option<&'static str> {
        let status = self.status(now);
        if self.last_reported == Some(status) {
            None
        } else {
            self.last_reported = Some(status);
            Some(status)
        }
    }
}

impl ScheduleObservations {
    fn observe(&mut self, due: Instant, now: Instant, period: Duration) {
        let lateness = now.duration_since(due);
        self.decisions = self.decisions.saturating_add(1);
        if lateness >= period {
            self.frame_late = self.frame_late.saturating_add(1);
        }
        let micros = u64::try_from(lateness.as_micros()).unwrap_or(u64::MAX);
        self.max_lateness_us = self.max_lateness_us.max(micros);
    }
}

#[derive(Clone, Copy)]
struct ResyncObservation {
    dropped: usize,
    loop_gap: Option<Duration>,
    previous_decision: Option<(Duration, Duration)>,
    batch_packet: usize,
    previous_packet_gap: Option<Duration>,
}

#[derive(Default)]
struct ResyncObservations {
    total: u64,
    first: [Option<ResyncObservation>; 8],
    last_packet: Option<Instant>,
}

impl ResyncObservations {
    fn observe_admission(
        &mut self,
        admission: InsertOutcome,
        loop_gap: Option<Duration>,
        previous_decision: Option<(Instant, Duration)>,
        batch_packet: usize,
        now: Instant,
    ) {
        let previous_packet_gap = self
            .last_packet
            .replace(now)
            .map(|previous| now.duration_since(previous));
        if let InsertOutcome::Resynchronized { dropped_frames } = admission {
            self.record(ResyncObservation {
                dropped: dropped_frames,
                loop_gap,
                previous_decision: previous_decision
                    .map(|(when, lateness)| (now.duration_since(when), lateness)),
                batch_packet,
                previous_packet_gap,
            });
        }
    }

    fn record(&mut self, observation: ResyncObservation) {
        if let Some(slot) = usize::try_from(self.total)
            .ok()
            .and_then(|index| self.first.get_mut(index))
        {
            *slot = Some(observation);
        }
        self.total = self.total.saturating_add(1);
    }

    fn print(&self) {
        lab_println!("RESULT resync events {}", self.total);
        for (index, event) in self.first.iter().flatten().enumerate() {
            let loop_gap = event
                .loop_gap
                .map_or_else(|| "none".to_owned(), |gap| gap.as_micros().to_string());
            let (age, lateness) = event.previous_decision.map_or_else(
                || ("none".to_owned(), "none".to_owned()),
                |(age, lateness)| {
                    (
                        age.as_micros().to_string(),
                        lateness.as_micros().to_string(),
                    )
                },
            );
            let packet_gap = event
                .previous_packet_gap
                .map_or_else(|| "none".to_owned(), |gap| gap.as_micros().to_string());
            lab_println!(
                "RESULT resync event {} dropped {} loop_gap_us {loop_gap} decision_age_us {age} decision_lateness_us {lateness} batch_packet {} previous_packet_gap_us {packet_gap}",
                index + 1,
                event.dropped,
                event.batch_packet,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)] // One line of cumulative lab observations.
fn status_if_due(
    next: &mut Option<Instant>,
    now: Instant,
    metrics: StreamMetricsSnapshot,
    decoded: u64,
    peak: f32,
    output: &str,
    adaptive: bool,
    startup_buffer_ms: u64,
) -> Option<String> {
    if next.is_none_or(|due| now < due) {
        return None;
    }
    *next = Some(now + STATUS_PERIOD);
    Some(format_status(
        metrics,
        decoded,
        peak,
        output,
        adaptive,
        startup_buffer_ms,
    ))
}

fn format_status(
    metrics: StreamMetricsSnapshot,
    decoded: u64,
    peak: f32,
    output: &str,
    adaptive: bool,
    startup_buffer_ms: u64,
) -> String {
    let mut status = format!(
        "STATUS packets {} rejected {} decoded {decoded} peak {peak:.3} plc {} decode_errors {} buffered {} output {output} late {} resync_dropped {}",
        metrics.authenticated_packets,
        metrics.rejected_packets,
        metrics.plc_frames,
        metrics.decode_errors,
        metrics.jitter_frames,
        metrics.late_packets,
        metrics.jitter_resync_dropped_frames,
    );
    if adaptive {
        write!(
            status,
            " playout adaptive target {} min {} max {} jitter_ms {} gated {} forced {} resets {}",
            metrics.target_frames,
            metrics.target_min_frames,
            metrics.target_max_frames,
            metrics.target_smoothed_jitter_ms,
            metrics.target_gated_ticks,
            metrics.target_forced_playouts,
            metrics.stream_resets
        )
        .expect("writing to a String cannot fail");
    } else {
        status.push_str(" playout fixed");
    }
    write!(status, " startup_buffer_ms {startup_buffer_ms}")
        .expect("writing to a String cannot fail");
    status
}

fn output_state(playing: bool, retry_at: Option<Instant>) -> &'static str {
    if retry_at.is_some() {
        "recovering"
    } else if playing {
        "active"
    } else {
        "software-check"
    }
}

fn poll_media(receiver: &mut Receiver) -> LabResult<Option<UdpPollOutcome>> {
    match receiver.poll() {
        Ok(outcome) => Ok(Some(outcome)),
        Err(
            UdpReceiverError::Socket(UdpReceiveError::DatagramTooLarge)
            | UdpReceiverError::SourceEndpointChanged
            | UdpReceiverError::Pipeline(
                ReceiverPipelineError::Ingress(
                    IngressError::Parse(_)
                    | IngressError::UnknownStream
                    | IngressError::Authentication(_)
                    | IngressError::Replay(_),
                )
                | ReceiverPipelineError::Decode(DecodeWorkerError::Frame(_)),
            ),
        ) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn drain_stale_media(receiver: &mut Receiver) -> LabResult<bool> {
    for _ in 0..MAX_MEDIA_POLLS {
        if matches!(poll_media(receiver)?, Some(UdpPollOutcome::Empty)) {
            receiver.hard_resynchronize();
            return Ok(true);
        }
    }
    Ok(false)
}

fn playout_stalled(active: bool, gap: Option<Duration>) -> bool {
    active && gap.is_some_and(|elapsed| elapsed >= PLAYOUT_STALL)
}

fn arm_playout(
    next: &mut Option<Instant>,
    admission: InsertOutcome,
    recovering: bool,
    now: Instant,
    startup_buffer: Duration,
) {
    if next.is_none()
        && !recovering
        && matches!(
            admission,
            InsertOutcome::Inserted
                | InsertOutcome::Reordered
                | InsertOutcome::Resynchronized { .. }
        )
    {
        *next = Some(now + startup_buffer);
    }
}

fn next_playout_deadline(deadline: Instant, now: Instant, period: Duration) -> Instant {
    let phase = now.duration_since(deadline).as_nanos() % period.as_nanos();
    let remaining_nanos = u64::try_from(period.as_nanos() - phase)
        .expect("one playout period fits in u64 nanoseconds");
    now + Duration::from_nanos(remaining_nanos).max(period / 2)
}

fn reset_expired_empty_playout(
    receiver: &mut Receiver,
    next_playout: &mut Option<Instant>,
    consecutive_plc: &mut u8,
    now: Instant,
) {
    if next_playout.is_some_and(|due| now >= due)
        && *consecutive_plc >= MAX_CONSECUTIVE_PLC
        && receiver.jitter_len() == 0
    {
        receiver.hard_resynchronize();
        *next_playout = None;
        *consecutive_plc = 0;
    }
}

fn decode_playout(
    receiver: &mut Receiver,
    arrivals_pending: bool,
) -> LabResult<Option<DecodeStep>> {
    match receiver.decode_next_with_arrivals_pending(arrivals_pending) {
        Ok(step) => Ok(Some(step)),
        Err(DecodeWorkerError::Decoder(error))
            if error.code() == opus::ErrorCode::InvalidPacket =>
        {
            // The pipeline has already retired the affected audio state.
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn decode_live_playout(
    receiver: &mut Receiver,
    metrics: &StreamCounters,
    consecutive_plc: &mut u8,
) -> LabResult<Option<DecodeStep>> {
    if *consecutive_plc >= MAX_CONSECUTIVE_PLC && metrics.snapshot().jitter_frames == 0 {
        receiver.hard_resynchronize();
        *consecutive_plc = 0;
        return Ok(None);
    }
    let step = decode_playout(receiver, true)?;
    match step {
        Some(DecodeStep::Concealed { .. }) => {
            *consecutive_plc = consecutive_plc.saturating_add(1);
        }
        Some(DecodeStep::NotReady) => {}
        _ => *consecutive_plc = 0,
    }
    Ok(step)
}

fn drain_stop_tail(
    receiver: &mut Receiver,
    metrics: &StreamCounters,
    consumer: &mut Option<RealtimePcmConsumer<SAMPLES>>,
    next_playout: Option<Instant>,
    period: Duration,
    decoded: &mut u64,
    peak: &mut f32,
) -> LabResult<()> {
    let start = Instant::now();
    let deadline = start + STOP_DRAIN_LIMIT;
    let mut last_activity = start;
    let mut next = next_playout.unwrap_or(start);
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        for _ in 0..32 {
            match poll_media(receiver)? {
                Some(UdpPollOutcome::Empty) => break,
                Some(UdpPollOutcome::Processed { .. }) => last_activity = Instant::now(),
                None => {}
            }
        }
        let now = Instant::now();
        if now >= next && metrics.snapshot().jitter_frames > 0 {
            if let Some(DecodeStep::Decoded { .. }) = decode_playout(receiver, false)? {
                *decoded += 1;
                last_activity = now;
            }
            if let Some(pcm) = consumer {
                let mut samples = [0_f32; SAMPLES];
                pcm.pop_into(&mut samples);
                for sample in samples {
                    *peak = peak.max(sample.abs());
                }
            }
            next = next_playout_deadline(next, now, period);
        }
        if metrics.snapshot().jitter_frames == 0
            && now.duration_since(last_activity) >= STOP_DRAIN_QUIET
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

struct ObservedDecoder {
    decoder: lab_decoder::Decoder,
    peak: Arc<AtomicU32>,
    interval_peak: Arc<AtomicU32>,
    probe: Option<Arc<Mutex<lab_probe::ProbeCheck>>>,
}

impl FrameDecoder for ObservedDecoder {
    type Error = opus::Error;

    fn decode(&mut self, input: &[u8], output: &mut [f32]) -> Result<usize, Self::Error> {
        let count = self.decoder.decode(input, output)?;
        let peak = output[..count]
            .iter()
            .filter(|sample| sample.is_finite())
            .fold(0_f32, |peak, sample| peak.max(sample.abs()));
        self.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
        self.interval_peak
            .fetch_max(peak.to_bits(), Ordering::Relaxed);
        if let Some(probe) = &self.probe {
            probe
                .lock()
                .expect("probe lock poisoned")
                .observe(&output[..count]);
        }
        Ok(count)
    }

    fn decode_plc(&mut self, output: &mut [f32]) -> Result<usize, Self::Error> {
        let count = self.decoder.decode_plc(output)?;
        if let Some(probe) = &self.probe {
            probe
                .lock()
                .expect("probe lock poisoned")
                .observe(&output[..count]);
        }
        Ok(count)
    }

    fn reset(&mut self) {
        self.decoder.reset();
    }
}

#[cfg(feature = "playback")]
struct Playback(Option<PlaybackState>);

#[cfg(feature = "playback")]
struct PlaybackState {
    controller: sonimesh_app::ReceiverOutputController<sonimesh_platform::CpalOutput, SAMPLES>,
    selection: sonimesh_app::OutputSelection,
    follow_default: bool,
    next_check: Option<Instant>,
    worker: Option<default_output_probe::DefaultOutputProbe>,
    requests_tx: std::sync::mpsc::SyncSender<lab_control::OutputRequest>,
    requests: std::sync::mpsc::Receiver<lab_control::OutputRequest>,
    active_session: Arc<std::sync::atomic::AtomicU64>,
    next_session: u64,
    pending_switch: Option<lab_control::OutputRequest>,
}

#[cfg(feature = "playback")]
impl PlaybackState {
    fn cancel_switch(&mut self) {
        self.active_session.store(0, Ordering::Release);
        if let Some(request) = self.pending_switch.take() {
            lab_println!("OUTPUT-SWITCH {} stale", request.id);
        }
        while let Ok(request) = self.requests.try_recv() {
            lab_println!("OUTPUT-SWITCH {} stale", request.id);
        }
        if let Some(worker) = &mut self.worker {
            worker.invalidate();
        }
    }
}

#[cfg(not(feature = "playback"))]
struct Playback;

#[cfg(feature = "playback")]
fn current_output_selection(
    output: &sonimesh_platform::CpalOutput,
    device: Option<&sonimesh_platform::OutputDeviceId>,
) -> Result<sonimesh_app::OutputSelection, String> {
    let probe = match device {
        Some(id) => output.device_probe(id),
        None => output.default_device_probe(),
    }
    .map_err(|error| error.to_string())?;
    let config = probe
        .output_config(None, 8_192)
        .map_err(|error| error.to_string())?;
    Ok(sonimesh_app::OutputSelection {
        device: Some(probe.device.id),
        config,
    })
}

#[cfg_attr(
    not(feature = "playback"),
    allow(clippy::unused_self, clippy::unnecessary_wraps)
)]
impl Playback {
    fn start_controls(&self, startup_buffer_ms: &Arc<AtomicU64>) -> LabResult<()> {
        #[cfg(not(feature = "playback"))]
        let _ = startup_buffer_ms;
        #[cfg(feature = "playback")]
        if let Some(state) = &self.0 {
            lab_control::start_console_control_with_output(
                state.controller.gain_handle(),
                state.requests_tx.clone(),
                Arc::clone(&state.active_session),
                Some(Arc::clone(startup_buffer_ms)),
            );
            return Ok(());
        }
        Err("console control requires active playback".into())
    }

    fn abort(&mut self) {
        #[cfg(feature = "playback")]
        if let Some(state) = &mut self.0 {
            state.cancel_switch();
            state.controller.stop();
        }
    }

    fn prepare(options: &Options) -> LabResult<Self> {
        #[cfg(feature = "playback")]
        {
            if options.play {
                let (output, selection, follow_default) =
                    if options.output_id_stdin || options.output_id_framed {
                        use sonimesh_platform::{CpalOutput, OutputDeviceId};
                        use std::io::Read;
                        let mut id = String::new();
                        if options.output_id_framed {
                            let mut stdin = std::io::stdin().lock();
                            let mut length = [0_u8; 4];
                            stdin.read_exact(&mut length)?;
                            let length = u32::from_be_bytes(length) as usize;
                            if length == 0 || length > 4096 {
                                return Err("invalid output ID".into());
                            }
                            let mut bytes = vec![0; length];
                            stdin.read_exact(&mut bytes)?;
                            id = String::from_utf8(bytes)?;
                        } else {
                            std::io::stdin().take(4097).read_to_string(&mut id)?;
                        }
                        if id.is_empty() || id.len() > 4096 {
                            return Err("invalid output ID".into());
                        }
                        let output = CpalOutput::new();
                        let probe = output.device_probe(&OutputDeviceId::new(id))?;
                        let config = probe.output_config(None, 8_192)?;
                        (
                            output,
                            sonimesh_app::OutputSelection {
                                device: Some(probe.device.id),
                                config,
                            },
                            false,
                        )
                    } else {
                        common::prepare_output_with_default_choice(options.select_output)
                            .map_err(|e| e.to_string())?
                    };
                let factory = sonimesh_app::ReceiverPcmEndpointFactory::new(
                    8,
                    sonimesh_app::SourcePcmFormat::new(48_000, 2)?,
                    Arc::new(StreamCounters::default()),
                );
                let controller = sonimesh_app::ReceiverOutputController::new(output, factory);
                if let Some(volume) = options.initial_volume {
                    controller
                        .gain_handle()
                        .set_gain(f32::from(volume) / 100.0)?;
                }
                let pinned_device = if follow_default {
                    None
                } else {
                    selection.device.clone()
                };
                let worker = Some(default_output_probe::DefaultOutputProbe::new(
                    pinned_device,
                    |target| {
                        current_output_selection(&sonimesh_platform::CpalOutput::new(), target)
                    },
                )?);
                let (requests_tx, requests) = std::sync::mpsc::sync_channel(1);
                return Ok(Self(Some(PlaybackState {
                    controller,
                    selection,
                    follow_default,
                    next_check: None,
                    worker,
                    requests_tx,
                    requests,
                    active_session: Arc::new(std::sync::atomic::AtomicU64::new(0)),
                    next_session: 0,
                    pending_switch: None,
                })));
            }
            Ok(Self(None))
        }
        #[cfg(not(feature = "playback"))]
        {
            if options.play {
                return Err("--play requires the playback feature".into());
            }
            Ok(Self)
        }
    }

    fn start(&mut self, receiver: &mut Receiver) -> LabResult<bool> {
        #[cfg(feature = "playback")]
        if let Some(PlaybackState {
            controller,
            selection,
            follow_default,
            next_check,
            worker,
            active_session,
            next_session,
            ..
        }) = &mut self.0
        {
            if let Some(worker) = worker {
                worker.invalidate();
            }
            let device = if *follow_default {
                None
            } else {
                selection.device.as_ref()
            };
            *selection = current_output_selection(controller.output(), device)?;
            controller.start(selection.clone(), receiver)?;
            *next_session = next_session.wrapping_add(1).max(1);
            active_session.store(*next_session, Ordering::Release);
            lab_println!("OUTPUT-SESSION {}", *next_session);
            *next_check = Some(Instant::now() + Duration::from_secs(1));
            return Ok(true);
        }
        let _ = receiver;
        Ok(false)
    }

    #[allow(clippy::too_many_lines)] // Coordinates requests and recovery for one lab output.
    fn monitor(&mut self, receiver: &mut Receiver, retry_at: &mut Option<Instant>) -> bool {
        #[cfg(feature = "playback")]
        if let Some(PlaybackState {
            controller,
            selection,
            follow_default,
            next_check,
            worker,
            requests,
            active_session,
            pending_switch,
            ..
        }) = &mut self.0
        {
            let now = Instant::now();
            let worker = worker.as_mut().expect("playback has a probe worker");
            if let Ok(request) = requests.try_recv() {
                if request.session != active_session.load(Ordering::Acquire) {
                    lab_println!("OUTPUT-SWITCH {} stale", request.id);
                } else if pending_switch.is_some() || retry_at.is_some() {
                    lab_println!("OUTPUT-SWITCH {} busy", request.id);
                } else {
                    worker.set_target(
                        request
                            .device
                            .as_ref()
                            .map(|id| sonimesh_platform::OutputDeviceId::new(id.clone()))
                            .as_ref(),
                    );
                    worker.invalidate();
                    *pending_switch = Some(request);
                }
            }
            if pending_switch.is_some() {
                if let Some(health) = controller.monitor() {
                    let request = pending_switch.take().expect("pending switch");
                    worker.invalidate();
                    *retry_at = Some(now + Duration::from_secs(1));
                    eprintln!("Output failed ({health:?}); retrying the selected device.");
                    lab_println!("OUTPUT-SWITCH {} recovering", request.id);
                    return true;
                }
                if pending_switch
                    .as_ref()
                    .is_some_and(|request| now >= request.deadline)
                {
                    let request = pending_switch.take().expect("pending switch");
                    worker.invalidate();
                    lab_println!("OUTPUT-SWITCH {} unavailable", request.id);
                    return false;
                }
                match worker.poll_result() {
                    None => return false,
                    Some(Err(_)) => {
                        let request = pending_switch.take().expect("pending switch");
                        lab_println!("OUTPUT-SWITCH {} unavailable", request.id);
                    }
                    Some(Ok(target)) => {
                        let request = pending_switch.take().expect("pending switch");
                        let follow = request.device.is_none();
                        let (outcome, interrupted) =
                            switch_output(controller, receiver, selection, target, retry_at, now);
                        if outcome == "applied" {
                            *follow_default = follow;
                            *next_check = Some(now + Duration::from_secs(1));
                        }
                        lab_println!("OUTPUT-SWITCH {} {}", request.id, outcome);
                        return interrupted;
                    }
                }
            }
            worker.set_target(if *follow_default {
                None
            } else {
                selection.device.as_ref()
            });
            if retry_at.is_none()
                && sonimesh_platform::AudioOutput::health(controller.output())
                    != sonimesh_platform::OutputHealth::Healthy
            {
                worker.invalidate();
            }
            if *follow_default {
                return follow_default_output(
                    controller,
                    receiver,
                    selection,
                    next_check,
                    retry_at,
                    now,
                    |_| worker.poll(),
                );
            }
            let mut resolved = None;
            let interrupted = maintain_output(controller, receiver, retry_at, now, |_| {
                let current = worker.poll()?;
                resolved = Some(current.clone());
                Ok(Some(current))
            });
            if retry_at.is_none() {
                if let Some(current) = resolved {
                    *selection = current;
                }
            }
            return interrupted;
        }
        let _ = (receiver, retry_at);
        false
    }

    fn stop(&mut self) -> LabResult<()> {
        #[cfg(feature = "playback")]
        if let Some(state) = &mut self.0 {
            state.cancel_switch();
            let status = state.controller.output().status();
            state.controller.stop();
            lab_println!(
                "RESULT output callbacks {} stream errors {} oversized {}",
                status.callback_count,
                status.stream_errors,
                status.oversized_callbacks
            );
            if status.callback_count == 0
                || status.stream_errors != 0
                || status.oversized_callbacks != 0
            {
                return Err("output did not render cleanly".into());
            }
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "playback"))]
fn switch_output<O: sonimesh_platform::AudioOutput>(
    output: &mut sonimesh_app::ReceiverOutputController<O, SAMPLES>,
    receiver: &mut Receiver,
    selection: &mut sonimesh_app::OutputSelection,
    target: sonimesh_app::OutputSelection,
    retry_at: &mut Option<Instant>,
    now: Instant,
) -> (&'static str, bool) {
    if target == *selection {
        return ("applied", false);
    }
    output.stop();
    if output.start(target.clone(), receiver).is_ok() {
        *selection = target;
        return ("applied", true);
    }
    if output.recover(receiver).is_ok() {
        return ("restored", true);
    }
    *retry_at = Some(now + Duration::from_secs(1));
    ("recovering", true)
}

#[cfg(any(test, feature = "playback"))]
fn maintain_output<O: sonimesh_platform::AudioOutput>(
    output: &mut sonimesh_app::ReceiverOutputController<O, SAMPLES>,
    receiver: &mut Receiver,
    retry_at: &mut Option<Instant>,
    now: Instant,
    resolve: impl FnOnce(&O) -> Result<Option<sonimesh_app::OutputSelection>, String>,
) -> bool {
    if let Some(health) = output.monitor() {
        eprintln!("Output failed ({health:?}); retrying the selected device.");
        *retry_at = Some(now + Duration::from_secs(1));
    }
    if retry_at.is_some_and(|deadline| now >= deadline) {
        let result = resolve(output.output()).and_then(|selection| {
            match selection {
                Some(selection) => output.start(selection, receiver),
                None => output.recover(receiver),
            }
            .map_err(|error| error.to_string())
        });
        match result {
            Ok(()) => {
                *retry_at = None;
                lab_println!("Output recovered; waiting for fresh audio.");
                return true;
            }
            Err(error) => {
                eprintln!("Output recovery failed: {error}");
                *retry_at = Some(now + Duration::from_secs(1));
            }
        }
    }
    retry_at.is_some()
}

#[cfg(any(test, feature = "playback"))]
fn follow_default_output<O: sonimesh_platform::AudioOutput>(
    output: &mut sonimesh_app::ReceiverOutputController<O, SAMPLES>,
    receiver: &mut Receiver,
    selection: &mut sonimesh_app::OutputSelection,
    next_check: &mut Option<Instant>,
    retry_at: &mut Option<Instant>,
    now: Instant,
    mut resolve: impl FnMut(&O) -> Result<sonimesh_app::OutputSelection, String>,
) -> bool {
    let mut recovered_selection = None;
    let interrupted = maintain_output(output, receiver, retry_at, now, |backend| {
        let current = resolve(backend)?;
        recovered_selection = Some(current.clone());
        Ok(Some(current))
    });
    if interrupted {
        if retry_at.is_none() {
            if let Some(current) = recovered_selection {
                *selection = current;
            }
            *next_check = Some(now + Duration::from_secs(1));
        }
        return true;
    }
    if next_check.is_some_and(|deadline| now < deadline) {
        return false;
    }
    *next_check = Some(now + Duration::from_secs(1));
    let Ok(current) = resolve(output.output()) else {
        return false;
    };
    if current == *selection {
        return false;
    }
    output.stop();
    match output.start(current.clone(), receiver) {
        Ok(()) => {
            *selection = current;
            lab_println!("Output switched to the current system default.");
        }
        Err(error) => {
            eprintln!("Output switch failed: {error}");
            match output.recover(receiver) {
                Ok(()) => {
                    eprintln!("Previous output restored; retrying the default later.");
                    *next_check = Some(now + Duration::from_secs(5));
                }
                Err(error) => {
                    eprintln!("Previous output could not restart: {error}");
                    *retry_at = Some(now + Duration::from_secs(1));
                }
            }
        }
    }
    true
}

fn stop_output(retry_at: Option<Instant>, stop: impl FnOnce() -> LabResult<()>) -> LabResult<()> {
    let result = stop();
    if retry_at.is_some() {
        return Err("output device did not recover before the session ended".into());
    }
    result
}

#[allow(clippy::too_many_lines)] // This one-shot lab owns the control and media lifetimes together.
#[allow(clippy::too_many_arguments)] // Control state and lab fault injection are scoped to this run.
fn receive_audio<S: std::io::Read + std::io::Write>(
    session_number: u64,
    framed: &mut UntrustedControlStream<S>,
    coordinator: &mut ControlStreamCoordinator,
    control_token: sonimesh_app::ControlSessionToken,
    root: SessionSecret,
    options: &Options,
    playback: &mut Playback,
    disconnects_remaining: &mut u8,
    disconnect_injected: &mut bool,
    rejected_starts: &mut u8,
) -> LabResult<()> {
    let mut allocator = MediaSessionAllocator::new(root);
    // Keep the bounded audio pipeline off the control thread's stack. The
    // receiver owns PCM/jitter buffers that are too large for the default
    // process stack once both active and retry state are represented here.
    let mut receiver: Option<Box<Receiver>> = None;
    let mut pending_receiver: Option<(MediaStreamIdentity, Box<PreparedReceiver>)> = None;
    let mut consumer = None;
    let mut counters = None;
    let mut next_playout = None;
    let mut playout_period = PLAYOUT_PERIOD;
    let mut consecutive_plc = 0;
    let mut next_status = None;
    let mut retry_at = None;
    let mut last_output_state = None;
    let mut decoded = 0_u64;
    let mut peak = 0_f32;
    let mut schedule = ScheduleObservations::default();
    let mut activity = MediaActivity::default();
    let mut resyncs = ResyncObservations::default();
    let mut previous_loop = None;
    let mut draining_stale = false;
    let mut previous_decision: Option<(Instant, Duration)> = None;
    let mut playing = false;
    let disconnect_deadline = if *disconnects_remaining > 0 {
        options
            .disconnect_after_ms
            .map(|delay| Instant::now() + Duration::from_millis(delay))
    } else {
        None
    };
    let decoded_peak = Arc::new(AtomicU32::new(0));
    let interval_peak = Arc::new(AtomicU32::new(0));
    let probe = options
        .check_probe
        .then(|| Arc::new(Mutex::new(lab_probe::ProbeCheck::new())));
    let mut next_signal = None;
    let mut previous_signal_decoded = 0_u64;
    let deadline = Instant::now() + Duration::from_secs(40);
    while receiver.is_some() || Instant::now() < deadline {
        let loop_start = Instant::now();
        if receiver.is_some() && disconnect_deadline.is_some_and(|due| loop_start >= due) {
            lab_println!("RESULT injected control disconnect");
            *disconnects_remaining -= 1;
            *disconnect_injected = true;
            return Err("test-injected control disconnect".into());
        }
        let loop_gap = previous_loop.map(|previous| loop_start.duration_since(previous));
        previous_loop = Some(loop_start);
        if !draining_stale && playout_stalled(next_playout.is_some(), loop_gap) {
            if let Some(pipeline) = &mut receiver {
                pipeline.hard_resynchronize();
                next_playout = None;
                consecutive_plc = 0;
                draining_stale = true;
            }
        }
        match framed.poll()? {
            UntrustedControlPoll::Frame(frame) => {
                let action = match coordinator.accept(control_token, &frame) {
                    Ok(action) => action,
                    Err(error) => {
                        send_reply(
                            framed,
                            &ControlReply::for_rejection(frame.request_id, &error)?,
                        )?;
                        continue;
                    }
                };
                let reply = match action {
                    ControlStreamAction::Start { token, request } => {
                        lab_println!(
                            "RESULT StreamStart session {session_number} identity={:016x}/{} injection_remaining {}",
                            request.identity.session_id,
                            request.identity.stream_id,
                            *rejected_starts
                        );
                        if take_injected_start_rejection(*disconnect_injected, rejected_starts) {
                            coordinator.abort_pending(token)?;
                            lab_println!(
                                "RESULT injected start rejection remaining {rejected_starts}"
                            );
                            ControlReply::error(
                                sonimesh_protocol::ErrorCode::RetryLater,
                                true,
                                "test-injected receiver unavailable",
                            )?
                        } else if receiver.is_some()
                            || request.sample_rate_hz != 48_000
                            || request.channels != 2
                            || !matches!(request.frame_duration_ms, 10 | 20)
                            || options.startup_buffer()
                                > Duration::from_millis(
                                    u64::from(request.frame_duration_ms)
                                        * (JITTER_FRAMES as u64 - 1),
                                )
                            || pending_receiver
                                .as_ref()
                                .is_some_and(|(identity, prepared)| {
                                    *identity == request.identity
                                        && prepared.0.opus_frame_config().is_some_and(|frame| {
                                            u32::from(frame.frame_duration_ms())
                                                != request.frame_duration_ms
                                        })
                                })
                        {
                            coordinator.abort_pending(token)?;
                            ControlReply::error(
                                sonimesh_protocol::ErrorCode::UnsupportedCapability,
                                false,
                                "lab requires one 48 kHz stereo 10 or 20 ms stream with a fitting startup buffer",
                            )?
                        } else {
                            let prepared = start_prepared(
                                &mut pending_receiver,
                                request.identity,
                                || {
                                    let grant = allocator
                                        .supply_for_authenticated_control_session(
                                            coordinator,
                                            control_token,
                                            request.identity,
                                            MediaDirection::AndroidToDesktop,
                                        )?;
                                    let metrics = Arc::new(StreamCounters::default());
                                    let (producer, next_consumer) =
                                        realtime_pcm_queue::<SAMPLES>(8)?;
                                    let worker = StreamDecodeWorker::new_for_opus(
                                        ObservedDecoder {
                                            decoder: lab_decoder::Decoder::new()?,
                                            peak: Arc::clone(&decoded_peak),
                                            interval_peak: Arc::clone(&interval_peak),
                                            probe: probe.clone(),
                                        },
                                        producer,
                                        0,
                                        OpusFrameConfig::new(
                                            48_000,
                                            2,
                                            u16::try_from(request.frame_duration_ms)?,
                                        )?,
                                    )?;
                                    let socket = match &options.media_socket {
                                        Some(socket) => socket.try_clone()?,
                                        None => UdpSocket::bind(SocketAddrV4::new(
                                            options.bind,
                                            options.media_port,
                                        ))?,
                                    };
                                    let pipeline = if options.adaptive {
                                        let mut pipeline =
                                            Receiver::from_socket_with_worker_and_adaptive_target(
                                                socket,
                                                grant.root(),
                                                grant.context(),
                                                worker,
                                                Arc::clone(&metrics),
                                                AdaptiveTargetConfig::preset(
                                                    JitterMode::Balanced,
                                                    request.frame_duration_ms,
                                                    JITTER_FRAMES,
                                                    1_000_000_000,
                                                ),
                                            )?;
                                        pipeline.enable_target_gated_playout(
                                            TargetGatedPlayoutConfig { max_gate_ticks: 3 },
                                        )?;
                                        pipeline
                                    } else {
                                        Receiver::from_socket_with_worker(
                                            socket,
                                            grant.root(),
                                            grant.context(),
                                            worker,
                                            Arc::clone(&metrics),
                                        )?
                                    };
                                    Ok(Box::new((pipeline, next_consumer, metrics)))
                                },
                                |prepared| playback.start(&mut prepared.0),
                            )?;
                            let (prepared, started) = match prepared {
                                Ok(result) => result,
                                Err(error) => {
                                    eprintln!("output start failed: {error}");
                                    coordinator.abort_pending(token)?;
                                    send_reply(
                                        framed,
                                        &ControlReply::error(
                                            sonimesh_protocol::ErrorCode::RetryLater,
                                            true,
                                            "output unavailable",
                                        )?
                                        .into_envelope(frame.request_id)?,
                                    )?;
                                    continue;
                                }
                            };
                            let (pipeline, next_consumer, metrics) = *prepared;
                            playing = started;
                            playout_period =
                                Duration::from_millis(u64::from(request.frame_duration_ms));
                            retry_at = None;
                            last_output_state = None;
                            receiver = Some(Box::new(pipeline));
                            resyncs.last_packet = None;
                            consumer = if playing { None } else { Some(next_consumer) };
                            counters = Some(metrics);
                            coordinator.complete_start(token, request)?;
                            next_status = options.status.then(Instant::now);
                            next_signal = options
                                .signal_status
                                .then(|| Instant::now() + Duration::from_secs(1));
                            lab_println!("RESULT receiver started session {session_number}");
                            lab_println!(
                                "RESULT StreamStart accepted session {session_number} injection_remaining {}",
                                *rejected_starts
                            );
                            ControlReply::stream_status(
                                request.identity,
                                StreamState::Streaming,
                                "receiver ready",
                            )?
                        }
                    }
                    ControlStreamAction::Stop { token, identity } => {
                        if let (false, Some(pipeline), Some(metrics)) =
                            (draining_stale, &mut receiver, &counters)
                        {
                            drain_stop_tail(
                                pipeline,
                                metrics,
                                &mut consumer,
                                next_playout,
                                playout_period,
                                &mut decoded,
                                &mut peak,
                            )?;
                        }
                        let output_result = stop_output(retry_at, || playback.stop());
                        drop(receiver.take());
                        drop(consumer.take());
                        if playing {
                            peak = f32::from_bits(decoded_peak.load(Ordering::Relaxed));
                        }
                        if let Some(metrics) = counters.take() {
                            let snapshot = metrics.snapshot();
                            let now = Instant::now();
                            activity.observe(now, snapshot.authenticated_packets);
                            let (gaps, longest_gap) = activity.gap_summary(now);
                            lab_println!(
                                "RESULT media_gaps {gaps} longest_gap_ms {}",
                                longest_gap.as_millis()
                            );
                            if options.status {
                                lab_println!(
                                    "{}",
                                    format_status(
                                        snapshot,
                                        decoded,
                                        peak,
                                        "stopped",
                                        options.adaptive,
                                        options.startup_buffer_ms.load(Ordering::Relaxed),
                                    )
                                );
                                lab_println!("MEDIA {}", activity.status(now));
                            }
                            lab_println!(
                                "RESULT packets {} rejected {} late {} resync_dropped {} plc {} decode_errors {} buffered {}",
                                snapshot.authenticated_packets,
                                snapshot.rejected_packets,
                                snapshot.late_packets,
                                snapshot.jitter_resync_dropped_frames,
                                snapshot.plc_frames,
                                snapshot.decode_errors,
                                snapshot.jitter_frames,
                            );
                        }
                        coordinator.complete_stop(token, identity)?;
                        let reply = ControlReply::stream_status(
                            identity,
                            StreamState::Stopped,
                            "receiver stopped",
                        )?
                        .into_envelope(frame.request_id)?;
                        send_reply(framed, &reply)?;
                        output_result?;
                        lab_println!("RESULT decoded {decoded} peak {peak:.3}");
                        lab_println!(
                            "RESULT schedule decisions {} frame_late {} max_lateness_us {}",
                            schedule.decisions,
                            schedule.frame_late,
                            schedule.max_lateness_us
                        );
                        resyncs.print();
                        if let Some(probe) = &probe {
                            match probe.lock().expect("probe lock poisoned").detect() {
                                Ok(()) => lab_println!("RESULT latency probe detected"),
                                Err(error) => return Err(format!("latency probe not detected in first 30 seconds of decoded audio: {error}").into()),
                            }
                        }
                        if decoded == 0 || peak < 0.001 {
                            if options.require_tone {
                                return Err("no non-silent audio decoded".into());
                            }
                            lab_println!(
                                "No capturable audio detected; the source may be silent or capture-limited, or media packets may not have arrived."
                            );
                        }
                        return Ok(());
                    }
                    _ => ControlReply::error(
                        sonimesh_protocol::ErrorCode::InvalidRequest,
                        false,
                        "unsupported lab command",
                    )?,
                };
                send_reply(framed, &reply.into_envelope(frame.request_id)?)?;
            }
            UntrustedControlPoll::Closed => return Err("control channel closed".into()),
            UntrustedControlPoll::Empty => {}
        }
        if let (Some(pipeline), Some(metrics)) = (&mut receiver, &counters) {
            if playback.monitor(pipeline, &mut retry_at) {
                next_playout = None;
                consecutive_plc = 0;
            }
            let current_output_state = output_state(playing, retry_at);
            if last_output_state != Some(current_output_state) {
                lab_println!("OUTPUT {current_output_state}");
                last_output_state = Some(current_output_state);
            }
            if draining_stale {
                draining_stale = !drain_stale_media(pipeline)?;
            } else {
                reset_expired_empty_playout(
                    pipeline,
                    &mut next_playout,
                    &mut consecutive_plc,
                    Instant::now(),
                );
                let mut batch_packet = 0;
                for _ in 0..MAX_MEDIA_POLLS {
                    match poll_media(pipeline)? {
                        None => continue,
                        Some(UdpPollOutcome::Empty) => break,
                        Some(UdpPollOutcome::Processed { admission, .. }) => {
                            batch_packet += 1;
                            resyncs.observe_admission(
                                admission,
                                loop_gap,
                                previous_decision,
                                batch_packet,
                                Instant::now(),
                            );
                            arm_playout(
                                &mut next_playout,
                                admission,
                                retry_at.is_some(),
                                Instant::now(),
                                options.startup_buffer(),
                            );
                        }
                    }
                }
            }
            let now = Instant::now();
            activity.observe(now, metrics.snapshot().authenticated_packets);
            if let Some(due) = next_playout.filter(|due| now >= *due) {
                schedule.observe(due, now, playout_period);
                previous_decision = Some((now, now.duration_since(due)));
                match decode_live_playout(pipeline, metrics, &mut consecutive_plc)? {
                    Some(DecodeStep::Decoded { .. }) => decoded += 1,
                    Some(_) => {}
                    None => {
                        next_playout = None;
                        continue;
                    }
                }
                if let Some(pcm) = &mut consumer {
                    let mut samples = [0_f32; SAMPLES];
                    pcm.pop_into(&mut samples);
                    for sample in samples {
                        peak = peak.max(sample.abs());
                    }
                }
                next_playout = Some(next_playout_deadline(due, now, playout_period));
            }
            if next_status.is_some_and(|due| now >= due) {
                let output = output_state(playing, retry_at);
                let decoded_peak = f32::from_bits(decoded_peak.load(Ordering::Relaxed));
                if let Some(status) = status_if_due(
                    &mut next_status,
                    now,
                    metrics.snapshot(),
                    decoded,
                    decoded_peak,
                    output,
                    options.adaptive,
                    options.startup_buffer_ms.load(Ordering::Relaxed),
                ) {
                    lab_println!("{status}");
                }
            }
            if next_signal.is_some_and(|due| now >= due) {
                let interval_count = decoded.saturating_sub(previous_signal_decoded);
                previous_signal_decoded = decoded;
                let peak = f32::from_bits(interval_peak.swap(0, Ordering::Relaxed));
                if interval_count == 0 {
                    lab_println!("SIGNAL decoded 0 peak none");
                } else {
                    lab_println!("SIGNAL decoded {interval_count} peak {peak:.6}");
                }
                next_signal = Some(now + Duration::from_secs(1));
            }
            if let Some(state) = activity.changed(now) {
                lab_println!("MEDIA {state}");
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err("paired audio lab timed out".into())
}

fn send_reply<S: std::io::Read + std::io::Write>(
    framed: &mut UntrustedControlStream<S>,
    reply: &Envelope,
) -> LabResult<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut state = framed.send(reply)?;
    while state == UntrustedControlWrite::Pending && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
        state = framed.flush_write()?;
    }
    if state != UntrustedControlWrite::Complete {
        return Err("control reply failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonimesh_platform::{
        AudioOutput, OutputConfig, OutputDeviceId, OutputDeviceInfo, OutputError, OutputHealth,
        RenderSource, SampleFormat,
    };

    fn wait_for_media(receiver: &mut Receiver) -> Option<UdpPollOutcome> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let outcome = poll_media(receiver).unwrap();
            if !matches!(outcome, Some(UdpPollOutcome::Empty)) {
                return outcome;
            }
            assert!(
                Instant::now() < deadline,
                "loopback datagram was not received"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn injected_start_rejections_exhaust_after_twelve_three_attempt_sessions() {
        let mut remaining = 36;
        let mut disconnect_injected = false;

        assert!(!take_injected_start_rejection(
            disconnect_injected,
            &mut remaining,
        ));
        assert_eq!(remaining, 36);

        disconnect_injected = true;
        for _ in 0..12 {
            for _ in 0..3 {
                assert!(take_injected_start_rejection(
                    disconnect_injected,
                    &mut remaining,
                ));
            }
        }

        assert_eq!(remaining, 0);
        assert!(!take_injected_start_rejection(
            disconnect_injected,
            &mut remaining,
        ));
        assert_eq!(remaining, 0);
    }

    #[test]
    #[allow(clippy::too_many_lines)] // Runs control, protected UDP, native decoding, and stop in one fixture.
    fn receiver_runs_negotiated_ten_and_twenty_ms_opus_on_udp_loopback() {
        use sonimesh_protocol::{
            MediaKeyContext, MediaSealer, StartStream, StopStream, decode_control_frame,
            encode_control_frame,
        };
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream, UdpSocket};

        for (duration, startup_ms, adaptive) in [
            (10_u32, 0, false),
            (20, 0, false),
            (10, 120, true),
            (20, 120, true),
        ] {
            let udp_probe = UdpSocket::bind("127.0.0.1:0").unwrap();
            let media_port = udp_probe.local_addr().unwrap().port();
            drop(udp_probe);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            // A failed receiver closes the socket before replying; keep its error for the client.
            let (receiver_result, receiver_result_rx) = std::sync::mpsc::channel();
            let server = std::thread::Builder::new()
                .stack_size(LISTENER_STACK_BYTES)
                .spawn(move || {
                    let (socket, _) = listener.accept().unwrap();
                    socket.set_nonblocking(true).unwrap();
                    let mut framed = UntrustedControlStream::from_io(socket);
                    let mut state = SessionState::IDLE;
                    let mut pairing = PairingInvitationController::<1>::new();
                    pairing
                        .begin(&mut state, PairingId::new([1; 16]), 100, 50, 1)
                        .unwrap();
                    pairing
                        .verify_proof(&mut state, 101, PairingSource::new([2; 16]), || {
                            sonimesh_app::PairingProofVerification::Verified
                        })
                        .unwrap();
                    let mut coordinator = ControlStreamCoordinator::new(
                        state,
                        &[Capability::FrameDuration10Ms, Capability::FrameDuration20Ms],
                    )
                    .unwrap();
                    let token = coordinator.install_authenticated_control_session().unwrap();
                    let hello = Envelope {
                        protocol_version: 1,
                        request_id: 1,
                        payload: Some(envelope::Payload::Hello(Hello {
                            supported_versions: vec![1],
                            capabilities: vec![
                                Capability::FrameDuration10Ms as i32,
                                Capability::FrameDuration20Ms as i32,
                            ],
                            display_name: "test".into(),
                        })),
                    };
                    coordinator.accept(token, &hello).unwrap();
                    let options = Options {
                        media_port,
                        startup_buffer_ms: Arc::new(AtomicU64::new(startup_ms)),
                        adaptive,
                        require_tone: true,
                        ..Options::default()
                    };
                    let mut playback = Playback::prepare(&options).unwrap();
                    let result = receive_audio(
                        1,
                        &mut framed,
                        &mut coordinator,
                        token,
                        SessionSecret::new([7; 32]),
                        &options,
                        &mut playback,
                        &mut 0,
                        &mut false,
                        &mut 0,
                    );
                    let _ = receiver_result.send(format!("{result:?}"));
                    result
                })
                .unwrap();
            let mut client = TcpStream::connect(address).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let start = Envelope {
                protocol_version: 1,
                request_id: 2,
                payload: Some(envelope::Payload::StartStream(StartStream {
                    media_session_id: 7,
                    stream_id: 1,
                    sample_rate_hz: 48_000,
                    channels: 2,
                    frame_duration_ms: duration,
                    media_key_epoch: 0,
                })),
            };
            client
                .write_all(&encode_control_frame(&start).unwrap())
                .unwrap();
            let mut header = [0; 4];
            if let Err(error) = client.read_exact(&mut header) {
                std::thread::sleep(Duration::from_millis(200));
                panic!(
                    "the stream start reply was not read for {duration} ms frames: {error}; receiver: {:?}",
                    receiver_result_rx
                        .try_recv()
                        .unwrap_or_else(|_| "still running".into())
                );
            }
            let mut frame = vec![0; u32::from_be_bytes(header) as usize + 4];
            frame[..4].copy_from_slice(&header);
            client.read_exact(&mut frame[4..]).unwrap();
            let reply = decode_control_frame(&frame).unwrap();
            assert!(
                matches!(reply.payload, Some(envelope::Payload::StreamStatus(status)) if status.state == StreamState::Streaming as i32)
            );

            let context = MediaKeyContext::new(7, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
            let mut sealer = MediaSealer::new(&SessionSecret::new([7; 32]), context).unwrap();
            let mut encoder =
                opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio)
                    .unwrap();
            let samples = vec![0.25; duration as usize * 96];
            let mut payload = [0; 1_148];
            let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
            for index in 0..13 {
                let length = encoder.encode_float(&samples, &mut payload).unwrap();
                let packet = sealer
                    .seal(0, index * u64::from(duration) * 48, &payload[..length])
                    .unwrap();
                sender
                    .send_to(&packet.datagram, ("127.0.0.1", media_port))
                    .unwrap();
            }
            std::thread::sleep(Duration::from_millis(150));
            let stop = Envelope {
                protocol_version: 1,
                request_id: 3,
                payload: Some(envelope::Payload::StopStream(StopStream {
                    media_session_id: 7,
                    stream_id: 1,
                    media_key_epoch: 0,
                })),
            };
            client
                .write_all(&encode_control_frame(&stop).unwrap())
                .unwrap();
            client.read_exact(&mut header).unwrap();
            let mut frame = vec![0; u32::from_be_bytes(header) as usize + 4];
            frame[..4].copy_from_slice(&header);
            client.read_exact(&mut frame[4..]).unwrap();
            let reply = decode_control_frame(&frame).unwrap();
            assert!(
                matches!(reply.payload, Some(envelope::Payload::StreamStatus(status)) if status.state == StreamState::Stopped as i32)
            );
            server.join().unwrap().unwrap();
        }
    }

    #[cfg(feature = "playback")]
    #[test]
    #[ignore = "requires a default output device"]
    fn background_probe_resolves_real_default_output() {
        let mut worker = default_output_probe::DefaultOutputProbe::new(None, |target| {
            current_output_selection(&sonimesh_platform::CpalOutput::new(), target)
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let initial = loop {
            if let Ok(selection) = worker.poll() {
                assert!(selection.device.is_some());
                break selection;
            }
            assert!(
                Instant::now() < deadline,
                "default output probe did not complete"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let expected_id = initial.device.clone().unwrap();
        worker.set_target(Some(&expected_id));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(selection) = worker.poll() {
                assert_eq!(selection.device, Some(expected_id));
                break;
            }
            assert!(
                Instant::now() < deadline,
                "pinned output probe did not complete"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn fresh_media_sessions_decode_sequence_zero_and_conceal_later_loss() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};

        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let secret = SessionSecret::new([7; 32]);
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let size = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();

        for session in [1, 2] {
            let context =
                MediaKeyContext::new(session, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
            let counters = Arc::new(StreamCounters::default());
            let (producer, _) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
            let worker = StreamDecodeWorker::new_for_opus(
                ObservedDecoder {
                    decoder: lab_decoder::Decoder::new().unwrap(),
                    peak: Arc::new(AtomicU32::new(0)),
                    interval_peak: Arc::new(AtomicU32::new(0)),
                    probe: None,
                },
                producer,
                0,
                OpusFrameConfig::new(48_000, 2, 20).unwrap(),
            )
            .unwrap();
            let mut receiver = Receiver::from_socket_with_worker(
                socket.try_clone().unwrap(),
                &secret,
                context,
                worker,
                Arc::clone(&counters),
            )
            .unwrap();
            let mut sealer = MediaSealer::new(&secret, context).unwrap();
            let first = sealer.seal(0, 0, &payload[..size]).unwrap();
            let _dropped = sealer.seal(0, 960, &payload[..size]).unwrap();
            let third = sealer.seal(0, 1920, &payload[..size]).unwrap();
            for packet in [&first, &third] {
                sender.send_to(&packet.datagram, address).unwrap();
                assert!(matches!(
                    wait_for_media(&mut receiver),
                    Some(UdpPollOutcome::Processed { .. })
                ));
            }
            assert!(matches!(
                receiver.decode_next().unwrap(),
                DecodeStep::Decoded { sequence: 0, .. }
            ));
            assert!(matches!(
                receiver.decode_next().unwrap(),
                DecodeStep::Concealed { sequence: 1, .. }
            ));
            assert!(matches!(
                receiver.decode_next().unwrap(),
                DecodeStep::Decoded { sequence: 2, .. }
            ));
        }
    }

    #[test]
    fn stalled_playout_discards_udp_backlog_and_decodes_fresh_audio() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        assert!(!playout_stalled(true, Some(Duration::from_millis(159))));
        assert!(!playout_stalled(false, Some(Duration::from_secs(1))));
        assert!(playout_stalled(true, Some(Duration::from_millis(160))));
        let secret = SessionSecret::new([7; 32]);
        let context = MediaKeyContext::new(1, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, mut consumer) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let size = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = receiver.local_addr().unwrap();
        for sequence in 0..40 {
            let packet = sealer.seal(0, sequence * 960, &payload[..size]).unwrap();
            sender.send_to(&packet.datagram, address).unwrap();
        }
        receiver.hard_resynchronize();
        assert!(!drain_stale_media(&mut receiver).unwrap());
        assert!(drain_stale_media(&mut receiver).unwrap());
        assert_eq!(receiver.jitter_len(), 0);
        assert_eq!(metrics.snapshot().authenticated_packets, 40);
        let packet = sealer.seal(0, 40 * 960, &payload[..size]).unwrap();
        sender.send_to(&packet.datagram, address).unwrap();
        assert!(matches!(
            wait_for_media(&mut receiver),
            Some(UdpPollOutcome::Processed { .. })
        ));
        assert!(matches!(
            receiver.decode_next().unwrap(),
            DecodeStep::Decoded { .. }
        ));
        let mut samples = [0.0; SAMPLES];
        consumer.pop_into(&mut samples);
        assert!(samples.iter().any(|sample| sample.abs() > 0.001));
    }

    #[test]
    fn stop_drain_decodes_buffered_and_late_udp_frames() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([7; 32]);
        let context = MediaKeyContext::new(1, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, consumer) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let length = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let first = sealer.seal(0, 0, &payload[..length]).unwrap();
        let second = sealer.seal(0, 960, &payload[..length]).unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = receiver.local_addr().unwrap();
        sender.send_to(&first.datagram, address).unwrap();
        assert!(matches!(
            poll_media(&mut receiver).unwrap(),
            Some(UdpPollOutcome::Processed { .. })
        ));
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            sender.send_to(&second.datagram, address).unwrap();
        });
        let mut decoded = 0;
        let mut peak = 0.0;
        drain_stop_tail(
            &mut receiver,
            &metrics,
            &mut Some(consumer),
            None,
            PLAYOUT_PERIOD,
            &mut decoded,
            &mut peak,
        )
        .unwrap();
        thread.join().unwrap();
        assert_eq!(metrics.snapshot().authenticated_packets, 2);
        assert_eq!(metrics.snapshot().jitter_frames, 0);
        assert_eq!(decoded, 2);
        assert!(peak > 0.001);
    }

    #[derive(Default)]
    struct FaultOutput {
        source: Option<Box<dyn RenderSource>>,
        failed: bool,
        reject_start: bool,
        reject_sample_rate: Option<u32>,
        starts: usize,
        selection: Option<(Option<OutputDeviceId>, OutputConfig)>,
    }

    impl AudioOutput for FaultOutput {
        fn devices(&self) -> Result<Vec<OutputDeviceInfo>, OutputError> {
            Ok(Vec::new())
        }

        fn start(
            &mut self,
            device: Option<&OutputDeviceId>,
            config: OutputConfig,
            source: Box<dyn RenderSource>,
        ) -> Result<(), OutputError> {
            self.starts += 1;
            if self.reject_start || self.reject_sample_rate == Some(config.sample_rate_hz) {
                return Err(OutputError::DeviceUnavailable);
            }
            self.failed = false;
            self.selection = Some((device.cloned(), config));
            self.source = Some(source);
            Ok(())
        }

        fn stop(&mut self) {
            self.source = None;
        }

        fn health(&self) -> OutputHealth {
            if self.failed {
                OutputHealth::StreamError
            } else {
                OutputHealth::Healthy
            }
        }
    }

    #[test]
    fn initial_output_failure_reuses_prepared_receiver_on_retry() {
        let identity = MediaStreamIdentity {
            session_id: 1,
            stream_id: 1,
            key_epoch: 0,
        };
        let mut allocator = MediaSessionAllocator::new(SessionSecret::new([7; 32]));
        let metrics = Arc::new(StreamCounters::default());
        let factory = sonimesh_app::ReceiverPcmEndpointFactory::new(
            8,
            sonimesh_app::SourcePcmFormat::new(48_000, 2).unwrap(),
            Arc::clone(&metrics),
        );
        let mut output = sonimesh_app::ReceiverOutputController::new(
            FaultOutput {
                reject_start: true,
                ..FaultOutput::default()
            },
            factory,
        );
        let selection = sonimesh_app::OutputSelection {
            device: None,
            config: OutputConfig {
                sample_rate_hz: 48_000,
                channels: 2,
                sample_format: SampleFormat::Float32,
                requested_callback_frames: None,
                maximum_callback_frames: 960,
            },
        };
        let mut pending = None;
        let first: LabResult<_> = start_prepared(
            &mut pending,
            identity,
            || {
                let grant = allocator.supply(identity, MediaDirection::AndroidToDesktop)?;
                let (producer, consumer) = realtime_pcm_queue::<SAMPLES>(8)?;
                let worker = StreamDecodeWorker::new_for_opus(
                    ObservedDecoder {
                        decoder: lab_decoder::Decoder::new()?,
                        peak: Arc::new(AtomicU32::new(0)),
                        interval_peak: Arc::new(AtomicU32::new(0)),
                        probe: None,
                    },
                    producer,
                    0,
                    OpusFrameConfig::new(48_000, 2, 20)?,
                )?;
                let receiver = Receiver::bind_with_worker(
                    "127.0.0.1:0".parse()?,
                    grant.root(),
                    grant.context(),
                    worker,
                    Arc::clone(&metrics),
                )?;
                Ok((receiver, consumer))
            },
            |(receiver, _)| {
                output.start(selection.clone(), receiver)?;
                Ok(true)
            },
        );
        assert!(first.unwrap().is_err());
        let address = pending.as_ref().unwrap().1.0.local_addr().unwrap();
        assert_eq!(allocator.issued_count(), 1);
        output.output_mut().reject_start = false;
        let second: LabResult<_> = start_prepared(
            &mut pending,
            identity,
            || panic!("retry must retain the original receiver"),
            |(receiver, _)| {
                output.start(selection, receiver)?;
                Ok(true)
            },
        );
        let ((receiver, _), playing) = second.unwrap().unwrap();
        assert!(playing);
        assert_eq!(receiver.local_addr().unwrap(), address);
        assert_eq!(allocator.issued_count(), 1);
        assert_eq!(output.output().starts, 2);
        assert!(pending.is_none());
    }

    #[test]
    fn different_start_retires_failed_preparation() {
        let first = MediaStreamIdentity {
            session_id: 1,
            stream_id: 1,
            key_epoch: 0,
        };
        let second = MediaStreamIdentity {
            session_id: 2,
            ..first
        };
        let mut pending = Some((first, 10));
        let result: Result<_, ()> = start_prepared(&mut pending, second, || Ok(20), |_| Ok(true));
        assert_eq!(result, Ok(Ok((20, true))));
        assert!(pending.is_none());
    }

    #[test]
    #[allow(clippy::too_many_lines)] // Exercises fault, retry, and fresh media on one receiver.
    fn output_retries_without_replacing_media_session_and_discards_stale_audio() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([7; 32]);
        let context = MediaKeyContext::new(1, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, _) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let factory = sonimesh_app::ReceiverPcmEndpointFactory::new(
            8,
            sonimesh_app::SourcePcmFormat::new(48_000, 2).unwrap(),
            Arc::clone(&metrics),
        );
        let mut output =
            sonimesh_app::ReceiverOutputController::new(FaultOutput::default(), factory);
        output
            .start(
                sonimesh_app::OutputSelection {
                    device: Some(OutputDeviceId::new("pinned-output")),
                    config: OutputConfig {
                        sample_rate_hz: 48_000,
                        channels: 2,
                        sample_format: SampleFormat::Float32,
                        requested_callback_frames: None,
                        maximum_callback_frames: 960,
                    },
                },
                &mut receiver,
            )
            .unwrap();
        let controls = output.gain_handle();
        lab_control::apply_control("volume 50", &controls).unwrap();
        lab_control::apply_control("mute", &controls).unwrap();
        output.output_mut().failed = true;
        output.output_mut().reject_start = true;
        let now = Instant::now();
        let mut retry = None;
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now,
            |_| Ok(None)
        ));
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now + Duration::from_millis(999),
            |_| panic!("recovery must wait for its retry deadline")
        ));
        assert_eq!(output.output().starts, 1);
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now + Duration::from_secs(1),
            |_| Err("pinned output unavailable".into())
        ));
        assert_eq!(output.output().starts, 1);
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now + Duration::from_secs(2),
            |_| Ok(None)
        ));
        assert_eq!(output.output().starts, 2);

        let mut stopped = false;
        let error = stop_output(retry, || {
            stopped = true;
            Ok(())
        })
        .unwrap_err();
        assert!(stopped);
        assert_eq!(
            error.to_string(),
            "output device did not recover before the session ended"
        );

        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let length = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = receiver.local_addr().unwrap();
        let first = sealer.seal(0, 0, &payload[..length]).unwrap();
        sender.send_to(&first.datagram, address).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().authenticated_packets < 1 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
        }
        assert_eq!(metrics.snapshot().jitter_frames, 1);
        output.output_mut().reject_start = false;
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now + Duration::from_secs(3),
            |_| Ok(Some(sonimesh_app::OutputSelection {
                device: Some(OutputDeviceId::new("pinned-output")),
                config: OutputConfig {
                    sample_rate_hz: 44_100,
                    channels: 2,
                    sample_format: SampleFormat::Float32,
                    requested_callback_frames: None,
                    maximum_callback_frames: 960
                },
            }))
        ));
        assert!(retry.is_none());
        let (device, config) = output.output().selection.as_ref().unwrap();
        assert_eq!(device.as_ref(), Some(&OutputDeviceId::new("pinned-output")));
        assert_eq!(config.sample_rate_hz, 44_100);
        let mut selected = sonimesh_app::OutputSelection {
            device: device.clone(),
            config: *config,
        };
        let mut next_check = Some(now + Duration::from_secs(4));
        assert!(!follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_millis(3_999),
            |_| panic!("default check ran early")
        ));
        assert!(!follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(4),
            |_| Err("default query failed".into())
        ));
        assert!(output.output().source.is_some());
        let next_selection = sonimesh_app::OutputSelection {
            device: selected.device.clone(),
            config: OutputConfig {
                sample_rate_hz: 48_000,
                ..selected.config
            },
        };
        output.output_mut().reject_start = true;
        assert!(follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(5),
            |_| Ok(next_selection.clone())
        ));
        assert!(retry.is_some());
        assert_eq!(selected.device, Some(OutputDeviceId::new("pinned-output")));
        output.output_mut().reject_start = false;
        assert!(follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(6),
            |_| Ok(next_selection.clone())
        ));
        assert!(retry.is_none());
        assert_eq!(selected, next_selection);
        assert_eq!(
            output.output().selection.as_ref().unwrap().1.sample_rate_hz,
            48_000
        );
        assert_eq!(output.gain_handle().snapshot(), controls.snapshot());
        let starts = output.output().starts;
        assert!(!follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(7),
            |_| Ok(next_selection.clone())
        ));
        assert_eq!(output.output().starts, starts);
        let final_selection = sonimesh_app::OutputSelection {
            device: Some(OutputDeviceId::new("final-default")),
            config: OutputConfig {
                sample_rate_hz: 44_100,
                ..next_selection.config
            },
        };
        output.output_mut().reject_sample_rate = Some(44_100);
        assert!(follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(8),
            |_| Ok(final_selection.clone())
        ));
        assert!(retry.is_none());
        assert_eq!(selected, next_selection);
        assert_eq!(
            output.output().selection.as_ref().unwrap().1.sample_rate_hz,
            48_000
        );
        assert!(output.output().source.is_some());
        assert_eq!(output.gain_handle().snapshot(), controls.snapshot());
        assert!(!follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(12),
            |_| panic!("failed default should not be retried immediately")
        ));
        output.output_mut().reject_sample_rate = None;
        assert!(follow_default_output(
            &mut output,
            &mut receiver,
            &mut selected,
            &mut next_check,
            &mut retry,
            now + Duration::from_secs(13),
            |_| Ok(final_selection.clone())
        ));
        assert_eq!(selected, final_selection);
        assert!(stop_output(retry, || Ok(())).is_ok());
        assert_eq!(output.gain_handle().snapshot(), controls.snapshot());
        assert_eq!(metrics.snapshot().jitter_frames, 0);
        assert!(matches!(
            receiver.decode_next().unwrap(),
            DecodeStep::NotReady
        ));
        let second = sealer.seal(0, 960, &payload[..length]).unwrap();
        sender.send_to(&second.datagram, address).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().authenticated_packets < 2 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
        }
        assert!(matches!(
            receiver.decode_next().unwrap(),
            DecodeStep::Decoded { sequence: 1, .. }
        ));
        let mut samples = [0.0; SAMPLES];
        output
            .output_mut()
            .source
            .as_mut()
            .unwrap()
            .render(&mut samples);
        assert!(samples.iter().all(|sample| sample.abs() < 0.001));
        lab_control::apply_control("unmute", &controls).unwrap();
        let third = sealer.seal(0, 1_920, &payload[..length]).unwrap();
        sender.send_to(&third.datagram, address).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().authenticated_packets < 3 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
        }
        assert!(matches!(
            receiver.decode_next().unwrap(),
            DecodeStep::Decoded { sequence: 2, .. }
        ));
        output
            .output_mut()
            .source
            .as_mut()
            .unwrap()
            .render(&mut samples);
        assert!(samples.iter().any(|sample| sample.abs() > 0.001));
        output.output_mut().failed = true;
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now + Duration::from_secs(9),
            |_| Ok(None)
        ));
        assert!(maintain_output(
            &mut output,
            &mut receiver,
            &mut retry,
            now + Duration::from_secs(10),
            |_| Ok(None)
        ));
        assert!(retry.is_none());
        assert_eq!(
            output.output().selection.as_ref().unwrap().0.as_ref(),
            Some(&OutputDeviceId::new("final-default"))
        );
        let manual_target = sonimesh_app::OutputSelection {
            device: Some(OutputDeviceId::new("manual-output")),
            config: OutputConfig {
                sample_rate_hz: 48_000,
                ..selected.config
            },
        };
        output.output_mut().reject_sample_rate = Some(48_000);
        assert_eq!(
            switch_output(
                &mut output,
                &mut receiver,
                &mut selected,
                manual_target.clone(),
                &mut retry,
                now
            ),
            ("restored", true)
        );
        assert_eq!(selected, final_selection);
        assert_eq!(output.gain_handle().snapshot(), controls.snapshot());
        output.output_mut().reject_sample_rate = None;
        assert_eq!(
            switch_output(
                &mut output,
                &mut receiver,
                &mut selected,
                manual_target.clone(),
                &mut retry,
                now
            ),
            ("applied", true)
        );
        assert_eq!(selected, manual_target);
        assert_eq!(
            switch_output(
                &mut output,
                &mut receiver,
                &mut selected,
                manual_target,
                &mut retry,
                now
            ),
            ("applied", false)
        );
        output.output_mut().reject_start = true;
        assert_eq!(
            switch_output(
                &mut output,
                &mut receiver,
                &mut selected,
                final_selection.clone(),
                &mut retry,
                now
            ),
            ("recovering", true)
        );
        assert_eq!(selected.device, Some(OutputDeviceId::new("manual-output")));
        assert!(retry.is_some());
        output.output_mut().reject_start = false;
        output.recover(&mut receiver).unwrap();
        lab_control::apply_control("mute", &controls).unwrap();
        output.stop();
        output
            .start(
                sonimesh_app::OutputSelection {
                    device: None,
                    config: OutputConfig {
                        sample_rate_hz: 48_000,
                        channels: 2,
                        sample_format: SampleFormat::Float32,
                        requested_callback_frames: None,
                        maximum_callback_frames: 960,
                    },
                },
                &mut receiver,
            )
            .unwrap();
        assert_eq!(output.gain_handle().snapshot(), controls.snapshot());
        let fourth = sealer.seal(0, 2_880, &payload[..length]).unwrap();
        sender.send_to(&fourth.datagram, address).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().authenticated_packets < 4 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
        }
        assert!(matches!(
            receiver.decode_next().unwrap(),
            DecodeStep::Decoded { sequence: 3, .. }
        ));
        output
            .output_mut()
            .source
            .as_mut()
            .unwrap()
            .render(&mut samples);
        assert!(samples.iter().all(|sample| sample.abs() < 0.001));
    }

    #[test]
    fn rejected_datagrams_do_not_end_the_receiver_or_advance_replay() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([0x35; 32]);
        let context = MediaKeyContext::new(7, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, _consumer) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = receiver.local_addr().unwrap();
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let length = encoder
            .encode_float(&[0.25_f32; SAMPLES], &mut payload)
            .unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let valid = sealer.seal(0, 0, &payload[..length]).unwrap();
        let mut tampered = valid.datagram.clone();
        *tampered.last_mut().unwrap() ^= 1;
        for packet in [&[0_u8][..], &[0_u8; 1_201][..], &tampered[..]] {
            sender.send_to(packet, address).unwrap();
        }
        sender.send_to(&valid.datagram, address).unwrap();
        sender.send_to(&valid.datagram, address).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().rejected_packets < 4 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
            std::thread::yield_now();
        }
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.rejected_packets, 4);
        assert_eq!(snapshot.jitter_frames, 1);
        assert!(matches!(
            receiver.decode_next().unwrap(),
            DecodeStep::Decoded { sequence: 0, .. }
        ));
    }

    #[test]
    fn invalid_opus_frame_resets_playout_and_accepts_fresh_audio() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([0x35; 32]);
        let context = MediaKeyContext::new(7, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, mut consumer) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let invalid = sealer.seal(0, 0, &[0xff]).unwrap();
        sender
            .send_to(&invalid.datagram, receiver.local_addr().unwrap())
            .unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().authenticated_packets < 1 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
        }
        assert!(decode_playout(&mut receiver, false).unwrap().is_none());
        assert_eq!(metrics.snapshot().decode_errors, 1);

        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let length = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();
        let valid = sealer.seal(0, 960, &payload[..length]).unwrap();
        sender
            .send_to(&valid.datagram, receiver.local_addr().unwrap())
            .unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while metrics.snapshot().authenticated_packets < 2 && Instant::now() < until {
            poll_media(&mut receiver).unwrap();
        }
        assert!(matches!(
            decode_playout(&mut receiver, false).unwrap(),
            Some(DecodeStep::Decoded { sequence: 1, .. })
        ));
        let mut samples = [0.0; SAMPLES];
        consumer.pop_into(&mut samples);
        assert!(samples.iter().any(|sample| sample.abs() > 0.001));
    }

    #[test]
    #[allow(clippy::too_many_lines)] // One stream exercises loss, late arrival, and recovery together.
    fn live_playout_conceals_loss_and_restarts_after_outage() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([0x36; 32]);
        let context = MediaKeyContext::new(7, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, mut consumer) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let length = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let address = receiver.local_addr().unwrap();
        let send = |packet: &[u8]| {
            sender.send_to(packet, address).unwrap();
        };
        let first = sealer.seal(0, 0, &payload[..length]).unwrap();
        send(&first.datagram);
        poll_media(&mut receiver).unwrap();
        let mut consecutive_plc = 0;
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(),
            Some(DecodeStep::Decoded { sequence: 0, .. })
        ));
        let delayed = sealer.seal(0, 960, &payload[..length]).unwrap();
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(),
            Some(DecodeStep::Concealed { sequence: 1, .. })
        ));
        let next = sealer.seal(0, 1920, &payload[..length]).unwrap();
        send(&next.datagram);
        poll_media(&mut receiver).unwrap();
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(),
            Some(DecodeStep::Decoded { sequence: 2, .. })
        ));
        send(&delayed.datagram);
        let deadline = Instant::now() + Duration::from_secs(2);
        let admission = loop {
            if let Some(UdpPollOutcome::Processed { admission, .. }) =
                poll_media(&mut receiver).unwrap()
            {
                break admission;
            }
            assert!(Instant::now() < deadline, "delayed packet was not received");
        };
        assert_eq!(admission, InsertOutcome::Late);
        let now = Instant::now();
        let mut next_playout = None;
        arm_playout(&mut next_playout, admission, false, now, PLAYOUT_PERIOD);
        assert_eq!(next_playout, None);
        arm_playout(
            &mut next_playout,
            InsertOutcome::Inserted,
            false,
            now,
            PLAYOUT_PERIOD,
        );
        assert_eq!(next_playout, Some(now + PLAYOUT_PERIOD));
        for sequence in 3..6 {
            assert!(
                matches!(decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(), Some(DecodeStep::Concealed { sequence: actual, .. }) if actual == sequence)
            );
        }
        let resumed = sealer.seal(0, 2880, &payload[..length]).unwrap();
        send(&resumed.datagram);
        reset_expired_empty_playout(&mut receiver, &mut next_playout, &mut consecutive_plc, now);
        assert_eq!(consecutive_plc, 3);
        assert_eq!(next_playout, Some(now + PLAYOUT_PERIOD));
        reset_expired_empty_playout(
            &mut receiver,
            &mut next_playout,
            &mut consecutive_plc,
            now + PLAYOUT_PERIOD,
        );
        assert_eq!(consecutive_plc, 0);
        assert_eq!(next_playout, None);
        let Some(UdpPollOutcome::Processed { admission, .. }) = poll_media(&mut receiver).unwrap()
        else {
            panic!("queued recovery packet was not received");
        };
        assert_eq!(admission, InsertOutcome::Inserted);
        arm_playout(
            &mut next_playout,
            admission,
            false,
            now + PLAYOUT_PERIOD,
            PLAYOUT_PERIOD,
        );
        assert_eq!(next_playout, Some(now + PLAYOUT_PERIOD * 2));
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(),
            Some(DecodeStep::Decoded { sequence: 3, .. })
        ));
        let mut samples = [0.0; SAMPLES];
        consumer.pop_into(&mut samples);
        assert!(samples.iter().any(|sample| sample.abs() > 0.001));
        for index in 4..8 {
            let _ = sealer.seal(0, index * 960, &payload[..length]).unwrap();
        }
        let later = sealer.seal(0, 8 * 960, &payload[..length]).unwrap();
        send(&later.datagram);
        poll_media(&mut receiver).unwrap();
        for sequence in 4..8 {
            assert!(
                matches!(decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(), Some(DecodeStep::Concealed { sequence: actual, .. }) if actual == sequence)
            );
        }
        reset_expired_empty_playout(
            &mut receiver,
            &mut next_playout,
            &mut consecutive_plc,
            now + PLAYOUT_PERIOD * 2,
        );
        assert_eq!(consecutive_plc, 4);
        assert_eq!(receiver.jitter_len(), 1);
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut consecutive_plc).unwrap(),
            Some(DecodeStep::Decoded { sequence: 8, .. })
        ));
        assert_eq!(metrics.snapshot().plc_frames, 8);
    }

    #[test]
    fn adaptive_live_playout_bounds_waits_recovers_and_drains() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([0x37; 32]);
        let context = MediaKeyContext::new(8, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, _consumer) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker_and_adaptive_target(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
            AdaptiveTargetConfig::preset(JitterMode::Balanced, 20, 8, 1_000),
        )
        .unwrap();
        receiver
            .enable_target_gated_playout(TargetGatedPlayoutConfig { max_gate_ticks: 3 })
            .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let mut payload = [0_u8; 1_148];
        let length = encoder
            .encode_float(&[0.25; SAMPLES], &mut payload)
            .unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let first = sealer.seal(0, 0, &payload[..length]).unwrap();
        sender
            .send_to(&first.datagram, receiver.local_addr().unwrap())
            .unwrap();
        poll_media(&mut receiver).unwrap();
        let mut plc = 0;
        for _ in 0..3 {
            assert!(matches!(
                decode_live_playout(&mut receiver, &metrics, &mut plc).unwrap(),
                Some(DecodeStep::NotReady)
            ));
        }
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut plc).unwrap(),
            Some(DecodeStep::Decoded { sequence: 0, .. })
        ));
        for sequence in 1..=3 {
            for _ in 0..3 {
                assert!(matches!(
                    decode_live_playout(&mut receiver, &metrics, &mut plc).unwrap(),
                    Some(DecodeStep::NotReady)
                ));
                assert_eq!(plc, sequence - 1);
            }
            assert!(
                matches!(decode_live_playout(&mut receiver, &metrics, &mut plc).unwrap(), Some(DecodeStep::Concealed { sequence: actual, .. }) if actual == u32::from(sequence))
            );
        }
        assert!(
            decode_live_playout(&mut receiver, &metrics, &mut plc)
                .unwrap()
                .is_none()
        );
        let resumed = sealer.seal(0, 960, &payload[..length]).unwrap();
        sender
            .send_to(&resumed.datagram, receiver.local_addr().unwrap())
            .unwrap();
        poll_media(&mut receiver).unwrap();
        assert!(matches!(
            decode_live_playout(&mut receiver, &metrics, &mut plc).unwrap(),
            Some(DecodeStep::NotReady)
        ));
        assert!(matches!(
            decode_playout(&mut receiver, false).unwrap(),
            Some(DecodeStep::Decoded { sequence: 1, .. })
        ));
    }

    #[test]
    fn schedule_observations_record_late_decisions_and_maximum() {
        let due = Instant::now();
        let mut observations = ScheduleObservations::default();
        observations.observe(due, due + Duration::from_millis(19), PLAYOUT_PERIOD);
        observations.observe(due, due + Duration::from_millis(20), PLAYOUT_PERIOD);
        observations.observe(due, due + Duration::from_micros(41_500), PLAYOUT_PERIOD);
        assert_eq!(observations.decisions, 3);
        assert_eq!(observations.frame_late, 2);
        assert_eq!(observations.max_lateness_us, 41_500);
    }

    #[test]
    fn resync_observations_retain_first_events_and_count_the_rest() {
        let mut observations = ResyncObservations::default();
        for dropped in 0..12 {
            observations.record(ResyncObservation {
                dropped,
                loop_gap: Some(Duration::from_millis(dropped as u64)),
                previous_decision: (dropped != 0)
                    .then_some((Duration::from_millis(5), Duration::from_millis(2))),
                batch_packet: 1,
                previous_packet_gap: None,
            });
        }
        assert_eq!(observations.total, 12);
        let first = observations.first[0].unwrap();
        assert_eq!(first.dropped, 0);
        assert_eq!(first.previous_decision, None);
        let last = observations.first[7].unwrap();
        assert_eq!(last.dropped, 7);
        assert_eq!(last.loop_gap, Some(Duration::from_millis(7)));
        assert_eq!(
            last.previous_decision,
            Some((Duration::from_millis(5), Duration::from_millis(2)))
        );
    }

    #[test]
    fn resync_observations_capture_real_udp_buffer_overflow() {
        use sonimesh_protocol::{MediaKeyContext, MediaSealer};
        use std::net::UdpSocket;

        let secret = SessionSecret::new([7; 32]);
        let context = MediaKeyContext::new(1, 1, 0, MediaDirection::AndroidToDesktop).unwrap();
        let metrics = Arc::new(StreamCounters::default());
        let (producer, _) = realtime_pcm_queue::<SAMPLES>(8).unwrap();
        let worker = StreamDecodeWorker::new_for_opus(
            ObservedDecoder {
                decoder: lab_decoder::Decoder::new().unwrap(),
                peak: Arc::new(AtomicU32::new(0)),
                interval_peak: Arc::new(AtomicU32::new(0)),
                probe: None,
            },
            producer,
            0,
            OpusFrameConfig::new(48_000, 2, 20).unwrap(),
        )
        .unwrap();
        let mut receiver = Receiver::bind_with_worker(
            "127.0.0.1:0".parse().unwrap(),
            &secret,
            context,
            worker,
            Arc::clone(&metrics),
        )
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut sealer = MediaSealer::new(&secret, context).unwrap();
        let mut observations = ResyncObservations::default();
        let now = Instant::now();
        for sequence in 0..=JITTER_FRAMES as u64 {
            let packet = sealer.seal(0, sequence * 960, &[1]).unwrap();
            sender
                .send_to(&packet.datagram, receiver.local_addr().unwrap())
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(UdpPollOutcome::Processed { admission, .. }) =
                    poll_media(&mut receiver).unwrap()
                {
                    observations.observe_admission(
                        admission,
                        Some(Duration::from_millis(3)),
                        Some((now, Duration::from_millis(1))),
                        usize::try_from(sequence + 1).unwrap(),
                        now + Duration::from_millis(5 + sequence),
                    );
                    break;
                }
                assert!(Instant::now() < deadline, "UDP packet was not received");
                std::thread::yield_now();
            }
        }
        assert_eq!(
            metrics.snapshot().jitter_resync_dropped_frames,
            JITTER_FRAMES as u64
        );
        assert_eq!(observations.total, 1);
        let event = observations.first[0].unwrap();
        assert_eq!(event.dropped, JITTER_FRAMES);
        assert_eq!(event.loop_gap, Some(Duration::from_millis(3)));
        assert_eq!(
            event.previous_decision,
            Some((Duration::from_millis(21), Duration::from_millis(1)))
        );
        assert_eq!(event.batch_packet, JITTER_FRAMES + 1);
        assert_eq!(event.previous_packet_gap, Some(Duration::from_millis(1)));
    }

    #[test]
    fn playout_wait_starts_only_for_queued_frames_and_is_not_restarted() {
        let now = Instant::now();
        for admission in [
            InsertOutcome::Duplicate,
            InsertOutcome::Late,
            InsertOutcome::SequenceExhausted,
            InsertOutcome::Disabled,
        ] {
            let mut next = None;
            arm_playout(&mut next, admission, false, now, PLAYOUT_PERIOD);
            assert_eq!(next, None);
        }
        for admission in [
            InsertOutcome::Inserted,
            InsertOutcome::Reordered,
            InsertOutcome::Resynchronized { dropped_frames: 2 },
        ] {
            let mut next = None;
            arm_playout(&mut next, admission, true, now, PLAYOUT_PERIOD);
            assert_eq!(next, None);
            arm_playout(&mut next, admission, false, now, PLAYOUT_PERIOD);
            assert_eq!(next, Some(now + PLAYOUT_PERIOD));
            arm_playout(
                &mut next,
                admission,
                false,
                now + PLAYOUT_PERIOD,
                PLAYOUT_PERIOD,
            );
            assert_eq!(next, Some(now + PLAYOUT_PERIOD));
        }
    }

    #[test]
    fn zero_startup_wait_schedules_the_first_accepted_frame_immediately() {
        let now = Instant::now();
        let mut next = None;
        arm_playout(
            &mut next,
            InsertOutcome::Inserted,
            false,
            now,
            Duration::ZERO,
        );
        assert_eq!(next, Some(now));
    }

    #[test]
    fn playout_deadline_does_not_accumulate_poll_delay() {
        let origin = Instant::now();
        let mut deadline = origin;
        for step in 1..=1_000 {
            let now = deadline + Duration::from_millis(2);
            deadline = next_playout_deadline(deadline, now, PLAYOUT_PERIOD);
            assert_eq!(deadline, origin + PLAYOUT_PERIOD * step);
        }
    }

    #[test]
    fn ten_ms_playout_uses_its_own_deadline_and_lateness_threshold() {
        let period = Duration::from_millis(10);
        let due = Instant::now();
        assert_eq!(
            next_playout_deadline(due, due + Duration::from_millis(2), period),
            due + period
        );
        assert_eq!(
            next_playout_deadline(due, due + Duration::from_millis(21), period),
            due + period * 3
        );
        let mut observations = ScheduleObservations::default();
        observations.observe(due, due + Duration::from_millis(9), period);
        observations.observe(due, due + period, period);
        assert_eq!(observations.frame_late, 1);
    }

    #[test]
    fn playout_deadline_skips_missed_ticks_and_limits_catchup() {
        let deadline = Instant::now();
        let almost_next = deadline + Duration::from_millis(19);
        assert_eq!(
            next_playout_deadline(deadline, almost_next, PLAYOUT_PERIOD),
            almost_next + Duration::from_millis(10)
        );
        let late = deadline + Duration::from_millis(21);
        assert_eq!(
            next_playout_deadline(deadline, late, PLAYOUT_PERIOD),
            deadline + Duration::from_millis(40)
        );
        let much_later = deadline + Duration::from_secs(5);
        assert_eq!(
            next_playout_deadline(deadline, much_later, PLAYOUT_PERIOD),
            much_later + PLAYOUT_PERIOD
        );
    }

    #[test]
    fn playout_deadline_maintains_bounded_spacing_under_variable_delays() {
        let mut deadline = Instant::now();
        for delay_ms in [0, 2, 9, 10, 19, 20, 21, 29, 39, 41, 500]
            .into_iter()
            .cycle()
            .take(1_000)
        {
            let now = deadline + Duration::from_millis(delay_ms);
            let next = next_playout_deadline(deadline, now, PLAYOUT_PERIOD);
            assert!(next.duration_since(now) >= Duration::from_millis(10));
            assert!(next.duration_since(now) <= PLAYOUT_PERIOD);
            deadline = next;
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // Covers valid and invalid combinations of CLI options.
    fn playback_arguments_preserve_default_and_require_explicit_selection() {
        let args = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        let defaults = Options::parse(args(&[])).unwrap();
        assert!(!defaults.play && !defaults.require_tone);
        assert!(!defaults.check_probe);
        assert!(
            Options::parse(args(&["--check-probe"]))
                .unwrap()
                .check_probe
        );
        assert!(Options::parse(args(&["--check-probe", "--check-probe"])).is_err());
        assert!(Options::parse(args(&["--check-probe", "--keep-listening"])).is_err());
        assert!(!defaults.status);
        assert!(!defaults.adaptive);
        assert_eq!(defaults.initial_volume, None);
        for value in ["0", "35", "100"] {
            assert_eq!(
                Options::parse(args(&["--play", "--initial-volume", value]))
                    .unwrap()
                    .initial_volume,
                Some(value.parse().unwrap())
            );
        }
        for value in ["101", "invalid"] {
            assert!(Options::parse(args(&["--play", "--initial-volume", value])).is_err());
        }
        assert!(Options::parse(args(&["--initial-volume", "35"])).is_err());
        assert!(Options::parse(args(&["--play", "--initial-volume"])).is_err());
        assert!(
            Options::parse(args(&[
                "--play",
                "--initial-volume",
                "35",
                "--initial-volume",
                "50"
            ]))
            .is_err()
        );
        assert_eq!(defaults.startup_buffer(), Duration::from_millis(60));
        for value in ["0", "20", "40", "60", "80", "100", "120"] {
            let options = Options::parse(args(&["--startup-buffer-ms", value])).unwrap();
            assert_eq!(
                options.startup_buffer().as_millis(),
                value.parse::<u128>().unwrap()
            );
        }
        // The console `buffer` command changes what the next playout start uses.
        let adjusted = Options::parse(args(&["--startup-buffer-ms", "20"])).unwrap();
        lab_control::apply_startup_buffer("buffer 100", &adjusted.startup_buffer_ms).unwrap();
        assert_eq!(adjusted.startup_buffer(), Duration::from_millis(100));
        for value in ["1", "19", "30", "140", "invalid"] {
            assert!(Options::parse(args(&["--startup-buffer-ms", value])).is_err());
        }
        assert!(Options::parse(args(&["--startup-buffer-ms"])).is_err());
        assert!(
            Options::parse(args(&[
                "--startup-buffer-ms",
                "20",
                "--startup-buffer-ms",
                "40"
            ]))
            .is_err()
        );
        assert!(Options::parse(args(&["--status"])).unwrap().status);
        assert!(Options::parse(args(&["--status", "--status"])).is_err());
        assert!(
            Options::parse(args(&["--signal-status"]))
                .unwrap()
                .signal_status
        );
        assert!(Options::parse(args(&["--signal-status", "--signal-status"])).is_err());
        assert!(Options::parse(args(&["--adaptive"])).unwrap().adaptive);
        assert!(Options::parse(args(&["--adaptive", "--adaptive"])).is_err());
        assert_eq!(Options::parse(args(&[])).unwrap().control_port, 47610);
        assert_eq!(
            Options::parse(args(&["--control-port", "47611"]))
                .unwrap()
                .control_port,
            47611
        );
        assert_eq!(
            Options::parse(args(&["--control-port", "0"]))
                .unwrap()
                .control_port,
            0
        );
        for value in ["65536", "invalid"] {
            assert!(Options::parse(args(&["--control-port", value])).is_err());
        }
        assert!(Options::parse(args(&["--control-port"])).is_err());
        assert!(Options::parse(args(&["--control-port", "1", "--control-port", "2"])).is_err());
        assert_eq!(Options::parse(args(&[])).unwrap().media_port, 39093);
        assert_eq!(
            Options::parse(args(&["--media-port", "0"]))
                .unwrap()
                .media_port,
            0
        );
        assert_eq!(
            Options::parse(args(&["--media-port", "39094"]))
                .unwrap()
                .media_port,
            39094
        );
        for value in ["65536", "invalid"] {
            assert!(Options::parse(args(&["--media-port", value])).is_err());
        }
        assert!(Options::parse(args(&["--media-port"])).is_err());
        assert!(Options::parse(args(&["--media-port", "1", "--media-port", "2"])).is_err());
        let playback =
            Options::parse(args(&["--require-tone", "--play", "--select-output"])).unwrap();
        assert!(playback.play && playback.require_tone && playback.select_output);
        assert!(Options::parse(args(&["--select-output"])).is_err());
        assert!(Options::parse(args(&["--output-id-stdin"])).is_err());
        assert!(Options::parse(args(&["--output-id-framed"])).is_err());
        assert!(Options::parse(args(&["--play", "--output-id-framed", "--control"])).is_ok());
        assert!(Options::parse(args(&["--play", "--output-id-stdin", "--control"])).is_err());
        assert!(
            Options::parse(args(&["--play", "--output-id-framed", "--output-id-stdin"])).is_err()
        );
        assert!(
            Options::parse(args(&["--play", "--output-id-stdin"]))
                .unwrap()
                .output_id_stdin
        );
        assert!(Options::parse(args(&["--play", "--output-id-stdin", "--select-output"])).is_err());
        assert!(
            Options::parse(args(&["--play", "--output-id-stdin", "--output-id-stdin"])).is_err()
        );
        assert!(Options::parse(args(&["--control"])).is_err());
        assert!(
            Options::parse(args(&["--play", "--control"]))
                .unwrap()
                .control
        );
        assert!(Options::parse(args(&["--play", "--play"])).is_err());
        assert!(
            Options::parse(args(&["--keep-listening"]))
                .unwrap()
                .keep_listening
        );
        assert!(Options::parse(args(&["--keep-listening", "--keep-listening"])).is_err());
        let disconnect =
            Options::parse(args(&["--keep-listening", "--disconnect-after-ms", "3000"])).unwrap();
        assert_eq!(disconnect.disconnect_after_ms, Some(3_000));
        assert_eq!(disconnect.disconnect_count, None);
        let repeated = Options::parse(args(&[
            "--keep-listening",
            "--disconnect-after-ms",
            "3000",
            "--disconnect-count",
            "13",
        ]))
        .unwrap();
        assert_eq!(repeated.disconnect_count, Some(13));
        for value in ["0", "21", "invalid"] {
            assert!(
                Options::parse(args(&[
                    "--keep-listening",
                    "--disconnect-after-ms",
                    "3000",
                    "--disconnect-count",
                    value,
                ]))
                .is_err()
            );
        }
        assert!(Options::parse(args(&["--keep-listening", "--disconnect-count", "2"])).is_err());
        assert!(
            Options::parse(args(&[
                "--keep-listening",
                "--disconnect-after-ms",
                "3000",
                "--disconnect-count",
                "2",
                "--disconnect-count",
                "3",
            ]))
            .is_err()
        );
        for value in ["0", "99", "120001", "invalid"] {
            assert!(
                Options::parse(args(&["--keep-listening", "--disconnect-after-ms", value,]))
                    .is_err()
            );
        }
        assert!(Options::parse(args(&["--disconnect-after-ms", "3000"])).is_err());
        assert!(
            Options::parse(args(&[
                "--keep-listening",
                "--disconnect-after-ms",
                "3000",
                "--disconnect-after-ms",
                "4000",
            ]))
            .is_err()
        );
        let reject_starts = Options::parse(args(&[
            "--keep-listening",
            "--disconnect-after-ms",
            "1000",
            "--reject-starts",
            "36",
        ]))
        .unwrap();
        assert_eq!(reject_starts.reject_starts, 36);
        for value in ["0", "37", "invalid"] {
            assert!(
                Options::parse(args(&[
                    "--keep-listening",
                    "--disconnect-after-ms",
                    "1000",
                    "--reject-starts",
                    value,
                ]))
                .is_err()
            );
        }
        assert!(Options::parse(args(&["--keep-listening", "--reject-starts", "1"])).is_err());
        assert!(
            Options::parse(args(&[
                "--keep-listening",
                "--disconnect-after-ms",
                "1000",
                "--reject-starts"
            ]))
            .is_err()
        );
        assert!(
            Options::parse(args(&[
                "--keep-listening",
                "--disconnect-after-ms",
                "1000",
                "--reject-starts",
                "1",
                "--reject-starts",
                "2",
            ]))
            .is_err()
        );
        assert!(
            Options::parse(args(&[
                "--disconnect-after-ms",
                "1000",
                "--reject-starts",
                "1",
            ]))
            .is_err()
        );
        let network = Options::parse(args(&["--bind", "0.0.0.0", "--host", "10.0.2.2"])).unwrap();
        assert_eq!(network.bind, Ipv4Addr::UNSPECIFIED);
        assert_eq!(network.host, Ipv4Addr::new(10, 0, 2, 2));
        assert!(Options::parse(args(&["--bind", "0.0.0.0"])).is_err());
        assert!(Options::parse(args(&["--bind", "0.0.0.0", "--host", "0.0.0.0"])).is_err());
    }

    #[test]
    fn rendered_lab_invitation_is_bounded_and_decodes_to_the_listener_host() {
        let payload =
            render_lab_invitation(&[0xAB; 32], Ipv4Addr::new(10, 0, 2, 2), 47611).unwrap();
        assert_eq!(payload.len(), 67 + "10.0.2.2".len() + 32);
        let decoded = sonimesh_protocol::parse_pairing_qr_payload(&payload).unwrap();
        assert_eq!(decoded.pairing_id, LAB_ID);
        assert_eq!(decoded.pairing_secret, LAB_SECRET);
        assert_eq!(decoded.control_host, "10.0.2.2");
        assert_eq!(decoded.control_port, 47611);
        assert_eq!(decoded.desktop_tls_spki, &[0xAB; 32]);
        assert_eq!(bytes_to_hex(&payload).len(), payload.len() * 2);
    }

    #[test]
    fn lab_identity_is_the_published_rfc_6979_test_key() {
        // RFC 6979 Appendix A.2.5 public key, so a dependency upgrade that
        // changed the SPKI could not silently invalidate saved lab invitations.
        const SPKI_HEX: &str = "3059301306072a8648ce3d020106082a8648ce3d03010703420004\
            60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6\
            7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299";
        let first = lab_identity().unwrap();
        let second = lab_identity().unwrap();
        let pin = first.key_pair.public_key_der();
        assert_eq!(bytes_to_hex(&pin), SPKI_HEX);
        assert_eq!(pin.len(), 91);
        assert_eq!(pin, second.key_pair.public_key_der());
        let payload = render_lab_invitation(&pin, Ipv4Addr::LOCALHOST, 47610).unwrap();
        let decoded = sonimesh_protocol::parse_pairing_qr_payload(&payload).unwrap();
        assert_eq!(decoded.desktop_tls_spki, pin);
    }

    #[test]
    fn live_status_reports_media_progress_and_output_recovery() {
        let now = Instant::now();
        let mut next = Some(now + STATUS_PERIOD);
        let metrics = StreamMetricsSnapshot {
            authenticated_packets: 120,
            rejected_packets: 3,
            late_packets: 9,
            jitter_resync_dropped_frames: 6,
            plc_frames: 2,
            decode_errors: 1,
            jitter_frames: 4,
            target_frames: 3,
            target_min_frames: 2,
            target_max_frames: 4,
            target_smoothed_jitter_ms: 17,
            target_gated_ticks: 7,
            target_forced_playouts: 2,
            stream_resets: 1,
            ..StreamMetricsSnapshot::default()
        };
        assert!(
            status_if_due(&mut next, now, metrics, 115, 0.25, "recovering", true, 60).is_none()
        );
        let late = now + STATUS_PERIOD * 3;
        assert_eq!(
            status_if_due(&mut next, late, metrics, 115, 0.25, "recovering", true, 60).as_deref(),
            Some(
                "STATUS packets 120 rejected 3 decoded 115 peak 0.250 plc 2 decode_errors 1 buffered 4 output recovering late 9 resync_dropped 6 playout adaptive target 3 min 2 max 4 jitter_ms 17 gated 7 forced 2 resets 1 startup_buffer_ms 60"
            )
        );
        assert!(
            status_if_due(&mut next, late, metrics, 115, 0.25, "recovering", true, 60).is_none()
        );
        assert_eq!(
            status_if_due(
                &mut next,
                late + STATUS_PERIOD,
                StreamMetricsSnapshot::default(),
                0,
                0.0,
                "software-check",
                false,
                0
            )
            .as_deref(),
            Some(
                "STATUS packets 0 rejected 0 decoded 0 peak 0.000 plc 0 decode_errors 0 buffered 0 output software-check late 0 resync_dropped 0 playout fixed startup_buffer_ms 0"
            )
        );
        assert!(status_if_due(&mut None, late, metrics, 0, 0.0, "active", false, 60).is_none());
    }

    #[test]
    fn media_activity_distinguishes_first_packet_gap_and_resumption() {
        let now = Instant::now();
        let mut activity = MediaActivity::default();
        activity.observe(now, 0);
        assert_eq!(
            activity.changed(now + Duration::from_secs(20)),
            Some("waiting")
        );
        assert_eq!(activity.changed(now + Duration::from_secs(20)), None);
        activity.observe(now + Duration::from_secs(20), 1);
        assert_eq!(
            activity.changed(now + Duration::from_millis(21_999)),
            Some("receiving")
        );
        activity.observe(now + Duration::from_secs(22), 1);
        assert_eq!(
            activity.changed(now + Duration::from_secs(22)),
            Some("interrupted")
        );
        activity.observe(now + Duration::from_secs(23), 2);
        assert_eq!(
            activity.changed(now + Duration::from_secs(23)),
            Some("receiving")
        );
    }

    #[test]
    fn media_gap_summary_counts_resumed_and_ongoing_gaps_once() {
        let start = Instant::now();
        let mut activity = MediaActivity::default();
        activity.observe(start, 0);
        assert_eq!(
            activity.gap_summary(start + Duration::from_secs(20)),
            (0, Duration::ZERO)
        );
        activity.observe(start + Duration::from_secs(20), 1);
        activity.observe(start + Duration::from_secs(21), 2);
        assert_eq!(
            activity.gap_summary(start + Duration::from_secs(23)),
            (1, Duration::from_secs(2))
        );
        activity.observe(start + Duration::from_secs(24), 3);
        assert_eq!(
            activity.gap_summary(start + Duration::from_secs(25)),
            (1, Duration::from_secs(3))
        );
        assert_eq!(
            activity.gap_summary(start + Duration::from_secs(28)),
            (2, Duration::from_secs(4))
        );
    }

    #[test]
    fn output_state_prioritizes_recovery_over_playback_mode() {
        assert_eq!(output_state(true, None), "active");
        assert_eq!(output_state(false, None), "software-check");
        assert_eq!(output_state(true, Some(Instant::now())), "recovering");
    }

    #[test]
    fn decoder_observes_the_decoded_tone() {
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        let samples: Vec<f32> = (0..SAMPLES)
            .map(|index| if (index / 48) % 2 == 0 { 0.25 } else { -0.25 })
            .collect();
        let mut packet = [0_u8; 1_148];
        let length = encoder.encode_float(&samples, &mut packet).unwrap();
        let peak = Arc::new(AtomicU32::new(0));
        let interval_peak = Arc::new(AtomicU32::new(0));
        let mut decoder = ObservedDecoder {
            decoder: lab_decoder::Decoder::new().unwrap(),
            peak: Arc::clone(&peak),
            interval_peak: Arc::clone(&interval_peak),
            probe: None,
        };
        let mut pcm = [0.0; SAMPLES];
        assert_eq!(
            decoder.decode(&packet[..length], &mut pcm).unwrap(),
            SAMPLES
        );
        assert!(f32::from_bits(peak.load(Ordering::Relaxed)) > 0.001);
        assert!(f32::from_bits(interval_peak.swap(0, Ordering::Relaxed)) > 0.001);
        decoder.decode_plc(&mut pcm).unwrap();
        assert_eq!(interval_peak.load(Ordering::Relaxed), 0);
        assert!(f32::from_bits(peak.load(Ordering::Relaxed)) > 0.001);
    }
}
