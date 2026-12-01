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


/// All GPU resources and camera constants for one exact guest frame.
/// Matrix values are row-major, matching the pinned Streamline 2.14.16 ABI.
#[derive(Debug, Clone, Copy)]
pub struct DlssFrameSubmission {
    pub frame_index: u64,
    pub mode: crate::dlss::Quality,
    pub hdr: bool,
    pub command_list: *mut std::ffi::c_void,
    pub color: *mut std::ffi::c_void,
    pub color_state: u32,
    pub depth: *mut std::ffi::c_void,
    pub depth_state: u32,
    pub motion_vectors: *mut std::ffi::c_void,
    pub motion_vectors_state: u32,
    pub output: *mut std::ffi::c_void,
    pub output_state: u32,
    pub render_width: u32,
    pub render_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub color_extent: [u32; 2],
    pub depth_extent: [u32; 2],
    pub motion_vectors_extent: [u32; 2],
    pub motion_vectors_format: u32,
    pub camera_view_to_clip: [[f32; 4]; 4],
    pub clip_to_camera_view: [[f32; 4]; 4],
    pub clip_to_prev_clip: [[f32; 4]; 4],
    pub prev_clip_to_clip: [[f32; 4]; 4],
    pub jitter_pixels: [f32; 2],
    pub motion_vector_scale: [f32; 2],
    pub camera_position: [f32; 3],
    pub camera_up: [f32; 3],
    pub camera_right: [f32; 3],
    pub camera_forward: [f32; 3],
    pub camera_near: f32,
    pub camera_far: f32,
    pub camera_fov_radians: f32,
    pub camera_aspect_ratio: f32,
    pub depth_inverted: bool,
    pub camera_motion_included: bool,
    pub motion_vectors_3d: bool,
    pub reset_history: bool,
    pub orthographic: bool,
    pub motion_vectors_dilated: bool,
    pub motion_vectors_jittered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssSubmissionError {
    StreamlineUnavailable,
    InvalidFrameIndex,
    NullResource,
    AliasedResources,
    InvalidExtent,
    InvalidCameraMetadata,
    Streamline(i32),
}

/// Reject singular transforms before their inverse/projection data crosses the FFI boundary.
fn matrix_is_invertible(matrix: &[[f32; 4]; 4]) -> bool {
    let mut work = [[0.0_f64; 4]; 4];
    for row in 0..4 {
        for column in 0..4 {
            work[row][column] = f64::from(matrix[row][column]);
        }
    }
    for pivot in 0..4 {
        let best = (pivot..4).max_by(|&left, &right| {
            work[left][pivot].abs().total_cmp(&work[right][pivot].abs())
        }).unwrap_or(pivot);
        if work[best][pivot].abs() <= 1.0e-8 {
            return false;
        }
        if best != pivot {
            work.swap(best, pivot);
        }
        let divisor = work[pivot][pivot];
        for column in pivot..4 {
            work[pivot][column] /= divisor;
        }
        for row in 0..4 {
            if row == pivot {
                continue;
            }
            let factor = work[row][pivot];
            for column in pivot..4 {
                work[row][column] -= factor * work[pivot][column];
            }
        }
    }
    true
}

impl DlssFrameSubmission {
    fn validate(&self) -> Result<(), DlssSubmissionError> {
        if self.frame_index > u64::from(u32::MAX) {
            return Err(DlssSubmissionError::InvalidFrameIndex);
        }
        if self.command_list.is_null() || self.color.is_null() || self.depth.is_null()
            || self.motion_vectors.is_null() || self.output.is_null() {
            return Err(DlssSubmissionError::NullResource);
        }
        // Streamline reads three independent inputs and writes a dedicated
        // output. Aliasing any of these resources can create read/write hazards
        // or silently overwrite source data, so reject it before crossing FFI.
        let resources = [
            self.color as usize,
            self.depth as usize,
            self.motion_vectors as usize,
            self.output as usize,
        ];
        for index in 0..resources.len() {
            if resources[index + 1..].contains(&resources[index]) {
                return Err(DlssSubmissionError::AliasedResources);
            }
        }
        if resources.contains(&(self.command_list as usize)) {
            return Err(DlssSubmissionError::AliasedResources);
        }
        const MAX_TEXTURE_DIMENSION: u32 = 16_384;
        if self.render_width == 0 || self.render_height == 0
            || self.output_width <= self.render_width || self.output_height <= self.render_height
            || [self.render_width, self.render_height, self.output_width, self.output_height]
                .iter().any(|&v| v > MAX_TEXTURE_DIMENSION)
            || self.color_extent != [self.render_width, self.render_height]
            || self.depth_extent != [self.render_width, self.render_height]
            || self.motion_vectors_extent != [self.render_width, self.render_height]
            || !matches!(self.motion_vectors_format, 16 | 34) {
            return Err(DlssSubmissionError::InvalidExtent);
        }
        let matrices = [
            &self.camera_view_to_clip, &self.clip_to_camera_view,
            &self.clip_to_prev_clip, &self.prev_clip_to_clip,
        ];
        if matrices.iter().any(|m| {
            m.iter().flatten().any(|v| !v.is_finite()) || !matrix_is_invertible(m)
        })
            || self.jitter_pixels.iter().any(|v| !v.is_finite() || !(-0.5..0.5).contains(v))
            || self.motion_vector_scale.iter().any(|v| !v.is_finite() || *v == 0.0)
            || self.camera_position.iter().chain(self.camera_up.iter())
                .chain(self.camera_right.iter()).chain(self.camera_forward.iter())
                .any(|v| !v.is_finite())
            || !self.camera_near.is_finite() || !self.camera_far.is_finite()
            || !self.camera_fov_radians.is_finite() || !self.camera_aspect_ratio.is_finite()
            || self.camera_near <= 0.0 || self.camera_far <= self.camera_near
            || self.camera_fov_radians <= 0.0 || self.camera_fov_radians >= std::f32::consts::PI
            || self.camera_aspect_ratio <= 0.0 {
            return Err(DlssSubmissionError::InvalidCameraMetadata);
        }
        Ok(())
    }
}

#[cfg(all(windows, victory_streamline_sdk))]
unsafe extern "C" {
    fn victory_streamline_init(plugin_dir: *const u16) -> i32;
    fn victory_streamline_check_dlss(luid: *const u8, luid_size: u32) -> i32;
    fn victory_streamline_set_device(device: *mut std::ffi::c_void) -> i32;
    fn victory_streamline_shutdown() -> i32;
    fn victory_streamline_evaluate_dlss(
        frame_index: u32, mode: i32, hdr: i32, command_list: *mut std::ffi::c_void,
        color: *mut std::ffi::c_void, color_state: u32,
        depth: *mut std::ffi::c_void, depth_state: u32,
        motion: *mut std::ffi::c_void, motion_state: u32,
        output: *mut std::ffi::c_void, output_state: u32,
        render_width: u32, render_height: u32, output_width: u32, output_height: u32,
        camera_view_to_clip: *const f32, clip_to_camera_view: *const f32,
        clip_to_prev_clip: *const f32, prev_clip_to_clip: *const f32,
        jitter_x: f32, jitter_y: f32, mvec_scale_x: f32, mvec_scale_y: f32,
        camera_position: *const f32, camera_up: *const f32,
        camera_right: *const f32, camera_forward: *const f32,
        camera_near: f32, camera_far: f32, camera_fov: f32, camera_aspect: f32,
        depth_inverted: i32, camera_motion_included: i32, motion_vectors_3d: i32,
        reset_history: i32, orthographic: i32, motion_vectors_dilated: i32,
        motion_vectors_jittered: i32,
    ) -> i32;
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

/// Submit one fully-described frame to Streamline DLSS SR.
///
/// # Safety
/// Every native pointer must identify a live D3D12 object of the documented
/// type, owned by the device bound to Streamline. The command list must be
/// recording on that device, all source contents must be complete before the
/// tagged commands, and the caller must restore/re-establish command-list state
/// after Streamline evaluation before recording further dependent work.
/// Matrices, resource states, motion-vector conventions and camera metadata
/// must come from this same guest frame; guessed values are not accepted.
pub unsafe fn evaluate_dlss_frame(
    submission: &DlssFrameSubmission,
) -> Result<(), DlssSubmissionError> {
    submission.validate()?;
    #[cfg(all(windows, victory_streamline_sdk))]
    {
        if !INITIALIZED.load(Ordering::Acquire) || !DLSS_SUPPORTED.load(Ordering::Acquire) {
            return Err(DlssSubmissionError::StreamlineUnavailable);
        }
        let flatten = |m: &[[f32; 4]; 4]| m.as_ptr().cast::<f32>();
        let mode = quality_mode_code(submission.mode);
        // SAFETY: upheld by the caller contract; all pointers refer to live
        // resources or fixed-size arrays for the duration of this call.
        let result = unsafe {
            victory_streamline_evaluate_dlss(
                submission.frame_index as u32, mode, submission.hdr as i32,
                submission.command_list,
                submission.color, submission.color_state,
                submission.depth, submission.depth_state,
                submission.motion_vectors, submission.motion_vectors_state,
                submission.output, submission.output_state,
                submission.render_width, submission.render_height,
                submission.output_width, submission.output_height,
                flatten(&submission.camera_view_to_clip),
                flatten(&submission.clip_to_camera_view),
                flatten(&submission.clip_to_prev_clip),
                flatten(&submission.prev_clip_to_clip),
                submission.jitter_pixels[0], submission.jitter_pixels[1],
                submission.motion_vector_scale[0], submission.motion_vector_scale[1],
                submission.camera_position.as_ptr(), submission.camera_up.as_ptr(),
                submission.camera_right.as_ptr(), submission.camera_forward.as_ptr(),
                submission.camera_near, submission.camera_far,
                submission.camera_fov_radians, submission.camera_aspect_ratio,
                submission.depth_inverted as i32, submission.camera_motion_included as i32,
                submission.motion_vectors_3d as i32, submission.reset_history as i32,
                submission.orthographic as i32, submission.motion_vectors_dilated as i32,
                submission.motion_vectors_jittered as i32,
            )
        };
        if result == 0 { Ok(()) } else { Err(DlssSubmissionError::Streamline(result)) }
    }
    #[cfg(not(all(windows, victory_streamline_sdk)))]
    {
        Err(DlssSubmissionError::StreamlineUnavailable)
    }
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

#[cfg(test)]
mod dlss_submission_validation_tests {
    use super::{DlssFrameSubmission, DlssSubmissionError};
    use crate::dlss::Quality;
    use std::ffi::c_void;
    use std::ptr::NonNull;

    fn valid_submission() -> DlssFrameSubmission {
        let resource = |address| NonNull::<c_void>::new(address as *mut c_void).unwrap().as_ptr();
        let identity = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        DlssFrameSubmission {
            frame_index: 7,
            mode: Quality::Quality,
            hdr: false,
            command_list: resource(1),
            color: resource(2),
            color_state: 0,
            depth: resource(3),
            depth_state: 0,
            motion_vectors: resource(4),
            motion_vectors_state: 0,
            output: resource(5),
            output_state: 0,
            render_width: 1280,
            render_height: 720,
            output_width: 1920,
            output_height: 1080,
            color_extent: [1280, 720],
            depth_extent: [1280, 720],
            motion_vectors_extent: [1280, 720],
            motion_vectors_format: 34,
            camera_view_to_clip: identity,
            clip_to_camera_view: identity,
            clip_to_prev_clip: identity,
            prev_clip_to_clip: identity,
            jitter_pixels: [0.125, -0.25],
            motion_vector_scale: [1.0, 1.0],
            camera_position: [0.0, 0.0, 0.0],
            camera_up: [0.0, 1.0, 0.0],
            camera_right: [1.0, 0.0, 0.0],
            camera_forward: [0.0, 0.0, 1.0],
            camera_near: 0.1,
            camera_far: 1000.0,
            camera_fov_radians: 1.0,
            camera_aspect_ratio: 16.0 / 9.0,
            depth_inverted: false,
            camera_motion_included: true,
            motion_vectors_3d: false,
            reset_history: false,
            orthographic: false,
            motion_vectors_dilated: false,
            motion_vectors_jittered: false,
        }
    }

    #[test]
    fn accepts_complete_same_frame_submission_metadata() {
        assert_eq!(valid_submission().validate(), Ok(()));
    }

    #[test]
    fn rejects_aliased_input_and_output_resources() {
        let mut submission = valid_submission();
        submission.depth = submission.color;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::AliasedResources));

        submission = valid_submission();
        submission.output = submission.motion_vectors;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::AliasedResources));
    }

    #[test]
    fn rejects_resource_pointer_aliasing_the_command_list() {
        let mut submission = valid_submission();
        submission.output = submission.command_list;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::AliasedResources));
    }

    #[test]
    fn rejects_null_d3d12_objects() {
        let mut submission = valid_submission();
        submission.motion_vectors = std::ptr::null_mut();
        assert_eq!(submission.validate(), Err(DlssSubmissionError::NullResource));
    }

    #[test]
    fn rejects_mismatched_or_unsupported_motion_vector_resources() {
        let mut submission = valid_submission();
        submission.motion_vectors_extent = [640, 360];
        assert_eq!(submission.validate(), Err(DlssSubmissionError::InvalidExtent));
        submission = valid_submission();
        submission.motion_vectors_format = 28;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::InvalidExtent));
    }

    #[test]
    fn rejects_singular_camera_transforms() {
        let mut submission = valid_submission();
        submission.clip_to_prev_clip[3] = [0.0; 4];
        assert_eq!(
            submission.validate(),
            Err(DlssSubmissionError::InvalidCameraMetadata)
        );
    }

    #[test]
    fn rejects_non_finite_camera_matrices_and_out_of_range_jitter() {
        let mut submission = valid_submission();
        submission.camera_view_to_clip[0][0] = f32::NAN;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::InvalidCameraMetadata));
        submission = valid_submission();
        submission.jitter_pixels[1] = 0.5;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::InvalidCameraMetadata));
    }

    #[test]
    fn rejects_frame_indices_outside_streamline_token_range() {
        let mut submission = valid_submission();
        submission.frame_index = u64::from(u32::MAX) + 1;
        assert_eq!(submission.validate(), Err(DlssSubmissionError::InvalidFrameIndex));
    }
}

