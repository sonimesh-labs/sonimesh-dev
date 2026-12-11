//! Windows system-routed Bluetooth media playback.

use serde::Serialize;

/// Paired playback sources and the generation for selecting one.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidates {
    generation: u32,
    names: Vec<String>,
    ids: Vec<String>,
    capability: PlaybackCapability,
}

/// How the host can receive Bluetooth audio.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum PlaybackCapability {
    /// The application can receive decoded audio samples.
    ApplicationPcmSource,
    /// The operating system owns audio playback.
    SystemRouted,
    /// The platform does not support playback.
    Unsupported,
}

/// State of the selected playback connection.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackState {
    /// No connection is enabled.
    Idle,
    /// Windows is accepting a connection from the selected source.
    Waiting,
    /// Windows reports an open connection.
    Open,
}

#[cfg(test)]
mod capability_tests {
    use super::{Candidates, PlaybackCapability};

    #[test]
    fn candidates_serialize_capability_names_and_shape() {
        for (capability, expected) in [
            (
                PlaybackCapability::ApplicationPcmSource,
                "ApplicationPcmSource",
            ),
            (PlaybackCapability::SystemRouted, "SystemRouted"),
            (PlaybackCapability::Unsupported, "Unsupported"),
        ] {
            let candidates = Candidates {
                generation: 7,
                names: vec!["Headset".into()],
                ids: vec!["device-id".into()],
                capability,
            };
            let value = serde_json::to_value(candidates).unwrap();
            assert_eq!(
                value,
                serde_json::json!({
                    "generation": 7,
                    "names": ["Headset"],
                    "ids": ["device-id"],
                    "capability": expected,
                })
            );
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{Candidates, PlaybackCapability, PlaybackState};
    use sonimesh_windows_audio::{CapturePathState, CaptureRecoveryWorker};
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Media::Audio::{
        AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus,
        AudioPlaybackConnectionState,
    };

    fn sort_candidates<T>(mut candidates: Vec<(String, String, T)>) -> Vec<(String, String, T)> {
        candidates.sort_by(|left, right| {
            left.0
                .to_lowercase()
                .cmp(&right.0.to_lowercase())
                .then_with(|| left.0.cmp(&right.0))
                .then_with(|| left.1.cmp(&right.1))
        });
        candidates
    }

    fn open_error(status: AudioPlaybackConnectionOpenResultStatus, code: i32) -> String {
        let message = if status == AudioPlaybackConnectionOpenResultStatus::RequestTimedOut {
            "Windows timed out connecting. Check that the source is nearby and try again."
        } else if status == AudioPlaybackConnectionOpenResultStatus::DeniedBySystem {
            "Windows denied the playback connection. Check the device's Bluetooth connection and try again."
        } else {
            "Windows could not open the playback connection. Check the source and try again."
        };
        format!("{message} (Windows error 0x{code:08X})")
    }

    fn open(connection: &AudioPlaybackConnection) -> Result<(), String> {
        let result = connection.Open().map_err(|error| error.to_string())?;
        let status = result.Status().map_err(|error| error.to_string())?;
        if status != AudioPlaybackConnectionOpenResultStatus::Success {
            let code = result.ExtendedError().map_err(|error| error.to_string())?.0;
            return Err(open_error(status, code));
        }
        Ok(())
    }

    fn playback_state(
        state: AudioPlaybackConnectionState,
        path_state: CapturePathState,
        previously_opened: bool,
    ) -> Result<PlaybackState, String> {
        match state {
            AudioPlaybackConnectionState::Opened => Ok(PlaybackState::Open),
            AudioPlaybackConnectionState::Closed => match path_state {
                CapturePathState::Connected => Ok(PlaybackState::Open),
                CapturePathState::Unknown if previously_opened => Ok(PlaybackState::Open),
                CapturePathState::Unknown | CapturePathState::Disconnected => {
                    Ok(PlaybackState::Waiting)
                }
            },
            _ => Err("Unknown playback connection state.".into()),
        }
    }

    /// Owns one Windows Bluetooth playback connection.
    #[derive(Default)]
    pub struct Bluetooth {
        devices: Vec<DeviceInformation>,
        generation: u32,
        connection: Option<AudioPlaybackConnection>,
        recovery: Option<CaptureRecoveryWorker>,
        opened: bool,
    }

    impl Bluetooth {
        /// Opens the Windows Bluetooth settings page.
        ///
        /// # Errors
        /// Returns an error if Windows Settings cannot be launched.
        pub fn open_settings() -> Result<(), String> {
            std::process::Command::new("explorer.exe")
                .arg("ms-settings:bluetooth")
                .spawn()
                .map(|_| ())
                .map_err(|error| error.to_string())
        }

        /// Refreshes paired playback sources.
        ///
        /// # Errors
        /// Returns an error if Windows cannot enumerate sources.
        pub fn refresh(&mut self) -> Result<Candidates, String> {
            let selector =
                AudioPlaybackConnection::GetDeviceSelector().map_err(|e| e.to_string())?;
            let collection = DeviceInformation::FindAllAsyncAqsFilter(&selector)
                .map_err(|e| e.to_string())?
                .join()
                .map_err(|e| e.to_string())?;
            let count = collection.Size().map_err(|e| e.to_string())?.min(64);
            let mut candidates = Vec::new();
            for index in 0..count {
                let device = collection.GetAt(index).map_err(|e| e.to_string())?;
                let name = device.Name().map_err(|e| e.to_string())?.to_string_lossy();
                let id = device.Id().map_err(|e| e.to_string())?.to_string_lossy();
                candidates.push((name, id, device));
            }
            let candidates = sort_candidates(candidates);
            let names = candidates.iter().map(|(name, _, _)| name.clone()).collect();
            let ids = candidates.iter().map(|(_, id, _)| id.clone()).collect();
            let devices = candidates
                .into_iter()
                .map(|(_, _, device)| device)
                .collect();
            self.devices = devices;
            self.generation = self.generation.wrapping_add(1);
            Ok(Candidates {
                generation: self.generation,
                names,
                ids,
                capability: PlaybackCapability::SystemRouted,
            })
        }

        fn start(
            &mut self,
            generation: u32,
            index: usize,
        ) -> Result<(AudioPlaybackConnection, String), String> {
            if self.connection.is_some() {
                return Err("Disconnect the current source first.".into());
            }
            if generation != self.generation {
                return Err("The device list changed. Select a source again.".into());
            }
            let device = self.devices.get(index).ok_or("Select a listed source.")?;
            let device_id = device.Id().map_err(|e| e.to_string())?;
            let connection =
                AudioPlaybackConnection::TryCreateFromId(&device_id).map_err(|e| e.to_string())?;
            if let Err(error) = connection.Start() {
                let _ = connection.Close();
                return Err(error.to_string());
            }
            Ok((connection, device_id.to_string_lossy()))
        }

        fn start_recovery(&mut self, device_id: String) -> Result<CaptureRecoveryWorker, String> {
            self.stop_recovery();
            CaptureRecoveryWorker::start(device_id)
        }

        fn stop_recovery(&mut self) {
            if let Some(mut recovery) = self.recovery.take() {
                recovery.stop();
            }
        }

        /// Allows the selected phone to initiate a connection.
        ///
        /// # Errors
        /// Returns an error if the selection expired or Windows cannot start playback.
        pub fn prepare(&mut self, generation: u32, index: usize) -> Result<(), String> {
            let (connection, device_id) = self.start(generation, index)?;
            let recovery = match self.start_recovery(device_id) {
                Ok(recovery) => recovery,
                Err(error) => {
                    let _ = connection.Close();
                    return Err(error);
                }
            };
            self.connection = Some(connection);
            self.recovery = Some(recovery);
            self.opened = false;
            Ok(())
        }

        /// Starts and opens a playback connection to the selected phone.
        ///
        /// # Errors
        /// Returns an error if the selection expired or Windows rejects the connection.
        pub fn connect(&mut self, generation: u32, index: usize) -> Result<(), String> {
            let (connection, device_id) = self.start(generation, index)?;
            if let Err(error) = open(&connection) {
                let _ = connection.Close();
                return Err(error);
            }
            let recovery = match self.start_recovery(device_id) {
                Ok(recovery) => recovery,
                Err(error) => {
                    let _ = connection.Close();
                    return Err(error);
                }
            };
            self.connection = Some(connection);
            self.recovery = Some(recovery);
            self.opened = true;
            Ok(())
        }

        /// Tries to open the current prepared connection again.
        ///
        /// # Errors
        /// Returns an error if no connection is prepared or Windows rejects the connection.
        pub fn retry(&mut self) -> Result<PlaybackState, String> {
            let state = self.status()?;
            if state == PlaybackState::Open {
                return Ok(state);
            }
            let connection = self.connection.as_ref().ok_or("Select a listed source.")?;
            open(connection)?;
            self.opened = true;
            Ok(PlaybackState::Open)
        }

        /// Reads the Windows connection state without discarding a closed connection.
        ///
        /// # Errors
        /// Returns an error if the state cannot be read.
        pub fn status(&mut self) -> Result<PlaybackState, String> {
            let Some(connection) = &self.connection else {
                return Ok(PlaybackState::Idle);
            };
            let state = connection.State().map_err(|e| e.to_string())?;
            let path_state = self
                .recovery
                .as_ref()
                .map_or(CapturePathState::Unknown, CaptureRecoveryWorker::path_state);
            let next = playback_state(state, path_state, self.opened)?;
            self.opened = next == PlaybackState::Open;
            Ok(next)
        }

        /// Closes the current Windows playback connection.
        ///
        /// # Errors
        /// Returns an error if Windows cannot close the connection.
        pub fn disconnect(&mut self) -> Result<(), String> {
            self.stop_recovery();
            if let Some(connection) = &self.connection {
                connection.Close().map_err(|e| e.to_string())?;
            }
            self.connection = None;
            self.opened = false;
            Ok(())
        }
    }

    impl Drop for Bluetooth {
        fn drop(&mut self) {
            let _ = self.disconnect();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{
            Bluetooth, PlaybackCapability, PlaybackState, open_error, playback_state,
            sort_candidates,
        };
        use sonimesh_windows_audio::CapturePathState;
        use windows::Media::Audio::{
            AudioPlaybackConnectionOpenResultStatus, AudioPlaybackConnectionState,
        };

        #[test]
        fn duplicate_names_have_stable_id_order() {
            let candidates = vec![
                ("Phone".into(), "device-b".into(), 2),
                ("Headset".into(), "headset".into(), 3),
                ("Phone".into(), "device-a".into(), 1),
            ];
            let sorted = sort_candidates(candidates);
            assert_eq!(
                sorted,
                vec![
                    ("Headset".into(), "headset".into(), 3),
                    ("Phone".into(), "device-a".into(), 1),
                    ("Phone".into(), "device-b".into(), 2),
                ]
            );
        }

        #[test]
        fn open_failures_explain_what_happened() {
            assert!(
                open_error(AudioPlaybackConnectionOpenResultStatus::RequestTimedOut, 0)
                    .contains("timed out")
            );
            assert!(
                open_error(AudioPlaybackConnectionOpenResultStatus::DeniedBySystem, 0)
                    .contains("denied")
            );
            assert!(
                open_error(AudioPlaybackConnectionOpenResultStatus::UnknownFailure, 0)
                    .contains("could not open")
            );
            assert!(
                open_error(
                    AudioPlaybackConnectionOpenResultStatus::UnknownFailure,
                    i32::from_be_bytes([0x80, 0x07, 0x00, 0x1F])
                )
                .contains("0x8007001F")
            );
        }

        #[test]
        fn closed_connection_remains_available_for_recovery() {
            assert_eq!(
                playback_state(
                    AudioPlaybackConnectionState::Closed,
                    CapturePathState::Disconnected,
                    true,
                )
                .unwrap(),
                PlaybackState::Waiting
            );
        }

        #[test]
        fn opened_connection_reports_open() {
            assert_eq!(
                playback_state(
                    AudioPlaybackConnectionState::Opened,
                    CapturePathState::Disconnected,
                    false,
                )
                .unwrap(),
                PlaybackState::Open
            );
        }

        #[test]
        fn connected_capture_path_survives_a_transient_windows_close() {
            assert_eq!(
                playback_state(
                    AudioPlaybackConnectionState::Closed,
                    CapturePathState::Connected,
                    true,
                )
                .unwrap(),
                PlaybackState::Open
            );
        }

        #[test]
        fn an_opened_connection_keeps_its_state_until_capture_path_is_observed() {
            assert_eq!(
                playback_state(
                    AudioPlaybackConnectionState::Closed,
                    CapturePathState::Unknown,
                    true,
                )
                .unwrap(),
                PlaybackState::Open
            );
        }

        #[test]
        fn connection_requires_a_current_list_and_valid_selection() {
            let mut bluetooth = Bluetooth::default();
            assert!(bluetooth.connect(1, 0).is_err());
            assert!(bluetooth.connect(0, 0).is_err());
            assert!(bluetooth.retry().is_err());
            assert_eq!(bluetooth.status().unwrap(), PlaybackState::Idle);
            bluetooth.disconnect().unwrap();
        }

        #[test]
        #[ignore = "queries the Windows playback device inventory"]
        fn windows_discovery_returns_a_usable_snapshot() {
            let mut bluetooth = Bluetooth::default();
            let snapshot = bluetooth.refresh().unwrap();
            assert_eq!(snapshot.generation, 1);
            assert!(snapshot.names.len() <= 64);
            println!("Windows playback candidates: {}", snapshot.names.len());
            assert_eq!(snapshot.ids.len(), snapshot.names.len());
            let candidates = snapshot
                .names
                .iter()
                .cloned()
                .zip(snapshot.ids.iter().cloned())
                .collect::<Vec<_>>();
            let mut sorted = candidates.clone();
            sorted.sort_by(|left, right| {
                left.0
                    .to_lowercase()
                    .cmp(&right.0.to_lowercase())
                    .then_with(|| left.0.cmp(&right.0))
                    .then_with(|| left.1.cmp(&right.1))
            });
            assert_eq!(candidates, sorted);
            assert_eq!(snapshot.capability, PlaybackCapability::SystemRouted);
            assert!(bluetooth.connect(0, 0).is_err());
        }

        #[test]
        #[ignore = "opens the sole Windows playback candidate; requires a test source"]
        fn real_connection_opens_reports_state_and_closes() {
            let mut bluetooth = Bluetooth::default();
            let snapshot = bluetooth.refresh().unwrap();
            assert_eq!(
                snapshot.names.len(),
                1,
                "the test requires exactly one candidate"
            );
            bluetooth
                .connect(snapshot.generation, 0)
                .expect("opening the system playback connection failed");
            assert_eq!(
                bluetooth.status().expect("could not read connection state"),
                PlaybackState::Open
            );
            bluetooth
                .disconnect()
                .expect("closing the system playback connection failed");
            assert_eq!(bluetooth.status().unwrap(), PlaybackState::Idle);
        }

        #[test]
        #[ignore = "requires a Windows Bluetooth candidate that can enter inbound wait"]
        fn direct_open_failure_can_fall_back_to_inbound_wait() {
            let mut bluetooth = Bluetooth::default();
            let initial = bluetooth.refresh().unwrap();
            assert_eq!(
                initial.names.len(),
                1,
                "the test requires exactly one candidate"
            );

            if let Err(error) = bluetooth.connect(initial.generation, 0) {
                eprintln!("direct open result: {error}");
            } else {
                assert_eq!(bluetooth.status().unwrap(), PlaybackState::Open);
                bluetooth.disconnect().unwrap();
            }
            assert_eq!(bluetooth.status().unwrap(), PlaybackState::Idle);

            let refreshed = bluetooth.refresh().unwrap();
            assert_eq!(refreshed.names.len(), 1);
            bluetooth
                .prepare(refreshed.generation, 0)
                .expect("inbound wait should remain available after direct open");
            let state = bluetooth.status().unwrap();
            eprintln!("inbound wait state: {state:?}");
            assert!(matches!(
                state,
                PlaybackState::Waiting | PlaybackState::Open
            ));
            bluetooth.disconnect().unwrap();
            assert_eq!(bluetooth.status().unwrap(), PlaybackState::Idle);
        }

        #[test]
        #[ignore = "starts a short Windows playback wait; requires exactly one candidate"]
        fn real_windows_inbound_wait_reports_state_and_closes() {
            let mut bluetooth = Bluetooth::default();
            let snapshot = bluetooth.refresh().unwrap();
            assert_eq!(
                snapshot.names.len(),
                1,
                "the test requires exactly one candidate"
            );
            bluetooth
                .prepare(snapshot.generation, 0)
                .expect("could not prepare Windows playback");
            let state = bluetooth
                .status()
                .expect("could not read Windows playback state");
            assert!(matches!(
                state,
                PlaybackState::Waiting | PlaybackState::Open
            ));
            std::thread::sleep(std::time::Duration::from_secs(2));
            let _ = bluetooth
                .status()
                .expect("could not poll Windows playback state");
            bluetooth
                .disconnect()
                .expect("could not close Windows playback wait");
            assert_eq!(bluetooth.status().unwrap(), PlaybackState::Idle);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{Candidates, PlaybackCapability, PlaybackState};
    /// Stub for platforms without Windows system playback.
    #[derive(Default)]
    pub struct Bluetooth;
    impl Bluetooth {
        /// Reports that Bluetooth Settings requires Windows.
        ///
        /// # Errors
        /// Always returns an unsupported platform error.
        pub fn open_settings() -> Result<(), String> {
            Err("Bluetooth settings are available on Windows.".into())
        }

        /// Returns an empty list on unsupported platforms.
        ///
        /// # Errors
        /// This stub does not return errors.
        pub fn refresh(&mut self) -> Result<Candidates, String> {
            Ok(Candidates {
                generation: 0,
                names: Vec::new(),
                ids: Vec::new(),
                capability: PlaybackCapability::Unsupported,
            })
        }
        /// Reports that opening a playback connection requires Windows.
        ///
        /// # Errors
        /// Always returns an unsupported platform error.
        pub fn connect(&mut self, _: u32, _: usize) -> Result<(), String> {
            Err("Bluetooth playback experiment requires Windows.".into())
        }
        /// Reports that allowing inbound playback requires Windows.
        ///
        /// # Errors
        /// Always returns an unsupported platform error.
        pub fn prepare(&mut self, _: u32, _: usize) -> Result<(), String> {
            Err("Bluetooth playback experiment requires Windows.".into())
        }
        /// Reports that retrying a playback connection requires Windows.
        ///
        /// # Errors
        /// Always returns an unsupported platform error.
        pub fn retry(&mut self) -> Result<PlaybackState, String> {
            Err("Bluetooth playback experiment requires Windows.".into())
        }
        /// Returns the idle state.
        ///
        /// # Errors
        /// This stub does not return errors.
        pub fn status(&mut self) -> Result<PlaybackState, String> {
            Ok(PlaybackState::Idle)
        }
        /// Leaves the stub idle.
        ///
        /// # Errors
        /// This stub does not return errors.
        pub fn disconnect(&mut self) -> Result<(), String> {
            Ok(())
        }
    }
}

pub use platform::Bluetooth;
