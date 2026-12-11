#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod bluetooth_receiver;

use bluetooth_receiver::BluetoothReceiver;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use sonimesh_paired_lab_control::{Lab, LabSnapshot};
use sonimesh_platform::{
    AudioOutput, CpalDeviceProbe, CpalOutput, MAX_CALLBACK_FRAMES, OutputDeviceId, RenderSource,
};
use tauri::{
    AppHandle, Emitter, Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ID: &str = "sonimesh-tray";

struct ShellState {
    output: CpalOutput,
    lab: Lab,
    output_inventory: OutputInventory,
    preferred_output_id: Option<String>,
    selected_output_id: Option<String>,
    selection_path: PathBuf,
    test_tone_running: Arc<AtomicBool>,
}

#[derive(Default)]
struct LifecycleState {
    exiting: AtomicBool,
    cleanup_started: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrayStatus {
    Waiting,
}

#[derive(Clone)]
struct TrayLabels {
    waiting: String,
    open: String,
    settings: String,
    exit: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            waiting: "Waiting for phone".into(),
            open: "Open SoniMesh".into(),
            settings: "Settings…".into(),
            exit: "Exit SoniMesh".into(),
        }
    }
}

#[derive(Clone)]
struct TrayPresentation {
    labels: TrayLabels,
    status: TrayStatus,
}

impl Default for TrayPresentation {
    fn default() -> Self {
        Self {
            labels: TrayLabels::default(),
            status: TrayStatus::Waiting,
        }
    }
}

#[derive(Default)]
struct TrayState {
    presentation: Mutex<TrayPresentation>,
}

#[derive(Default)]
struct OutputInventory {
    devices: Vec<OutputDevice>,
    initialized: bool,
    initial_error: Option<String>,
}

impl OutputInventory {
    fn ensure_initialized(
        &mut self,
        probe: impl FnOnce() -> Result<Vec<OutputDevice>, String>,
    ) -> Result<(), String> {
        if !self.initialized {
            match probe() {
                Ok(devices) => {
                    self.devices = devices;
                    self.initialized = true;
                }
                Err(error) => {
                    self.initialized = true;
                    self.initial_error = Some(error);
                }
            }
        }
        match &self.initial_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn refresh(
        &mut self,
        probe: impl FnOnce() -> Result<Vec<OutputDevice>, String>,
    ) -> Result<(), String> {
        let devices = probe()?;
        self.devices = devices;
        self.initialized = true;
        self.initial_error = None;
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputSelectionPreference {
    selected_output_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopSnapshot {
    session: &'static str,
    output_devices: Vec<OutputDevice>,
    selected_output_id: Option<String>,
    gain: f32,
    muted: bool,
    output: OutputState,
    pairing: PairingState,
    reconnect_remaining_ms: Option<u32>,
    metrics: StreamMetrics,
    replies: Vec<ControlReply>,
    diagnostic_exports: Vec<DiagnosticExportReceipt>,
    capabilities: DesktopCapabilities,
    preview_adapter: bool,
    lab: LabSnapshot,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ControlReply {
    kind: &'static str,
    request_id: u64,
    detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticExportReceipt {
    sequence: String,
    bytes: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopCapabilities {
    receiver: bool,
    pairing: bool,
    stream_controls: bool,
    diagnostics: bool,
    output_test: bool,
    lab: bool,
    bluetooth: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputDevice {
    id: String,
    label: String,
    sample_rate_hz: u32,
    channels: u16,
    is_default: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputState {
    selection_retained: bool,
    selection_fallback: bool,
    follows_system_default: bool,
    stream_active: bool,
    fault_reported: bool,
    health: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PairingState {
    state: &'static str,
    expires_in_seconds: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StreamMetrics {
    authenticated_packets: String,
    duplicate_packets: String,
    rejected_packets: String,
    late_packets: String,
    reordered_packets: String,
    jitter_resync_dropped_frames: String,
    plc_frames: String,
    decode_errors: String,
    pcm_underflows: String,
    pcm_refill_limit_hits: String,
    pcm_overflows: String,
    pcm_discontinuities: String,
    queued_pcm_blocks: u32,
    queued_pcm_high_water_blocks: u32,
    jitter_frames: u32,
    jitter_high_water_frames: u32,
    target_min_frames: u32,
    target_max_frames: u32,
    target_frames: u32,
    target_smoothed_jitter_ms: u32,
    target_raised_steps: u32,
    target_lowered_steps: u32,
    target_gated_ticks: String,
    target_forced_playouts: String,
    stream_resets: String,
    nominal_input_sample_rate_hz: u32,
    nominal_output_sample_rate_hz: u32,
    drift_adjustment_ppm: i32,
    drift_hard_resyncs: String,
    current_jitter_ms: u32,
    playout_delay_ms: u32,
}

impl From<CpalDeviceProbe> for OutputDevice {
    fn from(probe: CpalDeviceProbe) -> Self {
        Self {
            id: probe.device.id.as_str().to_owned(),
            label: probe.device.display_name,
            sample_rate_hz: probe.sample_rate_hz,
            channels: probe.channels,
            is_default: probe.device.is_default,
        }
    }
}

impl DesktopSnapshot {
    fn from_state(state: &mut ShellState) -> Result<Self, String> {
        let output = &state.output;
        state
            .output_inventory
            .ensure_initialized(|| probe_output_devices(output))?;
        let (selected_output_id, selection_fallback) = resolve_output_selection(
            state.preferred_output_id.as_deref(),
            &state.output_inventory.devices,
        );
        state.selected_output_id = selected_output_id;
        let lab = state.lab.refresh();

        Ok(Self {
            session: "idle",
            output_devices: state.output_inventory.devices.clone(),
            selected_output_id: state.selected_output_id.clone(),
            gain: 1.0,
            muted: false,
            output: OutputState {
                selection_retained: state.selected_output_id.is_some(),
                selection_fallback,
                follows_system_default: state.preferred_output_id.is_none(),
                stream_active: false,
                fault_reported: false,
                health: "healthy",
            },
            pairing: PairingState {
                state: "inactive",
                expires_in_seconds: None,
            },
            reconnect_remaining_ms: None,
            metrics: StreamMetrics::empty(),
            replies: Vec::new(),
            diagnostic_exports: Vec::new(),
            capabilities: DesktopCapabilities {
                receiver: false,
                pairing: false,
                stream_controls: false,
                diagnostics: false,
                output_test: true,
                lab: true,
                bluetooth: cfg!(windows),
            },
            preview_adapter: false,
            lab,
        })
    }
}

impl StreamMetrics {
    fn empty() -> Self {
        Self {
            authenticated_packets: "0".into(),
            duplicate_packets: "0".into(),
            rejected_packets: "0".into(),
            late_packets: "0".into(),
            reordered_packets: "0".into(),
            jitter_resync_dropped_frames: "0".into(),
            plc_frames: "0".into(),
            decode_errors: "0".into(),
            pcm_underflows: "0".into(),
            pcm_refill_limit_hits: "0".into(),
            pcm_overflows: "0".into(),
            pcm_discontinuities: "0".into(),
            queued_pcm_blocks: 0,
            queued_pcm_high_water_blocks: 0,
            jitter_frames: 0,
            jitter_high_water_frames: 0,
            target_min_frames: 0,
            target_max_frames: 0,
            target_frames: 0,
            target_smoothed_jitter_ms: 0,
            target_raised_steps: 0,
            target_lowered_steps: 0,
            target_gated_ticks: "0".into(),
            target_forced_playouts: "0".into(),
            stream_resets: "0".into(),
            nominal_input_sample_rate_hz: 0,
            nominal_output_sample_rate_hz: 0,
            drift_adjustment_ppm: 0,
            drift_hard_resyncs: "0".into(),
            current_jitter_ms: 0,
            playout_delay_ms: 0,
        }
    }
}

#[tauri::command]
fn desktop_snapshot(state: tauri::State<'_, Mutex<ShellState>>) -> Result<DesktopSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    DesktopSnapshot::from_state(&mut state)
}

#[tauri::command]
fn desktop_open_sound_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:sound")
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Windows sound settings are available on Windows.".into())
    }
}

#[tauri::command]
fn desktop_select_output(
    state: tauri::State<'_, Mutex<ShellState>>,
    device_id: Option<String>,
) -> Result<DesktopSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    let devices = probe_output_devices(&state.output)?;
    state.output_inventory.refresh(|| Ok(devices))?;
    state.preferred_output_id = persist_output_preference(
        &state.selection_path,
        device_id.as_deref(),
        &state.output_inventory.devices,
    )?;
    DesktopSnapshot::from_state(&mut state)
}

#[tauri::command]
fn desktop_refresh_output_devices(
    state: tauri::State<'_, Mutex<ShellState>>,
) -> Result<DesktopSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    let devices = probe_output_devices(&state.output)?;
    state.output_inventory.refresh(|| Ok(devices))?;
    DesktopSnapshot::from_state(&mut state)
}

#[tauri::command]
async fn desktop_test_output(state: tauri::State<'_, Mutex<ShellState>>) -> Result<(), String> {
    let (device_id, running_guard) = {
        let state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
        let device_id = state
            .selected_output_id
            .as_ref()
            .map(|id| OutputDeviceId::new(id.clone()))
            .ok_or_else(|| "Select an available output device first.".to_owned())?;
        state
            .test_tone_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "An output test is already running.".to_owned())?;
        (
            device_id,
            TestToneRunGuard(Arc::clone(&state.test_tone_running)),
        )
    };

    tauri::async_runtime::spawn_blocking(move || {
        let _running_guard = running_guard;
        play_test_tone(&device_id)
    })
    .await
    .map_err(|_| "The output test could not complete.".to_owned())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Keep IPC argument names alongside Tauri's injected state.
fn desktop_lab_start(
    state: tauri::State<'_, Mutex<ShellState>>,
    bluetooth: tauri::State<'_, BluetoothReceiver>,
    host: String,
    startup_buffer_ms: u16,
    adaptive: bool,
    media_port: u16,
    control_port: u16,
    initial_volume: u8,
) -> Result<LabSnapshot, String> {
    let _bluetooth_idle = bluetooth.idle_guard()?;
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    let devices = probe_output_devices(&state.output)?;
    let preferred_output_id = state.preferred_output_id.clone();
    let selected_output_id = refresh_output_selection(
        preferred_output_id.as_deref(),
        &mut state.output_inventory,
        devices,
    )?;
    state.selected_output_id = selected_output_id;
    // Preserve the Windows-default policy instead of pinning its current endpoint.
    let output_id = preferred_output_id.and(state.selected_output_id.clone());
    state
        .lab
        .start(
            &host,
            output_id.as_deref(),
            startup_buffer_ms,
            adaptive,
            media_port,
            control_port,
            initial_volume,
        )
        .map_err(|error| error.to_owned())
}

#[tauri::command]
fn desktop_lab_stop(state: tauri::State<'_, Mutex<ShellState>>) -> Result<LabSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    Ok(state.lab.stop())
}

#[tauri::command]
fn desktop_lab_control(
    state: tauri::State<'_, Mutex<ShellState>>,
    volume: Option<u8>,
    muted: Option<bool>,
    startup_buffer_ms: Option<u16>,
) -> Result<LabSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    state
        .lab
        .control(volume, muted, startup_buffer_ms)
        .map_err(str::to_owned)?;
    Ok(state.lab.refresh())
}

#[tauri::command]
fn desktop_lab_switch_output(
    state: tauri::State<'_, Mutex<ShellState>>,
    output_id: Option<String>,
) -> Result<LabSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    let output_id = match output_id.as_deref() {
        Some(device_id) => {
            let devices = probe_output_devices(&state.output)?;
            state.output_inventory.refresh(|| Ok(devices))?;
            validate_lab_output_id(Some(device_id), &state.output_inventory.devices)?
        }
        None => None,
    };
    state
        .lab
        .switch_output(output_id.as_deref())
        .map_err(str::to_owned)
}

#[tauri::command]
fn desktop_lab_hosts() -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        use std::net::Ipv4Addr;
        use windows::Networking::{Connectivity::NetworkInformation, HostNameType};

        let hosts = NetworkInformation::GetHostNames()
            .map_err(|_| "Could not list desktop addresses.".to_owned())?;
        let count = hosts
            .Size()
            .map_err(|_| "Could not list desktop addresses.".to_owned())?
            .min(256);
        let mut addresses = Vec::new();
        for index in 0..count {
            let host = hosts
                .GetAt(index)
                .map_err(|_| "Could not list desktop addresses.".to_owned())?;
            if host
                .Type()
                .map_err(|_| "Could not list desktop addresses.".to_owned())?
                != HostNameType::Ipv4
            {
                continue;
            }
            let canonical = host
                .CanonicalName()
                .map_err(|_| "Could not list desktop addresses.".to_owned())?;
            if let Ok(address) = canonical.to_string_lossy().parse::<Ipv4Addr>() {
                addresses.push(address);
            }
        }
        Ok(usable_lab_addresses(addresses))
    }
    #[cfg(not(windows))]
    {
        let interfaces =
            if_addrs::get_if_addrs().map_err(|_| "Could not list desktop addresses.".to_owned())?;
        let addresses = interfaces
            .into_iter()
            .filter_map(|interface| match interface.ip() {
                std::net::IpAddr::V4(address) => Some(address),
                std::net::IpAddr::V6(_) => None,
            });
        Ok(usable_lab_addresses(addresses))
    }
}

fn usable_lab_addresses(addresses: impl IntoIterator<Item = std::net::Ipv4Addr>) -> Vec<String> {
    let mut addresses: Vec<_> = addresses
        .into_iter()
        .filter(|address| {
            !address.is_unspecified()
                && !address.is_loopback()
                && !address.is_multicast()
                && !address.is_broadcast()
        })
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    addresses
        .into_iter()
        .map(|address| address.to_string())
        .collect()
}

struct TestToneRunGuard(Arc<AtomicBool>);

impl Drop for TestToneRunGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn play_test_tone(device_id: &OutputDeviceId) -> Result<(), String> {
    let mut output = CpalOutput::new();
    let probe = output
        .device_probe(device_id)
        .map_err(|error| format!("Could not inspect the selected output: {error}"))?;
    let config = probe
        .output_config(None, MAX_CALLBACK_FRAMES)
        .map_err(|error| format!("The selected output format is unsupported: {error}"))?;
    let completed = Arc::new(AtomicBool::new(false));
    output
        .start(
            Some(device_id),
            config,
            Box::new(OutputTestTone::new(
                config.sample_rate_hz,
                config.channels,
                Arc::clone(&completed),
            )),
        )
        .map_err(|error| format!("Could not start the selected output: {error}"))?;

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while !completed.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let generated = completed.load(Ordering::Acquire);
    let status = output.status();
    if generated {
        let callback_drain =
            f64::from(status.maximum_callback_frames) / f64::from(config.sample_rate_hz);
        std::thread::sleep(std::time::Duration::from_secs_f64(callback_drain + 0.1));
    }
    output.stop();

    if !generated || status.callback_count == 0 || status.stream_errors > 0 {
        return Err("The output stopped before the test tone completed.".into());
    }
    if status.oversized_callbacks > 0 {
        return Err("The output requested a callback larger than the configured limit.".into());
    }
    Ok(())
}

struct OutputTestTone {
    sample_rate_hz: u32,
    channels: usize,
    frame: u32,
    completed: Arc<AtomicBool>,
}

impl OutputTestTone {
    fn new(sample_rate_hz: u32, channels: u16, completed: Arc<AtomicBool>) -> Self {
        Self {
            sample_rate_hz,
            channels: usize::from(channels),
            frame: 0,
            completed,
        }
    }
}

impl RenderSource for OutputTestTone {
    fn render(&mut self, output: &mut [f32]) {
        let duration_frames = self.sample_rate_hz * 6 / 5;
        let fade_frames = (self.sample_rate_hz / 100).max(1);
        for samples in output.chunks_mut(self.channels) {
            let value = if self.frame < duration_frames {
                let remaining = duration_frames - self.frame;
                let envelope = (self.frame.min(remaining) as f32 / fade_frames as f32).min(1.0);
                let phase =
                    std::f32::consts::TAU * 440.0 * (self.frame % self.sample_rate_hz) as f32
                        / self.sample_rate_hz as f32;
                self.frame += 1;
                phase.sin() * 0.03 * envelope
            } else {
                0.0
            };
            samples.fill(value);
        }
        if self.frame >= duration_frames {
            self.completed.store(true, Ordering::Release);
        }
    }
}

fn select_available_output(device_id: &str, devices: &[OutputDevice]) -> Result<String, String> {
    devices
        .iter()
        .find(|device| device.id == device_id)
        .map(|device| device.id.clone())
        .ok_or_else(|| "The selected output device is no longer available.".into())
}

fn validate_lab_output_id(
    output_id: Option<&str>,
    devices: &[OutputDevice],
) -> Result<Option<String>, String> {
    output_id
        .map(|device_id| select_available_output(device_id, devices))
        .transpose()
}

fn resolve_output_selection(
    preferred_id: Option<&str>,
    devices: &[OutputDevice],
) -> (Option<String>, bool) {
    if let Some(device) = preferred_id
        .and_then(|preferred_id| devices.iter().find(|device| device.id == preferred_id))
    {
        return (Some(device.id.clone()), false);
    }

    let fallback = devices
        .iter()
        .find(|device| device.is_default)
        .or_else(|| devices.first())
        .map(|device| device.id.clone());
    (fallback, preferred_id.is_some())
}

fn refresh_output_selection(
    preferred_id: Option<&str>,
    inventory: &mut OutputInventory,
    devices: Vec<OutputDevice>,
) -> Result<Option<String>, String> {
    inventory.refresh(|| Ok(devices))?;
    Ok(resolve_output_selection(preferred_id, &inventory.devices).0)
}

fn probe_output_devices(output: &CpalOutput) -> Result<Vec<OutputDevice>, String> {
    output
        .probe_devices()
        .map_err(|error| error.to_string())
        .map(|devices| devices.into_iter().map(OutputDevice::from).collect())
}

fn load_selected_output(path: &Path) -> Option<String> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<OutputSelectionPreference>(&bytes).ok())
        .map(|preference| preference.selected_output_id)
}

fn save_selected_output(path: &Path, device_id: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "The output settings path is invalid.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create output settings: {error}"))?;
    let preference = OutputSelectionPreference {
        selected_output_id: device_id.to_owned(),
    };
    let bytes = serde_json::to_vec(&preference)
        .map_err(|error| format!("Could not encode output settings: {error}"))?;
    fs::write(path, bytes).map_err(|error| format!("Could not save output settings: {error}"))
}

fn persist_output_preference(
    path: &Path,
    device_id: Option<&str>,
    devices: &[OutputDevice],
) -> Result<Option<String>, String> {
    if let Some(device_id) = device_id {
        let selected = select_available_output(device_id, devices)?;
        save_selected_output(path, &selected)?;
        Ok(Some(selected))
    } else {
        match fs::remove_file(path) {
            Ok(()) => Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("Could not clear output settings: {error}")),
        }
    }
}

#[tauri::command]
fn desktop_window_start_drag(window: tauri::WebviewWindow) -> Result<(), String> {
    window.start_dragging().map_err(|error| error.to_string())
}

#[tauri::command]
fn desktop_window_hide(window: tauri::WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|error| error.to_string())
}

fn show_main_window(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| "The main window is unavailable.".to_owned())?;
    window.show().map_err(|error| error.to_string())?;
    window.unminimize().map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())
}

fn hide_main_window(app: &AppHandle) -> Result<(), String> {
    app.get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| "The main window is unavailable.".to_owned())?
        .hide()
        .map_err(|error| error.to_string())
}

fn is_autostart_args(args: &[String]) -> bool {
    args.iter().any(|argument| argument == "--autostart")
}

fn startup_should_hide(autostart: bool, hide_on_autostart: bool) -> bool {
    autostart && hide_on_autostart
}

fn close_request_hides_window(exiting: bool) -> bool {
    !exiting
}

fn begin_cleanup(cleanup_started: &AtomicBool) -> bool {
    !cleanup_started.swap(true, Ordering::AcqRel)
}

fn cleanup_runtime(app: &AppHandle) {
    let lifecycle = app.state::<LifecycleState>();
    if !begin_cleanup(&lifecycle.cleanup_started) {
        return;
    }

    app.state::<BluetoothReceiver>().shutdown();
    if let Some(state) = app.try_state::<Mutex<ShellState>>() {
        if let Ok(mut state) = state.lock() {
            state.lab.stop();
            state.output.stop();
        }
    }
}

fn request_app_exit(app: &AppHandle) {
    app.state::<LifecycleState>()
        .exiting
        .store(true, Ordering::Release);
    cleanup_runtime(app);
    app.exit(0);
}

fn tray_status_text(presentation: &TrayPresentation) -> &str {
    match presentation.status {
        TrayStatus::Waiting => &presentation.labels.waiting,
    }
}

fn build_tray_menu(
    app: &AppHandle,
    presentation: &TrayPresentation,
) -> tauri::Result<Menu<tauri::Wry>> {
    let status = MenuItem::with_id(
        app,
        "tray_status",
        format!("SoniMesh · {}", tray_status_text(presentation)),
        false,
        None::<&str>,
    )?;
    let open = MenuItem::with_id(
        app,
        "tray_open",
        &presentation.labels.open,
        true,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(
        app,
        "tray_settings",
        &presentation.labels.settings,
        true,
        None::<&str>,
    )?;
    let exit = MenuItem::with_id(
        app,
        "tray_exit",
        &presentation.labels.exit,
        true,
        None::<&str>,
    )?;
    let first_separator = PredefinedMenuItem::separator(app)?;
    let last_separator = PredefinedMenuItem::separator(app)?;
    let items: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = vec![
        &status,
        &first_separator,
        &open,
        &settings,
        &last_separator,
        &exit,
    ];
    Menu::with_items(app, &items)
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let presentation = app
        .state::<TrayState>()
        .presentation
        .lock()
        .map_err(|_| tauri::Error::Io(std::io::Error::other("tray state is unavailable")))?
        .clone();
    let menu = build_tray_menu(app, &presentation)?;
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.ico"))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(format!("SoniMesh — {}", tray_status_text(&presentation)))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_autostart_args(&args) {
                let _ = show_main_window(app);
            }
        }))
        .manage(LifecycleState::default())
        .manage(TrayState::default())
        .manage(BluetoothReceiver::default())
        .on_menu_event(|app, event| {
            if event.id() == "tray_open" {
                let _ = show_main_window(app);
            } else if event.id() == "tray_settings" {
                if show_main_window(app).is_ok() {
                    let _ = app.emit("desktop-open-settings", ());
                }
            } else if event.id() == "tray_exit" {
                request_app_exit(app);
            }
        })
        .on_tray_icon_event(|app, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let _ = show_main_window(app);
            }
            _ => {}
        })
        .setup(|app| {
            let selection_path = app.path().app_config_dir()?.join("output-selection.json");
            let preferred_output_id = load_selected_output(&selection_path);
            app.manage(Mutex::new(ShellState {
                output: CpalOutput::new(),
                lab: Lab::default(),
                output_inventory: OutputInventory::default(),
                preferred_output_id,
                selected_output_id: None,
                selection_path,
                test_tone_running: Arc::new(AtomicBool::new(false)),
            }));
            setup_tray(app.handle())?;
            if !startup_should_hide(
                std::env::args().any(|argument| argument == "--autostart"),
                true,
            ) {
                show_main_window(app.handle())?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            desktop_window_start_drag,
            desktop_window_hide,
            desktop_snapshot,
            desktop_open_sound_settings,
            desktop_select_output,
            desktop_refresh_output_devices,
            desktop_test_output,
            desktop_lab_start,
            desktop_lab_stop,
            desktop_lab_control,
            desktop_lab_switch_output,
            desktop_lab_hosts,
            bluetooth_receiver::desktop_bluetooth_settings,
            bluetooth_receiver::desktop_bluetooth_candidates,
            bluetooth_receiver::desktop_bluetooth_connect,
            bluetooth_receiver::desktop_bluetooth_status,
            bluetooth_receiver::desktop_bluetooth_retry,
            bluetooth_receiver::desktop_bluetooth_disconnect
        ])
        .build(tauri::generate_context!())
        .expect("failed to build SoniMesh desktop shell")
        .run(|app, event| match event {
            tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } if label == MAIN_WINDOW_LABEL => {
                if close_request_hides_window(
                    app.state::<LifecycleState>()
                        .exiting
                        .load(Ordering::Acquire),
                ) {
                    api.prevent_close();
                    let _ = hide_main_window(app);
                }
            }
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit => {
                cleanup_runtime(app);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::{
        DesktopCapabilities, DesktopSnapshot, OutputDevice, OutputInventory, OutputTestTone,
        begin_cleanup, close_request_hides_window, is_autostart_args, load_selected_output,
        persist_output_preference, refresh_output_selection, resolve_output_selection,
        save_selected_output, select_available_output, startup_should_hide, usable_lab_addresses,
        validate_lab_output_id,
    };
    use sonimesh_paired_lab_control::LabSnapshot;
    use sonimesh_platform::RenderSource;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn autostart_arguments_are_exact_and_order_independent() {
        assert!(is_autostart_args(&[
            "sonimesh.exe".into(),
            "--autostart".into()
        ]));
        assert!(is_autostart_args(&[
            "--autostart".into(),
            "--another-argument".into()
        ]));
        assert!(!is_autostart_args(&["sonimesh.exe".into()]));
        assert!(!is_autostart_args(&["--autostart=false".into()]));
    }

    #[test]
    fn startup_hides_only_for_enabled_autostart_and_hidden_preference() {
        assert!(startup_should_hide(true, true));
        assert!(!startup_should_hide(true, false));
        assert!(!startup_should_hide(false, true));
        assert!(!startup_should_hide(false, false));
    }

    #[test]
    fn ordinary_window_close_hides_without_starting_exit_cleanup() {
        assert!(close_request_hides_window(false));
        assert!(!close_request_hides_window(true));
    }

    #[test]
    fn explicit_exit_cleanup_runs_at_most_once() {
        let cleanup_started = AtomicBool::new(false);

        assert!(begin_cleanup(&cleanup_started));
        assert!(!begin_cleanup(&cleanup_started));
    }

    #[test]
    fn output_inventory_is_cached_until_explicitly_refreshed() {
        let mut inventory = OutputInventory::default();
        let mut probes = 0;
        let devices = vec![OutputDevice {
            id: "device-a".into(),
            label: "Speakers".into(),
            sample_rate_hz: 48_000,
            channels: 2,
            is_default: true,
        }];

        inventory
            .ensure_initialized(|| {
                probes += 1;
                Ok(devices.clone())
            })
            .unwrap();
        inventory
            .ensure_initialized(|| {
                probes += 1;
                Ok(Vec::new())
            })
            .unwrap();
        assert_eq!(probes, 1);
        assert_eq!(inventory.devices.len(), 1);

        inventory
            .refresh(|| {
                probes += 1;
                Ok(Vec::new())
            })
            .unwrap();
        assert_eq!(probes, 2);
        assert!(inventory.devices.is_empty());
    }

    #[test]
    fn failed_initial_inventory_probe_waits_for_an_explicit_retry() {
        let mut inventory = OutputInventory::default();
        let mut probes = 0;

        assert!(
            inventory
                .ensure_initialized(|| {
                    probes += 1;
                    Err("backend unavailable".into())
                })
                .is_err()
        );
        let error = inventory
            .ensure_initialized(|| {
                probes += 1;
                Ok(Vec::new())
            })
            .unwrap_err();
        assert_eq!(error, "backend unavailable");
        assert_eq!(probes, 1);

        assert!(
            inventory
                .refresh(|| Err("still unavailable".into()))
                .is_err()
        );
        assert_eq!(
            inventory
                .ensure_initialized(|| panic!("unexpected probe"))
                .unwrap_err(),
            "backend unavailable"
        );

        inventory
            .refresh(|| {
                probes += 1;
                Ok(Vec::new())
            })
            .unwrap();
        assert_eq!(probes, 2);
        inventory
            .ensure_initialized(|| panic!("already initialized"))
            .unwrap();
    }

    #[test]
    fn output_selection_preference_persists_and_ignores_invalid_data() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "sonimesh-output-selection-{}-{unique}",
            std::process::id()
        ));
        let path = directory.join("output-selection.json");

        save_selected_output(&path, "device-a").unwrap();
        assert_eq!(load_selected_output(&path).as_deref(), Some("device-a"));

        assert_eq!(persist_output_preference(&path, None, &[]).unwrap(), None);
        assert_eq!(load_selected_output(&path), None);
        assert_eq!(persist_output_preference(&path, None, &[]).unwrap(), None);

        let devices = [OutputDevice {
            id: "fallback".into(),
            label: "Speakers".into(),
            sample_rate_hz: 48_000,
            channels: 2,
            is_default: true,
        }];
        assert_eq!(
            persist_output_preference(&path, Some("fallback"), &devices).unwrap(),
            Some("fallback".into())
        );
        assert!(persist_output_preference(&path, Some("missing"), &devices).is_err());
        assert_eq!(load_selected_output(&path).as_deref(), Some("fallback"));

        std::fs::write(&path, b"{").unwrap();
        assert_eq!(load_selected_output(&path), None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn output_selection_requires_an_id_from_the_current_inventory() {
        let devices = vec![OutputDevice {
            id: "device-a".into(),
            label: "Speakers".into(),
            sample_rate_hz: 48_000,
            channels: 2,
            is_default: true,
        }];

        assert_eq!(
            select_available_output("device-a", &devices).unwrap(),
            "device-a"
        );
        assert!(select_available_output("removed-device", &devices).is_err());
    }

    #[test]
    fn lab_output_switch_accepts_current_devices_and_system_default_only() {
        let devices = vec![
            OutputDevice {
                id: "speaker".into(),
                label: "Speakers".into(),
                sample_rate_hz: 48_000,
                channels: 2,
                is_default: true,
            },
            OutputDevice {
                id: "headphones".into(),
                label: "Headphones".into(),
                sample_rate_hz: 48_000,
                channels: 2,
                is_default: false,
            },
        ];

        assert_eq!(
            validate_lab_output_id(Some("headphones"), &devices).unwrap(),
            Some("headphones".into())
        );
        assert_eq!(validate_lab_output_id(None, &devices).unwrap(), None);
        assert!(validate_lab_output_id(Some("removed"), &devices).is_err());
    }

    #[test]
    fn refreshing_inventory_falls_back_and_restores_preferred_output_when_it_returns() {
        let devices = vec![
            OutputDevice {
                id: "default-device".into(),
                label: "Speakers".into(),
                sample_rate_hz: 48_000,
                channels: 2,
                is_default: true,
            },
            OutputDevice {
                id: "other-device".into(),
                label: "Headphones".into(),
                sample_rate_hz: 48_000,
                channels: 2,
                is_default: false,
            },
        ];

        assert_eq!(
            resolve_output_selection(Some("removed-device"), &devices),
            (Some("default-device".into()), true)
        );
        assert_eq!(
            resolve_output_selection(Some("other-device"), &devices),
            (Some("other-device".into()), false)
        );
        assert_eq!(resolve_output_selection(None, &[]), (None, false));
        assert_eq!(
            resolve_output_selection(None, &devices),
            (Some("default-device".into()), false)
        );
        let mut changed_default = devices.clone();
        changed_default[0].is_default = false;
        changed_default[1].is_default = true;
        assert_eq!(
            resolve_output_selection(None, &changed_default),
            (Some("other-device".into()), false)
        );
        assert_eq!(
            resolve_output_selection(
                Some("removed-device"),
                &[
                    devices[0].clone(),
                    OutputDevice {
                        id: "removed-device".into(),
                        label: "Reconnected headphones".into(),
                        sample_rate_hz: 48_000,
                        channels: 2,
                        is_default: false,
                    },
                ],
            ),
            (Some("removed-device".into()), false)
        );
    }

    #[test]
    fn listener_start_uses_current_fallback_and_restores_preferred_endpoint() {
        let preferred = OutputDevice {
            id: "headphones".into(),
            label: "Headphones".into(),
            sample_rate_hz: 48_000,
            channels: 2,
            is_default: false,
        };
        let fallback = OutputDevice {
            id: "speakers".into(),
            label: "Speakers".into(),
            sample_rate_hz: 48_000,
            channels: 2,
            is_default: true,
        };
        let mut inventory = OutputInventory::default();

        assert_eq!(
            refresh_output_selection(Some("headphones"), &mut inventory, vec![fallback.clone()])
                .unwrap()
                .as_deref(),
            Some("speakers")
        );
        assert_eq!(
            refresh_output_selection(
                Some("headphones"),
                &mut inventory,
                vec![fallback, preferred],
            )
            .unwrap()
            .as_deref(),
            Some("headphones")
        );
    }

    #[test]
    fn output_test_tone_is_bounded_and_finishes_in_silence() {
        let completed = Arc::new(AtomicBool::new(false));
        let mut tone = OutputTestTone::new(48_000, 2, Arc::clone(&completed));
        let mut samples = vec![0.0; 48_000 * 2 * 2];

        tone.render(&mut samples);

        assert!(completed.load(Ordering::Acquire));
        assert!(samples.iter().all(|sample| sample.abs() <= 0.03));
        assert_eq!(samples[0], 0.0);
        assert!(
            samples[48_000 * 12 / 5..]
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }

    #[test]
    fn output_setup_snapshot_marks_unimplemented_receiver_controls_unavailable() {
        let capabilities = DesktopCapabilities {
            receiver: false,
            pairing: false,
            stream_controls: false,
            diagnostics: false,
            output_test: true,
            lab: true,
            bluetooth: cfg!(windows),
        };
        let encoded = serde_json::to_value(capabilities).unwrap();

        assert_eq!(encoded["receiver"], false);
        assert_eq!(encoded["pairing"], false);
        assert_eq!(encoded["streamControls"], false);
        assert_eq!(encoded["diagnostics"], false);
        assert_eq!(encoded["outputTest"], true);
        assert_eq!(encoded["lab"], true);
        assert_eq!(encoded["bluetooth"], cfg!(windows));
    }

    #[test]
    fn lab_host_candidates_are_filtered_sorted_and_deduplicated() {
        let candidates = usable_lab_addresses([
            "192.168.1.4".parse().unwrap(),
            "127.0.0.1".parse().unwrap(),
            "10.0.0.2".parse().unwrap(),
            "0.0.0.0".parse().unwrap(),
            "224.0.0.1".parse().unwrap(),
            "255.255.255.255".parse().unwrap(),
            "192.168.1.4".parse().unwrap(),
        ]);
        assert_eq!(candidates, ["10.0.0.2", "192.168.1.4"]);
    }

    #[cfg(windows)]
    #[test]
    fn windows_lab_host_command_returns_usable_sorted_addresses() {
        let addresses = super::desktop_lab_hosts().unwrap();
        let parsed = addresses
            .iter()
            .map(|address| address.parse::<std::net::Ipv4Addr>().unwrap())
            .collect::<Vec<_>>();
        assert!(parsed.iter().all(|address| {
            !address.is_unspecified()
                && !address.is_loopback()
                && !address.is_multicast()
                && !address.is_broadcast()
        }));
        assert!(parsed.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn snapshot_contract_uses_frontend_camel_case_names() {
        let snapshot = DesktopSnapshot {
            session: "idle",
            output_devices: Vec::new(),
            selected_output_id: None,
            gain: 1.0,
            muted: false,
            output: super::OutputState {
                selection_retained: false,
                selection_fallback: false,
                follows_system_default: true,
                stream_active: false,
                fault_reported: false,
                health: "healthy",
            },
            pairing: super::PairingState {
                state: "inactive",
                expires_in_seconds: None,
            },
            reconnect_remaining_ms: None,
            metrics: super::StreamMetrics::empty(),
            replies: Vec::new(),
            diagnostic_exports: Vec::new(),
            capabilities: DesktopCapabilities {
                receiver: false,
                pairing: false,
                stream_controls: false,
                diagnostics: false,
                output_test: true,
                lab: true,
                bluetooth: cfg!(windows),
            },
            preview_adapter: false,
            lab: LabSnapshot::default(),
        };
        let encoded = serde_json::to_value(snapshot).unwrap();

        assert_eq!(encoded["outputDevices"].as_array().unwrap().len(), 0);
        assert_eq!(encoded["selectedOutputId"], serde_json::Value::Null);
        assert_eq!(encoded["output"]["selectionFallback"], false);
        assert_eq!(encoded["output"]["followsSystemDefault"], true);
        assert_eq!(encoded["previewAdapter"], false);
        assert!(encoded.get("output_devices").is_none());
        assert_eq!(encoded["metrics"]["authenticatedPackets"], "0");
    }
}
