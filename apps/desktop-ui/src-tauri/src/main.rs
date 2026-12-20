#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod bluetooth_receiver;

use bluetooth_receiver::BluetoothReceiver;
use sonimesh_platform::bluetooth::PlaybackState;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, TryLockError,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use std::{collections::HashMap, io::Write};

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
use tauri_plugin_autostart::ManagerExt;

const AUTOSTART_ARG: &str = "--autostart";
const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ID: &str = "sonimesh-tray";
const DESKTOP_PREFERENCES_FILE: &str = "desktop-preferences.json";
const DESKTOP_PREFERENCES_SCHEMA_VERSION: u32 = 1;
const WINDOW_PLACEMENT_FILE: &str = "desktop-window.json";
const WINDOW_PLACEMENT_SCHEMA_VERSION: u32 = 1;
const MIN_WINDOW_WIDTH: u32 = 380;
const MIN_WINDOW_HEIGHT: u32 = 420;
const TITLE_STRIP_HEIGHT: i64 = 48;
const MIN_VISIBLE_TITLE_WIDTH: i64 = 64;
const MIN_VISIBLE_TITLE_HEIGHT: i64 = 16;
const EXIT_CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const EXIT_TOTAL_CLEANUP_TIMEOUT: Duration = Duration::from_secs(7);
const TRAY_STATUS_ID: &str = "tray_status";
const TRAY_OPEN_ID: &str = "tray_open";
const TRAY_TOGGLE_MUTE_ID: &str = "tray_toggle_mute";
const TRAY_STOP_ID: &str = "tray_stop";
const TRAY_SOUND_SETTINGS_ID: &str = "tray_sound_settings";
const TRAY_SETTINGS_ID: &str = "tray_settings";
const TRAY_EXIT_ID: &str = "tray_exit";

struct ShellState {
    output: CpalOutput,
    lab: Lab,
    output_inventory: OutputInventory,
    preferred_output_id: Option<String>,
    selected_output_id: Option<String>,
    selection_path: PathBuf,
    test_tone_running: Arc<AtomicBool>,
}

struct LabStartOptions {
    host: String,
    startup_buffer_ms: u16,
    adaptive: bool,
    media_port: u16,
    control_port: u16,
    initial_volume: u8,
}

#[derive(Default)]
struct LifecycleState {
    exiting: AtomicBool,
}

#[derive(Default)]
struct OpenSettingsRequest {
    pending: AtomicBool,
}

impl OpenSettingsRequest {
    fn request(&self) {
        self.pending.store(true, Ordering::Release);
    }

    fn take(&self) -> bool {
        self.pending.swap(false, Ordering::AcqRel)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayStatus {
    Waiting,
    Connected,
    Stopped,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TraySource {
    #[default]
    None,
    LocalNetwork,
    Bluetooth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrayLabels {
    waiting: String,
    connected: String,
    stopped: String,
    error: String,
    open: String,
    mute: String,
    unmute: String,
    stop_receiving: String,
    sound_settings: String,
    settings: String,
    exit: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        tray_labels("en")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrayPresentation {
    labels: TrayLabels,
    status: TrayStatus,
    source: TraySource,
    muted: Option<bool>,
}

impl Default for TrayPresentation {
    fn default() -> Self {
        Self {
            labels: TrayLabels::default(),
            status: TrayStatus::Stopped,
            source: TraySource::None,
            muted: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TrayMenuEntry {
    Status(String),
    Command { id: &'static str, label: String },
    Separator,
}

struct TrayState {
    presentation: Mutex<TrayPresentation>,
    action_error_until: Mutex<Option<Instant>>,
    apply_lock: Mutex<()>,
}

impl Default for TrayState {
    fn default() -> Self {
        Self {
            presentation: Mutex::new(TrayPresentation::default()),
            action_error_until: Mutex::new(None),
            apply_lock: Mutex::new(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DesktopPreferences {
    schema_version: u32,
    hide_on_autostart: bool,
    tray_locale: String,
}

impl Default for DesktopPreferences {
    fn default() -> Self {
        Self {
            schema_version: DESKTOP_PREFERENCES_SCHEMA_VERSION,
            hide_on_autostart: true,
            tray_locale: "en".into(),
        }
    }
}

struct DesktopPreferencesState {
    path: PathBuf,
    preferences: Mutex<DesktopPreferences>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WindowPlacement {
    schema_version: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl WindowPlacement {
    fn is_valid(&self) -> bool {
        self.schema_version == WINDOW_PLACEMENT_SCHEMA_VERSION
            && self.width >= MIN_WINDOW_WIDTH
            && self.height >= MIN_WINDOW_HEIGHT
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScreenRect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

struct WindowPlacementState {
    path: PathBuf,
    pending: Mutex<Option<WindowPlacement>>,
}

struct StartupContext {
    from_autostart: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AutostartStatus {
    enabled: bool,
    registered: bool,
    user_disabled: bool,
    command_matches: bool,
    state_valid: bool,
}

impl AutostartStatus {
    #[cfg(windows)]
    fn off() -> Self {
        Self {
            state_valid: true,
            ..Self::default()
        }
    }

    #[cfg(not(windows))]
    fn from_platform_enabled(enabled: bool) -> Self {
        Self {
            enabled,
            registered: enabled,
            command_matches: enabled,
            state_valid: true,
            ..Self::default()
        }
    }

    fn unverified() -> Self {
        Self::default()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartupContextView {
    from_autostart: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopSettingsView {
    autostart_enabled: bool,
    autostart_registered: bool,
    autostart_user_disabled: bool,
    autostart_command_matches: bool,
    autostart_state_valid: bool,
    hide_on_autostart: bool,
    tray_locale: String,
    app_version: &'static str,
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

fn normalize_tray_locale(locale: &str) -> String {
    match locale {
        "zh-Hans" | "zh-Hant" | "ja" | "ko" | "es" | "pt-BR" => locale.to_owned(),
        _ => "en".to_owned(),
    }
}

fn load_desktop_preferences(path: &Path) -> DesktopPreferences {
    let Ok(bytes) = fs::read(path) else {
        return DesktopPreferences::default();
    };
    let Ok(mut preferences) = serde_json::from_slice::<DesktopPreferences>(&bytes) else {
        return DesktopPreferences::default();
    };
    if preferences.schema_version != DESKTOP_PREFERENCES_SCHEMA_VERSION {
        return DesktopPreferences::default();
    }
    preferences.tray_locale = normalize_tray_locale(&preferences.tray_locale);
    preferences
}

fn save_desktop_preferences(path: &Path, preferences: &DesktopPreferences) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "The desktop settings path is invalid.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create desktop settings: {error}"))?;
    let bytes = serde_json::to_vec_pretty(preferences)
        .map_err(|error| format!("Could not encode desktop settings: {error}"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not prepare desktop settings: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file_mut().sync_all())
        .map_err(|error| format!("Could not write desktop settings: {error}"))?;
    temporary
        .persist(path)
        .map(|_| ())
        .map_err(|error| format!("Could not replace desktop settings: {}", error.error))
}

fn load_window_placement(path: &Path) -> Option<WindowPlacement> {
    let bytes = fs::read(path).ok()?;
    let placement = serde_json::from_slice::<WindowPlacement>(&bytes).ok()?;
    placement.is_valid().then_some(placement)
}

fn save_window_placement(path: &Path, placement: &WindowPlacement) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "The window placement path is invalid.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create window placement settings: {error}"))?;
    let bytes = serde_json::to_vec_pretty(placement)
        .map_err(|error| format!("Could not encode window placement settings: {error}"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not prepare window placement settings: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file_mut().sync_all())
        .map_err(|error| format!("Could not write window placement settings: {error}"))?;
    temporary.persist(path).map(|_| ()).map_err(|error| {
        format!(
            "Could not replace window placement settings: {}",
            error.error
        )
    })
}

fn placement_visible_on_monitors(placement: &WindowPlacement, monitors: &[ScreenRect]) -> bool {
    let left = i64::from(placement.x);
    let top = i64::from(placement.y);
    let right = left + i64::from(placement.width);
    let bottom = top + i64::from(placement.height).min(TITLE_STRIP_HEIGHT);
    monitors.iter().any(|monitor| {
        let monitor_left = i64::from(monitor.x);
        let monitor_top = i64::from(monitor.y);
        let monitor_right = monitor_left + i64::from(monitor.width);
        let monitor_bottom = monitor_top + i64::from(monitor.height);
        let overlap_width = right.min(monitor_right) - left.max(monitor_left);
        let overlap_height = bottom.min(monitor_bottom) - top.max(monitor_top);
        overlap_width >= MIN_VISIBLE_TITLE_WIDTH && overlap_height >= MIN_VISIBLE_TITLE_HEIGHT
    })
}

fn catalog_for_locale(locale: &str) -> Option<&'static str> {
    match locale {
        "zh-Hans" => Some(include_str!("../../src/locales/zh-Hans.json")),
        "zh-Hant" => Some(include_str!("../../src/locales/zh-Hant.json")),
        "ja" => Some(include_str!("../../src/locales/ja.json")),
        "ko" => Some(include_str!("../../src/locales/ko.json")),
        "es" => Some(include_str!("../../src/locales/es.json")),
        "pt-BR" => Some(include_str!("../../src/locales/pt-BR.json")),
        _ => None,
    }
}

fn tray_labels(locale: &str) -> TrayLabels {
    let values = catalog_for_locale(locale)
        .and_then(|catalog| serde_json::from_str::<HashMap<String, String>>(catalog).ok())
        .unwrap_or_default();
    let label = |key: &str, fallback: &str| {
        values
            .get(key)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    };
    TrayLabels {
        waiting: label("Waiting for phone", "Waiting for phone"),
        connected: label("Connected", "Connected"),
        stopped: label("Stopped", "Stopped"),
        error: label("Operation failed", "Operation failed"),
        open: label("Open SoniMesh", "Open SoniMesh"),
        mute: label("Mute", "Mute"),
        unmute: label("Unmute", "Unmute"),
        stop_receiving: label("Stop receiving", "Stop receiving"),
        sound_settings: label("Open Windows sound settings", "Open Windows sound settings"),
        settings: label("Settings…", "Settings…"),
        exit: label("Exit SoniMesh", "Exit SoniMesh"),
    }
}

fn desktop_settings_view(
    preferences: &DesktopPreferences,
    autostart: AutostartStatus,
) -> DesktopSettingsView {
    DesktopSettingsView {
        autostart_enabled: autostart.enabled,
        autostart_registered: autostart.registered,
        autostart_user_disabled: autostart.user_disabled,
        autostart_command_matches: autostart.command_matches,
        autostart_state_valid: autostart.state_valid,
        hide_on_autostart: preferences.hide_on_autostart,
        tray_locale: preferences.tray_locale.clone(),
        app_version: env!("CARGO_PKG_VERSION"),
    }
}

fn current_desktop_preferences(
    state: &DesktopPreferencesState,
) -> Result<DesktopPreferences, String> {
    state
        .preferences
        .lock()
        .map(|preferences| preferences.clone())
        .map_err(|_| "Desktop settings are unavailable.".to_owned())
}

fn replace_desktop_preferences(
    state: &DesktopPreferencesState,
    update: impl FnOnce(&mut DesktopPreferences),
) -> Result<DesktopPreferences, String> {
    let mut preferences = state
        .preferences
        .lock()
        .map_err(|_| "Desktop settings are unavailable.".to_owned())?;
    let mut next = preferences.clone();
    update(&mut next);
    save_desktop_preferences(&state.path, &next)?;
    *preferences = next.clone();
    Ok(next)
}

#[tauri::command]
fn desktop_startup_context(context: tauri::State<'_, StartupContext>) -> StartupContextView {
    StartupContextView {
        from_autostart: context.from_autostart,
    }
}

#[tauri::command]
fn desktop_get_settings(
    app: AppHandle,
    state: tauri::State<'_, DesktopPreferencesState>,
) -> Result<DesktopSettingsView, String> {
    let autostart = query_autostart_status(&app).unwrap_or_else(|error| {
        eprintln!("Could not verify the SoniMesh startup setting: {error}");
        AutostartStatus::unverified()
    });
    Ok(desktop_settings_view(
        &current_desktop_preferences(&state)?,
        autostart,
    ))
}

#[tauri::command]
fn desktop_set_autostart(
    app: AppHandle,
    state: tauri::State<'_, DesktopPreferencesState>,
    enabled: bool,
) -> Result<DesktopSettingsView, String> {
    let preferences = current_desktop_preferences(&state)?;
    let autostart = set_autostart(&app, enabled)?;
    Ok(desktop_settings_view(&preferences, autostart))
}

#[tauri::command]
fn desktop_set_hide_on_autostart(
    app: AppHandle,
    state: tauri::State<'_, DesktopPreferencesState>,
    enabled: bool,
) -> Result<DesktopSettingsView, String> {
    let autostart = query_autostart_status(&app).unwrap_or_else(|error| {
        eprintln!("Could not verify the SoniMesh startup setting: {error}");
        AutostartStatus::unverified()
    });
    let preferences = replace_desktop_preferences(&state, |preferences| {
        preferences.hide_on_autostart = enabled;
    })?;
    Ok(desktop_settings_view(&preferences, autostart))
}

#[tauri::command]
fn desktop_sync_tray_locale(
    app: AppHandle,
    state: tauri::State<'_, DesktopPreferencesState>,
    locale: String,
) -> Result<(), String> {
    let preferences = replace_desktop_preferences(&state, |preferences| {
        preferences.tray_locale = normalize_tray_locale(&locale);
    })?;
    let labels = tray_labels(&preferences.tray_locale);
    let next = {
        let tray_state = app.state::<TrayState>();
        let presentation = tray_state
            .presentation
            .lock()
            .map_err(|_| "Tray state is unavailable.".to_owned())?;
        if presentation.labels == labels {
            return Ok(());
        }
        TrayPresentation {
            labels,
            ..presentation.clone()
        }
    };
    apply_tray_presentation(&app, next, true)
}

#[tauri::command]
fn desktop_take_pending_open_settings(request: tauri::State<'_, OpenSettingsRequest>) -> bool {
    request.take()
}

#[tauri::command]
fn desktop_open_startup_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:startupapps")
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Windows startup settings are available on Windows.".into())
    }
}

// Polled once per second by the UI. Keep child-process and device inspection
// off the IPC thread so native window movement stays responsive.
#[tauri::command(async)]
fn desktop_snapshot(state: tauri::State<'_, Mutex<ShellState>>) -> Result<DesktopSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    DesktopSnapshot::from_state(&mut state)
}

#[tauri::command]
fn desktop_open_sound_settings() -> Result<(), String> {
    open_windows_sound_settings()
}

fn open_windows_sound_settings() -> Result<(), String> {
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

#[cfg(windows)]
const AUTOSTART_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const AUTOSTART_APPROVAL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(windows)]
const AUTOSTART_VALUE_NAME: &str = "SoniMesh";

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq)]
enum AutostartValue {
    Missing,
    Present {
        value_type: winreg::enums::RegType,
        bytes: Vec<u8>,
    },
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq)]
struct AutostartSnapshot {
    run: AutostartValue,
    approval: AutostartValue,
}

#[cfg(windows)]
fn query_autostart_status(_app: &AppHandle) -> Result<AutostartStatus, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the SoniMesh executable: {error}"))?;
    let snapshot = read_autostart_snapshot()?;
    Ok(autostart_status_from_snapshot(
        &snapshot,
        &autostart_command(&executable),
    ))
}

#[cfg(not(windows))]
fn query_autostart_status(app: &AppHandle) -> Result<AutostartStatus, String> {
    app.autolaunch()
        .is_enabled()
        .map(AutostartStatus::from_platform_enabled)
        .map_err(|error| format!("Could not read the desktop startup setting: {error}"))
}

#[cfg(windows)]
fn read_autostart_snapshot() -> Result<AutostartSnapshot, String> {
    Ok(AutostartSnapshot {
        run: read_autostart_value(AUTOSTART_RUN_KEY)?,
        approval: read_autostart_value(AUTOSTART_APPROVAL_KEY)?,
    })
}

#[cfg(windows)]
fn read_autostart_value(key_path: &str) -> Result<AutostartValue, String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match current_user.open_subkey(key_path) {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AutostartValue::Missing);
        }
        Err(error) => {
            return Err(format!(
                "Could not open the Windows startup entry {key_path}: {error}"
            ));
        }
    };
    match key.get_raw_value(AUTOSTART_VALUE_NAME) {
        Ok(value) => Ok(AutostartValue::Present {
            value_type: value.vtype,
            bytes: value.bytes,
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AutostartValue::Missing),
        Err(error) => Err(format!(
            "Could not read the Windows startup entry {key_path}: {error}"
        )),
    }
}

#[cfg(windows)]
fn autostart_status_from_snapshot(
    snapshot: &AutostartSnapshot,
    expected_command: &str,
) -> AutostartStatus {
    use winreg::enums::{REG_BINARY, REG_SZ};

    let (registered, command_matches, run_valid) = match &snapshot.run {
        AutostartValue::Missing => (false, false, true),
        AutostartValue::Present { value_type, bytes } if *value_type == REG_SZ => {
            match decode_registry_string(bytes) {
                Some(command) => (true, command == expected_command, true),
                None => (true, false, false),
            }
        }
        AutostartValue::Present { .. } => (true, false, false),
    };
    if !registered {
        return AutostartStatus::off();
    }

    let (user_disabled, approval_valid) = match &snapshot.approval {
        AutostartValue::Missing => (false, true),
        AutostartValue::Present { value_type, bytes } if *value_type == REG_BINARY => {
            match startup_approval_disabled(bytes) {
                Some(disabled) => (disabled, true),
                None => (false, false),
            }
        }
        AutostartValue::Present { .. } => (false, false),
    };
    let state_valid = run_valid && approval_valid;
    AutostartStatus {
        enabled: command_matches && state_valid && !user_disabled,
        registered,
        user_disabled,
        command_matches,
        state_valid,
    }
}

#[cfg(windows)]
fn startup_approval_disabled(bytes: &[u8]) -> Option<bool> {
    let status = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
    match status {
        2 => Some(false),
        3 => Some(true),
        _ => None,
    }
}

#[cfg(windows)]
fn decode_registry_string(bytes: &[u8]) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut units = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect::<Vec<_>>();
    if units.last() == Some(&0) {
        units.pop();
    }
    if units.is_empty() || units.contains(&0) {
        return None;
    }
    String::from_utf16(&units).ok()
}

#[cfg(not(windows))]
fn set_autostart(app: &AppHandle, enabled: bool) -> Result<AutostartStatus, String> {
    let previous = query_autostart_status(app)?.enabled;
    update_autostart_state(previous, enabled, |requested| {
        transition_autostart(app, requested)
    })?;
    query_autostart_status(app)
}

#[cfg(windows)]
fn set_autostart(app: &AppHandle, enabled: bool) -> Result<AutostartStatus, String> {
    commit_autostart_change(
        read_autostart_snapshot(),
        || {
            transition_autostart(app, enabled)?;
            let observed = query_autostart_status(app)?;
            verify_requested_autostart_state(&observed, enabled)?;
            Ok(observed)
        },
        restore_autostart_snapshot,
    )
}

#[cfg(any(not(windows), test))]
fn update_autostart_state(
    previous: bool,
    requested: bool,
    mut transition: impl FnMut(bool) -> Result<(), String>,
) -> Result<bool, String> {
    match transition(requested) {
        Ok(()) => Ok(requested),
        Err(error) => match transition(previous) {
            Ok(()) => Err(error),
            Err(restore_error) => Err(format!(
                "{error} The previous startup setting could not be restored: {restore_error}"
            )),
        },
    }
}

#[cfg(windows)]
fn commit_autostart_change(
    snapshot: Result<AutostartSnapshot, String>,
    mutation: impl FnOnce() -> Result<AutostartStatus, String>,
    mut restore: impl FnMut(&AutostartSnapshot) -> Result<(), String>,
) -> Result<AutostartStatus, String> {
    let snapshot = snapshot?;
    match mutation() {
        Ok(status) => Ok(status),
        Err(error) => match restore(&snapshot) {
            Ok(()) => Err(error),
            Err(restore_error) => Err(format!(
                "{error} The previous Windows startup state could not be restored: {restore_error}"
            )),
        },
    }
}

#[cfg(windows)]
fn verify_requested_autostart_state(
    status: &AutostartStatus,
    requested: bool,
) -> Result<(), String> {
    if requested {
        if status.enabled {
            return Ok(());
        }
        return Err(
            "Windows did not keep the SoniMesh startup setting enabled at the current executable path."
                .into(),
        );
    }
    if status.registered {
        return Err("Windows still reports a SoniMesh startup entry.".into());
    }
    Ok(())
}

fn transition_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    if enabled {
        app.autolaunch()
            .enable()
            .map_err(|error| format!("Could not enable startup: {error}"))?;
        repair_autostart_command()
    } else {
        app.autolaunch()
            .disable()
            .map_err(|error| format!("Could not disable startup: {error}"))
    }
}

#[cfg(windows)]
fn restore_autostart_snapshot(snapshot: &AutostartSnapshot) -> Result<(), String> {
    restore_autostart_snapshot_with(snapshot, |key_path, value_name, value| {
        restore_autostart_value(key_path, value_name, value)
    })
}

#[cfg(windows)]
fn restore_autostart_snapshot_with(
    snapshot: &AutostartSnapshot,
    mut restore: impl FnMut(&str, &str, &AutostartValue) -> Result<(), String>,
) -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(error) = restore(AUTOSTART_RUN_KEY, AUTOSTART_VALUE_NAME, &snapshot.run) {
        errors.push(format!("Run value: {error}"));
    }
    if let Err(error) = restore(
        AUTOSTART_APPROVAL_KEY,
        AUTOSTART_VALUE_NAME,
        &snapshot.approval,
    ) {
        errors.push(format!("StartupApproved value: {error}"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(windows)]
fn restore_autostart_value(
    key_path: &str,
    value_name: &str,
    value: &AutostartValue,
) -> Result<(), String> {
    use winreg::{
        RegKey, RegValue,
        enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
    };

    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match current_user.open_subkey_with_flags(key_path, KEY_SET_VALUE) {
        Ok(key) => key,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && matches!(value, AutostartValue::Missing) =>
        {
            return Ok(());
        }
        Err(error) => {
            return Err(format!(
                "Could not open the Windows startup entry {key_path} for restore: {error}"
            ));
        }
    };
    match value {
        AutostartValue::Missing => match key.delete_value(value_name) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "Could not remove the Windows startup entry {key_path}: {error}"
            )),
        },
        AutostartValue::Present { value_type, bytes } => key
            .set_raw_value(
                value_name,
                &RegValue {
                    vtype: value_type.clone(),
                    bytes: bytes.clone(),
                },
            )
            .map_err(|error| {
                format!("Could not restore the Windows startup entry {key_path}: {error}")
            }),
    }
}

#[cfg(any(windows, test))]
fn autostart_command(executable: &Path) -> String {
    format!("\"{}\" {AUTOSTART_ARG}", executable.display())
}

#[cfg(windows)]
fn repair_autostart_command() -> Result<(), String> {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
    };

    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the SoniMesh executable: {error}"))?;
    let command = autostart_command(&executable);
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let run = current_user
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )
        .map_err(|error| format!("Could not open the Windows startup registry key: {error}"))?;
    run.set_value("SoniMesh", &command)
        .map_err(|error| format!("Could not save the SoniMesh startup command: {error}"))
}

#[cfg(not(windows))]
fn repair_autostart_command() -> Result<(), String> {
    Ok(())
}

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
fn desktop_lab_start(
    app: AppHandle,
    host: String,
    startup_buffer_ms: u16,
    adaptive: bool,
    media_port: u16,
    control_port: u16,
    initial_volume: u8,
) -> Result<LabSnapshot, String> {
    let result = start_lab_receiver(
        &app,
        LabStartOptions {
            host,
            startup_buffer_ms,
            adaptive,
            media_port,
            control_port,
            initial_volume,
        },
    );
    if result.is_ok() {
        clear_tray_action_error(&app);
    } else {
        mark_tray_action_failed(&app);
    }
    result
}

fn start_lab_receiver(app: &AppHandle, options: LabStartOptions) -> Result<LabSnapshot, String> {
    let bluetooth = app.state::<BluetoothReceiver>();
    let _bluetooth_idle = bluetooth.idle_guard()?;
    let state = app.state::<Mutex<ShellState>>();
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    let devices = probe_output_devices(&state.output)?;
    if devices.is_empty() {
        return Err("No output devices found. Connect an output device, then try again.".into());
    }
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
            &options.host,
            output_id.as_deref(),
            options.startup_buffer_ms,
            options.adaptive,
            options.media_port,
            options.control_port,
            options.initial_volume,
        )
        .map_err(|error| error.to_owned())
}

#[tauri::command(async)]
fn desktop_lab_stop(
    app: AppHandle,
    state: tauri::State<'_, Mutex<ShellState>>,
) -> Result<LabSnapshot, String> {
    let mut state = state.lock().map_err(|_| "Desktop state is unavailable.")?;
    let snapshot = state.lab.stop();
    drop(state);
    clear_tray_action_error(&app);
    Ok(snapshot)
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

#[tauri::command(async)]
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

#[tauri::command(async)]
fn desktop_lab_hosts() -> Result<Vec<String>, String> {
    discover_lab_hosts()
}

fn discover_lab_hosts() -> Result<Vec<String>, String> {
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

fn select_autostart_lab_host(hosts: Vec<String>) -> Result<String, String> {
    hosts
        .into_iter()
        .next()
        .ok_or_else(|| "No usable local network address is available.".into())
}

fn start_autostart_receiver(app: &AppHandle) -> Result<LabSnapshot, String> {
    let result = discover_lab_hosts()
        .and_then(select_autostart_lab_host)
        .and_then(|host| {
            start_lab_receiver(
                app,
                LabStartOptions {
                    host,
                    startup_buffer_ms: 60,
                    adaptive: false,
                    media_port: 0,
                    control_port: 0,
                    initial_volume: 60,
                },
            )
        });
    if result.is_ok() {
        clear_tray_action_error(app);
    } else {
        mark_tray_action_failed(app);
    }
    result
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

fn restore_window_placement(app: &AppHandle, placement: &WindowPlacement) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return;
    };
    let _ = window.set_size(tauri::PhysicalSize::new(placement.width, placement.height));
    let monitors = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|monitor| ScreenRect {
            x: monitor.position().x,
            y: monitor.position().y,
            width: monitor.size().width,
            height: monitor.size().height,
        })
        .collect::<Vec<_>>();
    if placement_visible_on_monitors(placement, &monitors) {
        let _ = window.set_position(tauri::PhysicalPosition::new(placement.x, placement.y));
    } else {
        let _ = window.center();
    }
}

fn queue_window_placement_save(app: &AppHandle) {
    let Some(state) = app.try_state::<WindowPlacementState>() else {
        return;
    };
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return;
    };
    if window.is_minimized().unwrap_or(false) || window.is_maximized().unwrap_or(false) {
        return;
    }
    let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    let placement = WindowPlacement {
        schema_version: WINDOW_PLACEMENT_SCHEMA_VERSION,
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    };
    if !placement.is_valid() {
        return;
    }
    if let Ok(mut pending) = state.pending.lock() {
        *pending = Some(placement);
    }
}

fn flush_window_placement(app: &AppHandle) {
    let Some(state) = app.try_state::<WindowPlacementState>() else {
        return;
    };
    let pending = state
        .pending
        .lock()
        .ok()
        .and_then(|mut pending| pending.take());
    let Some(placement) = pending else {
        return;
    };
    if let Err(error) = save_window_placement(&state.path, &placement) {
        eprintln!("Could not save the SoniMesh window placement: {error}");
    }
}

fn is_autostart_args(args: &[String]) -> bool {
    args.iter().any(|argument| argument == "--autostart")
}

fn startup_should_hide(autostart: bool, hide_on_autostart: bool) -> bool {
    autostart && hide_on_autostart
}

fn startup_should_repair_autostart(
    autostart_registered: bool,
    from_autostart: bool,
    debug_build: bool,
) -> bool {
    autostart_registered && !from_autostart && !debug_build
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseRequestAction {
    HideToTray,
    IgnoreWhileExiting,
}

fn close_request_action(exiting: bool) -> CloseRequestAction {
    if exiting {
        CloseRequestAction::IgnoreWhileExiting
    } else {
        CloseRequestAction::HideToTray
    }
}

fn begin_exit(exiting: &AtomicBool) -> bool {
    !exiting.swap(true, Ordering::AcqRel)
}

fn exit_cleanup_diagnostic(cleaned: bool) -> Option<&'static str> {
    (!cleaned).then_some(
        "SoniMesh exit cleanup reached its bounded timeout; terminating with partial cleanup.",
    )
}

fn stop_shell_runtime_blocking(app: &AppHandle, timeout: Duration) -> bool {
    let Some(state) = app.try_state::<Mutex<ShellState>>() else {
        return true;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match state.try_lock() {
            Ok(mut state) => {
                state.lab.stop();
                state.output.stop();
                return true;
            }
            Err(TryLockError::Poisoned(poisoned)) => {
                let mut state = poisoned.into_inner();
                state.lab.stop();
                state.output.stop();
                return true;
            }
            Err(TryLockError::WouldBlock) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return false;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
        }
    }
}

fn cleanup_runtime_best_effort(app: &AppHandle) {
    let bluetooth = app.state::<BluetoothReceiver>();
    bluetooth.begin_shutdown();
    bluetooth.shutdown();
    if let Some(state) = app.try_state::<Mutex<ShellState>>() {
        match state.try_lock() {
            Ok(mut state) => {
                state.lab.stop();
                state.output.stop();
            }
            Err(TryLockError::Poisoned(poisoned)) => {
                let mut state = poisoned.into_inner();
                state.lab.stop();
                state.output.stop();
            }
            Err(TryLockError::WouldBlock) => {}
        }
    }
}

fn cleanup_runtime_best_effort_in_background(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || cleanup_runtime_best_effort(&app));
}

fn cleanup_runtime_for_exit(app: &AppHandle) -> bool {
    let bluetooth = app.state::<BluetoothReceiver>();
    bluetooth.begin_shutdown();
    let shell_stopped = stop_shell_runtime_blocking(app, EXIT_CLEANUP_TIMEOUT);
    let bluetooth_stopped = bluetooth.shutdown_blocking(EXIT_CLEANUP_TIMEOUT);
    shell_stopped && bluetooth_stopped
}

async fn await_exit_cleanup(
    cleanup: tauri::async_runtime::JoinHandle<bool>,
    timeout: Duration,
) -> bool {
    match tokio::time::timeout(timeout, cleanup).await {
        Ok(Ok(cleaned)) => cleaned,
        Ok(Err(_)) | Err(_) => false,
    }
}

fn request_app_exit(app: &AppHandle) {
    queue_window_placement_save(app);
    flush_window_placement(app);
    let lifecycle = app.state::<LifecycleState>();
    if !begin_exit(&lifecycle.exiting) {
        return;
    }

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let cleanup_app = app.clone();
        let cleanup =
            tauri::async_runtime::spawn_blocking(move || cleanup_runtime_for_exit(&cleanup_app));
        let cleaned = await_exit_cleanup(cleanup, EXIT_TOTAL_CLEANUP_TIMEOUT).await;
        if let Some(diagnostic) = exit_cleanup_diagnostic(cleaned) {
            eprintln!("{diagnostic}");
        }
        // Explicit exit is terminal: never leave a half-closed receiver and tray behind.
        app.exit(0);
    });
}

fn tray_status_text(presentation: &TrayPresentation) -> &str {
    match presentation.status {
        TrayStatus::Waiting => &presentation.labels.waiting,
        TrayStatus::Connected => &presentation.labels.connected,
        TrayStatus::Stopped => &presentation.labels.stopped,
        TrayStatus::Error => &presentation.labels.error,
    }
}

fn tray_tooltip(presentation: &TrayPresentation) -> String {
    format!("SoniMesh — {}", tray_status_text(presentation))
}

fn tray_mute_available(presentation: &TrayPresentation) -> bool {
    presentation.source == TraySource::LocalNetwork && presentation.muted.is_some()
}

fn tray_menu_entries(presentation: &TrayPresentation) -> Vec<TrayMenuEntry> {
    let command = |id: &'static str, label: &str| TrayMenuEntry::Command {
        id,
        label: label.to_owned(),
    };
    let mut items = vec![
        TrayMenuEntry::Status(format!("SoniMesh · {}", tray_status_text(presentation))),
        TrayMenuEntry::Separator,
        command(TRAY_OPEN_ID, &presentation.labels.open),
    ];
    if tray_mute_available(presentation) {
        items.push(command(
            TRAY_TOGGLE_MUTE_ID,
            if presentation.muted.unwrap_or(false) {
                &presentation.labels.unmute
            } else {
                &presentation.labels.mute
            },
        ));
    }
    if presentation.source != TraySource::None {
        items.push(command(TRAY_STOP_ID, &presentation.labels.stop_receiving));
    }
    if presentation.source == TraySource::Bluetooth {
        items.push(command(
            TRAY_SOUND_SETTINGS_ID,
            &presentation.labels.sound_settings,
        ));
    }
    items.push(command(TRAY_SETTINGS_ID, &presentation.labels.settings));
    items.push(TrayMenuEntry::Separator);
    items.push(command(TRAY_EXIT_ID, &presentation.labels.exit));
    items
}

enum BuiltTrayMenuItem {
    Item(MenuItem<tauri::Wry>),
    Separator(PredefinedMenuItem<tauri::Wry>),
}

impl BuiltTrayMenuItem {
    fn as_menu_item(&self) -> &dyn tauri::menu::IsMenuItem<tauri::Wry> {
        match self {
            Self::Item(item) => item,
            Self::Separator(item) => item,
        }
    }
}

fn build_tray_menu(
    app: &AppHandle,
    presentation: &TrayPresentation,
) -> tauri::Result<Menu<tauri::Wry>> {
    let built = tray_menu_entries(presentation)
        .into_iter()
        .map(|entry| match entry {
            TrayMenuEntry::Status(label) => {
                MenuItem::with_id(app, TRAY_STATUS_ID, label, false, None::<&str>)
                    .map(BuiltTrayMenuItem::Item)
            }
            TrayMenuEntry::Command { id, label } => {
                MenuItem::with_id(app, id, label, true, None::<&str>).map(BuiltTrayMenuItem::Item)
            }
            TrayMenuEntry::Separator => {
                PredefinedMenuItem::separator(app).map(BuiltTrayMenuItem::Separator)
            }
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let items = built
        .iter()
        .map(BuiltTrayMenuItem::as_menu_item)
        .collect::<Vec<_>>();
    Menu::with_items(app, &items)
}

fn tray_icon_asset(scale_factor: f64) -> &'static [u8] {
    let target_size = (16.0 * scale_factor.max(1.0)).round() as u32;
    match target_size {
        0..=16 => include_bytes!("../icons/tray-icon-16.png"),
        17..=20 => include_bytes!("../icons/tray-icon-20.png"),
        21..=24 => include_bytes!("../icons/tray-icon-24.png"),
        25..=28 => include_bytes!("../icons/tray-icon-28.png"),
        29..=32 => include_bytes!("../icons/tray-icon-32.png"),
        33..=40 => include_bytes!("../icons/tray-icon-40.png"),
        _ => include_bytes!("../icons/tray-icon-48.png"),
    }
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let presentation = app
        .state::<TrayState>()
        .presentation
        .lock()
        .map_err(|_| tauri::Error::Io(std::io::Error::other("tray state is unavailable")))?
        .clone();
    let menu = build_tray_menu(app, &presentation)?;
    let scale_factor = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .and_then(|window| window.primary_monitor().ok().flatten())
        .map_or(1.0, |monitor| monitor.scale_factor());
    // Tauri decodes an ICO to one bitmap, so use a simplified tray-specific
    // image at the nearest Windows icon size instead of scaling the full logo.
    let icon = tauri::image::Image::from_bytes(tray_icon_asset(scale_factor))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(tray_tooltip(&presentation))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .build(app)?;
    Ok(())
}

fn observed_tray_presentation(app: &AppHandle) -> Option<TrayPresentation> {
    let (labels, action_error) = app
        .try_state::<TrayState>()
        .map(|state| {
            let labels = state
                .presentation
                .try_lock()
                .ok()
                .map(|presentation| presentation.labels.clone())
                .unwrap_or_default();
            let mut action_error_until = state.action_error_until.try_lock().ok();
            let action_error = match action_error_until.as_deref_mut() {
                Some(until) => {
                    let active = tray_action_error_active(*until, Instant::now());
                    if !active {
                        *until = None;
                    }
                    active
                }
                None => false,
            };
            (labels, action_error)
        })
        .unwrap_or_default();
    let lab = app
        .try_state::<Mutex<ShellState>>()
        .and_then(|state| state.try_lock().ok().map(|mut state| state.lab.refresh()));
    let bluetooth = app
        .try_state::<BluetoothReceiver>()
        .and_then(|receiver| receiver.observed_status());

    let (mut status, source, muted) = match bluetooth {
        Some(PlaybackState::Open) => (TrayStatus::Connected, TraySource::Bluetooth, None),
        Some(PlaybackState::Waiting) => (TrayStatus::Waiting, TraySource::Bluetooth, None),
        Some(PlaybackState::Idle) | None => match lab {
            Some(lab) => local_network_tray_state(&lab),
            None => return None,
        },
    };
    if action_error {
        status = TrayStatus::Error;
    }

    Some(TrayPresentation {
        labels,
        status,
        source,
        muted,
    })
}

fn tray_action_error_active(until: Option<Instant>, now: Instant) -> bool {
    until.is_some_and(|until| now < until)
}

fn lab_status_is_error(status: &str) -> bool {
    let status = status.to_ascii_lowercase();
    ["error", "failed", "could not", "exited", "unavailable"]
        .iter()
        .any(|needle| status.contains(needle))
}

fn local_network_tray_state(lab: &LabSnapshot) -> (TrayStatus, TraySource, Option<bool>) {
    let source = if lab.running || lab.session_active {
        TraySource::LocalNetwork
    } else {
        TraySource::None
    };
    let muted = if lab.session_active { lab.muted } else { None };
    if lab_status_is_error(&lab.status) {
        (TrayStatus::Error, source, muted)
    } else if lab.session_active {
        (TrayStatus::Connected, TraySource::LocalNetwork, lab.muted)
    } else if lab.running {
        (TrayStatus::Waiting, TraySource::LocalNetwork, None)
    } else {
        (TrayStatus::Stopped, TraySource::None, None)
    }
}

fn refresh_tray(app: &AppHandle) {
    let Some(next) = observed_tray_presentation(app) else {
        return;
    };
    let _ = apply_tray_presentation(app, next, false);
}

fn apply_tray_presentation(
    app: &AppHandle,
    next: TrayPresentation,
    force: bool,
) -> Result<(), String> {
    let tray_state = app.state::<TrayState>();
    let _apply_guard = tray_state
        .apply_lock
        .lock()
        .map_err(|_| "Tray updates are unavailable.".to_owned())?;
    let changed = {
        let Ok(current) = tray_state.presentation.lock() else {
            return Err("Tray state is unavailable.".into());
        };
        force || *current != next
    };
    if !changed {
        return Ok(());
    }
    let menu = build_tray_menu(app, &next).map_err(|error| error.to_string())?;
    let tray = app
        .tray_by_id(TRAY_ID)
        .ok_or_else(|| "The tray icon is unavailable.".to_owned())?;
    tray.set_menu(Some(menu))
        .map_err(|error| error.to_string())?;
    tray.set_tooltip(Some(tray_tooltip(&next)))
        .map_err(|error| error.to_string())?;
    let mut current = tray_state
        .presentation
        .lock()
        .map_err(|_| "Tray state is unavailable.".to_owned())?;
    if force || *current != next {
        *current = next;
    }
    Ok(())
}

fn mark_tray_action_failed(app: &AppHandle) {
    let Some(tray_state) = app.try_state::<TrayState>() else {
        return;
    };
    let Ok(mut until) = tray_state.action_error_until.lock() else {
        return;
    };
    *until = Some(Instant::now() + Duration::from_secs(8));
    drop(until);
    refresh_tray(app);
}

fn clear_tray_action_error(app: &AppHandle) {
    let Some(tray_state) = app.try_state::<TrayState>() else {
        return;
    };
    let Ok(mut until) = tray_state.action_error_until.lock() else {
        return;
    };
    if until.take().is_none() {
        return;
    }
    drop(until);
    refresh_tray(app);
}

fn start_tray_updater(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        while !app
            .state::<LifecycleState>()
            .exiting
            .load(Ordering::Acquire)
        {
            refresh_tray(&app);
            flush_window_placement(&app);
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

fn toggle_tray_mute(app: &AppHandle) {
    let Some(state) = app.try_state::<Mutex<ShellState>>() else {
        return;
    };
    let mut state = match state.try_lock() {
        Ok(state) => state,
        Err(_) => {
            mark_tray_action_failed(app);
            return;
        }
    };
    let lab = state.lab.refresh();
    let Some(muted) = lab.muted.filter(|_| lab.session_active) else {
        return;
    };
    let result = state.lab.control(None, Some(!muted), None);
    drop(state);
    if result.is_err() {
        mark_tray_action_failed(app);
    } else {
        refresh_tray(app);
    }
}

fn stop_tray_reception(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut failed = app
            .state::<BluetoothReceiver>()
            .disconnect_reversible()
            .await
            .is_err();
        if let Some(state) = app.try_state::<Mutex<ShellState>>() {
            if let Ok(mut state) = state.lock() {
                let snapshot = state.lab.stop();
                failed |= lab_status_is_error(&snapshot.status);
            } else {
                failed = true;
            }
        } else {
            failed = true;
        }
        if failed {
            mark_tray_action_failed(&app);
        } else {
            clear_tray_action_error(&app);
        }
    });
}

fn request_open_settings(app: &AppHandle) {
    app.state::<OpenSettingsRequest>().request();
    if show_main_window(app).is_err() {
        let _ = app.state::<OpenSettingsRequest>().take();
        mark_tray_action_failed(app);
        return;
    }
    if app.emit("desktop-open-settings", ()).is_err() {
        mark_tray_action_failed(app);
    }
}

fn main() {
    let startup_context = StartupContext {
        from_autostart: is_autostart_args(&std::env::args().collect::<Vec<_>>()),
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_autostart_args(&args) && show_main_window(app).is_err() {
                mark_tray_action_failed(app);
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("SoniMesh")
                .arg(AUTOSTART_ARG)
                .build(),
        )
        .manage(LifecycleState::default())
        .manage(OpenSettingsRequest::default())
        .manage(startup_context)
        .manage(BluetoothReceiver::default())
        .on_menu_event(|app, event| {
            if event.id() == TRAY_OPEN_ID {
                if show_main_window(app).is_err() {
                    mark_tray_action_failed(app);
                }
            } else if event.id() == TRAY_TOGGLE_MUTE_ID {
                toggle_tray_mute(app);
            } else if event.id() == TRAY_STOP_ID {
                stop_tray_reception(app);
            } else if event.id() == TRAY_SOUND_SETTINGS_ID {
                if open_windows_sound_settings().is_err() {
                    mark_tray_action_failed(app);
                }
            } else if event.id() == TRAY_SETTINGS_ID {
                request_open_settings(app);
            } else if event.id() == TRAY_EXIT_ID {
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
                if show_main_window(app).is_err() {
                    mark_tray_action_failed(app);
                }
            }
            _ => {}
        })
        .setup(|app| {
            let selection_path = app.path().app_config_dir()?.join("output-selection.json");
            let preferences_path = app.path().app_config_dir()?.join(DESKTOP_PREFERENCES_FILE);
            let window_placement_path = app.path().app_config_dir()?.join(WINDOW_PLACEMENT_FILE);
            let preferences = load_desktop_preferences(&preferences_path);
            let preferred_output_id = load_selected_output(&selection_path);
            let window_placement = load_window_placement(&window_placement_path);
            app.manage(Mutex::new(ShellState {
                output: CpalOutput::new(),
                lab: Lab::default(),
                output_inventory: OutputInventory::default(),
                preferred_output_id,
                selected_output_id: None,
                selection_path,
                test_tone_running: Arc::new(AtomicBool::new(false)),
            }));
            app.manage(DesktopPreferencesState {
                path: preferences_path,
                preferences: Mutex::new(preferences.clone()),
            });
            app.manage(WindowPlacementState {
                path: window_placement_path,
                pending: Mutex::new(None),
            });
            let autostart_registered = query_autostart_status(app.handle())
                .map(|status| status.registered)
                .unwrap_or_else(|error| {
                    eprintln!("Could not verify the SoniMesh startup setting: {error}");
                    false
                });
            if startup_should_repair_autostart(
                autostart_registered,
                app.state::<StartupContext>().from_autostart,
                cfg!(debug_assertions),
            ) {
                // Refresh the registered executable path after portable or installed-path moves.
                // Do not disable an existing registration if this best-effort refresh fails.
                if let Err(error) = repair_autostart_command() {
                    eprintln!("Could not refresh the SoniMesh startup command: {error}");
                }
            }
            let tray_state = TrayState::default();
            tray_state
                .presentation
                .lock()
                .expect("tray state is available during setup")
                .labels = tray_labels(&preferences.tray_locale);
            app.manage(tray_state);
            setup_tray(app.handle())?;
            if app.state::<StartupContext>().from_autostart {
                if let Err(error) = start_autostart_receiver(app.handle()) {
                    eprintln!("Could not start the SoniMesh receiver after login: {error}");
                }
            }
            refresh_tray(app.handle());
            if let Some(placement) = window_placement {
                restore_window_placement(app.handle(), &placement);
            }
            if !startup_should_hide(
                app.state::<StartupContext>().from_autostart,
                preferences.hide_on_autostart,
            ) {
                show_main_window(app.handle())?;
            }
            start_tray_updater(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            desktop_window_start_drag,
            desktop_window_hide,
            desktop_startup_context,
            desktop_get_settings,
            desktop_set_autostart,
            desktop_set_hide_on_autostart,
            desktop_sync_tray_locale,
            desktop_take_pending_open_settings,
            desktop_open_startup_settings,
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
            tauri::RunEvent::WindowEvent { label, event, .. } if label == MAIN_WINDOW_LABEL => {
                match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        let action = close_request_action(
                            app.state::<LifecycleState>()
                                .exiting
                                .load(Ordering::Acquire),
                        );
                        api.prevent_close();
                        if action == CloseRequestAction::HideToTray {
                            let _ = hide_main_window(app);
                        }
                    }
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                        queue_window_placement_save(app);
                    }
                    _ => {}
                }
            }
            tauri::RunEvent::Exit => {
                flush_window_placement(app);
                cleanup_runtime_best_effort_in_background(app);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::{
        AUTOSTART_APPROVAL_KEY, AUTOSTART_RUN_KEY, AutostartSnapshot, AutostartStatus,
        AutostartValue, autostart_status_from_snapshot, commit_autostart_change,
        decode_registry_string, restore_autostart_snapshot_with, restore_autostart_value,
        verify_requested_autostart_state,
    };
    use super::{
        CloseRequestAction, DesktopCapabilities, DesktopPreferences, DesktopSnapshot,
        MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, OpenSettingsRequest, OutputDevice, OutputInventory,
        OutputTestTone, ScreenRect, TRAY_EXIT_ID, TRAY_OPEN_ID, TRAY_SETTINGS_ID,
        TRAY_SOUND_SETTINGS_ID, TRAY_STOP_ID, TRAY_TOGGLE_MUTE_ID, TrayMenuEntry, TrayPresentation,
        TraySource, TrayStatus, WINDOW_PLACEMENT_SCHEMA_VERSION, WindowPlacement,
        autostart_command, await_exit_cleanup, begin_exit, close_request_action,
        exit_cleanup_diagnostic, is_autostart_args, load_desktop_preferences, load_selected_output,
        load_window_placement, local_network_tray_state, persist_output_preference,
        placement_visible_on_monitors, refresh_output_selection, resolve_output_selection,
        save_desktop_preferences, save_selected_output, save_window_placement,
        select_autostart_lab_host, select_available_output, startup_should_hide,
        startup_should_repair_autostart, tray_labels, tray_menu_entries, tray_mute_available,
        update_autostart_state, usable_lab_addresses, validate_lab_output_id,
    };
    use sonimesh_paired_lab_control::LabSnapshot;
    use sonimesh_platform::RenderSource;
    use std::path::Path;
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
    fn startup_repairs_autostart_only_for_release_manual_launches() {
        assert!(startup_should_repair_autostart(true, false, false));
        assert!(!startup_should_repair_autostart(false, false, false));
        assert!(!startup_should_repair_autostart(true, true, false));
        assert!(!startup_should_repair_autostart(true, false, true));
    }

    #[test]
    fn autostart_command_always_quotes_the_executable_path() {
        assert_eq!(
            autostart_command(Path::new(r"C:\Users\Example User\SoniMesh.exe")),
            r#""C:\Users\Example User\SoniMesh.exe" --autostart"#
        );
    }

    #[cfg(windows)]
    fn registry_string(value: &str) -> Vec<u8> {
        value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    #[cfg(windows)]
    #[test]
    fn autostart_status_requires_the_current_executable_command_and_approval() {
        use winreg::enums::{REG_BINARY, REG_SZ};

        let expected = r#""C:\Apps\SoniMesh.exe" --autostart"#;
        let snapshot = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: REG_SZ,
                bytes: registry_string(expected),
            },
            approval: AutostartValue::Missing,
        };
        assert_eq!(
            autostart_status_from_snapshot(&snapshot, expected),
            AutostartStatus {
                enabled: true,
                registered: true,
                user_disabled: false,
                command_matches: true,
                state_valid: true,
            }
        );

        let disabled = AutostartSnapshot {
            approval: AutostartValue::Present {
                value_type: REG_BINARY,
                bytes: vec![3, 0, 0, 0, 0x87, 0xA1, 0xF0, 0xAE, 0xE1, 0x89, 0xDD, 0x01],
            },
            ..snapshot.clone()
        };
        let status = autostart_status_from_snapshot(&disabled, expected);
        assert!(!status.enabled);
        assert!(status.registered);
        assert!(status.user_disabled);
        assert!(status.command_matches);
        assert!(status.state_valid);

        let enabled = AutostartSnapshot {
            approval: AutostartValue::Present {
                value_type: REG_BINARY,
                bytes: vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            },
            ..snapshot.clone()
        };
        let status = autostart_status_from_snapshot(&enabled, expected);
        assert!(status.enabled);
        assert!(status.registered);
        assert!(!status.user_disabled);
        assert!(status.command_matches);
        assert!(status.state_valid);

        let stale = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: REG_SZ,
                bytes: registry_string(r#""C:\Old\SoniMesh.exe" --autostart"#),
            },
            approval: AutostartValue::Missing,
        };
        let status = autostart_status_from_snapshot(&stale, expected);
        assert!(!status.enabled);
        assert!(status.registered);
        assert!(!status.command_matches);
        assert!(status.state_valid);
    }

    #[cfg(windows)]
    #[test]
    fn malformed_registry_values_are_reported_as_unverified() {
        use winreg::enums::{REG_BINARY, REG_SZ};

        let expected = r#""C:\Apps\SoniMesh.exe" --autostart"#;
        let snapshot = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: REG_SZ,
                bytes: registry_string(expected),
            },
            approval: AutostartValue::Present {
                value_type: REG_BINARY,
                bytes: vec![2, 0, 0],
            },
        };
        let status = autostart_status_from_snapshot(&snapshot, expected);
        assert!(!status.enabled);
        assert!(status.registered);
        assert!(!status.state_valid);

        let snapshot = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: REG_BINARY,
                bytes: registry_string(expected),
            },
            approval: AutostartValue::Missing,
        };
        let status = autostart_status_from_snapshot(&snapshot, expected);
        assert!(!status.enabled);
        assert!(status.registered);
        assert!(!status.command_matches);
        assert!(!status.state_valid);

        let snapshot = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: REG_SZ,
                bytes: registry_string(expected),
            },
            approval: AutostartValue::Present {
                value_type: REG_BINARY,
                bytes: vec![4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            },
        };
        let status = autostart_status_from_snapshot(&snapshot, expected);
        assert!(!status.enabled);
        assert!(status.registered);
        assert!(!status.user_disabled);
        assert!(status.command_matches);
        assert!(!status.state_valid);
    }

    #[cfg(windows)]
    #[test]
    fn registry_strings_are_decoded_strictly() {
        assert_eq!(
            decode_registry_string(&registry_string("abc")),
            Some("abc".into())
        );
        assert_eq!(
            decode_registry_string(
                &"abc"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>()
            ),
            Some("abc".into())
        );
        assert_eq!(decode_registry_string(&[b'a', 0, b'b']), None);
        assert_eq!(decode_registry_string(&[0x00, 0xd8]), None);
        assert_eq!(
            decode_registry_string(&[b'a', 0, 0, 0, b'b', 0, 0, 0]),
            None
        );
        assert_eq!(decode_registry_string(&[0, 0]), None);
    }

    #[cfg(windows)]
    #[test]
    fn autostart_snapshot_failure_does_not_mutate_or_restore() {
        let mut mutated = false;
        let mut restored = false;
        let error = commit_autostart_change(
            Err("snapshot failed".into()),
            || {
                mutated = true;
                Err("mutation failed".into())
            },
            |_| {
                restored = true;
                Ok(())
            },
        )
        .unwrap_err();

        assert_eq!(error, "snapshot failed");
        assert!(!mutated);
        assert!(!restored);
    }

    #[cfg(windows)]
    #[test]
    fn autostart_mutation_failure_restores_the_exact_snapshot() {
        let snapshot = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: winreg::enums::REG_EXPAND_SZ,
                bytes: registry_string("%LOCALAPPDATA%\\SoniMesh.exe"),
            },
            approval: AutostartValue::Missing,
        };
        let expected = snapshot.clone();
        let error = commit_autostart_change(
            Ok(snapshot),
            || Err("enable failed".into()),
            |restored| {
                assert_eq!(restored, &expected);
                Ok(())
            },
        )
        .unwrap_err();

        assert_eq!(error, "enable failed");
    }

    #[cfg(windows)]
    #[test]
    fn autostart_mutation_and_rollback_errors_are_both_reported() {
        let snapshot = AutostartSnapshot {
            run: AutostartValue::Missing,
            approval: AutostartValue::Missing,
        };
        let error = commit_autostart_change(
            Ok(snapshot),
            || Err("disable failed".into()),
            |_| Err("approval restore failed".into()),
        )
        .unwrap_err();

        assert!(error.contains("disable failed"));
        assert!(error.contains("approval restore failed"));
    }

    #[cfg(windows)]
    #[test]
    fn autostart_restore_attempts_both_values_and_reports_both_failures() {
        let snapshot = AutostartSnapshot {
            run: AutostartValue::Present {
                value_type: winreg::enums::REG_SZ,
                bytes: registry_string("run"),
            },
            approval: AutostartValue::Present {
                value_type: winreg::enums::REG_BINARY,
                bytes: vec![1, 2, 3, 4, 5, 6, 7, 8],
            },
        };
        let mut restored = Vec::new();
        let error = restore_autostart_snapshot_with(&snapshot, |key_path, value_name, value| {
            restored.push((key_path.to_owned(), value_name.to_owned(), value.clone()));
            if key_path == AUTOSTART_RUN_KEY {
                Err("run restore failed".into())
            } else {
                Err("approval restore failed".into())
            }
        })
        .unwrap_err();

        assert_eq!(restored.len(), 2);
        assert_eq!(restored[0].0, AUTOSTART_RUN_KEY);
        assert_eq!(restored[1].0, AUTOSTART_APPROVAL_KEY);
        assert!(error.contains("run restore failed"));
        assert!(error.contains("approval restore failed"));
    }

    #[cfg(windows)]
    #[test]
    fn requested_autostart_state_requires_a_complete_transition() {
        let disabled = AutostartStatus::default();
        assert!(verify_requested_autostart_state(&disabled, false).is_ok());
        assert!(verify_requested_autostart_state(&disabled, true).is_err());

        let enabled = AutostartStatus {
            enabled: true,
            registered: true,
            command_matches: true,
            state_valid: true,
            ..AutostartStatus::default()
        };
        assert!(verify_requested_autostart_state(&enabled, true).is_ok());
        assert!(verify_requested_autostart_state(&enabled, false).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn autostart_restore_preserves_raw_registry_type_and_bytes() {
        use std::time::{SystemTime, UNIX_EPOCH};
        use winreg::{
            RegKey, RegValue,
            enums::{HKEY_CURRENT_USER, REG_BINARY, REG_EXPAND_SZ, REG_SZ},
        };

        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let key_path = format!(
            r"Software\SoniMesh\autostart-tests\{}-{suffix}",
            std::process::id()
        );
        let current_user = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = current_user
            .create_subkey(&key_path)
            .expect("create test key");
        let run = AutostartValue::Present {
            value_type: REG_SZ,
            bytes: registry_string(r#""C:\Program Files\SoniMesh\sonimesh.exe" --autostart"#),
        };
        let approval = AutostartValue::Present {
            value_type: REG_BINARY,
            bytes: vec![2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        };
        key.set_raw_value(
            "RunValue",
            &RegValue {
                vtype: REG_EXPAND_SZ,
                bytes: registry_string("%TEMP%\\wrong.exe"),
            },
        )
        .expect("seed run value");
        key.set_raw_value(
            "ApprovalValue",
            &RegValue {
                vtype: REG_BINARY,
                bytes: vec![0; 12],
            },
        )
        .expect("seed approval value");

        restore_autostart_value(&key_path, "RunValue", &run).expect("restore run value");
        restore_autostart_value(&key_path, "ApprovalValue", &approval)
            .expect("restore approval value");

        assert_eq!(
            key.get_raw_value("RunValue").expect("read run value"),
            RegValue {
                vtype: REG_SZ,
                bytes: match run {
                    AutostartValue::Present { bytes, .. } => bytes,
                    AutostartValue::Missing => unreachable!(),
                },
            }
        );
        assert_eq!(
            key.get_raw_value("ApprovalValue")
                .expect("read approval value"),
            RegValue {
                vtype: REG_BINARY,
                bytes: match approval {
                    AutostartValue::Present { bytes, .. } => bytes,
                    AutostartValue::Missing => unreachable!(),
                },
            }
        );

        restore_autostart_value(&key_path, "RunValue", &AutostartValue::Missing)
            .expect("remove run value");
        assert_eq!(
            key.get_raw_value("RunValue")
                .expect_err("run value is absent")
                .kind(),
            std::io::ErrorKind::NotFound
        );

        drop(key);
        current_user
            .delete_subkey_all(&key_path)
            .expect("remove test key");
    }

    #[test]
    fn pending_open_settings_request_is_consumed_once() {
        let request = OpenSettingsRequest::default();
        assert!(!request.take());

        request.request();
        assert!(request.take());
        assert!(!request.take());
    }

    #[test]
    fn main_window_can_listen_for_tray_events() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json"))
                .expect("desktop capability should be valid JSON");
        assert_eq!(
            capability["windows"],
            serde_json::json!(["main"]),
            "the event capability must target the main window"
        );
        let permissions = capability["permissions"]
            .as_array()
            .expect("desktop capability permissions should be an array");
        for permission in ["core:event:allow-listen", "core:event:allow-unlisten"] {
            assert!(
                permissions.iter().any(|candidate| candidate == permission),
                "missing desktop event permission: {permission}"
            );
        }
    }

    #[test]
    fn close_requests_are_always_prevented_and_hide_only_when_not_exiting() {
        assert_eq!(close_request_action(false), CloseRequestAction::HideToTray);
        assert_eq!(
            close_request_action(true),
            CloseRequestAction::IgnoreWhileExiting
        );
    }

    #[test]
    fn explicit_exit_request_is_started_at_most_once() {
        let exiting = AtomicBool::new(false);

        assert!(begin_exit(&exiting));
        assert!(!begin_exit(&exiting));
    }

    #[test]
    fn explicit_exit_logs_but_terminates_after_a_cleanup_timeout() {
        assert_eq!(exit_cleanup_diagnostic(true), None);
        assert!(
            exit_cleanup_diagnostic(false)
                .unwrap()
                .contains("terminating with partial cleanup")
        );
    }

    #[test]
    fn explicit_exit_cleanup_wait_is_bounded() {
        let (release, wait) = std::sync::mpsc::channel();
        let cleanup = tauri::async_runtime::spawn_blocking(move || {
            let _ = wait.recv();
            false
        });
        let cleaned = tauri::async_runtime::block_on(await_exit_cleanup(
            cleanup,
            std::time::Duration::from_millis(20),
        ));

        assert!(!cleaned);
        release.send(()).expect("release cleanup worker");
    }

    #[test]
    fn explicit_exit_cleanup_returns_the_completion_state() {
        let cleanup = tauri::async_runtime::spawn_blocking(|| true);
        let cleaned = tauri::async_runtime::block_on(await_exit_cleanup(
            cleanup,
            std::time::Duration::from_secs(1),
        ));

        assert!(cleaned);
    }

    #[test]
    fn autostart_mutation_rolls_back_the_previous_state() {
        let mut transitions = Vec::new();
        let result = update_autostart_state(false, true, |state| {
            transitions.push(state);
            if state {
                Err("enable failed".into())
            } else {
                Ok(())
            }
        });

        assert_eq!(result.unwrap_err(), "enable failed");
        assert_eq!(transitions, vec![true, false]);
    }

    #[test]
    fn autostart_rollback_failure_is_reported_with_both_errors() {
        let mut transitions = Vec::new();
        let result = update_autostart_state(true, false, |state| {
            transitions.push(state);
            Err(if state {
                "restore failed"
            } else {
                "disable failed"
            }
            .into())
        });

        let error = result.unwrap_err();
        assert!(error.contains("disable failed"));
        assert!(error.contains("restore failed"));
        assert_eq!(transitions, vec![false, true]);
    }

    #[test]
    fn autostart_mutation_reports_the_requested_state_after_success() {
        let mut transitions = Vec::new();
        let result = update_autostart_state(false, true, |state| {
            transitions.push(state);
            Ok(())
        });

        assert!(result.unwrap());
        assert_eq!(transitions, vec![true]);
    }

    #[test]
    fn tray_status_reports_a_listener_error_before_waiting() {
        let mut lab = LabSnapshot::default();
        lab.running = true;
        lab.status = "Listener exited.".into();

        assert_eq!(
            local_network_tray_state(&lab),
            (TrayStatus::Error, TraySource::LocalNetwork, None)
        );
    }

    #[test]
    fn tray_error_keeps_active_session_controls_available() {
        let mut lab = LabSnapshot::default();
        lab.running = true;
        lab.session_active = true;
        lab.muted = Some(true);
        lab.status = "Session failed; waiting for Android".into();

        assert_eq!(
            local_network_tray_state(&lab),
            (TrayStatus::Error, TraySource::LocalNetwork, Some(true))
        );
    }

    #[test]
    fn tray_mute_stays_available_during_a_recoverable_action_error() {
        let presentation = TrayPresentation {
            status: TrayStatus::Error,
            source: TraySource::LocalNetwork,
            muted: Some(false),
            ..TrayPresentation::default()
        };

        assert!(tray_mute_available(&presentation));
        assert!(!tray_mute_available(&TrayPresentation {
            source: TraySource::Bluetooth,
            ..presentation
        }));
        assert!(!tray_mute_available(&TrayPresentation::default()));
    }

    fn tray_menu_command_ids(presentation: &TrayPresentation) -> Vec<&'static str> {
        tray_menu_entries(presentation)
            .into_iter()
            .filter_map(|entry| match entry {
                TrayMenuEntry::Command { id, .. } => Some(id),
                TrayMenuEntry::Status(_) | TrayMenuEntry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn tray_menu_exposes_mode_specific_commands_in_documented_order() {
        let idle = TrayPresentation::default();
        assert_eq!(
            tray_menu_command_ids(&idle),
            vec![TRAY_OPEN_ID, TRAY_SETTINGS_ID, TRAY_EXIT_ID]
        );

        let local_network = TrayPresentation {
            source: TraySource::LocalNetwork,
            muted: Some(false),
            ..TrayPresentation::default()
        };
        assert_eq!(
            tray_menu_command_ids(&local_network),
            vec![
                TRAY_OPEN_ID,
                TRAY_TOGGLE_MUTE_ID,
                TRAY_STOP_ID,
                TRAY_SETTINGS_ID,
                TRAY_EXIT_ID,
            ]
        );

        let bluetooth = TrayPresentation {
            source: TraySource::Bluetooth,
            ..TrayPresentation::default()
        };
        assert_eq!(
            tray_menu_command_ids(&bluetooth),
            vec![
                TRAY_OPEN_ID,
                TRAY_STOP_ID,
                TRAY_SOUND_SETTINGS_ID,
                TRAY_SETTINGS_ID,
                TRAY_EXIT_ID,
            ]
        );

        let entries = tray_menu_entries(&local_network);
        assert!(matches!(entries.first(), Some(TrayMenuEntry::Status(_))));
        assert!(matches!(entries.get(1), Some(TrayMenuEntry::Separator)));
        assert!(matches!(
            entries.get(entries.len() - 2),
            Some(TrayMenuEntry::Separator)
        ));
        assert!(matches!(
            entries.last(),
            Some(TrayMenuEntry::Command {
                id: TRAY_EXIT_ID,
                ..
            })
        ));
    }

    #[test]
    fn tray_labels_cover_every_supported_locale() {
        let english = tray_labels("en");
        for locale in ["zh-Hans", "zh-Hant", "ja", "ko", "es", "pt-BR"] {
            let labels = tray_labels(locale);
            for (name, translated, fallback) in [
                ("waiting", &labels.waiting, &english.waiting),
                ("connected", &labels.connected, &english.connected),
                ("stopped", &labels.stopped, &english.stopped),
                ("error", &labels.error, &english.error),
                ("open", &labels.open, &english.open),
                ("mute", &labels.mute, &english.mute),
                ("unmute", &labels.unmute, &english.unmute),
                (
                    "stop_receiving",
                    &labels.stop_receiving,
                    &english.stop_receiving,
                ),
                (
                    "sound_settings",
                    &labels.sound_settings,
                    &english.sound_settings,
                ),
                ("settings", &labels.settings, &english.settings),
                ("exit", &labels.exit, &english.exit),
            ] {
                assert!(!translated.trim().is_empty(), "{locale} has empty {name}");
                assert_ne!(
                    translated, fallback,
                    "{locale} is missing tray translation for {name}"
                );
            }
        }
        assert_eq!(tray_labels("unsupported-locale"), english);
    }

    #[test]
    fn tray_icon_asset_tracks_windows_scale_factor() {
        for (scale_factor, expected_size) in [
            (1.0, 16),
            (1.25, 20),
            (1.5, 24),
            (1.75, 28),
            (2.0, 32),
            (2.5, 40),
            (3.0, 48),
        ] {
            let image =
                tauri::image::Image::from_bytes(crate::tray_icon_asset(scale_factor)).unwrap();
            assert_eq!(
                (image.width(), image.height()),
                (expected_size, expected_size)
            );
        }
    }

    #[test]
    fn desktop_preferences_default_when_missing_or_invalid() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "sonimesh-desktop-preferences-{}-{unique}",
            std::process::id()
        ));
        let path = directory.join("desktop-preferences.json");

        assert_eq!(
            load_desktop_preferences(&path),
            DesktopPreferences::default()
        );

        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(
            load_desktop_preferences(&path),
            DesktopPreferences::default()
        );

        std::fs::write(&path, br#"{"hideOnAutostart":false,"trayLocale":"ja"}"#).unwrap();
        assert_eq!(
            load_desktop_preferences(&path),
            DesktopPreferences::default()
        );

        std::fs::write(
            &path,
            br#"{"schemaVersion":99,"hideOnAutostart":false,"trayLocale":"ja"}"#,
        )
        .unwrap();
        assert_eq!(
            load_desktop_preferences(&path),
            DesktopPreferences::default()
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn desktop_preferences_round_trip_with_atomic_replacement() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "sonimesh-desktop-preferences-{}-{unique}",
            std::process::id()
        ));
        let path = directory.join("desktop-preferences.json");
        let first = DesktopPreferences {
            hide_on_autostart: false,
            tray_locale: "ja".into(),
            ..DesktopPreferences::default()
        };
        let second = DesktopPreferences {
            hide_on_autostart: true,
            tray_locale: "zh-Hans".into(),
            ..DesktopPreferences::default()
        };

        save_desktop_preferences(&path, &first).unwrap();
        save_desktop_preferences(&path, &second).unwrap();

        assert_eq!(load_desktop_preferences(&path), second);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn window_placement_round_trips_and_ignores_invalid_files() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "sonimesh-window-placement-{}-{unique}",
            std::process::id()
        ));
        let path = directory.join("desktop-window.json");
        let placement = WindowPlacement {
            schema_version: WINDOW_PLACEMENT_SCHEMA_VERSION,
            x: -1280,
            y: 120,
            width: 900,
            height: 700,
        };

        assert_eq!(load_window_placement(&path), None);
        save_window_placement(&path, &placement).unwrap();
        assert_eq!(load_window_placement(&path), Some(placement));

        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(load_window_placement(&path), None);

        std::fs::write(
            &path,
            br#"{"schemaVersion":1,"x":0,"y":0,"width":379,"height":420}"#,
        )
        .unwrap();
        assert_eq!(load_window_placement(&path), None);

        std::fs::write(
            &path,
            br#"{"schemaVersion":2,"x":0,"y":0,"width":460,"height":620}"#,
        )
        .unwrap();
        assert_eq!(load_window_placement(&path), None);

        std::fs::write(
            &path,
            br#"{"schemaVersion":1,"x":0,"y":0,"width":460,"height":620,"extra":true}"#,
        )
        .unwrap();
        assert_eq!(load_window_placement(&path), None);

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn window_placement_requires_the_title_strip_on_a_monitor() {
        let monitor = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let placement = |x, y| WindowPlacement {
            schema_version: WINDOW_PLACEMENT_SCHEMA_VERSION,
            x,
            y,
            width: 460,
            height: 620,
        };

        assert!(placement_visible_on_monitors(
            &placement(100, 100),
            &[monitor]
        ));
        assert!(placement_visible_on_monitors(
            &placement(-380, 100),
            &[monitor]
        ));
        assert!(placement_visible_on_monitors(
            &placement(1800, 100),
            &[monitor]
        ));
        assert!(placement_visible_on_monitors(
            &placement(100, -30),
            &[monitor]
        ));
        assert!(!placement_visible_on_monitors(
            &placement(-400, 100),
            &[monitor]
        ));
        assert!(!placement_visible_on_monitors(
            &placement(100, 1065),
            &[monitor]
        ));
        assert!(!placement_visible_on_monitors(
            &placement(100, -100),
            &[monitor]
        ));
        assert!(!placement_visible_on_monitors(
            &placement(2000, 100),
            &[monitor]
        ));
        assert!(!placement_visible_on_monitors(&placement(100, 100), &[]));

        let secondary = ScreenRect {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert!(placement_visible_on_monitors(
            &placement(2000, 100),
            &[monitor, secondary]
        ));
    }

    #[test]
    fn window_placement_minimum_matches_tauri_configuration() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("valid tauri config");
        assert_eq!(
            config["app"]["windows"][0]["minWidth"],
            serde_json::json!(MIN_WINDOW_WIDTH)
        );
        assert_eq!(
            config["app"]["windows"][0]["minHeight"],
            serde_json::json!(MIN_WINDOW_HEIGHT)
        );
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

    #[test]
    fn autostart_uses_the_first_available_lan_address_or_reports_unavailable() {
        assert_eq!(
            select_autostart_lab_host(vec!["10.0.0.2".into(), "192.168.1.4".into()]).unwrap(),
            "10.0.0.2"
        );
        let error = select_autostart_lab_host(Vec::new()).unwrap_err();
        assert!(error.contains("No usable local network address"));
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
