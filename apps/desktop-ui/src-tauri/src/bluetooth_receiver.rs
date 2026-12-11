use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use sonimesh_platform::bluetooth::{Bluetooth, Candidates, PlaybackState};
use tauri::{AppHandle, Manager, State};

use crate::ShellState;

#[derive(Default)]
pub struct BluetoothReceiver(Arc<ReceiverState>);

#[derive(Default)]
struct ReceiverState {
    bluetooth: Mutex<Bluetooth>,
    closing: AtomicBool,
}

impl ReceiverState {
    fn ensure_open(&self) -> Result<(), String> {
        if self.closing.load(Ordering::Acquire) {
            return Err("The desktop is closing.".into());
        }
        Ok(())
    }
}

impl BluetoothReceiver {
    pub fn observed_status(&self) -> Option<PlaybackState> {
        if self.0.closing.load(Ordering::Acquire) {
            return None;
        }
        self.0.bluetooth.try_lock().ok()?.status().ok()
    }

    pub async fn disconnect_reversible(&self) -> Result<(), String> {
        self.run(Bluetooth::disconnect).await
    }

    pub fn idle_guard(&self) -> Result<MutexGuard<'_, Bluetooth>, String> {
        let mut guard = self
            .0
            .bluetooth
            .try_lock()
            .map_err(|_| "Bluetooth is busy. Try again.")?;
        self.0.ensure_open()?;
        if guard.status()? != PlaybackState::Idle {
            return Err("Disconnect Bluetooth before using the local network.".into());
        }
        Ok(guard)
    }

    pub fn shutdown(&self) {
        if self.0.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut receiver) = self.0.bluetooth.try_lock() {
            let _ = receiver.disconnect();
        } else {
            // Do not wait on WinRT discovery or connection calls on the window thread.
            let state = Arc::clone(&self.0);
            tauri::async_runtime::spawn_blocking(move || {
                if let Ok(mut receiver) = state.bluetooth.lock() {
                    let _ = receiver.disconnect();
                }
            });
        }
    }

    async fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Bluetooth) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let state = Arc::clone(&self.0);
        tauri::async_runtime::spawn_blocking(move || {
            let mut receiver = state
                .bluetooth
                .lock()
                .map_err(|_| "Bluetooth state unavailable.")?;
            state.ensure_open()?;
            let result = operation(&mut receiver);
            if state.closing.load(Ordering::Acquire) {
                let _ = receiver.disconnect();
            }
            result
        })
        .await
        .map_err(|_| "The Bluetooth action could not complete.")?
    }
}

#[tauri::command]
pub async fn desktop_bluetooth_settings() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(Bluetooth::open_settings)
        .await
        .map_err(|_| "Bluetooth Settings could not open.")?
}

#[tauri::command]
pub async fn desktop_bluetooth_candidates(
    receiver: State<'_, BluetoothReceiver>,
) -> Result<Candidates, String> {
    receiver.run(Bluetooth::refresh).await
}

#[tauri::command]
pub async fn desktop_bluetooth_connect(
    receiver: State<'_, BluetoothReceiver>,
    app: AppHandle,
    generation: u32,
    index: usize,
) -> Result<PlaybackState, String> {
    receiver
        .run(move |bluetooth| {
            let shell = app.state::<Mutex<ShellState>>();
            if shell
                .lock()
                .map_err(|_| "Desktop state is unavailable.")?
                .lab
                .refresh()
                .running
            {
                return Err("Disconnect the local network before using Bluetooth.".into());
            }
            bluetooth.prepare(generation, index)?;
            if let Ok(state) = bluetooth.retry() {
                return Ok(state);
            }
            bluetooth.status().inspect_err(|_| {
                let _ = bluetooth.disconnect();
            })
        })
        .await
}

#[tauri::command]
pub async fn desktop_bluetooth_status(
    receiver: State<'_, BluetoothReceiver>,
) -> Result<PlaybackState, String> {
    receiver.run(Bluetooth::status).await
}

#[tauri::command]
pub async fn desktop_bluetooth_retry(
    receiver: State<'_, BluetoothReceiver>,
) -> Result<PlaybackState, String> {
    receiver.run(Bluetooth::retry).await
}

#[tauri::command]
pub async fn desktop_bluetooth_disconnect(
    receiver: State<'_, BluetoothReceiver>,
) -> Result<(), String> {
    receiver.run(Bluetooth::disconnect).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_rejects_new_bluetooth_and_network_operations() {
        let receiver = BluetoothReceiver::default();
        assert!(receiver.idle_guard().is_ok());
        receiver.shutdown();
        assert!(receiver.idle_guard().is_err());
        assert!(tauri::async_runtime::block_on(receiver.run(Bluetooth::status)).is_err());
    }
}
