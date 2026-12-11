//! Windows A2DP capture-path recovery.

#[cfg(any(windows, test))]
mod policy;

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_impl;

#[cfg(windows)]
pub use windows_impl::{CapturePathState, CaptureRecoveryWorker};

/// Observed state of the A2DP capture path for a selected source.
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapturePathState {
    /// No capture-path observation is available yet.
    Unknown,
    /// Windows reports a connected A2DP capture path.
    Connected,
    /// Windows reports no connected A2DP capture path.
    Disconnected,
}

/// A disabled recovery worker on platforms without Windows audio sessions.
#[cfg(not(windows))]
#[derive(Debug, Default)]
pub struct CaptureRecoveryWorker;

#[cfg(not(windows))]
impl CaptureRecoveryWorker {
    /// Creates a disabled worker.
    ///
    /// # Errors
    ///
    /// This stub does not return errors.
    pub fn start(_device_id: String) -> Result<Self, String> {
        Ok(Self)
    }

    /// Leaves the disabled worker stopped.
    pub fn stop(&mut self) {}

    /// Reports an unknown A2DP capture path on unsupported platforms.
    #[must_use]
    pub const fn path_state(&self) -> CapturePathState {
        CapturePathState::Unknown
    }
}
