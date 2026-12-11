//! Windows A2DP capture-path recovery.

mod policy;

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_impl;

#[cfg(windows)]
pub use windows_impl::CaptureRecoveryWorker;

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
}
