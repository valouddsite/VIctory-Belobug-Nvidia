//! Streamline startup-order contract for the future native backend.
//!
//! This module is independent of NVIDIA headers and DLLs. It provides a
//! testable guard for lifecycle ordering; it does not load Streamline, call
//! slInit, bind a D3D12 device, or activate DLSS.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsApi { Dxgi, Direct3D12 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamlinePhase { Cold, Initialized, DeviceBound, FeatureSupportChecked, Shutdown }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupOrderError {
    InitializationAlreadyAttempted,
    InitializationTooLate,
    InitializationRequired,
    DeviceBindingBeforeInitialization,
    FeatureQueryBeforeDeviceBinding,
    ShutdownBeforeInitialization,
    AlreadyShutdown,
}

/// CPU-side lifecycle contract owned by the process/renderer bootstrap.
/// Advance a phase only after its corresponding real Streamline operation succeeds.
/// This type does not intercept graphics API calls automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamlineStartupContract {
    phase: StreamlinePhase,
    graphics_api_seen: bool,
}

impl Default for StreamlineStartupContract {
    fn default() -> Self { Self::new() }
}

impl StreamlineStartupContract {
    pub const fn new() -> Self {
        Self { phase: StreamlinePhase::Cold, graphics_api_seen: false }
    }

    pub const fn phase(&self) -> StreamlinePhase { self.phase }

    /// Report the first DXGI/D3D12 boundary. A call before initialization
    /// permanently makes a later Streamline initialization invalid.
    pub fn note_graphics_api_use(&mut self, _api: GraphicsApi) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::Cold => {
                self.graphics_api_seen = true;
                Err(StartupOrderError::InitializationRequired)
            }
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => Ok(()),
        }
    }

    /// Call only after the real slInit operation succeeds.
    pub fn mark_initialized(&mut self) -> Result<(), StartupOrderError> {
        if self.graphics_api_seen { return Err(StartupOrderError::InitializationTooLate); }
        match self.phase {
            StreamlinePhase::Cold => { self.phase = StreamlinePhase::Initialized; Ok(()) }
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => Err(StartupOrderError::InitializationAlreadyAttempted),
        }
    }

    /// Call only after slSetD3DDevice succeeds for the renderer device.
    pub fn mark_device_bound(&mut self) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::Initialized => { self.phase = StreamlinePhase::DeviceBound; Ok(()) }
            StreamlinePhase::Cold => Err(StartupOrderError::DeviceBindingBeforeInitialization),
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => Err(StartupOrderError::InitializationAlreadyAttempted),
        }
    }

    /// Call only after the adapter's DLSS feature-support query completes.
    pub fn mark_feature_support_checked(&mut self) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::DeviceBound => { self.phase = StreamlinePhase::FeatureSupportChecked; Ok(()) }
            StreamlinePhase::Cold | StreamlinePhase::Initialized => Err(StartupOrderError::FeatureQueryBeforeDeviceBinding),
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            StreamlinePhase::FeatureSupportChecked => Err(StartupOrderError::InitializationAlreadyAttempted),
        }
    }

    /// Call after slShutdown and before destroying DXGI/D3D12 objects.
    pub fn mark_shutdown(&mut self) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::Cold => Err(StartupOrderError::ShutdownBeforeInitialization),
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => { self.phase = StreamlinePhase::Shutdown; Ok(()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GraphicsApi, StartupOrderError, StreamlinePhase, StreamlineStartupContract};

    #[test]
    fn initialization_must_precede_first_graphics_api_call() {
        let mut c = StreamlineStartupContract::new();
        assert_eq!(c.note_graphics_api_use(GraphicsApi::Dxgi), Err(StartupOrderError::InitializationRequired));
        assert_eq!(c.mark_initialized(), Err(StartupOrderError::InitializationTooLate));
        assert_eq!(c.phase(), StreamlinePhase::Cold);
    }

    #[test]
    fn device_binding_and_feature_query_follow_initialization() {
        let mut c = StreamlineStartupContract::new();
        c.mark_initialized().unwrap();
        assert_eq!(c.mark_feature_support_checked(), Err(StartupOrderError::FeatureQueryBeforeDeviceBinding));
        c.mark_device_bound().unwrap();
        c.mark_feature_support_checked().unwrap();
        assert_eq!(c.phase(), StreamlinePhase::FeatureSupportChecked);
    }

    #[test]
    fn graphics_api_use_is_allowed_after_initialization() {
        let mut c = StreamlineStartupContract::new();
        c.mark_initialized().unwrap();
        assert_eq!(c.note_graphics_api_use(GraphicsApi::Direct3D12), Ok(()));
    }

    #[test]
    fn shutdown_is_terminal() {
        let mut c = StreamlineStartupContract::new();
        c.mark_initialized().unwrap();
        c.mark_shutdown().unwrap();
        assert_eq!(c.note_graphics_api_use(GraphicsApi::Dxgi), Err(StartupOrderError::AlreadyShutdown));
        assert_eq!(c.mark_device_bound(), Err(StartupOrderError::AlreadyShutdown));
    }

    #[test]
    fn initialization_cannot_be_repeated() {
        let mut c = StreamlineStartupContract::new();
        c.mark_initialized().unwrap();
        assert_eq!(c.mark_initialized(), Err(StartupOrderError::InitializationAlreadyAttempted));
    }
}
