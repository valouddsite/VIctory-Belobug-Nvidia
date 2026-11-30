//! Optional NVIDIA Streamline bootstrap and lifecycle contract.
//!
//! The native bridge is compiled only when `VICTORY_STREAMLINE_SDK_DIR`
//! points to an official Streamline SDK checkout. At runtime the signed
//! `sl.interposer.dll` and its plugins are loaded from
//! `VICTORY_STREAMLINE_DIR` (or the executable's `Streamline/bin/x64` folder).
//! Without either dependency, the renderer keeps its existing non-DLSS path.

use std::sync::OnceLock;

/// Render-resolution bounds returned by the loaded Streamline DLSS plugin.
/// Advisory only until the host renderer resizes its scene targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DlssOptimalSettings {
    pub render_width: u32,
    pub render_height: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub max_width: u32,
    pub max_height: u32,
}

/// One-entry cache for successful plugin settings. Platform-independent so
/// its matching and replacement behavior can be unit-tested without the SDK.
#[cfg(any(all(windows, victory_streamline_sdk), test))]
#[derive(Debug, Default)]
struct OptimalSettingsCache {
    entry: Option<(crate::dlss::Quality, u32, u32, bool, DlssOptimalSettings)>,
}

#[cfg(any(all(windows, victory_streamline_sdk), test))]
impl OptimalSettingsCache {
    fn get(
        &self,
        quality: crate::dlss::Quality,
        output_width: u32,
        output_height: u32,
        hdr: bool,
    ) -> Option<DlssOptimalSettings> {
        self.entry.and_then(|(q, width, height, cached_hdr, settings)| {
            (q == quality && width == output_width && height == output_height && cached_hdr == hdr)
                .then_some(settings)
        })
    }

    fn insert(
        &mut self,
        quality: crate::dlss::Quality,
        output_width: u32,
        output_height: u32,
        hdr: bool,
        settings: DlssOptimalSettings,
    ) {
        self.entry = Some((quality, output_width, output_height, hdr, settings));
    }
}

/// Why a plugin-provided optimal-resolution result was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssOptimalSettingsError {
    ZeroDimension,
    ExtentTooLarge,
    InvalidBounds,
    RecommendedExtentOutsideBounds,
}

impl DlssOptimalSettings {
    /// Reject malformed plugin output before it can influence renderer planning.
    ///
    /// Streamline's values are advisory, but every extent must still be a
    /// valid non-zero D3D12 2D texture extent and the recommended size must
    /// lie inside the plugin's reported bounds.
    pub fn validate(self) -> Result<Self, DlssOptimalSettingsError> {
        const MAX_TEXTURE_DIMENSION: u32 = 16_384;
        let dimensions = [
            self.render_width, self.render_height,
            self.min_width, self.min_height,
            self.max_width, self.max_height,
        ];
        if dimensions.contains(&0) {
            return Err(DlssOptimalSettingsError::ZeroDimension);
        }
        if dimensions.iter().any(|&value| value > MAX_TEXTURE_DIMENSION) {
            return Err(DlssOptimalSettingsError::ExtentTooLarge);
        }
        if self.min_width > self.max_width || self.min_height > self.max_height {
            return Err(DlssOptimalSettingsError::InvalidBounds);
        }
        if self.render_width < self.min_width
            || self.render_width > self.max_width
            || self.render_height < self.min_height
            || self.render_height > self.max_height
        {
            return Err(DlssOptimalSettingsError::RecommendedExtentOutsideBounds);
        }
        Ok(self)
    }
}

#[cfg(any(all(windows, victory_streamline_sdk), test))]
fn quality_mode_code(quality: crate::dlss::Quality) -> i32 {
    match quality {
        crate::dlss::Quality::Quality => 0,
        crate::dlss::Quality::Balanced => 1,
        crate::dlss::Quality::Performance => 2,
        crate::dlss::Quality::UltraPerformance => 3,
    }
}
#[cfg(all(windows, victory_streamline_sdk))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(all(windows, victory_streamline_sdk))]
use std::sync::Mutex;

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

/// CPU-side lifecycle contract. State advances only after the matching
/// native Streamline call has succeeded.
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

    /// Report a graphics API boundary. A call before initialization makes
    /// any later Streamline initialization invalid.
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

    pub fn mark_initialized(&mut self) -> Result<(), StartupOrderError> {
        if self.graphics_api_seen { return Err(StartupOrderError::InitializationTooLate); }
        match self.phase {
            StreamlinePhase::Cold => { self.phase = StreamlinePhase::Initialized; Ok(()) }
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => Err(StartupOrderError::InitializationAlreadyAttempted),
        }
    }

    pub fn mark_device_bound(&mut self) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::Initialized => { self.phase = StreamlinePhase::DeviceBound; Ok(()) }
            StreamlinePhase::Cold => Err(StartupOrderError::DeviceBindingBeforeInitialization),
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => Err(StartupOrderError::InitializationAlreadyAttempted),
        }
    }

    pub fn mark_feature_support_checked(&mut self) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::DeviceBound => { self.phase = StreamlinePhase::FeatureSupportChecked; Ok(()) }
            StreamlinePhase::Cold | StreamlinePhase::Initialized => Err(StartupOrderError::FeatureQueryBeforeDeviceBinding),
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            StreamlinePhase::FeatureSupportChecked => Err(StartupOrderError::InitializationAlreadyAttempted),
        }
    }

    pub fn mark_shutdown(&mut self) -> Result<(), StartupOrderError> {
        match self.phase {
            StreamlinePhase::Cold => Err(StartupOrderError::ShutdownBeforeInitialization),
            StreamlinePhase::Shutdown => Err(StartupOrderError::AlreadyShutdown),
            _ => { self.phase = StreamlinePhase::Shutdown; Ok(()) }
        }
    }
}

static PREPARED: OnceLock<bool> = OnceLock::new();
#[cfg(all(windows, victory_streamline_sdk))]
static INITIALIZED: AtomicBool = AtomicBool::new(false);
#[cfg(all(windows, victory_streamline_sdk))]
static DLSS_SUPPORTED: AtomicBool = AtomicBool::new(false);
#[cfg(all(windows, victory_streamline_sdk))]
static CONTRACT: Mutex<StreamlineStartupContract> = Mutex::new(StreamlineStartupContract::new());

#[cfg(all(windows, victory_streamline_sdk))]
unsafe extern "C" {
    fn victory_streamline_init(plugin_dir: *const u16) -> i32;
    fn victory_streamline_check_dlss(luid: *const u8, luid_size: u32) -> i32;
    fn victory_streamline_set_device(device: *mut std::ffi::c_void) -> i32;
    fn victory_streamline_shutdown() -> i32;
    fn victory_streamline_dlss_optimal_settings(
        mode: i32, output_width: u32, output_height: u32, hdr: i32,
        render_width: *mut u32, render_height: *mut u32,
        min_width: *mut u32, min_height: *mut u32,
        max_width: *mut u32, max_height: *mut u32,
    ) -> i32;
}

#[cfg(all(windows, victory_streamline_sdk))]
fn initialize_native() -> bool {
    use std::os::windows::ffi::OsStrExt;

    let dir = std::env::var_os("VICTORY_STREAMLINE_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
            [
                exe_dir.join("Streamline").join("bin").join("x64"),
                exe_dir.join("bin").join("x64"),
            ].into_iter().find(|candidate| candidate.is_dir())
        });
    let Some(dir) = dir else {
        tracing::info!("DLSS: Streamline SDK was enabled at build time, but no runtime directory was found; using the normal renderer");
        return false;
    };
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: the path is NUL-terminated UTF-16 and remains alive for the call.
    let result = unsafe { victory_streamline_init(wide.as_ptr()) };
    if result != 0 {
        tracing::warn!(result, path = %dir.display(), "DLSS: Streamline initialization failed; using the normal renderer");
        return false;
    }
    if let Err(error) = CONTRACT.lock().unwrap_or_else(|e| e.into_inner()).mark_initialized() {
        tracing::error!(?error, "DLSS: internal Streamline lifecycle contract rejected successful initialization");
        return false;
    }
    INITIALIZED.store(true, Ordering::Release);
    // This adapter-independent check is deliberately made before Agility or
    // any DXGI/D3D12 API is touched.
    // SAFETY: null LUID requests Streamline's general OS/driver compatibility check.
    let support = unsafe { victory_streamline_check_dlss(std::ptr::null(), 0) };
    if support == 0 {
        tracing::info!("DLSS: Streamline initialized and reports general DLSS compatibility");
    } else {
        tracing::warn!(result = support, "DLSS: no generally supported adapter/driver was reported; normal rendering remains available");
    }
    true
}

#[cfg(not(all(windows, victory_streamline_sdk)))]
fn initialize_native() -> bool {
    tracing::debug!("DLSS: native Streamline bridge is not built (set VICTORY_STREAMLINE_SDK_DIR when building on Windows); using the normal renderer");
    false
}

/// Initialize Streamline before the first DXGI/D3D12 API call.
///
/// This is a no-op fallback when the optional SDK bridge was not built or
/// the signed runtime DLLs are not installed. It must not be called in DllMain.
pub fn prepare() {
    let _ = PREPARED.get_or_init(initialize_native);
}

#[cfg(all(windows, victory_streamline_sdk))]
pub(crate) fn bind_device(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) {
    if !INITIALIZED.load(Ordering::Acquire) { return; }
    use windows::core::Interface;

    // SAFETY: the live D3D12 device is retained by Host for the process run.
    let result = unsafe { victory_streamline_set_device(device.as_raw()) };
    if result != 0 {
        tracing::warn!(result, "DLSS: slSetD3DDevice failed; using the normal renderer");
        return;
    }
    if let Err(error) = CONTRACT.lock().unwrap_or_else(|e| e.into_inner()).mark_device_bound() {
        tracing::error!(?error, "DLSS: device-binding lifecycle contract failed");
        return;
    }
    // Query the exact adapter selected by the existing host-device policy.
    let luid = unsafe { device.GetAdapterLuid() };
    let result = unsafe {
        victory_streamline_check_dlss(
            std::ptr::from_ref(&luid).cast::<u8>(),
            std::mem::size_of_val(&luid) as u32,
        )
    };
    if let Err(error) = CONTRACT.lock().unwrap_or_else(|e| e.into_inner()).mark_feature_support_checked() {
        tracing::error!(?error, "DLSS: feature-query lifecycle contract failed");
        return;
    }
    DLSS_SUPPORTED.store(result == 0, Ordering::Release);
    if result == 0 {
        tracing::info!("DLSS: selected D3D12 adapter reports DLSS support");
    } else {
        tracing::warn!(result, "DLSS: selected adapter does not support DLSS; using the normal renderer");
    }
}

#[cfg(all(windows, not(victory_streamline_sdk)))]
pub(crate) fn bind_device(_device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) {}

/// Query the loaded DLSS plugin for its recommended source resolution.
/// The renderer does not yet consume this result to resize guest scene targets.
pub fn optimal_settings(quality: crate::dlss::Quality, output_width: u32, output_height: u32, hdr: bool) -> Option<DlssOptimalSettings> {
    if output_width == 0 || output_height == 0 { return None; }
    #[cfg(all(windows, victory_streamline_sdk))]
    {
        // Streamline's feature functions are documented as not thread-safe.
        // Serialize calls and retain successful results for an unchanged
        // output extent/quality/HDR tuple instead of querying on every frame.
        static CACHE: OnceLock<std::sync::Mutex<OptimalSettingsCache>> = OnceLock::new();
        let mut cache = CACHE.get_or_init(|| std::sync::Mutex::new(OptimalSettingsCache::default()))
            .lock().unwrap_or_else(|e| e.into_inner());
        if let Some(settings) = cache.get(quality, output_width, output_height, hdr) {
            return Some(settings);
        }
        if !INITIALIZED.load(Ordering::Acquire) || !DLSS_SUPPORTED.load(Ordering::Acquire) { return None; }
        let phase = CONTRACT.lock().unwrap_or_else(|e| e.into_inner()).phase();
        if phase != StreamlinePhase::FeatureSupportChecked { return None; }
        let (mut width, mut height, mut min_width, mut min_height, mut max_width, mut max_height) = (0, 0, 0, 0, 0, 0);
        // SAFETY: all output pointers refer to live local u32 values; the bridge validates dimensions.
        let result = unsafe {
            victory_streamline_dlss_optimal_settings(
                quality_mode_code(quality), output_width, output_height, i32::from(hdr),
                &mut width, &mut height, &mut min_width, &mut min_height,
                &mut max_width, &mut max_height,
            )
        };
        if result != 0 {
            tracing::warn!(result, output_width, output_height, "DLSS: optimal-resolution query failed");
            return None;
        }
        let settings = DlssOptimalSettings {
            render_width: width,
            render_height: height,
            min_width,
            min_height,
            max_width,
            max_height,
        };
        match settings.validate() {
            Ok(settings) => {
                cache.insert(quality, output_width, output_height, hdr, settings);
                Some(settings)
            }
            Err(error) => {
                tracing::warn!(?error, output_width, output_height, ?settings, "DLSS: plugin returned invalid optimal-resolution bounds");
                None
            }
        }
    }
    #[cfg(not(all(windows, victory_streamline_sdk)))]
    {
        let _ = (quality, output_width, output_height, hdr);
        None
    }
}
/// Shut down Streamline after the GPU-using command has finished. The host
/// D3D12 device is process-owned and remains alive until process exit.
pub fn shutdown() {
    #[cfg(all(windows, victory_streamline_sdk))]
    if INITIALIZED.swap(false, Ordering::AcqRel) {
        // SAFETY: shutdown is called on the main thread after the run ends.
        let result = unsafe { victory_streamline_shutdown() };
        if result == 0 {
            if let Err(error) = CONTRACT.lock().unwrap_or_else(|e| e.into_inner()).mark_shutdown() {
                tracing::error!(?error, "DLSS: shutdown lifecycle contract failed");
            }
            tracing::info!("DLSS: Streamline shut down");
        } else {
            tracing::warn!(result, "DLSS: slShutdown reported an error");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{quality_mode_code, GraphicsApi, StartupOrderError, StreamlinePhase, StreamlineStartupContract};

    #[test]
    fn optimal_settings_cache_requires_exact_dimensions_quality_and_hdr() {
        use crate::dlss::Quality;
        let settings = super::DlssOptimalSettings {
            render_width: 1280, render_height: 720,
            min_width: 640, min_height: 360,
            max_width: 1920, max_height: 1080,
        };
        let mut cache = super::OptimalSettingsCache::default();
        assert_eq!(cache.get(Quality::Quality, 1920, 1080, false), None);
        cache.insert(Quality::Quality, 1920, 1080, false, settings);
        assert_eq!(cache.get(Quality::Quality, 1920, 1080, false), Some(settings));
        assert_eq!(cache.get(Quality::Balanced, 1920, 1080, false), None);
        assert_eq!(cache.get(Quality::Quality, 2560, 1440, false), None);
        assert_eq!(cache.get(Quality::Quality, 1920, 1080, true), None);
    }

    #[test]
    fn optimal_settings_cache_replaces_previous_entry() {
        use crate::dlss::Quality;
        let first = super::DlssOptimalSettings {
            render_width: 1280, render_height: 720,
            min_width: 640, min_height: 360,
            max_width: 1920, max_height: 1080,
        };
        let second = super::DlssOptimalSettings {
            render_width: 1707, render_height: 960,
            min_width: 853, min_height: 480,
            max_width: 2560, max_height: 1440,
        };
        let mut cache = super::OptimalSettingsCache::default();
        cache.insert(Quality::Quality, 1920, 1080, false, first);
        cache.insert(Quality::Balanced, 2560, 1440, false, second);
        assert_eq!(cache.get(Quality::Quality, 1920, 1080, false), None);
        assert_eq!(cache.get(Quality::Balanced, 2560, 1440, false), Some(second));
    }

    #[test]
    fn quality_presets_map_to_streamline_dlss_modes() {
        use crate::dlss::Quality;
        assert_eq!(quality_mode_code(Quality::Quality), 0);
        assert_eq!(quality_mode_code(Quality::Balanced), 1);
        assert_eq!(quality_mode_code(Quality::Performance), 2);
        assert_eq!(quality_mode_code(Quality::UltraPerformance), 3);
    }

    #[test]
    fn optimal_settings_reject_zero_output_extent() {
        assert!(super::optimal_settings(crate::dlss::Quality::Quality, 0, 1440, false).is_none());
        assert!(super::optimal_settings(crate::dlss::Quality::Quality, 2560, 0, false).is_none());
    }

    #[test]
    fn optimal_settings_accept_a_recommendation_inside_plugin_bounds() {
        let settings = super::DlssOptimalSettings {
            render_width: 1707, render_height: 960,
            min_width: 1280, min_height: 720,
            max_width: 2560, max_height: 1440,
        };
        assert_eq!(settings.validate(), Ok(settings));
    }

    #[test]
    fn optimal_settings_reject_zero_or_oversized_dimensions() {
        use super::DlssOptimalSettingsError as Error;
        let zero = super::DlssOptimalSettings {
            render_width: 0, render_height: 960,
            min_width: 1280, min_height: 720,
            max_width: 2560, max_height: 1440,
        };
        assert_eq!(zero.validate(), Err(Error::ZeroDimension));
        let oversized = super::DlssOptimalSettings {
            render_width: 1707, render_height: 960,
            min_width: 1280, min_height: 720,
            max_width: 16_385, max_height: 1440,
        };
        assert_eq!(oversized.validate(), Err(Error::ExtentTooLarge));
    }

    #[test]
    fn optimal_settings_reject_inverted_bounds() {
        let settings = super::DlssOptimalSettings {
            render_width: 1707, render_height: 960,
            min_width: 1800, min_height: 720,
            max_width: 1600, max_height: 1440,
        };
        assert_eq!(settings.validate(), Err(super::DlssOptimalSettingsError::InvalidBounds));
    }

    #[test]
    fn optimal_settings_reject_recommendations_outside_bounds() {
        let settings = super::DlssOptimalSettings {
            render_width: 2700, render_height: 960,
            min_width: 1280, min_height: 720,
            max_width: 2560, max_height: 1440,
        };
        assert_eq!(settings.validate(), Err(super::DlssOptimalSettingsError::RecommendedExtentOutsideBounds));
    }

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
