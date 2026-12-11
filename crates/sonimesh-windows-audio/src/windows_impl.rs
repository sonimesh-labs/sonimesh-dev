use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionEnumerator, IAudioSessionManager2, IDeviceTopology, IMMDevice,
    IMMDeviceEnumerator, IPart, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::Media::KernelStreaming::{IKsJackDescription, KSJACK_DESCRIPTION};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::core::{Interface, PCWSTR, PWSTR};

use crate::policy::{CaptureSample, RecoveryAction, RecoveryPolicy};

const CAPTURE_ENDPOINT_PREFIX: &str = "{0.0.1.00000000}.";
const SESSION_ENDPOINT_MARKER: &str = "%b{";
const GUID_LENGTH: usize = 38;
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const STOP_POLL_INTERVAL: Duration = Duration::from_millis(100);
const PATH_STATE_UNKNOWN: u8 = 0;
const PATH_STATE_CONNECTED: u8 = 1;
const PATH_STATE_DISCONNECTED: u8 = 2;

/// Observed state of the A2DP capture path for a selected source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapturePathState {
    /// No capture-path observation is available yet.
    Unknown,
    /// Windows reports a connected A2DP capture path.
    Connected,
    /// Windows reports no connected A2DP capture path.
    Disconnected,
}

/// Owns the Windows watchdog for one selected Bluetooth playback source.
#[derive(Debug)]
pub struct CaptureRecoveryWorker {
    stop: Arc<AtomicBool>,
    path_state: Arc<AtomicU8>,
    join: Option<JoinHandle<()>>,
}

impl CaptureRecoveryWorker {
    /// Starts monitoring the selected Windows Bluetooth playback device.
    ///
    /// # Errors
    ///
    /// Returns an error if the watchdog thread cannot be created.
    pub fn start(device_id: String) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let path_state = Arc::new(AtomicU8::new(PATH_STATE_UNKNOWN));
        let worker_path_state = Arc::clone(&path_state);
        let join = thread::Builder::new()
            .name("sonimesh-a2dp-recovery".into())
            .spawn(move || run(&device_id, &worker_stop, &worker_path_state))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            stop,
            path_state,
            join: Some(join),
        })
    }

    /// Returns the most recent A2DP capture-path observation.
    #[must_use]
    pub fn path_state(&self) -> CapturePathState {
        match self.path_state.load(Ordering::Acquire) {
            PATH_STATE_CONNECTED => CapturePathState::Connected,
            PATH_STATE_DISCONNECTED => CapturePathState::Disconnected,
            _ => CapturePathState::Unknown,
        }
    }

    /// Stops monitoring and restores a mute applied by the watchdog.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for CaptureRecoveryWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug)]
struct Binding {
    capture_endpoint_id: String,
    endpoint_guid: String,
    render_endpoint_id: String,
}

#[derive(Debug)]
struct WindowsCapture {
    device_id: String,
    binding: Option<Binding>,
}

impl WindowsCapture {
    fn new(device_id: String) -> Self {
        Self {
            device_id,
            binding: None,
        }
    }

    fn observe(&mut self) -> CaptureSample {
        let Ok(_apartment) = ComApartment::initialize() else {
            return CaptureSample::default();
        };
        let Ok(enumerator) = device_enumerator() else {
            return CaptureSample::default();
        };

        if let Some(sample) = self.observe_existing(&enumerator) {
            return sample;
        }
        self.binding = None;
        self.discover(&enumerator).unwrap_or_default()
    }

    fn set_mute(&self, muted: bool) -> bool {
        let Ok(_apartment) = ComApartment::initialize() else {
            return false;
        };
        let Ok(enumerator) = device_enumerator() else {
            return false;
        };
        let Some(binding) = self.binding.as_ref() else {
            return false;
        };
        let Some(session) = find_session(&enumerator, binding) else {
            return false;
        };
        let Ok(volume) = session.cast::<ISimpleAudioVolume>() else {
            return false;
        };
        // SAFETY: `volume` is a live COM interface for this call and a null
        // event-context pointer is explicitly permitted by `SetMute`.
        unsafe { volume.SetMute(muted, std::ptr::null()) }.is_ok()
    }

    fn observe_existing(&self, enumerator: &IMMDeviceEnumerator) -> Option<CaptureSample> {
        let binding = self.binding.as_ref()?;
        let capture = get_device(enumerator, &binding.capture_endpoint_id)?;
        // SAFETY: `capture` is a live COM endpoint returned by WASAPI.
        if unsafe { capture.GetState() }.ok()? != DEVICE_STATE_ACTIVE {
            return None;
        }
        if !endpoint_matches_device(&capture, &self.device_id) {
            return None;
        }
        let session = find_session(enumerator, binding)?;
        Some(sample_for(&capture, &session))
    }

    fn discover(&mut self, enumerator: &IMMDeviceEnumerator) -> Result<CaptureSample, ()> {
        // SAFETY: the enumerator is live and the render data flow is a valid
        // WASAPI endpoint query.
        let endpoints = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            .map_err(|_| ())?;
        // SAFETY: the endpoint collection is live for the duration of the scan.
        let count = unsafe { endpoints.GetCount() }.map_err(|_| ())?;
        for render_index in 0..count {
            // SAFETY: each index is bounded by the collection count.
            let Ok(render) = (unsafe { endpoints.Item(render_index) }) else {
                continue;
            };
            let Some(render_id) = device_id(&render) else {
                continue;
            };
            let Ok(sessions) = sessions_on(&render) else {
                continue;
            };
            // SAFETY: the session enumerator is live for the duration of the scan.
            let Ok(session_count) = (unsafe { sessions.GetCount() }) else {
                continue;
            };
            for session_index in 0..session_count {
                // SAFETY: each index is bounded by the session count.
                let Ok(session) = (unsafe { sessions.GetSession(session_index) }) else {
                    continue;
                };
                let Ok(guid) = session_endpoint_guid(&session) else {
                    continue;
                };
                let capture_id = format!("{CAPTURE_ENDPOINT_PREFIX}{guid}");
                let Some(capture) = get_device(enumerator, &capture_id) else {
                    continue;
                };
                if !endpoint_matches_device(&capture, &self.device_id) {
                    continue;
                }
                let sample = sample_for(&capture, &session);
                self.binding = Some(Binding {
                    capture_endpoint_id: capture_id,
                    endpoint_guid: guid,
                    render_endpoint_id: render_id.clone(),
                });
                return Ok(sample);
            }
        }
        Err(())
    }
}

fn run(device_id: &str, stop: &AtomicBool, path_state: &AtomicU8) {
    let mut capture = WindowsCapture::new(device_id.to_owned());
    let mut policy = RecoveryPolicy::new();

    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        let sample = capture.observe();
        path_state.store(
            if sample.endpoint_found
                && sample.session_found
                && (sample.session_active || sample.streaming == Some(true))
            {
                PATH_STATE_CONNECTED
            } else {
                PATH_STATE_DISCONNECTED
            },
            Ordering::Release,
        );
        let action = policy.step(now, sample);
        match action {
            RecoveryAction::Mute if !capture.set_mute(true) => {
                policy.note_mute_failed(now);
            }
            RecoveryAction::Unmute if !capture.set_mute(false) => {
                if sample.endpoint_found && sample.session_found {
                    policy.note_unmute_failed(now);
                } else {
                    policy.note_session_lost();
                }
            }
            RecoveryAction::None | RecoveryAction::Mute | RecoveryAction::Unmute => {}
        }
        wait_for_stop(stop, POLL_INTERVAL);
    }

    if policy.is_muted_by_recovery() {
        let _ = capture.set_mute(false);
    }
}

fn wait_for_stop(stop: &AtomicBool, duration: Duration) {
    let deadline = Instant::now() + duration;
    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        thread::sleep((deadline - now).min(STOP_POLL_INTERVAL));
    }
}

fn sample_for(capture: &IMMDevice, session: &IAudioSessionControl) -> CaptureSample {
    let streaming = read_streaming(capture);
    let session_active = session
        .cast::<IAudioSessionControl2>()
        .ok()
        // SAFETY: the session control remains live until this read completes.
        .and_then(|control| unsafe { control.GetState() }.ok())
        == Some(AudioSessionStateActive);
    let mute = session
        .cast::<ISimpleAudioVolume>()
        .ok()
        // SAFETY: the volume interface remains live until this read completes.
        .and_then(|volume| unsafe { volume.GetMute() }.ok());
    let peak = capture
        .activate::<IAudioMeterInformation>()
        .ok()
        // SAFETY: the activated meter remains live until this read completes.
        .and_then(|meter| unsafe { meter.GetPeakValue() }.ok());

    CaptureSample {
        endpoint_found: true,
        session_found: true,
        session_active,
        mute_observed: mute.is_some(),
        session_muted: mute.is_some_and(windows::core::BOOL::as_bool),
        streaming,
        peak_observed: peak.is_some(),
        peak: peak.unwrap_or_default(),
    }
}

fn read_streaming(capture: &IMMDevice) -> Option<bool> {
    let topology = capture.activate::<IDeviceTopology>().ok()?;
    // SAFETY: the topology and returned connector are live for this query.
    let connector = unsafe { topology.GetConnector(0) }.ok()?;
    // SAFETY: the connector is live; the returned endpoint interface is retained.
    let adapter_connector = unsafe { connector.GetConnectedTo() }.ok()?;
    let part = adapter_connector.cast::<IPart>().ok()?;
    let mut raw_jack = std::ptr::null_mut();
    // SAFETY: the part supports querying the kernel-streaming jack description,
    // and the destination points to valid writable storage for the interface.
    unsafe {
        part.Activate(
            CLSCTX_ALL.0,
            &IKsJackDescription::IID,
            Some(&raw mut raw_jack),
        )
    }
    .ok()?;
    // SAFETY: a successful activation returned a live `IKsJackDescription`
    // interface whose ownership is transferred to the wrapper.
    let jack = unsafe { IKsJackDescription::from_raw(raw_jack) };
    // SAFETY: the jack interface remains live for the count and description reads.
    let count = unsafe { jack.GetJackCount() }.ok()?;
    if count == 0 {
        return None;
    }
    let mut description = std::mem::MaybeUninit::<KSJACK_DESCRIPTION>::zeroed();
    // SAFETY: `description` points to enough writable storage, and the call
    // initializes it only on success.
    unsafe { jack.GetJackDescription(0, description.as_mut_ptr()) }.ok()?;
    // SAFETY: a successful `GetJackDescription` initialized the structure.
    Some(unsafe { description.assume_init() }.IsConnected.as_bool())
}

fn endpoint_matches_device(capture: &IMMDevice, device_id: &str) -> bool {
    capture
        .activate::<IDeviceTopology>()
        .ok()
        // SAFETY: the topology and connector are live until the ID is copied.
        .and_then(|topology| unsafe { topology.GetConnector(0) }.ok())
        // SAFETY: the connector remains live until the connected-device ID is copied.
        .and_then(|connector| unsafe { connector.GetDeviceIdConnectedTo() }.ok())
        .map(take_pwstr)
        .is_some_and(|connected_to| id_suffix_matches(&connected_to, device_id))
}

fn find_session(
    enumerator: &IMMDeviceEnumerator,
    binding: &Binding,
) -> Option<IAudioSessionControl> {
    let render = get_device(enumerator, &binding.render_endpoint_id)?;
    let sessions = sessions_on(&render).ok()?;
    // SAFETY: the session enumerator is live for this scan.
    let count = unsafe { sessions.GetCount() }.ok()?;
    for index in 0..count {
        // SAFETY: each index is bounded by the session count.
        let Ok(session) = (unsafe { sessions.GetSession(index) }) else {
            continue;
        };
        if session_endpoint_guid(&session).ok().as_deref() == Some(binding.endpoint_guid.as_str()) {
            return Some(session);
        }
    }
    None
}

fn sessions_on(render: &IMMDevice) -> windows::core::Result<IAudioSessionEnumerator> {
    let manager = render.activate::<IAudioSessionManager2>()?;
    // SAFETY: the activated session manager remains live for this call.
    unsafe { manager.GetSessionEnumerator() }
}

fn session_endpoint_guid(session: &IAudioSessionControl) -> Result<String, ()> {
    let control = session.cast::<IAudioSessionControl2>().map_err(|_| ())?;
    // SAFETY: the session control remains live until its identifier is copied.
    let identifier = unsafe { control.GetSessionIdentifier() }.map_err(|_| ())?;
    let identifier = take_pwstr(identifier);
    let marker = identifier.rfind(SESSION_ENDPOINT_MARKER).ok_or(())?;
    let guid_start = marker + SESSION_ENDPOINT_MARKER.len() - 1;
    let guid = identifier
        .get(guid_start..guid_start + GUID_LENGTH)
        .ok_or(())?;
    if !guid.starts_with('{') || !guid.ends_with('}') {
        return Err(());
    }
    Ok(guid.to_owned())
}

fn get_device(enumerator: &IMMDeviceEnumerator, id: &str) -> Option<IMMDevice> {
    let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL terminated and remains live for the call.
    unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }.ok()
}

fn device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: the device remains live until its identifier is copied.
    unsafe { device.GetId() }.ok().map(take_pwstr)
}

fn device_enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: COM is initialized for this call, and the class ID is the
    // documented WASAPI device enumerator.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn take_pwstr(value: PWSTR) -> String {
    // SAFETY: WASAPI returns a NUL-terminated string allocated with
    // `CoTaskMemAlloc`, and that ownership is transferred to the caller.
    let result = unsafe { value.to_string() }.unwrap_or_default();
    // SAFETY: the allocation is still owned by this function and is freed
    // exactly once after its contents have been copied.
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    result
}

fn id_suffix_matches(connected_to: &str, requested: &str) -> bool {
    connected_to.len() >= requested.len()
        && connected_to.is_char_boundary(connected_to.len() - requested.len())
        && connected_to[connected_to.len() - requested.len()..].eq_ignore_ascii_case(requested)
}

struct ComApartment {
    needs_uninitialize: bool,
}

impl ComApartment {
    fn initialize() -> Result<Self, ()> {
        // SAFETY: pairing every successful initialization with exactly one
        // uninitialization in `Drop` follows the COM apartment contract.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            return Ok(Self {
                needs_uninitialize: true,
            });
        }
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self {
                needs_uninitialize: false,
            });
        }
        Err(())
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.needs_uninitialize {
            // SAFETY: this balances the successful initialization recorded by
            // `initialize`.
            unsafe { CoUninitialize() };
        }
    }
}

trait ActivateInterface: Sized {
    fn activate<T: Interface>(&self) -> windows::core::Result<T>;
}

impl ActivateInterface for IMMDevice {
    fn activate<T: Interface>(&self) -> windows::core::Result<T> {
        // SAFETY: the caller retains the device until activation returns, and
        // the requested interface is documented for this endpoint type.
        unsafe { IMMDevice::Activate(self, CLSCTX_ALL, None) }
    }
}

#[cfg(test)]
mod tests {
    use super::id_suffix_matches;

    #[test]
    fn topology_suffix_matching_is_case_insensitive() {
        assert!(id_suffix_matches(
            r"{2}.\?\swd#mmdevapi#phone",
            r"\?\swd#mmdevapi#phone"
        ));
        assert!(!id_suffix_matches("prefix-other", "phone"));
    }
}
