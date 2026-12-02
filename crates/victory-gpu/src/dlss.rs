//! DLSS integration preflight and safe fallback.
//!
//! The current presentation path copies/composites the guest image into the
//! host swap chain. An optional Streamline bridge can be initialized when an
//! official SDK is supplied at build time, but the renderer does not yet expose
//! a complete, verified DLSS input set (especially per-frame motion vectors
//! and jitter) or evaluate/present a DLSS result. This module deliberately
//! never reports DLSS as active.
//!
//! Keep the input contract and output-resolution planning here so a later
//! Streamline backend can be added without silently enabling an incomplete
//! temporal upscaler.

use std::sync::OnceLock;

/// User-selectable DLSS quality preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    #[default]
    Quality,
    Balanced,
    Performance,
    UltraPerformance,
}

impl Quality {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "quality" => Some(Self::Quality),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            "ultra-performance" | "ultra_performance" => Some(Self::UltraPerformance),
            _ => None,
        }
    }

    /// Approximate internal-resolution scale used for planning only.
    /// The render path must not apply this until Streamline is operational.
    pub const fn scale(self) -> f32 {
        match self {
            Self::Quality => 0.6667,
            Self::Balanced => 0.58,
            Self::Performance => 0.5,
            Self::UltraPerformance => 0.3333,
        }
    }
}

/// Inputs that must be supplied and correctly tagged for temporal DLSS SR.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameInputs {
    pub color: bool,
    pub depth: bool,
    pub motion_vectors: bool,
    pub jitter: bool,
    pub exposure: bool,
}

impl FrameInputs {
    /// Returns the required inputs that are absent. Exposure is optional for
    /// SDR; the other four are required for a valid temporal evaluation.
    pub fn missing_required(self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if !self.color {
            missing.push("scene color");
        }
        if !self.depth {
            missing.push("depth");
        }
        if !self.motion_vectors {
            missing.push("motion vectors");
        }
        if !self.jitter {
            missing.push("sub-pixel jitter");
        }
        missing
    }

    pub fn ready(self) -> bool {
        self.missing_required().is_empty()
    }
}

/// Whether a DXGI format is one of NVIDIA DLSS SR's supported two-channel
/// floating-point motion-vector formats. This is format compatibility only;
/// it does not establish that a resource actually contains motion vectors.
pub const fn is_motion_vector_format(dxgi_format: u32) -> bool {
    matches!(dxgi_format, 16 | 34) // R32G32_FLOAT or R16G16_FLOAT
}

#[cfg(test)]
mod motion_vector_format_candidate_tests {
    use super::is_motion_vector_format;

    #[test]
    fn accepts_only_the_two_supported_float2_formats() {
        assert!(is_motion_vector_format(16));
        assert!(is_motion_vector_format(34));
        for format in [0, 10, 28, 33, 35, 41, 87] {
            assert!(!is_motion_vector_format(format), "unexpected format {format}");
        }
    }
}

/// Units used by the renderer when it writes motion-vector components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionVectorUnits {
    /// Motion vectors are expressed in render-resolution pixels.
    Pixels,
    /// Motion vectors are normalized to the render extent.
    Normalized,
}

/// Direction of the motion-vector displacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionVectorDirection {
    /// Vector points from the current pixel to its previous-frame location.
    CurrentToPrevious,
    /// Vector points from the previous-frame pixel to its current location.
    PreviousToCurrent,
}

/// Per-frame metadata needed before motion vectors and jitter can be tagged
/// for a future Streamline DLSS SR evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalFrameMetadata {
    pub render_width: u32,
    pub render_height: u32,
    pub motion_vector_width: u32,
    pub motion_vector_height: u32,
    pub motion_vector_scale_x: f32,
    pub motion_vector_scale_y: f32,
    /// Sub-pixel projection jitter in render-pixel units.
    pub jitter_x_pixels: f32,
    pub jitter_y_pixels: f32,
    pub motion_vector_units: MotionVectorUnits,
    pub motion_vector_direction: MotionVectorDirection,
    /// Must be false after camera cuts, resize or any temporal-history reset.
    pub previous_frame_valid: bool,
}

/// Rejection reasons for incomplete or ambiguous temporal metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalMetadataError {
    ZeroRenderExtent,
    ZeroMotionVectorExtent,
    ExtentTooLarge,
    MotionVectorExtentMismatch,
    InvalidMotionVectorScale,
    InvalidJitter,
    JitterOutOfRange,
    MissingPreviousFrame,
}

/// Validate metadata without guessing motion-vector conventions or modifying
/// renderer resources. This is a CPU-side contract, not proof that the supplied
/// vectors are accurate or that a previous-frame history texture exists.
pub fn validate_temporal_frame_metadata(
    metadata: TemporalFrameMetadata,
) -> Result<(), TemporalMetadataError> {
    if metadata.render_width == 0 || metadata.render_height == 0 {
        return Err(TemporalMetadataError::ZeroRenderExtent);
    }
    if metadata.motion_vector_width == 0 || metadata.motion_vector_height == 0 {
        return Err(TemporalMetadataError::ZeroMotionVectorExtent);
    }
    const MAX_TEXTURE_DIMENSION: u32 = 16_384;
    if [
        metadata.render_width,
        metadata.render_height,
        metadata.motion_vector_width,
        metadata.motion_vector_height,
    ].iter().any(|&extent| extent > MAX_TEXTURE_DIMENSION) {
        return Err(TemporalMetadataError::ExtentTooLarge);
    }
    if metadata.motion_vector_width != metadata.render_width
        || metadata.motion_vector_height != metadata.render_height
    {
        return Err(TemporalMetadataError::MotionVectorExtentMismatch);
    }
    if !metadata.motion_vector_scale_x.is_finite()
        || !metadata.motion_vector_scale_y.is_finite()
        || metadata.motion_vector_scale_x == 0.0
        || metadata.motion_vector_scale_y == 0.0
    {
        return Err(TemporalMetadataError::InvalidMotionVectorScale);
    }
    if !metadata.jitter_x_pixels.is_finite() || !metadata.jitter_y_pixels.is_finite() {
        return Err(TemporalMetadataError::InvalidJitter);
    }
    if !(-0.5..0.5).contains(&metadata.jitter_x_pixels)
        || !(-0.5..0.5).contains(&metadata.jitter_y_pixels)
    {
        return Err(TemporalMetadataError::JitterOutOfRange);
    }
    if !metadata.previous_frame_valid {
        return Err(TemporalMetadataError::MissingPreviousFrame);
    }
    Ok(())
}

/// Resolution plan for a future DLSS pass. This does not resize resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolutionPlan {
    pub render_width: u32,
    pub render_height: u32,
    pub output_width: u32,
    pub output_height: u32,
}

impl ResolutionPlan {
    pub fn new(output_width: u32, output_height: u32, quality: Quality) -> Option<Self> {
        if output_width == 0 || output_height == 0 {
            return None;
        }
        let scale = quality.scale();
        let scaled = |value: u32| ((value as f32 * scale).round() as u32).max(1);
        Some(Self {
            render_width: scaled(output_width),
            render_height: scaled(output_height),
            output_width,
            output_height,
        })
    }
}


/// Stable slots in the future shared shader-visible DLSS descriptor table.
///
/// D3D12 permits only one CBV/SRV/UAV heap to be bound at a time. Keeping the
/// three input SRVs and output UAV in one table avoids replacing the input
/// heap when the output heap is bound. This is a layout contract only: it
/// creates no descriptors and does not prove resource states or lifetimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DlssDescriptorSlot {
    SceneColor = 0,
    Depth = 1,
    MotionVectors = 2,
    Output = 3,
}

/// Fixed descriptor-table layout for one DLSS evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DlssDescriptorTableLayout;

impl DlssDescriptorTableLayout {
    pub const DESCRIPTOR_COUNT: u32 = 4;

    pub const fn slot(self, slot: DlssDescriptorSlot) -> u32 {
        slot as u32
    }

    /// Byte offset of a descriptor from the heap's CPU/GPU start handle.
    ///
    /// The caller supplies the device-specific descriptor increment returned
    /// by D3D12. None means the increment is zero or multiplication overflowed.
    /// This does not create a heap or prove that the heap contains the slot.
    pub const fn byte_offset(
        self,
        slot: DlssDescriptorSlot,
        descriptor_increment: u32,
    ) -> Option<u32> {
        if descriptor_increment == 0 {
            return None;
        }
        (slot as u32).checked_mul(descriptor_increment)
    }

    /// Whether a descriptor index belongs to this four-entry table.
    pub const fn contains(self, descriptor_index: u32) -> bool {
        descriptor_index < Self::DESCRIPTOR_COUNT
    }
}

/// Pixel format for a dedicated DLSS output texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssOutputFormat {
    R8G8B8A8Unorm,
    R10G10B10A2Unorm,
    R16G16B16A16Float,
}

impl DlssOutputFormat {
    /// DXGI_FORMAT numeric value, kept independent of the Windows bindings so
    /// output sizing can be validated on every CI platform.
    pub const fn dxgi_format(self) -> u32 {
        match self {
            Self::R8G8B8A8Unorm => 28,
            Self::R10G10B10A2Unorm => 24,
            Self::R16G16B16A16Float => 10,
        }
    }

    pub const fn bytes_per_pixel(self) -> u64 {
        match self {
            Self::R8G8B8A8Unorm | Self::R10G10B10A2Unorm => 4,
            Self::R16G16B16A16Float => 8,
        }
    }
}

/// Validated dimensions and format for a dedicated 2D DLSS output texture.
/// This is an allocation request, not evidence that a GPU resource exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DlssOutputTargetDesc {
    pub width: u32,
    pub height: u32,
    pub format: DlssOutputFormat,
    pub estimated_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssOutputTargetDescError {
    ZeroExtent,
    ExtentTooLarge,
    AllocationSizeOverflow,
}

impl DlssOutputTargetDesc {
    pub fn new(
        width: u32,
        height: u32,
        format: DlssOutputFormat,
    ) -> Result<Self, DlssOutputTargetDescError> {
        const MAX_TEXTURE_DIMENSION: u32 = 16_384;
        if width == 0 || height == 0 {
            return Err(DlssOutputTargetDescError::ZeroExtent);
        }
        if width > MAX_TEXTURE_DIMENSION || height > MAX_TEXTURE_DIMENSION {
            return Err(DlssOutputTargetDescError::ExtentTooLarge);
        }
        let estimated_bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(format.bytes_per_pixel()))
            .ok_or(DlssOutputTargetDescError::AllocationSizeOverflow)?;
        Ok(Self {
            width,
            height,
            format,
            estimated_bytes,
        })
    }
}

/// Decision for reusing or allocating the dedicated DLSS output texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssOutputAllocationAction {
    ReuseExisting,
    AllocateNew,
}

/// Conservative allocation-planning errors. The estimate is a lower bound;
/// the caller must still handle a real D3D12 allocation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssOutputAllocationError {
    BudgetUnavailable,
    InsufficientBudget { required_bytes: u64, available_bytes: u64 },
    BudgetEstimateOverflow,
}

/// Result of checking whether a requested output target can be allocated
/// without exceeding the adapter's reported *available* local-memory budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DlssOutputAllocationPlan {
    pub action: DlssOutputAllocationAction,
    pub estimated_required_bytes: u64,
    pub available_bytes: Option<u64>,
}

impl DlssOutputAllocationPlan {
    /// Reserve 25% headroom above the pixel payload estimate for driver
    /// allocation granularity and bookkeeping. This is a conservative
    /// planning margin, not an exact prediction of DXGI residency cost.
    pub fn new(
        current: Option<DlssOutputTargetDesc>,
        requested: DlssOutputTargetDesc,
        available_bytes: Option<u64>,
    ) -> Result<Self, DlssOutputAllocationError> {
        if current == Some(requested) {
            return Ok(Self {
                action: DlssOutputAllocationAction::ReuseExisting,
                estimated_required_bytes: 0,
                available_bytes,
            });
        }
        let estimated_required_bytes = requested
            .estimated_bytes
            .checked_mul(5)
            .and_then(|bytes| bytes.checked_add(3))
            .map(|bytes| bytes / 4)
            .ok_or(DlssOutputAllocationError::BudgetEstimateOverflow)?;
        let available = available_bytes.ok_or(DlssOutputAllocationError::BudgetUnavailable)?;
        if estimated_required_bytes > available {
            return Err(DlssOutputAllocationError::InsufficientBudget {
                required_bytes: estimated_required_bytes,
                available_bytes: available,
            });
        }
        Ok(Self {
            action: DlssOutputAllocationAction::AllocateNew,
            estimated_required_bytes,
            available_bytes,
        })
    }
}

/// Safe CPU-side decision for using or replacing a dedicated DLSS output target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssOutputTargetUseAction {
    /// The matching resource's previous GPU use has completed.
    ReuseNow,
    /// The matching resource is still in use; wait for this submission fence value.
    WaitForSubmission,
    /// Allocate a replacement and retire the old resource only after its last use.
    AllocateReplacement,
}

/// Lifetime decision for a target that may still be referenced by submitted GPU work.
///
/// Submission values must come from the same host fence timeline. This planner
/// does not wait, allocate, release COM objects or establish cross-queue ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DlssOutputTargetLifetimePlan {
    pub action: DlssOutputTargetUseAction,
    pub wait_for_submission: Option<u64>,
    pub retire_previous_after_submission: Option<u64>,
    pub allocation: Option<DlssOutputAllocationPlan>,
}

pub fn plan_dlss_output_target_lifetime(
    current: Option<DlssOutputTargetDesc>,
    requested: DlssOutputTargetDesc,
    current_last_submission: u64,
    completed_submission: u64,
    available_bytes: Option<u64>,
) -> Result<DlssOutputTargetLifetimePlan, DlssOutputAllocationError> {
    if current == Some(requested) {
        if current_last_submission > completed_submission {
            return Ok(DlssOutputTargetLifetimePlan {
                action: DlssOutputTargetUseAction::WaitForSubmission,
                wait_for_submission: Some(current_last_submission),
                retire_previous_after_submission: None,
                allocation: None,
            });
        }
        return Ok(DlssOutputTargetLifetimePlan {
            action: DlssOutputTargetUseAction::ReuseNow,
            wait_for_submission: None,
            retire_previous_after_submission: None,
            allocation: Some(DlssOutputAllocationPlan::new(
                current, requested, available_bytes,
            )?),
        });
    }

    let allocation = DlssOutputAllocationPlan::new(
        current, requested, available_bytes,
    )?;
    Ok(DlssOutputTargetLifetimePlan {
        action: DlssOutputTargetUseAction::AllocateReplacement,
        wait_for_submission: None,
        retire_previous_after_submission: current
            .and_then(|_| (current_last_submission > completed_submission)
                .then_some(current_last_submission)),
        allocation: Some(allocation),
    })
}

#[cfg(test)]
mod dlss_output_target_lifetime_tests {
    use super::{
        plan_dlss_output_target_lifetime, DlssOutputTargetDesc as Desc,
        DlssOutputTargetUseAction as Action, DlssOutputFormat as Format,
    };

    fn target(width: u32) -> Desc {
        Desc::new(width, 1080, Format::R8G8B8A8Unorm).unwrap()
    }

    #[test]
    fn matching_target_waits_for_its_last_gpu_submission() {
        let desc = target(1920);
        let plan = plan_dlss_output_target_lifetime(
            Some(desc), desc, 42, 41, None,
        ).unwrap();
        assert_eq!(plan.action, Action::WaitForSubmission);
        assert_eq!(plan.wait_for_submission, Some(42));
        assert_eq!(plan.retire_previous_after_submission, None);
        assert_eq!(plan.allocation, None);
    }

    #[test]
    fn matching_target_is_reused_after_its_submission_completes() {
        let desc = target(1920);
        let plan = plan_dlss_output_target_lifetime(
            Some(desc), desc, 42, 42, None,
        ).unwrap();
        assert_eq!(plan.action, Action::ReuseNow);
        assert_eq!(plan.wait_for_submission, None);
        assert_eq!(plan.allocation.unwrap().estimated_required_bytes, 0);
    }

    #[test]
    fn replacement_keeps_old_target_until_its_last_submission_completes() {
        let old = target(1920);
        let new = target(2560);
        let budget = new.estimated_bytes * 5 / 4;
        let plan = plan_dlss_output_target_lifetime(
            Some(old), new, 90, 89, Some(budget),
        ).unwrap();
        assert_eq!(plan.action, Action::AllocateReplacement);
        assert_eq!(plan.retire_previous_after_submission, Some(90));
        assert_eq!(plan.allocation.unwrap().action, super::DlssOutputAllocationAction::AllocateNew);
    }

    #[test]
    fn completed_old_target_needs_no_deferred_retirement() {
        let old = target(1920);
        let new = target(1280);
        let budget = new.estimated_bytes * 5 / 4;
        let plan = plan_dlss_output_target_lifetime(
            Some(old), new, 90, 90, Some(budget),
        ).unwrap();
        assert_eq!(plan.action, Action::AllocateReplacement);
        assert_eq!(plan.retire_previous_after_submission, None);
    }

    #[test]
    fn replacement_still_obeys_live_budget_policy() {
        let old = target(1920);
        let new = target(2560);
        assert!(plan_dlss_output_target_lifetime(
            Some(old), new, 90, 89, Some(1),
        ).is_err());
    }
}

/// Minimal resource metadata used to reject incompatible color/depth pairs
/// before a future temporal upscaler can consume them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureInfo {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub dimension: u32,
    /// Raw DXGI_FORMAT value from the D3D12 resource descriptor.
    pub format: u32,
    /// Number of array slices in the D3D12 texture resource.
    pub array_size: u32,
    /// Raw D3D12_RESOURCE_FLAGS bits from the host resource descriptor.
    pub flags: u32,
}

/// Conservative classification of the host-side D3D12 state tracker.
/// This is diagnostic metadata only: it is not proof of queue ordering and
/// never authorizes a DLSS evaluation or substitutes for a resource barrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostResourceStateClass {
    Common,
    ShaderResourceRead,
    OtherReadOnly,
    RenderTarget,
    DepthWrite,
    UnorderedAccess,
    CopySource,
    CopyDestination,
    Unknown,
}

/// Classify raw D3D12 resource-state bits.
///
/// D3D12 permits combinations of read-only states. A state is considered a
/// shader-resource read only when PIXEL or NON_PIXEL_SHADER_RESOURCE is set
/// and every bit belongs to the conservative read-only mask. Write states and
/// unrecognized bits are never classified as shader-readable.
pub const fn classify_host_resource_state(state: u32) -> HostResourceStateClass {
    const VERTEX_AND_CONSTANT_BUFFER: u32 = 0x1;
    const INDEX_BUFFER: u32 = 0x2;
    const RENDER_TARGET: u32 = 0x4;
    const UNORDERED_ACCESS: u32 = 0x8;
    const DEPTH_WRITE: u32 = 0x10;
    const DEPTH_READ: u32 = 0x20;
    const NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
    const PIXEL_SHADER_RESOURCE: u32 = 0x80;
    const INDIRECT_ARGUMENT: u32 = 0x200;
    const COPY_DEST: u32 = 0x400;
    const COPY_SOURCE: u32 = 0x800;
    const SHADER_READ: u32 = NON_PIXEL_SHADER_RESOURCE | PIXEL_SHADER_RESOURCE;
    const READ_ONLY: u32 = VERTEX_AND_CONSTANT_BUFFER
        | INDEX_BUFFER
        | DEPTH_READ
        | NON_PIXEL_SHADER_RESOURCE
        | PIXEL_SHADER_RESOURCE
        | INDIRECT_ARGUMENT
        | COPY_SOURCE;

    if state == 0 {
        HostResourceStateClass::Common
    } else if state == RENDER_TARGET {
        HostResourceStateClass::RenderTarget
    } else if state == DEPTH_WRITE {
        HostResourceStateClass::DepthWrite
    } else if state == UNORDERED_ACCESS {
        HostResourceStateClass::UnorderedAccess
    } else if state == COPY_DEST {
        HostResourceStateClass::CopyDestination
    } else if state == COPY_SOURCE {
        HostResourceStateClass::CopySource
    } else if state & SHADER_READ != 0 && state & !READ_ONLY == 0 {
        HostResourceStateClass::ShaderResourceRead
    } else if state & !READ_ONLY == 0 {
        HostResourceStateClass::OtherReadOnly
    } else {
        // Includes write/read mixtures and state bits not covered above.
        HostResourceStateClass::Unknown
    }
}

/// Whether a tracked state can be read through a D3D12 shader-resource view.
/// This is only a diagnostic predicate; it does not establish synchronization.
pub const fn is_shader_resource_readable(state: u32) -> bool {
    matches!(
        classify_host_resource_state(state),
        HostResourceStateClass::ShaderResourceRead
    )
}

/// Why a color/depth pair cannot be used for temporal reconstruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthPairStatus {
    Compatible,
    MissingExtent,
    NotTexture2D,
    ExtentMismatch,
    SampleCountMismatch,
    UnsupportedDepthFormat,
    ShaderResourceDenied,
}

/// Validate a scene-color texture against its bound depth view.
/// D3D12 texture2D dimension and DSV texture2D dimension are both 3.
pub fn validate_depth_pair(
    color: TextureInfo,
    depth: TextureInfo,
    depth_view_format: u32,
    depth_view_dimension: u32,
) -> DepthPairStatus {
    const TEXTURE2D: u32 = 3;
    const DEPTH_FORMATS: [u32; 4] = [20, 40, 45, 55];
    if color.width == 0 || color.height == 0 || depth.width == 0 || depth.height == 0
        || color.samples == 0 || depth.samples == 0
    {
        return DepthPairStatus::MissingExtent;
    }
    if color.dimension != TEXTURE2D || depth.dimension != TEXTURE2D || depth_view_dimension != TEXTURE2D {
        return DepthPairStatus::NotTexture2D;
    }
    if color.width != depth.width || color.height != depth.height {
        return DepthPairStatus::ExtentMismatch;
    }
    if color.samples != depth.samples {
        return DepthPairStatus::SampleCountMismatch;
    }
    const DENY_SHADER_RESOURCE: u32 = 0x8;
    if color.flags & DENY_SHADER_RESOURCE != 0 || depth.flags & DENY_SHADER_RESOURCE != 0 {
        return DepthPairStatus::ShaderResourceDenied;
    }
    if !DEPTH_FORMATS.contains(&depth_view_format) {
        return DepthPairStatus::UnsupportedDepthFormat;
    }
    DepthPairStatus::Compatible
}


/// Structural classification for a float2 render target considered as a
/// possible motion-vector texture. "StructurallyEligible" is not semantic
/// verification: shader writes, units, direction and temporal correspondence
/// still require capture/disassembly evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionVectorResourceShapeStatus {
    StructurallyEligible,
    UnsupportedViewFormat,
    NotTexture2D,
    ExtentMismatch,
    Multisampled,
    TextureArray,
    ShaderResourceDenied,
    MissingExtent,
}

/// Validate only the D3D12 shape/format contract of a possible motion-vector
/// target against the scene color extent. Never infer vector semantics.
pub fn validate_motion_vector_resource_shape(
    color: TextureInfo,
    motion_vectors: TextureInfo,
    motion_vector_view_format: u32,
) -> MotionVectorResourceShapeStatus {
    const TEXTURE2D: u32 = 3;
    const DENY_SHADER_RESOURCE: u32 = 0x8;
    if !is_motion_vector_format(motion_vector_view_format) {
        return MotionVectorResourceShapeStatus::UnsupportedViewFormat;
    }
    if color.width == 0 || color.height == 0
        || motion_vectors.width == 0 || motion_vectors.height == 0
    {
        return MotionVectorResourceShapeStatus::MissingExtent;
    }
    if color.dimension != TEXTURE2D || motion_vectors.dimension != TEXTURE2D {
        return MotionVectorResourceShapeStatus::NotTexture2D;
    }
    if color.width != motion_vectors.width || color.height != motion_vectors.height {
        return MotionVectorResourceShapeStatus::ExtentMismatch;
    }
    if color.samples != 1 || motion_vectors.samples != 1 {
        return MotionVectorResourceShapeStatus::Multisampled;
    }
    if motion_vectors.array_size != 1 {
        return MotionVectorResourceShapeStatus::TextureArray;
    }
    if motion_vectors.flags & DENY_SHADER_RESOURCE != 0 {
        return MotionVectorResourceShapeStatus::ShaderResourceDenied;
    }
    MotionVectorResourceShapeStatus::StructurallyEligible
}

#[cfg(test)]
mod motion_vector_resource_shape_tests {
    use super::{validate_motion_vector_resource_shape, MotionVectorResourceShapeStatus as Status, TextureInfo};

    fn texture(width: u32, height: u32, format: u32) -> TextureInfo {
        TextureInfo { width, height, samples: 1, dimension: 3, format, array_size: 1, flags: 0 }
    }

    #[test]
    fn accepts_only_structurally_eligible_float2_targets() {
        assert_eq!(
            validate_motion_vector_resource_shape(texture(1920,1080,28), texture(1920,1080,34), 34),
            Status::StructurallyEligible
        );
        assert_eq!(
            validate_motion_vector_resource_shape(texture(1920,1080,28), texture(1920,1080,16), 16),
            Status::StructurallyEligible
        );
    }

    #[test]
    fn rejects_wrong_format_extent_dimension_samples_arrays_and_flags() {
        let color = texture(1920,1080,28);
        let mut candidate = texture(1920,1080,34);
        assert_eq!(validate_motion_vector_resource_shape(color,candidate,28), Status::UnsupportedViewFormat);
        candidate.width = 1280;
        assert_eq!(validate_motion_vector_resource_shape(color,candidate,34), Status::ExtentMismatch);
        candidate = texture(1920,1080,34);
        candidate.dimension = 4;
        assert_eq!(validate_motion_vector_resource_shape(color,candidate,34), Status::NotTexture2D);
        candidate = texture(1920,1080,34);
        candidate.samples = 4;
        assert_eq!(validate_motion_vector_resource_shape(color,candidate,34), Status::Multisampled);
        candidate = texture(1920,1080,34);
        candidate.array_size = 2;
        assert_eq!(validate_motion_vector_resource_shape(color,candidate,34), Status::TextureArray);
        candidate = texture(1920,1080,34);
        candidate.flags = 0x8;
        assert_eq!(validate_motion_vector_resource_shape(color,candidate,34), Status::ShaderResourceDenied);
    }
}

/// Report each depth-pair validation outcome at most once per process.
/// This is diagnostic only; it does not authorize DLSS evaluation.
pub(crate) fn report_depth_pair_status(status: DepthPairStatus) {
    use std::sync::atomic::{AtomicU8, Ordering};
    static REPORTED: AtomicU8 = AtomicU8::new(0);
    let bit = 1u8 << (status as u8);
    let previous = REPORTED.fetch_or(bit, Ordering::Relaxed);
    if previous & bit != 0 {
        return;
    }
    match status {
        DepthPairStatus::Compatible => tracing::info!(
            "DLSS preflight: at least one bound color/depth target pair has matching 2D extent and sample count"
        ),
        other => tracing::warn!(?other, "DLSS preflight: bound color/depth target pair rejected"),
    }
}

/// A frame-local registry used to associate one presented color resource
/// with one unambiguous depth resource. Generic so its lifecycle can be
/// tested without constructing Direct3D resources.
struct FrameCandidateRegistry<T> {
    candidates: std::collections::HashMap<(u64, usize), Option<T>>,
}

impl<T> Default for FrameCandidateRegistry<T> {
    fn default() -> Self {
        Self {
            candidates: std::collections::HashMap::new(),
        }
    }
}

trait SubmissionTracked {
    fn recording_list(&self) -> usize;
    fn mark_submitted(&mut self, submission: u64);
    fn submission_completed(&self, finished: u64) -> bool;
}

impl<T: PartialEq> FrameCandidateRegistry<T> {
    fn prune(&mut self, frame: u64) {
        self.candidates
            .retain(|(candidate_frame, _), _| *candidate_frame >= frame);
    }

    fn register(&mut self, frame: u64, color_resource: usize, candidate: T) {
        if color_resource == 0 {
            return;
        }
        self.prune(frame);
        match self.candidates.entry((frame, color_resource)) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(Some(candidate));
            }
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                if entry.get().as_ref() != Some(&candidate) {
                    entry.insert(None);
                }
            }
        }
    }

    fn invalidate(&mut self, frame: u64, color_resource: usize) {
        if color_resource == 0 {
            return;
        }
        self.prune(frame);
        self.candidates.insert((frame, color_resource), None);
    }

    fn consume(&mut self, frame: u64, color_resource: usize) -> Option<T> {
        self.prune(frame);
        self.candidates.remove(&(frame, color_resource)).flatten()
    }
}

impl<T: PartialEq + SubmissionTracked> FrameCandidateRegistry<T> {
    fn mark_submitted(&mut self, recording_list: usize, submission: u64) {
        for candidate in self.candidates.values_mut().flatten() {
            if candidate.recording_list() == recording_list {
                candidate.mark_submitted(submission);
            }
        }
    }

    fn consume_completed(
        &mut self,
        frame: u64,
        color_resource: usize,
        finished_submission: u64,
    ) -> Option<T> {
        let candidate = self.consume(frame, color_resource)?;
        candidate.submission_completed(finished_submission).then_some(candidate)
    }
}

#[cfg(windows)]
pub(crate) struct MotionVectorTextureCandidate {
    pub(crate) texture: std::sync::Arc<crate::resource::HostTexture>,
    pub(crate) view_format: u32,
}

/// All data needed to register one frame-local color/depth/MRT candidate.
#[cfg(windows)]
pub(crate) struct PresentDepthCandidateRegistration {
    pub(crate) frame: u64,
    pub(crate) color_resource: usize,
    pub(crate) color: std::sync::Arc<crate::resource::HostTexture>,
    pub(crate) depth: std::sync::Arc<crate::resource::HostTexture>,
    pub(crate) motion_vectors: Option<MotionVectorTextureCandidate>,
    pub(crate) recording_list: usize,
    pub(crate) depth_view_format: u32,
    pub(crate) depth_view_dimension: u32,
}

#[cfg(windows)]
pub(crate) struct PresentedDepthCandidate {
    color: std::sync::Arc<crate::resource::HostTexture>,
    depth: std::sync::Arc<crate::resource::HostTexture>,
    /// A unique float2 MRT bound with this color/depth pair in the same
    /// command-list recording. It remains an unverified candidate only.
    motion_vectors: Option<MotionVectorTextureCandidate>,
    recording_list: usize,
    submission: Option<u64>,
    depth_view_format: u32,
    depth_view_dimension: u32,
}

#[cfg(windows)]
impl PartialEq for PresentedDepthCandidate {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.color, &other.color)
            && std::sync::Arc::ptr_eq(&self.depth, &other.depth)
            && match (&self.motion_vectors, &other.motion_vectors) {
                (Some(left), Some(right)) => {
                    std::sync::Arc::ptr_eq(&left.texture, &right.texture)
                        && left.view_format == right.view_format
                }
                (None, None) => true,
                _ => false,
            }
            && self.recording_list == other.recording_list
    }
}

#[cfg(windows)]
impl Eq for PresentedDepthCandidate {}

#[cfg(windows)]
impl SubmissionTracked for PresentedDepthCandidate {
    fn recording_list(&self) -> usize {
        self.recording_list
    }

    fn mark_submitted(&mut self, submission: u64) {
        match self.submission {
            None => self.submission = Some(submission),
            Some(existing) if existing == submission => {}
            Some(_) => self.submission = None,
        }
    }

    fn submission_completed(&self, finished: u64) -> bool {
        self.submission.is_some_and(|submission| submission <= finished)
    }
}

#[cfg(windows)]
static PRESENT_DEPTH_CANDIDATES: OnceLock<
    std::sync::Mutex<FrameCandidateRegistry<PresentedDepthCandidate>>,
> = OnceLock::new();

/// Retain an exact color/depth pair for the frame that is about to be presented.
/// A color target paired with multiple different depth resources is marked
/// ambiguous and will not be exposed as a temporal input.
#[cfg(windows)]
pub(crate) fn register_present_depth_candidate(
    registration: PresentDepthCandidateRegistration,
) {
    let PresentDepthCandidateRegistration {
        frame,
        color_resource,
        color,
        depth,
        motion_vectors,
        recording_list,
        depth_view_format,
        depth_view_dimension,
    } = registration;
    let candidates = PRESENT_DEPTH_CANDIDATES
        .get_or_init(|| std::sync::Mutex::new(FrameCandidateRegistry::default()));
    candidates
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .register(
            frame,
            color_resource,
            PresentedDepthCandidate {
                color,
                depth,
                motion_vectors,
                recording_list,
                submission: None,
                depth_view_format,
                depth_view_dimension,
            },
        );
}

/// Bind candidates recorded by this host list to the submission token assigned
/// by Host::submit. Candidates never included in a submission remain unusable.
#[cfg(windows)]
pub(crate) fn mark_present_depth_candidates_submitted(recording_list: usize, submission: u64) {
    let Some(candidates) = PRESENT_DEPTH_CANDIDATES.get() else {
        return;
    };
    candidates
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mark_submitted(recording_list, submission);
}

/// Invalidate a color candidate when a later target binding has no compatible
/// depth view. Once invalidated, another pair in the same frame stays ambiguous.
#[cfg(windows)]
pub(crate) fn invalidate_present_depth_candidate(frame: u64, color_resource: usize) {
    let candidates = PRESENT_DEPTH_CANDIDATES
        .get_or_init(|| std::sync::Mutex::new(FrameCandidateRegistry::default()));
    candidates
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .invalidate(frame, color_resource);
}

/// Consume a candidate only when the exact guest color resource is presented
/// in the same frame. The caller holds the returned resources through Present.
#[cfg(windows)]
pub(crate) fn consume_present_depth_candidate(
    frame: u64,
    color_resource: usize,
    finished_submission: u64,
    presented_color: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
) -> Option<PresentedDepthCandidate> {
    use windows::core::Interface;

    let candidates = PRESENT_DEPTH_CANDIDATES.get()?;
    let mut candidate = candidates
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .consume_completed(frame, color_resource, finished_submission)?;

    // The title may bind several render targets before presenting one of
    // them. Require the exact host resource selected by the presenter, not
    // merely a matching guest handle/frame pair.
    if candidate.color.texture.as_raw() != presented_color.as_raw() {
        tracing::warn!(
            frame,
            color_resource,
            "DLSS preflight: bound color/depth candidate does not match the exact presented host texture"
        );
        return None;
    }

    // Re-check the descriptors at consumption time. The candidate is only
    // metadata for a possible future DLSS input; no barriers or evaluation
    // are recorded here.
    let color_desc = unsafe { candidate.color.texture.GetDesc() };
    let depth_desc = unsafe { candidate.depth.texture.GetDesc() };
    let info = |desc: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DESC| TextureInfo {
        width: desc.Width.min(u64::from(u32::MAX)) as u32,
        height: desc.Height,
        samples: desc.SampleDesc.Count,
        dimension: desc.Dimension.0 as u32,
        format: desc.Format.0 as u32,
        array_size: desc.DepthOrArraySize as u32,
        flags: desc.Flags.0 as u32,
    };
    let status = validate_depth_pair(
        info(color_desc),
        info(depth_desc),
        candidate.depth_view_format,
        candidate.depth_view_dimension,
    );
    if let Some(motion_vectors) = candidate.motion_vectors.as_ref() {
        let motion_desc = unsafe { motion_vectors.texture.texture.GetDesc() };
        let motion_status = validate_motion_vector_resource_shape(
            info(color_desc),
            info(motion_desc),
            motion_vectors.view_format,
        );
        if motion_status != MotionVectorResourceShapeStatus::StructurallyEligible {
            tracing::warn!(
                frame,
                color_resource,
                ?motion_status,
                "DLSS preflight: same-frame float2 MRT candidate failed final shape validation; motion vectors remain unavailable"
            );
            candidate.motion_vectors = None;
        }
    }
    report_depth_pair_status(status);
    if status != DepthPairStatus::Compatible {
        tracing::warn!(
            frame,
            color_resource,
            ?status,
            "DLSS preflight: presented color/depth candidate failed its final descriptor validation"
        );
        return None;
    }

    // Snapshot the existing host state tracker for diagnostics only. The
    // values are not a proof of GPU visibility and do not trigger barriers.
    use std::sync::atomic::Ordering;
    let color_state = candidate.color.state.load(Ordering::Acquire);
    let depth_state = candidate.depth.state.load(Ordering::Acquire);
    static STATE_REPORTED: OnceLock<()> = OnceLock::new();
    STATE_REPORTED.get_or_init(|| {
        tracing::info!(
            color_state,
            depth_state,
            color_class = ?classify_host_resource_state(color_state),
            depth_class = ?classify_host_resource_state(depth_state),
            color_shader_readable = is_shader_resource_readable(color_state),
            depth_shader_readable = is_shader_resource_readable(depth_state),
            "DLSS preflight: sampled tracked D3D12 states for the completed color/depth candidate; shader-read flags are diagnostic only, no barriers or evaluation"
        );
    });
    static REPORTED: OnceLock<()> = OnceLock::new();
    REPORTED.get_or_init(|| {
        tracing::info!(
            "DLSS preflight: exact presented color resource matched an unambiguous depth resource recorded in the same frame"
        );
    });
    Some(candidate)
}

/// Record the exact color/depth pair that survived frame, resource-identity,
/// descriptor and GPU-completion checks. This is discovery telemetry only:
/// it deliberately does not transition resources or call Streamline.
#[cfg(windows)]
pub(crate) fn report_present_depth_candidate(
    frame: u64,
    guest_color_resource: usize,
    candidate: &PresentedDepthCandidate,
) {
    use std::sync::atomic::Ordering;

    let color_desc = unsafe { candidate.color.texture.GetDesc() };
    let depth_desc = unsafe { candidate.depth.texture.GetDesc() };
    let color_state = candidate.color.state.load(Ordering::Acquire);
    let depth_state = candidate.depth.state.load(Ordering::Acquire);
    let signature = (
        candidate.color.serial,
        candidate.depth.serial,
        color_desc.Width,
        color_desc.Height,
        color_desc.Format.0,
        depth_desc.Format.0,
        color_state,
        depth_state,
    );
    static REPORTED: OnceLock<std::sync::Mutex<Vec<(u64, u64, u64, u32, i32, i32, u32, u32)>>> =
        OnceLock::new();
    let mut reported = REPORTED
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if reported.contains(&signature) || reported.len() >= 128 {
        return;
    }
    reported.push(signature);
    drop(reported);

    tracing::info!(
        target: "victory_gpu::dlss",
        frame,
        guest_color_resource = format_args!("{guest_color_resource:#x}"),
        color_serial = candidate.color.serial,
        depth_serial = candidate.depth.serial,
        color_width = color_desc.Width,
        color_height = color_desc.Height,
        color_format = color_desc.Format.0,
        color_flags = format_args!("{:#x}", color_desc.Flags.0),
        depth_width = depth_desc.Width,
        depth_height = depth_desc.Height,
        depth_format = depth_desc.Format.0,
        depth_flags = format_args!("{:#x}", depth_desc.Flags.0),
        depth_view_format = candidate.depth_view_format,
        depth_view_dimension = candidate.depth_view_dimension,
        color_state = format_args!("{color_state:#x}"),
        depth_state = format_args!("{depth_state:#x}"),
        color_state_class = ?classify_host_resource_state(color_state),
        depth_state_class = ?classify_host_resource_state(depth_state),
        color_shader_readable = is_shader_resource_readable(color_state),
        depth_shader_readable = is_shader_resource_readable(depth_state),
        "DLSS discovery: exact completed presented color/depth pair captured; state and descriptor telemetry only"
    );
}


/// A validated, CPU-side proposal for moving a completed resource into a
/// shader-resource state. This deliberately does not create or submit a
/// D3D12 barrier; the caller must still prove queue ownership and ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderReadTransitionPlan {
    pub resource_id: usize,
    pub before_state: u32,
    pub after_state: u32,
    pub recording_list: usize,
    pub submission: u64,
    pub barrier_required: bool,
}

/// Why a proposed shader-read transition was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderReadTransitionError {
    NullResource,
    NullRecordingList,
    RecordingListMismatch,
    Unsubmitted,
    SubmissionNotCompleted,
    UnknownBeforeState,
    InvalidShaderReadTarget,
}

/// Validate the identity and completion metadata before a future renderer
/// integration is allowed to construct a D3D12 transition barrier.
///
/// This is a preflight contract only. In particular, completion of one host
/// submission does not prove that another queue has not changed the resource.
pub fn plan_shader_read_transition(
    resource_id: usize,
    recording_list: usize,
    expected_recording_list: usize,
    submission: u64,
    finished_submission: u64,
    before_state: u32,
    after_state: u32,
) -> Result<ShaderReadTransitionPlan, ShaderReadTransitionError> {
    if resource_id == 0 {
        return Err(ShaderReadTransitionError::NullResource);
    }
    if recording_list == 0 || expected_recording_list == 0 {
        return Err(ShaderReadTransitionError::NullRecordingList);
    }
    if recording_list != expected_recording_list {
        return Err(ShaderReadTransitionError::RecordingListMismatch);
    }
    if submission == 0 {
        return Err(ShaderReadTransitionError::Unsubmitted);
    }
    if submission > finished_submission {
        return Err(ShaderReadTransitionError::SubmissionNotCompleted);
    }
    if matches!(classify_host_resource_state(before_state), HostResourceStateClass::Unknown) {
        return Err(ShaderReadTransitionError::UnknownBeforeState);
    }
    if !is_shader_resource_readable(after_state) {
        return Err(ShaderReadTransitionError::InvalidShaderReadTarget);
    }

    Ok(ShaderReadTransitionPlan {
        resource_id,
        before_state,
        after_state,
        recording_list,
        submission,
        barrier_required: before_state != after_state,
    })
}

/// Validate the identity and completion metadata before proposing a transition
/// into D3D12_UNORDERED_ACCESS. This does not record a barrier or prove
/// cross-queue ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnorderedAccessTransitionError {
    NullResource,
    NullRecordingList,
    RecordingListMismatch,
    Unsubmitted,
    SubmissionNotCompleted,
    UnknownBeforeState,
}

/// CPU-only proposal for making the dedicated DLSS output available as a UAV.
pub fn plan_unordered_access_transition(
    resource_id: usize,
    recording_list: usize,
    expected_recording_list: usize,
    submission: u64,
    finished_submission: u64,
    before_state: u32,
) -> Result<ShaderReadTransitionPlan, UnorderedAccessTransitionError> {
    const UNORDERED_ACCESS: u32 = 0x8;
    if resource_id == 0 {
        return Err(UnorderedAccessTransitionError::NullResource);
    }
    if recording_list == 0 || expected_recording_list == 0 {
        return Err(UnorderedAccessTransitionError::NullRecordingList);
    }
    if recording_list != expected_recording_list {
        return Err(UnorderedAccessTransitionError::RecordingListMismatch);
    }
    if submission == 0 {
        return Err(UnorderedAccessTransitionError::Unsubmitted);
    }
    if submission > finished_submission {
        return Err(UnorderedAccessTransitionError::SubmissionNotCompleted);
    }
    if matches!(classify_host_resource_state(before_state), HostResourceStateClass::Unknown) {
        return Err(UnorderedAccessTransitionError::UnknownBeforeState);
    }
    Ok(ShaderReadTransitionPlan {
        resource_id,
        before_state,
        after_state: UNORDERED_ACCESS,
        recording_list,
        submission,
        barrier_required: before_state != UNORDERED_ACCESS,
    })
}

/// All CPU-side evidence required before a future Streamline DLSS SR call.
///
/// The resource identifiers and state values must come from the exact completed
/// guest frame. This function only validates and assembles transition
/// proposals; it does not record barriers, prove cross-queue ownership, tag
/// Streamline resources or evaluate DLSS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DlssEvaluationInputs {
    pub frame: TemporalFramePlan,
    pub resolution: ResolutionPlan,
    pub available_inputs: FrameInputs,
    pub temporal_metadata: TemporalFrameMetadata,
    /// Actual host texture metadata captured for this exact completed frame.
    pub color_texture: TextureInfo,
    pub depth_texture: TextureInfo,
    pub motion_vectors_texture: TextureInfo,
    /// Dedicated output texture at the final presentation resolution.
    pub output_texture: TextureInfo,
    pub depth_view_format: u32,
    pub depth_view_dimension: u32,
    pub color_resource_id: usize,
    pub depth_resource_id: usize,
    pub motion_vectors_resource_id: usize,
    pub output_resource_id: usize,
    pub recording_list: usize,
    pub expected_recording_list: usize,
    pub submission: u64,
    pub finished_submission: u64,
    pub color_before_state: u32,
    pub depth_before_state: u32,
    pub motion_vectors_before_state: u32,
    /// Tracked state of the dedicated output resource before DLSS evaluation.
    pub output_before_state: u32,
}

/// Why a future DLSS evaluation cannot be prepared from this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlssEvaluationPlanError {
    MissingRequiredInputs,
    RenderExtentMismatch,
    InvalidColorDepthPair(DepthPairStatus),
    MotionVectorTextureMismatch,
    UnsupportedMotionVectorFormat,
    MotionVectorsShaderResourceDenied,
    OutputTextureMismatch,
    OutputNotUnorderedAccessCapable,
    MultisampledInput,
    TextureArrayNotSupported,
    OutputIsNotLargerThanRender,
    JitterDoesNotMatchFrame,
    TemporalHistoryUnavailable,
    AliasedResources,
    InvalidTemporalMetadata(TemporalMetadataError),
    InvalidResourceTransition(ShaderReadTransitionError),
    InvalidOutputTransition(UnorderedAccessTransitionError),
}

/// Validated CPU-side input and transition proposal for one DLSS frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DlssEvaluationPlan {
    pub frame_index: u64,
    pub render_width: u32,
    pub render_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub output_resource_id: usize,
    pub jitter: TemporalJitter,
    pub reset_history: bool,
    pub color_transition: ShaderReadTransitionPlan,
    pub depth_transition: ShaderReadTransitionPlan,
    pub motion_vectors_transition: ShaderReadTransitionPlan,
    pub output_transition: ShaderReadTransitionPlan,
}

/// Assemble a conservative evaluation plan for a single completed frame.
///
/// The first frame after a reset is deliberately rejected until valid history
/// is available. A later Streamline integration can use the reset signal and
/// initialize history resources explicitly rather than guessing.
pub fn plan_dlss_evaluation(
    inputs: DlssEvaluationInputs,
) -> Result<DlssEvaluationPlan, DlssEvaluationPlanError> {
    if !inputs.available_inputs.ready() {
        return Err(DlssEvaluationPlanError::MissingRequiredInputs);
    }

    let frame = inputs.frame;
    let resolution = inputs.resolution;
    let metadata = inputs.temporal_metadata;

    if resolution.render_width != frame.render_width
        || resolution.render_height != frame.render_height
        || metadata.render_width != frame.render_width
        || metadata.render_height != frame.render_height
    {
        return Err(DlssEvaluationPlanError::RenderExtentMismatch);
    }
    let color_depth_status = validate_depth_pair(
        inputs.color_texture,
        inputs.depth_texture,
        inputs.depth_view_format,
        inputs.depth_view_dimension,
    );
    if color_depth_status != DepthPairStatus::Compatible {
        return Err(DlssEvaluationPlanError::InvalidColorDepthPair(color_depth_status));
    }
    // The pair must match the exact render extent used by this frame. Matching
    // color/depth dimensions alone is insufficient: both could belong to a
    // different viewport or a stale resolution after a resize.
    if inputs.color_texture.width != frame.render_width
        || inputs.color_texture.height != frame.render_height
        || inputs.depth_texture.width != frame.render_width
        || inputs.depth_texture.height != frame.render_height
    {
        return Err(DlssEvaluationPlanError::RenderExtentMismatch);
    }
    // Streamline DLSS SR consumes resolved 2D inputs. Never pass an MSAA
    // render target directly; the renderer must resolve it into single-sample
    // scene-color/depth/motion-vector textures first.
    if inputs.color_texture.samples != 1
        || inputs.depth_texture.samples != 1
        || inputs.motion_vectors_texture.samples != 1
    {
        return Err(DlssEvaluationPlanError::MultisampledInput);
    }
    // The current input contract is for ordinary Texture2D resources, not
    // texture arrays. Streamline view tagging must not silently select a slice.
    if inputs.color_texture.array_size != 1
        || inputs.depth_texture.array_size != 1
        || inputs.motion_vectors_texture.array_size != 1
    {
        return Err(DlssEvaluationPlanError::TextureArrayNotSupported);
    }
    let motion_vectors = inputs.motion_vectors_texture;
    // NVIDIA's DLSS SR input contract accepts two-channel floating-point
    // motion vectors only: R16G16_FLOAT (34) or R32G32_FLOAT (16).
    // Reject packed/integer/normalized formats instead of assuming that
    // their bit layout represents usable per-pixel velocity data.
    if !is_motion_vector_format(motion_vectors.format) {
        return Err(DlssEvaluationPlanError::UnsupportedMotionVectorFormat);
    }
    if motion_vectors.width != frame.render_width
        || motion_vectors.height != frame.render_height
        || motion_vectors.dimension != 3
        || motion_vectors.samples == 0
    {
        return Err(DlssEvaluationPlanError::MotionVectorTextureMismatch);
    }
    const DENY_SHADER_RESOURCE: u32 = 0x8;
    if motion_vectors.flags & DENY_SHADER_RESOURCE != 0 {
        return Err(DlssEvaluationPlanError::MotionVectorsShaderResourceDenied);
    }
    if resolution.output_width <= resolution.render_width
        || resolution.output_height <= resolution.render_height
    {
        return Err(DlssEvaluationPlanError::OutputIsNotLargerThanRender);
    }
    // DLSS SR needs a distinct final-resolution output target. A swap-chain
    // back buffer is not assumed to support UAV access; the renderer must
    // supply a dedicated texture whose descriptor explicitly allows UAVs.
    let output = inputs.output_texture;
    if output.width != resolution.output_width
        || output.height != resolution.output_height
        || output.dimension != 3
        || output.samples != 1
        || output.array_size != 1
    {
        return Err(DlssEvaluationPlanError::OutputTextureMismatch);
    }
    const ALLOW_UNORDERED_ACCESS: u32 = 0x4;
    if output.flags & ALLOW_UNORDERED_ACCESS == 0 {
        return Err(DlssEvaluationPlanError::OutputNotUnorderedAccessCapable);
    }
    if metadata.jitter_x_pixels != frame.jitter.x_pixels
        || metadata.jitter_y_pixels != frame.jitter.y_pixels
    {
        return Err(DlssEvaluationPlanError::JitterDoesNotMatchFrame);
    }
    if !frame.previous_frame_valid || !metadata.previous_frame_valid || frame.reset_reason.is_some() {
        return Err(DlssEvaluationPlanError::TemporalHistoryUnavailable);
    }
    validate_temporal_frame_metadata(metadata)
        .map_err(DlssEvaluationPlanError::InvalidTemporalMetadata)?;

    let resources = [
        inputs.color_resource_id,
        inputs.depth_resource_id,
        inputs.motion_vectors_resource_id,
        inputs.output_resource_id,
    ];
    if resources.contains(&0)
        || resources[0] == resources[1]
        || resources[0] == resources[2]
        || resources[1] == resources[2]
        || resources[3] == resources[0]
        || resources[3] == resources[1]
        || resources[3] == resources[2]
    {
        return Err(DlssEvaluationPlanError::AliasedResources);
    }

    const SHADER_READ: u32 = 0xC0;
    const DEPTH_SHADER_READ: u32 = 0xE0;
    let transition = |resource_id, before_state, after_state| {
        plan_shader_read_transition(
            resource_id,
            inputs.recording_list,
            inputs.expected_recording_list,
            inputs.submission,
            inputs.finished_submission,
            before_state,
            after_state,
        )
        .map_err(DlssEvaluationPlanError::InvalidResourceTransition)
    };

    // Validate the output transition first so its own failure is reported
    // directly rather than being shadowed by the same shared submission gate
    // while planning one of the input transitions.
    let output_transition = plan_unordered_access_transition(
        inputs.output_resource_id,
        inputs.recording_list,
        inputs.expected_recording_list,
        inputs.submission,
        inputs.finished_submission,
        inputs.output_before_state,
    )
    .map_err(DlssEvaluationPlanError::InvalidOutputTransition)?;

    Ok(DlssEvaluationPlan {
        frame_index: frame.frame_index,
        render_width: resolution.render_width,
        render_height: resolution.render_height,
        output_width: resolution.output_width,
        output_height: resolution.output_height,
        output_resource_id: inputs.output_resource_id,
        jitter: frame.jitter,
        reset_history: false,
        color_transition: transition(
            inputs.color_resource_id,
            inputs.color_before_state,
            SHADER_READ,
        )?,
        depth_transition: transition(
            inputs.depth_resource_id,
            inputs.depth_before_state,
            DEPTH_SHADER_READ,
        )?,
        motion_vectors_transition: transition(
            inputs.motion_vectors_resource_id,
            inputs.motion_vectors_before_state,
            SHADER_READ,
        )?,
        output_transition,
    })
}

#[cfg(test)]
mod dlss_evaluation_plan_tests {
    use super::{
        plan_dlss_evaluation, DepthPairStatus, DlssEvaluationInputs, DlssEvaluationPlanError as Error,
        FrameInputs, MotionVectorDirection, MotionVectorUnits, ResolutionPlan,
        TextureInfo, TemporalFrameMetadata, TemporalHistoryResetReason as Reset, TemporalMetadataError,
        TemporalHistoryTracker as Tracker, ShaderReadTransitionError,
    };

    fn valid_inputs() -> DlssEvaluationInputs {
        let mut tracker = Tracker::default();
        tracker.plan_frame(1, 1280, 720, false, false).unwrap();
        let frame = tracker.plan_frame(2, 1280, 720, false, false).unwrap();
        DlssEvaluationInputs {
            frame,
            resolution: ResolutionPlan {
                render_width: 1280,
                render_height: 720,
                output_width: 1920,
                output_height: 1080,
            },
            available_inputs: FrameInputs {
                color: true,
                depth: true,
                motion_vectors: true,
                jitter: true,
                exposure: false,
            },
            temporal_metadata: TemporalFrameMetadata {
                render_width: 1280,
                render_height: 720,
                motion_vector_width: 1280,
                motion_vector_height: 720,
                motion_vector_scale_x: 1.0,
                motion_vector_scale_y: 1.0,
                jitter_x_pixels: frame.jitter.x_pixels,
                jitter_y_pixels: frame.jitter.y_pixels,
                motion_vector_units: MotionVectorUnits::Pixels,
                motion_vector_direction: MotionVectorDirection::CurrentToPrevious,
                previous_frame_valid: true,
            },
            color_texture: TextureInfo { width: 1280, height: 720, samples: 1, dimension: 3, format: 28, array_size: 1, flags: 0 },
            depth_texture: TextureInfo { width: 1280, height: 720, samples: 1, dimension: 3, format: 40, array_size: 1, flags: 0 },
            motion_vectors_texture: TextureInfo { width: 1280, height: 720, samples: 1, dimension: 3, format: 34, array_size: 1, flags: 0 },
            output_texture: TextureInfo { width: 1920, height: 1080, samples: 1, dimension: 3, format: 28, array_size: 1, flags: 0x4 },
            depth_view_format: 40,
            depth_view_dimension: 3,
            color_resource_id: 0x100,
            depth_resource_id: 0x200,
            motion_vectors_resource_id: 0x300,
            output_resource_id: 0x400,
            recording_list: 0xabc,
            expected_recording_list: 0xabc,
            submission: 9,
            finished_submission: 9,
            color_before_state: 0x4,
            depth_before_state: 0x10,
            motion_vectors_before_state: 0x8,
            output_before_state: 0,
        }
    }

    #[test]
    fn complete_frame_produces_three_shader_read_transition_proposals() {
        let plan = plan_dlss_evaluation(valid_inputs()).unwrap();
        assert_eq!(plan.frame_index, 2);
        assert_eq!((plan.render_width, plan.render_height), (1280, 720));
        assert_eq!((plan.output_width, plan.output_height), (1920, 1080));
        assert_eq!(plan.output_resource_id, 0x400);
        assert_eq!(plan.color_transition.after_state, 0xC0);
        assert_eq!(plan.depth_transition.after_state, 0xE0);
        assert_eq!(plan.motion_vectors_transition.after_state, 0xC0);
        assert_eq!(plan.output_transition.after_state, 0x8);
        assert_eq!(plan.output_transition.resource_id, 0x400);
        assert!(plan.output_transition.barrier_required);
        assert!(plan.color_transition.barrier_required);
        assert!(!plan.reset_history);
    }

    #[test]
    fn motion_vector_format_must_match_nvidia_dlss_sr_contract() {
        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.format = 16; // R32G32_FLOAT
        assert!(plan_dlss_evaluation(inputs).is_ok());

        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.format = 28; // R8G8B8A8_UNORM
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::UnsupportedMotionVectorFormat)
        );
    }

    #[test]
    fn output_transition_requires_known_state_and_completed_exact_submission() {
        let mut inputs = valid_inputs();
        inputs.output_before_state = 0x8000_0000;
        assert!(matches!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidOutputTransition(
                super::UnorderedAccessTransitionError::UnknownBeforeState
            ))
        ));

        let mut inputs = valid_inputs();
        inputs.finished_submission = inputs.submission - 1;
        assert!(matches!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidOutputTransition(
                super::UnorderedAccessTransitionError::SubmissionNotCompleted
            ))
        ));
    }

    #[test]
    fn mismatched_color_depth_extent_and_depth_format_are_rejected() {
        let mut inputs = valid_inputs();
        inputs.depth_texture.width = 640;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidColorDepthPair(super::DepthPairStatus::ExtentMismatch))
        );

        let mut inputs = valid_inputs();
        inputs.depth_view_format = 0;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidColorDepthPair(super::DepthPairStatus::UnsupportedDepthFormat))
        );
    }

    #[test]
    fn color_and_depth_must_match_the_exact_frame_render_extent() {
        let mut inputs = valid_inputs();
        inputs.color_texture.width = 640;
        inputs.color_texture.height = 360;
        inputs.depth_texture.width = 640;
        inputs.depth_texture.height = 360;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::RenderExtentMismatch)
        );
    }

    #[test]
    fn motion_vector_texture_must_match_render_extent_and_be_2d() {
        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.height = 360;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::MotionVectorTextureMismatch));

        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.dimension = 4;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::MotionVectorTextureMismatch));
    }

    #[test]
    fn multisampled_inputs_are_rejected_until_resolved() {
        let mut inputs = valid_inputs();
        inputs.color_texture.samples = 4;
        inputs.depth_texture.samples = 4;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::MultisampledInput));

        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.samples = 2;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::MultisampledInput));
    }

    #[test]
    fn output_target_must_be_final_resolution_single_sample_2d_and_uav_capable() {
        let mut inputs = valid_inputs();
        inputs.output_texture.width = 1280;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::OutputTextureMismatch));

        let mut inputs = valid_inputs();
        inputs.output_texture.samples = 4;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::OutputTextureMismatch));

        let mut inputs = valid_inputs();
        inputs.output_texture.array_size = 2;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::OutputTextureMismatch));

        let mut inputs = valid_inputs();
        inputs.output_texture.flags = 0;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::OutputNotUnorderedAccessCapable));

        let mut inputs = valid_inputs();
        inputs.output_resource_id = inputs.color_resource_id;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::AliasedResources));
    }

    #[test]
    fn resources_that_deny_shader_resource_views_are_rejected() {
        let mut inputs = valid_inputs();
        inputs.color_texture.flags = 0x8;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidColorDepthPair(DepthPairStatus::ShaderResourceDenied))
        );

        let mut inputs = valid_inputs();
        inputs.depth_texture.flags = 0x8;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidColorDepthPair(DepthPairStatus::ShaderResourceDenied))
        );

        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.flags = 0x8;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::MotionVectorsShaderResourceDenied));
    }

    #[test]
    fn texture_arrays_are_rejected_until_slice_views_are_explicit() {
        let mut inputs = valid_inputs();
        inputs.color_texture.array_size = 2;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::TextureArrayNotSupported));

        let mut inputs = valid_inputs();
        inputs.motion_vectors_texture.array_size = 4;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::TextureArrayNotSupported));
    }

    #[test]
    fn missing_required_input_is_rejected() {
        let mut inputs = valid_inputs();
        inputs.available_inputs.motion_vectors = false;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::MissingRequiredInputs)
        );
    }

    #[test]
    fn mismatched_extent_and_jitter_are_rejected() {
        let mut inputs = valid_inputs();
        inputs.temporal_metadata.render_width = 640;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::RenderExtentMismatch));

        let mut inputs = valid_inputs();
        inputs.temporal_metadata.jitter_x_pixels += 0.125;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::JitterDoesNotMatchFrame));
    }

    #[test]
    fn first_frame_or_reset_cannot_be_evaluated_with_missing_history() {
        let mut inputs = valid_inputs();
        inputs.frame.previous_frame_valid = false;
        inputs.frame.reset_reason = Some(Reset::InitialFrame);
        inputs.temporal_metadata.previous_frame_valid = false;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::TemporalHistoryUnavailable)
        );
    }

    #[test]
    fn resource_aliasing_is_rejected() {
        let mut inputs = valid_inputs();
        inputs.motion_vectors_resource_id = inputs.depth_resource_id;
        assert_eq!(plan_dlss_evaluation(inputs), Err(Error::AliasedResources));
    }

    #[test]
    fn incomplete_submission_and_unknown_states_are_rejected() {
        let mut inputs = valid_inputs();
        inputs.finished_submission = 8;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidOutputTransition(
                super::UnorderedAccessTransitionError::SubmissionNotCompleted
            ))
        );

        let mut inputs = valid_inputs();
        inputs.color_before_state = 0xFFFF;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidResourceTransition(
                ShaderReadTransitionError::UnknownBeforeState
            ))
        );
    }

    #[test]
    fn invalid_motion_vector_contract_is_rejected() {
        let mut inputs = valid_inputs();
        inputs.temporal_metadata.motion_vector_width = 640;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidTemporalMetadata(TemporalMetadataError::MotionVectorExtentMismatch))
        );
        let mut inputs = valid_inputs();
        inputs.temporal_metadata.motion_vector_scale_x = f32::NAN;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::InvalidTemporalMetadata(TemporalMetadataError::InvalidMotionVectorScale))
        );
    }

    #[test]
    fn non_upscaled_output_extent_is_rejected() {
        let mut inputs = valid_inputs();
        inputs.resolution.output_width = inputs.resolution.render_width;
        assert_eq!(
            plan_dlss_evaluation(inputs),
            Err(Error::OutputIsNotLargerThanRender)
        );
    }
}

#[cfg(test)]
mod candidate_registry_tests {
    use super::FrameCandidateRegistry;

    #[derive(PartialEq)]
    struct Tracked {
        list: usize,
        submission: Option<u64>,
    }

    impl super::SubmissionTracked for Tracked {
        fn recording_list(&self) -> usize { self.list }
        fn mark_submitted(&mut self, submission: u64) { self.submission = Some(submission); }
        fn submission_completed(&self, finished: u64) -> bool {
            self.submission.is_some_and(|value| value <= finished)
        }
    }

    #[test]
    fn candidate_requires_its_recording_list_to_be_submitted_and_finished() {
        let mut registry = FrameCandidateRegistry::default();
        registry.register(60, 0x100, Tracked { list: 0xabc, submission: None });
        registry.mark_submitted(0xdef, 7);
        assert!(registry.consume_completed(60, 0x100, 99).is_none());

        registry.register(61, 0x100, Tracked { list: 0xabc, submission: None });
        registry.mark_submitted(0xabc, 8);
        assert!(registry.consume_completed(61, 0x100, 7).is_none());

        registry.register(62, 0x100, Tracked { list: 0xabc, submission: None });
        registry.mark_submitted(0xabc, 9);
        assert_eq!(
            registry.consume_completed(62, 0x100, 9).map(|item| item.submission),
            Some(Some(9))
        );
    }

    #[test]
    fn exact_color_depth_pair_is_consumed_only_in_its_frame() {
        let mut registry = FrameCandidateRegistry::default();
        registry.register(10, 0x100, 0x200_u64);

        assert_eq!(registry.consume(9, 0x100), None);
        assert_eq!(registry.consume(10, 0x101), None);
        assert_eq!(registry.consume(10, 0x100), Some(0x200));
        assert_eq!(registry.consume(10, 0x100), None);
    }

    #[test]
    fn conflicting_depth_pairs_are_rejected() {
        let mut registry = FrameCandidateRegistry::default();
        registry.register(20, 0x100, 0x200_u64);
        registry.register(20, 0x100, 0x201_u64);

        assert_eq!(registry.consume(20, 0x100), None);
    }

    #[test]
    fn repeated_identical_pair_remains_unambiguous() {
        let mut registry = FrameCandidateRegistry::default();
        registry.register(30, 0x100, 0x200_u64);
        registry.register(30, 0x100, 0x200_u64);

        assert_eq!(registry.consume(30, 0x100), Some(0x200));
    }

    #[test]
    fn invalidation_is_sticky_for_the_frame() {
        let mut registry = FrameCandidateRegistry::default();
        registry.register(40, 0x100, 0x200_u64);
        registry.invalidate(40, 0x100);
        registry.register(40, 0x100, 0x200_u64);

        assert_eq!(registry.consume(40, 0x100), None);
    }

    #[test]
    fn stale_frames_are_pruned_without_removing_future_frames() {
        let mut registry = FrameCandidateRegistry::default();
        registry.register(50, 0x100, 0x200_u64);
        registry.register(51, 0x100, 0x201_u64);

        assert_eq!(registry.consume(51, 0x100), Some(0x201));
        assert_eq!(registry.consume(50, 0x100), None);
    }
}

/// True only when no title submissions are waiting to start and every host
/// submission that has started has completed. This is a conservative safety
/// gate, not proof that a particular candidate was produced by a particular
/// command list.
pub(crate) const fn submissions_quiescent(queued: u64, started: u64, finished: u64) -> bool {
    queued == 0 && started == finished
}

/// Report once when a candidate is discarded because GPU work is still pending.
#[cfg(windows)]
pub(crate) fn report_present_candidate_not_quiescent() {
    static REPORTED: OnceLock<()> = OnceLock::new();
    REPORTED.get_or_init(|| {
        tracing::warn!(
            "DLSS preflight: discarded the presented depth candidate because host GPU submissions were still queued or in flight"
        );
    });
}

#[cfg(test)]
mod submission_quiescence_tests {
    use super::submissions_quiescent;

    #[test]
    fn quiescence_requires_no_queued_or_in_flight_submissions() {
        assert!(submissions_quiescent(0, 12, 12));
        assert!(!submissions_quiescent(1, 12, 12));
        assert!(!submissions_quiescent(0, 12, 11));
        assert!(!submissions_quiescent(2, 12, 10));
    }
}

/// Current backend state. DLSS stays unavailable until Streamline is linked,
/// initialized, and fed by the real renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendState {
    NotIntegrated,
}

pub const fn backend_state() -> BackendState {
    BackendState::NotIntegrated
}

/// Warn once if a user explicitly requests DLSS. The current frame path
/// remains unchanged and is presented normally.
/// Parsed user request for DLSS. This records intent only; it is never
/// evidence that the backend initialized or evaluated a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DlssRequestConfig {
    pub enabled: bool,
    pub quality: Quality,
    /// True when an explicit quality value was supplied but not recognized.
    pub invalid_quality: bool,
}

/// Parse the public environment variables without reading process state.
///
/// An absent, empty, or exactly "0" enable value disables the request. An
/// invalid quality falls back to Quality but remains visible to diagnostics.
pub fn parse_request_config(
    enabled_value: Option<&str>,
    quality_value: Option<&str>,
) -> DlssRequestConfig {
    let enabled = enabled_value.is_some_and(|value| {
        let normalized = value.trim().to_ascii_lowercase();
        !normalized.is_empty() && !matches!(normalized.as_str(), "0" | "false" | "no" | "off")
    });
    let parsed_quality = quality_value.and_then(Quality::parse);
    DlssRequestConfig {
        enabled,
        quality: parsed_quality.unwrap_or_default(),
        invalid_quality: enabled && quality_value.is_some() && parsed_quality.is_none(),
    }
}

/// Explicitly select the color-buffer transfer domain used by Streamline.
/// SDR is the safe default; HDR must be opted into by the caller.
pub fn parse_hdr_config(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
    })
}

/// Warn once if a user explicitly requests DLSS. The current frame path
/// remains unchanged and is presented normally.
pub fn report_requested_but_unavailable(output_width: u32, output_height: u32) {
    static REQUEST: OnceLock<DlssRequestConfig> = OnceLock::new();
    let request = *REQUEST.get_or_init(|| {
        let enabled = std::env::var("VICTORY_DLSS").ok();
        let quality = std::env::var("VICTORY_DLSS_QUALITY").ok();
        parse_request_config(enabled.as_deref(), quality.as_deref())
    });
    if !request.enabled { return; }
    static HDR: OnceLock<bool> = OnceLock::new();
    let hdr = *HDR.get_or_init(|| {
        let value = std::env::var("VICTORY_DLSS_HDR").ok();
        parse_hdr_config(value.as_deref())
    });

    // Query NVIDIA's optimal source extent and configure the DLSS viewport
    // options. This still does not tag inputs or execute the upscaling pass.
    if let Some(settings) = crate::streamline::optimal_settings(request.quality, output_width, output_height, hdr) {
        static LAST_QUERY: OnceLock<std::sync::Mutex<Option<(u32, u32, Quality, bool)>>> = OnceLock::new();
        let key = (output_width, output_height, request.quality, hdr);
        let mut last = LAST_QUERY.get_or_init(|| std::sync::Mutex::new(None))
            .lock().unwrap_or_else(|e| e.into_inner());
        if *last != Some(key) {
            tracing::info!(
                output_width, output_height, quality = ?request.quality, hdr,
                render_width = settings.render_width, render_height = settings.render_height,
                min_width = settings.min_width, min_height = settings.min_height,
                max_width = settings.max_width, max_height = settings.max_height,
                "DLSS plugin optimal render extent and viewport options configured (renderer still presents the original image)"
            );
            *last = Some(key);
        }
    }

    static REPORTED: OnceLock<()> = OnceLock::new();
    REPORTED.get_or_init(|| {
        if request.invalid_quality { tracing::warn!("unrecognized VICTORY_DLSS_QUALITY; defaulting to quality"); }
        tracing::info!(hdr, "DLSS: VICTORY_DLSS_HDR controls whether Streamline treats input color as HDR; default is SDR");
        tracing::warn!(
            quality = ?request.quality,
            "DLSS was requested but is NOT active: Streamline bootstrap and optimal-resolution query are available when the official SDK/runtime is installed, but the renderer still lacks verified per-frame motion vectors, jitter, resource tagging and DLSS evaluation; using the normal presentation path"
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_resource_state_classification_is_conservative() {
        assert_eq!(classify_host_resource_state(0), HostResourceStateClass::Common);
        assert_eq!(classify_host_resource_state(0x4), HostResourceStateClass::RenderTarget);
        assert_eq!(classify_host_resource_state(0x10), HostResourceStateClass::DepthWrite);
        assert_eq!(classify_host_resource_state(0x8), HostResourceStateClass::UnorderedAccess);
        assert_eq!(classify_host_resource_state(0x800), HostResourceStateClass::CopySource);
        assert_eq!(classify_host_resource_state(0x400), HostResourceStateClass::CopyDestination);
        assert_eq!(classify_host_resource_state(0x40 | 0x80), HostResourceStateClass::ShaderResourceRead);
        assert_eq!(classify_host_resource_state(0x20 | 0x40), HostResourceStateClass::ShaderResourceRead);
        assert_eq!(classify_host_resource_state(0x1 | 0x2), HostResourceStateClass::OtherReadOnly);
        assert_eq!(classify_host_resource_state(0x200), HostResourceStateClass::OtherReadOnly);
        assert_eq!(classify_host_resource_state(0x4 | 0x80), HostResourceStateClass::Unknown);
        assert_eq!(classify_host_resource_state(0x100), HostResourceStateClass::Unknown);
        assert_eq!(classify_host_resource_state(0x1000), HostResourceStateClass::Unknown);
    }

    #[test]
    fn shader_resource_readability_requires_shader_read_bits_and_no_write_state() {
        assert!(is_shader_resource_readable(0x40));
        assert!(is_shader_resource_readable(0x80));
        assert!(is_shader_resource_readable(0x20 | 0x40 | 0x80));
        assert!(is_shader_resource_readable(0x800 | 0x40));
        assert!(!is_shader_resource_readable(0));
        assert!(!is_shader_resource_readable(0x20));
        assert!(!is_shader_resource_readable(0x4));
        assert!(!is_shader_resource_readable(0x10));
        assert!(!is_shader_resource_readable(0x8));
        assert!(!is_shader_resource_readable(0x4 | 0x80));
    }

    #[test]
    fn quality_names_are_case_insensitive_and_invalid_values_are_rejected() {
        assert_eq!(Quality::parse("QUALITY"), Some(Quality::Quality));
        assert_eq!(Quality::parse("balanced"), Some(Quality::Balanced));
        assert_eq!(Quality::parse("Performance"), Some(Quality::Performance));
        assert_eq!(Quality::parse("ultra-performance"), Some(Quality::UltraPerformance));
        assert_eq!(Quality::parse("fastest"), None);
    }

    #[test]
    fn dlss_enable_flag_accepts_explicit_false_values_without_requesting_dlss() {
        for value in ["", "0", "false", "FALSE", " no ", "Off"] {
            let config = parse_request_config(Some(value), Some("balanced"));
            assert!(!config.enabled, "value {value:?} must disable DLSS");
            assert!(!config.invalid_quality);
        }

        for value in ["1", "true", "yes", "on", "enabled"] {
            let config = parse_request_config(Some(value), Some("balanced"));
            assert!(config.enabled, "value {value:?} must request DLSS");
            assert_eq!(config.quality, Quality::Balanced);
        }

        assert!(!parse_request_config(None, Some("quality")).enabled);
    }

    #[test]
    fn temporal_inputs_require_color_depth_motion_vectors_and_jitter() {
        let empty = FrameInputs::default();
        assert_eq!(
            empty.missing_required(),
            vec!["scene color", "depth", "motion vectors", "sub-pixel jitter"]
        );
        assert!(!empty.ready());

        let complete = FrameInputs {
            color: true,
            depth: true,
            motion_vectors: true,
            jitter: true,
            exposure: false,
        };
        assert!(complete.ready(), "exposure is optional for SDR");
    }

    #[test]
    fn quality_resolution_plans_are_smaller_than_output() {
        let plan = ResolutionPlan::new(2560, 1440, Quality::Quality).unwrap();
        assert_eq!((plan.output_width, plan.output_height), (2560, 1440));
        assert!(plan.render_width < plan.output_width);
        assert!(plan.render_height < plan.output_height);

        let performance =
            ResolutionPlan::new(2560, 1440, Quality::Performance).unwrap();
        assert!(performance.render_width < plan.render_width);
        assert!(performance.render_height < plan.render_height);
    }

    #[test]
    fn zero_sized_output_is_rejected() {
        assert!(ResolutionPlan::new(0, 1440, Quality::Quality).is_none());
        assert!(ResolutionPlan::new(2560, 0, Quality::Quality).is_none());
    }

    #[test]
    fn backend_is_never_misreported_as_active() {
        assert_eq!(backend_state(), BackendState::NotIntegrated);
    }
    #[test]
    fn depth_pair_validation_rejects_mismatched_or_untyped_inputs() {
        let color = TextureInfo { width: 1920, height: 1080, samples: 1, dimension: 3, format: 28, array_size: 1, flags: 0 };
        let depth = color;
        assert_eq!(validate_depth_pair(color, depth, 40, 3), DepthPairStatus::Compatible);
        assert_eq!(validate_depth_pair(TextureInfo { flags: 0x8, ..color }, depth, 40, 3), DepthPairStatus::ShaderResourceDenied);
        assert_eq!(validate_depth_pair(color, TextureInfo { flags: 0x8, ..depth }, 40, 3), DepthPairStatus::ShaderResourceDenied);
        assert_eq!(validate_depth_pair(color, TextureInfo { width: 1280, ..depth }, 40, 3), DepthPairStatus::ExtentMismatch);
        assert_eq!(validate_depth_pair(color, TextureInfo { samples: 4, ..depth }, 40, 3), DepthPairStatus::SampleCountMismatch);
        assert_eq!(validate_depth_pair(color, depth, 39, 3), DepthPairStatus::UnsupportedDepthFormat);
        assert_eq!(validate_depth_pair(color, depth, 40, 4), DepthPairStatus::NotTexture2D);
        assert_eq!(validate_depth_pair(color, TextureInfo { width: 0, ..depth }, 40, 3), DepthPairStatus::MissingExtent);
    }

}


#[cfg(test)]
mod shader_read_transition_tests {
    use super::{
        plan_shader_read_transition, ShaderReadTransitionError as Error,
    };

    const PIXEL_READ: u32 = 0x80;
    const NON_PIXEL_READ: u32 = 0x40;
    const RENDER_TARGET: u32 = 0x4;

    #[test]
    fn completed_matching_submission_produces_a_transition_plan() {
        let plan = plan_shader_read_transition(
            0x100, 0xabc, 0xabc, 12, 12, RENDER_TARGET,
            PIXEL_READ | NON_PIXEL_READ,
        ).unwrap();
        assert_eq!(plan.resource_id, 0x100);
        assert_eq!(plan.before_state, RENDER_TARGET);
        assert_eq!(plan.after_state, PIXEL_READ | NON_PIXEL_READ);
        assert!(plan.barrier_required);
    }

    #[test]
    fn already_shader_readable_state_does_not_need_a_barrier() {
        let plan = plan_shader_read_transition(
            0x100, 0xabc, 0xabc, 12, 12, PIXEL_READ, PIXEL_READ,
        ).unwrap();
        assert!(!plan.barrier_required);
    }

    #[test]
    fn rejects_null_resource_and_recording_list() {
        assert_eq!(
            plan_shader_read_transition(0, 0xabc, 0xabc, 1, 1, 0, PIXEL_READ),
            Err(Error::NullResource)
        );
        assert_eq!(
            plan_shader_read_transition(0x100, 0, 0, 1, 1, 0, PIXEL_READ),
            Err(Error::NullRecordingList)
        );
    }

    #[test]
    fn rejects_a_different_recording_list() {
        assert_eq!(
            plan_shader_read_transition(0x100, 0xabc, 0xdef, 1, 1, 0, PIXEL_READ),
            Err(Error::RecordingListMismatch)
        );
    }

    #[test]
    fn rejects_unsubmitted_and_incomplete_submissions() {
        assert_eq!(
            plan_shader_read_transition(0x100, 0xabc, 0xabc, 0, 0, 0, PIXEL_READ),
            Err(Error::Unsubmitted)
        );
        assert_eq!(
            plan_shader_read_transition(0x100, 0xabc, 0xabc, 9, 8, 0, PIXEL_READ),
            Err(Error::SubmissionNotCompleted)
        );
    }

    #[test]
    fn rejects_unknown_source_and_non_shader_target_states() {
        assert_eq!(
            plan_shader_read_transition(0x100, 0xabc, 0xabc, 1, 1, 0x1000, PIXEL_READ),
            Err(Error::UnknownBeforeState)
        );
        assert_eq!(
            plan_shader_read_transition(0x100, 0xabc, 0xabc, 1, 1, 0, RENDER_TARGET),
            Err(Error::InvalidShaderReadTarget)
        );
    }
}



#[cfg(test)]
mod temporal_metadata_tests {
    use super::{
        validate_temporal_frame_metadata, MotionVectorDirection, MotionVectorUnits,
        TemporalFrameMetadata, TemporalMetadataError as Error,
    };

    fn valid_metadata() -> TemporalFrameMetadata {
        TemporalFrameMetadata {
            render_width: 1920,
            render_height: 1080,
            motion_vector_width: 1920,
            motion_vector_height: 1080,
            motion_vector_scale_x: 1.0,
            motion_vector_scale_y: 1.0,
            jitter_x_pixels: 0.25,
            jitter_y_pixels: -0.25,
            motion_vector_units: MotionVectorUnits::Pixels,
            motion_vector_direction: MotionVectorDirection::CurrentToPrevious,
            previous_frame_valid: true,
        }
    }

    #[test]
    fn accepts_complete_finite_temporal_metadata() {
        assert_eq!(validate_temporal_frame_metadata(valid_metadata()), Ok(()));
    }

    #[test]
    fn rejects_zero_render_or_motion_vector_extent() {
        let mut metadata = valid_metadata();
        metadata.render_width = 0;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::ZeroRenderExtent));

        let mut metadata = valid_metadata();
        metadata.motion_vector_height = 0;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::ZeroMotionVectorExtent));
    }

    #[test]
    fn rejects_motion_vector_extent_mismatch() {
        let mut metadata = valid_metadata();
        metadata.motion_vector_width = 960;
        assert_eq!(
            validate_temporal_frame_metadata(metadata),
            Err(Error::MotionVectorExtentMismatch)
        );
    }

    #[test]
    fn rejects_zero_or_non_finite_motion_vector_scale() {
        let mut metadata = valid_metadata();
        metadata.motion_vector_scale_x = 0.0;
        assert_eq!(
            validate_temporal_frame_metadata(metadata),
            Err(Error::InvalidMotionVectorScale)
        );

        let mut metadata = valid_metadata();
        metadata.motion_vector_scale_y = f32::INFINITY;
        assert_eq!(
            validate_temporal_frame_metadata(metadata),
            Err(Error::InvalidMotionVectorScale)
        );
    }

    #[test]
    fn rejects_non_finite_jitter() {
        let mut metadata = valid_metadata();
        metadata.jitter_x_pixels = f32::NAN;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::InvalidJitter));
    }

    #[test]
    fn rejects_jitter_outside_the_subpixel_pixel_range() {
        let mut metadata = valid_metadata();
        metadata.jitter_x_pixels = 0.5;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::JitterOutOfRange));
        metadata = valid_metadata();
        metadata.jitter_y_pixels = -0.5001;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::JitterOutOfRange));
    }

    #[test]
    fn rejects_texture_extents_above_the_d3d12_2d_limit() {
        let mut metadata = valid_metadata();
        metadata.render_width = 16_385;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::ExtentTooLarge));
        metadata = valid_metadata();
        metadata.motion_vector_height = 16_385;
        assert_eq!(validate_temporal_frame_metadata(metadata), Err(Error::ExtentTooLarge));
    }

    #[test]
    fn rejects_missing_previous_frame_history() {
        let mut metadata = valid_metadata();
        metadata.previous_frame_valid = false;
        assert_eq!(
            validate_temporal_frame_metadata(metadata),
            Err(Error::MissingPreviousFrame)
        );
    }

    #[test]
    fn accepts_explicit_normalized_vectors_and_reverse_direction() {
        let mut metadata = valid_metadata();
        metadata.motion_vector_units = MotionVectorUnits::Normalized;
        metadata.motion_vector_direction = MotionVectorDirection::PreviousToCurrent;
        assert_eq!(validate_temporal_frame_metadata(metadata), Ok(()));
    }
}


/// Why temporal reconstruction history is unavailable for the current frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalHistoryResetReason {
    InitialFrame,
    RenderExtentChanged,
    OutputExtentChanged,
    CameraCut,
    ExplicitReset,
    FrameDiscontinuity,
}

/// Result of advancing the CPU-side temporal history lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemporalHistoryStatus {
    /// True only when the immediately preceding frame is a valid history source.
    pub previous_frame_valid: bool,
    /// Set when the current frame must start a new temporal history sequence.
    pub reset_reason: Option<TemporalHistoryResetReason>,
}

/// Invalid input to the temporal history lifecycle tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalHistoryError {
    ZeroRenderExtent,
    ZeroOutputExtent,
}

/// Tracks frame continuity and reset conditions for a future temporal upscaler.
///
/// This is metadata bookkeeping only. It does not allocate, retain, clear or
/// validate GPU history textures, and it must not be used as proof that history
/// pixels or motion vectors are available.
#[derive(Debug, Clone, Copy, Default)]
pub struct TemporalHistoryTracker {
    previous_frame: Option<(u64, u32, u32, u32, u32)>,
}

impl TemporalHistoryTracker {
    /// Advance history when only the render extent is available.
    ///
    /// This compatibility entry point treats output and render extents as
    /// identical. DLSS callers should prefer `begin_frame_for_resolution`
    /// so a display-resolution change also invalidates temporal history.
    pub fn begin_frame(
        &mut self,
        frame_index: u64,
        render_width: u32,
        render_height: u32,
        camera_cut: bool,
        explicit_reset: bool,
    ) -> Result<TemporalHistoryStatus, TemporalHistoryError> {
        self.begin_frame_for_resolution(
            frame_index,
            ResolutionPlan {
                render_width,
                render_height,
                output_width: render_width,
                output_height: render_height,
            },
            camera_cut,
            explicit_reset,
        )
    }

    /// Advance history for one rendered frame while tracking both render and
    /// final output extents. A change to either extent invalidates the previous
    /// frame, even when the internal render resolution remains unchanged.
    pub fn begin_frame_for_resolution(
        &mut self,
        frame_index: u64,
        resolution: ResolutionPlan,
        camera_cut: bool,
        explicit_reset: bool,
    ) -> Result<TemporalHistoryStatus, TemporalHistoryError> {
        let render_width = resolution.render_width;
        let render_height = resolution.render_height;
        let output_width = resolution.output_width;
        let output_height = resolution.output_height;
        if render_width == 0 || render_height == 0 {
            return Err(TemporalHistoryError::ZeroRenderExtent);
        }
        if output_width == 0 || output_height == 0 {
            return Err(TemporalHistoryError::ZeroOutputExtent);
        }

        let reset_reason = match self.previous_frame {
            None => Some(TemporalHistoryResetReason::InitialFrame),
            Some((_, width, height, _, _)) if width != render_width || height != render_height => {
                Some(TemporalHistoryResetReason::RenderExtentChanged)
            }
            Some((_, _, _, width, height)) if width != output_width || height != output_height => {
                Some(TemporalHistoryResetReason::OutputExtentChanged)
            }
            Some(_) if camera_cut => Some(TemporalHistoryResetReason::CameraCut),
            Some((_, _, _, _, _)) if explicit_reset => {
                Some(TemporalHistoryResetReason::ExplicitReset)
            }
            Some((previous_index, _, _, _, _))
                if previous_index.checked_add(1) != Some(frame_index) =>
            {
                Some(TemporalHistoryResetReason::FrameDiscontinuity)
            }
            Some((_, _, _, _, _)) => None,
        };

        self.previous_frame = Some((
            frame_index,
            render_width,
            render_height,
            output_width,
            output_height,
        ));
        Ok(TemporalHistoryStatus {
            previous_frame_valid: reset_reason.is_none(),
            reset_reason,
        })
    }

    /// Forget the tracked frame so the next call starts a fresh history sequence.
    pub fn invalidate(&mut self) {
        self.previous_frame = None;
    }
}

#[cfg(test)]
mod temporal_history_tests {
    use super::{
        ResolutionPlan, TemporalHistoryError, TemporalHistoryResetReason as Reset,
        TemporalHistoryTracker,
    };

    #[test]
    fn first_frame_starts_without_previous_history() {
        let mut tracker = TemporalHistoryTracker::default();
        let status = tracker.begin_frame(1, 1920, 1080, false, false).unwrap();
        assert!(!status.previous_frame_valid);
        assert_eq!(status.reset_reason, Some(Reset::InitialFrame));
    }

    #[test]
    fn consecutive_frames_preserve_history() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker.begin_frame(10, 1920, 1080, false, false).unwrap();
        let status = tracker.begin_frame(11, 1920, 1080, false, false).unwrap();
        assert!(status.previous_frame_valid);
        assert_eq!(status.reset_reason, None);
    }

    #[test]
    fn output_resolution_change_invalidates_history_even_when_render_extent_is_stable() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker
            .begin_frame_for_resolution(1, ResolutionPlan { render_width: 1280, render_height: 720, output_width: 1920, output_height: 1080 }, false, false)
            .unwrap();
        let status = tracker
            .begin_frame_for_resolution(2, ResolutionPlan { render_width: 1280, render_height: 720, output_width: 2560, output_height: 1440 }, false, false)
            .unwrap();
        assert_eq!(status.reset_reason, Some(Reset::OutputExtentChanged));
        assert!(!status.previous_frame_valid);

        let next = tracker
            .begin_frame_for_resolution(3, ResolutionPlan { render_width: 1280, render_height: 720, output_width: 2560, output_height: 1440 }, false, false)
            .unwrap();
        assert!(next.previous_frame_valid);
        assert_eq!(next.reset_reason, None);
    }

    #[test]
    fn zero_output_extent_is_rejected_without_advancing_history() {
        let mut tracker = TemporalHistoryTracker::default();
        assert_eq!(
            tracker.begin_frame_for_resolution(1, ResolutionPlan { render_width: 1280, render_height: 720, output_width: 0, output_height: 1080 }, false, false),
            Err(super::TemporalHistoryError::ZeroOutputExtent)
        );
        let valid = tracker
            .begin_frame_for_resolution(1, ResolutionPlan { render_width: 1280, render_height: 720, output_width: 1920, output_height: 1080 }, false, false)
            .unwrap();
        assert_eq!(valid.reset_reason, Some(Reset::InitialFrame));
    }

    #[test]
    fn resize_invalidates_history() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker.begin_frame(1, 1920, 1080, false, false).unwrap();
        let status = tracker.begin_frame(2, 1280, 720, false, false).unwrap();
        assert_eq!(status.reset_reason, Some(Reset::RenderExtentChanged));
        assert!(!status.previous_frame_valid);
    }

    #[test]
    fn camera_cut_and_explicit_reset_invalidate_history() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker.begin_frame(1, 1920, 1080, false, false).unwrap();
        assert_eq!(
            tracker.begin_frame(2, 1920, 1080, true, false).unwrap().reset_reason,
            Some(Reset::CameraCut)
        );
        assert_eq!(
            tracker.begin_frame(3, 1920, 1080, false, true).unwrap().reset_reason,
            Some(Reset::ExplicitReset)
        );
        assert!(tracker.begin_frame(4, 1920, 1080, false, false).unwrap().previous_frame_valid);
    }

    #[test]
    fn skipped_or_repeated_frame_indices_invalidate_history() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker.begin_frame(1, 1920, 1080, false, false).unwrap();
        assert_eq!(
            tracker.begin_frame(3, 1920, 1080, false, false).unwrap().reset_reason,
            Some(Reset::FrameDiscontinuity)
        );
        assert_eq!(
            tracker.begin_frame(3, 1920, 1080, false, false).unwrap().reset_reason,
            Some(Reset::FrameDiscontinuity)
        );
    }

    #[test]
    fn explicit_invalidation_and_zero_extent_are_handled() {
        let mut tracker = TemporalHistoryTracker::default();
        assert_eq!(
            tracker.begin_frame(1, 0, 1080, false, false),
            Err(TemporalHistoryError::ZeroRenderExtent)
        );
        tracker.begin_frame(1, 1920, 1080, false, false).unwrap();
        tracker.invalidate();
        assert_eq!(
            tracker.begin_frame(2, 1920, 1080, false, false).unwrap().reset_reason,
            Some(Reset::InitialFrame)
        );
    }
}


/// Sub-pixel projection offset for one temporal frame, in render-pixel units.
///
/// The sequence is deterministic and centered around zero. The renderer must
/// still apply this offset to its projection matrix and pass the same values
/// to the upscaler; generating the values alone does not jitter the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalJitter {
    pub x_pixels: f32,
    pub y_pixels: f32,
}

/// Projection-space form of a sub-pixel jitter sample.
///
/// Coordinates use the conventional D3D viewport orientation: +X points right
/// and +Y points up, while render-pixel Y increases downward. This helper
/// converts units only; the renderer must still apply the offset to its actual
/// camera projection and provide the matching pixel-space values to Streamline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalJitterNdc {
    pub x: f32,
    pub y: f32,
}

/// Convert a render-pixel jitter sample into normalized device-coordinate
/// offsets for a D3D-style viewport. Returns None for zero extents, non-finite
/// values, or offsets outside the supported half-pixel interval.
pub fn temporal_jitter_to_ndc(
    jitter: TemporalJitter,
    render_width: u32,
    render_height: u32,
) -> Option<TemporalJitterNdc> {
    if render_width == 0 || render_height == 0
        || !jitter.x_pixels.is_finite()
        || !jitter.y_pixels.is_finite()
        || !(-0.5..0.5).contains(&jitter.x_pixels)
        || !(-0.5..0.5).contains(&jitter.y_pixels)
    {
        return None;
    }
    Some(TemporalJitterNdc {
        x: 2.0 * jitter.x_pixels / render_width as f32,
        y: -2.0 * jitter.y_pixels / render_height as f32,
    })
}

fn halton(index: u64, base: u64) -> f64 {
    let mut index = index;
    let mut fraction = 1.0;
    let mut value = 0.0;
    while index > 0 {
        fraction /= base as f64;
        value += fraction * (index % base) as f64;
        index /= base;
    }
    value
}

/// Generate deterministic Halton(2, 3) sub-pixel jitter for a frame.
///
/// Values are centered in the interval [-0.5, 0.5) pixels. This is only a
/// sequence generator: callers remain responsible for applying the offset
/// consistently to the camera projection and the Streamline frame constants.
pub fn temporal_jitter(frame_index: u64) -> TemporalJitter {
    let sample = frame_index.saturating_add(1);
    TemporalJitter {
        x_pixels: (halton(sample, 2) - 0.5) as f32,
        y_pixels: (halton(sample, 3) - 0.5) as f32,
    }
}

/// One coherent CPU-side temporal frame description.
///
/// The frame index, render extent, history-validity decision and jitter sample
/// are produced together so callers cannot accidentally select jitter from a
/// different frame than the history tracker. This does not apply projection
/// jitter, create motion vectors or prove that GPU history textures exist.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemporalFramePlan {
    pub frame_index: u64,
    pub render_width: u32,
    pub render_height: u32,
    pub jitter: TemporalJitter,
    pub previous_frame_valid: bool,
    pub reset_reason: Option<TemporalHistoryResetReason>,
}

impl TemporalHistoryTracker {
    /// Advance temporal history and produce the matching frame's jitter.
    pub fn plan_frame(
        &mut self,
        frame_index: u64,
        render_width: u32,
        render_height: u32,
        camera_cut: bool,
        explicit_reset: bool,
    ) -> Result<TemporalFramePlan, TemporalHistoryError> {
        let history = self.begin_frame(
            frame_index,
            render_width,
            render_height,
            camera_cut,
            explicit_reset,
        )?;
        Ok(TemporalFramePlan {
            frame_index,
            render_width,
            render_height,
            jitter: temporal_jitter(frame_index),
            previous_frame_valid: history.previous_frame_valid,
            reset_reason: history.reset_reason,
        })
    }
}

#[cfg(test)]
mod temporal_frame_plan_tests {
    use super::{
        temporal_jitter, TemporalHistoryError, TemporalHistoryResetReason as Reset,
        TemporalHistoryTracker,
    };

    #[test]
    fn frame_plan_keeps_jitter_and_history_on_the_same_frame() {
        let mut tracker = TemporalHistoryTracker::default();
        let first = tracker.plan_frame(40, 1920, 1080, false, false).unwrap();
        assert_eq!(first.frame_index, 40);
        assert_eq!((first.render_width, first.render_height), (1920, 1080));
        assert_eq!(first.jitter, temporal_jitter(40));
        assert!(!first.previous_frame_valid);
        assert_eq!(first.reset_reason, Some(Reset::InitialFrame));

        let next = tracker.plan_frame(41, 1920, 1080, false, false).unwrap();
        assert_eq!(next.jitter, temporal_jitter(41));
        assert!(next.previous_frame_valid);
        assert_eq!(next.reset_reason, None);
    }

    #[test]
    fn frame_plan_reports_resize_and_camera_cut_resets() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker.plan_frame(1, 1920, 1080, false, false).unwrap();
        let resized = tracker.plan_frame(2, 1280, 720, false, false).unwrap();
        assert_eq!(resized.reset_reason, Some(Reset::RenderExtentChanged));
        assert!(!resized.previous_frame_valid);

        let cut = tracker.plan_frame(3, 1280, 720, true, false).unwrap();
        assert_eq!(cut.reset_reason, Some(Reset::CameraCut));
        assert!(!cut.previous_frame_valid);
    }

    #[test]
    fn frame_plan_reports_explicit_and_discontinuous_resets() {
        let mut tracker = TemporalHistoryTracker::default();
        tracker.plan_frame(10, 1280, 720, false, false).unwrap();
        let explicit = tracker.plan_frame(11, 1280, 720, false, true).unwrap();
        assert_eq!(explicit.reset_reason, Some(Reset::ExplicitReset));
        let skipped = tracker.plan_frame(13, 1280, 720, false, false).unwrap();
        assert_eq!(skipped.reset_reason, Some(Reset::FrameDiscontinuity));
    }

    #[test]
    fn zero_extent_is_rejected_without_advancing_the_tracker() {
        let mut tracker = TemporalHistoryTracker::default();
        assert_eq!(
            tracker.plan_frame(1, 0, 720, false, false),
            Err(TemporalHistoryError::ZeroRenderExtent)
        );
        let valid = tracker.plan_frame(1, 1280, 720, false, false).unwrap();
        assert_eq!(valid.reset_reason, Some(Reset::InitialFrame));
    }
}

#[cfg(test)]
mod temporal_jitter_tests {
    use super::{temporal_jitter, TemporalJitter};

    #[test]
    fn first_sample_is_deterministic() {
        assert_eq!(
            temporal_jitter(0),
            TemporalJitter {
                x_pixels: 0.0,
                y_pixels: -1.0 / 6.0,
            }
        );
    }

    #[test]
    fn sequence_is_deterministic_and_changes_between_frames() {
        let first = temporal_jitter(4);
        assert_eq!(first, temporal_jitter(4));
        assert_ne!(first, temporal_jitter(5));
    }

    #[test]
    fn offsets_stay_within_half_a_render_pixel() {
        for frame in 0..4096 {
            let jitter = temporal_jitter(frame);
            assert!(jitter.x_pixels >= -0.5 && jitter.x_pixels < 0.5);
            assert!(jitter.y_pixels >= -0.5 && jitter.y_pixels < 0.5);
        }
    }

    #[test]
    fn maximum_frame_index_stays_finite() {
        let jitter = temporal_jitter(u64::MAX);
        assert!(jitter.x_pixels.is_finite());
        assert!(jitter.y_pixels.is_finite());
    }
}

#[cfg(test)]
mod dlss_output_target_desc_tests {
    use super::{DlssOutputFormat as Format, DlssOutputTargetDesc as Desc, DlssOutputTargetDescError as Error};

    #[test]
    fn accepts_supported_output_formats_and_estimates_memory() {
        let sdr = Desc::new(1920, 1080, Format::R8G8B8A8Unorm).unwrap();
        assert_eq!(sdr.estimated_bytes, 1920 * 1080 * 4);
        let hdr = Desc::new(3840, 2160, Format::R16G16B16A16Float).unwrap();
        assert_eq!(hdr.estimated_bytes, 3840 * 2160 * 8);
        assert_eq!(Format::R10G10B10A2Unorm.dxgi_format(), 24);
    }

    #[test]
    fn rejects_zero_or_out_of_range_dimensions() {
        assert_eq!(Desc::new(0, 1080, Format::R8G8B8A8Unorm), Err(Error::ZeroExtent));
        assert_eq!(Desc::new(1920, 0, Format::R8G8B8A8Unorm), Err(Error::ZeroExtent));
        assert_eq!(Desc::new(16_385, 1080, Format::R8G8B8A8Unorm), Err(Error::ExtentTooLarge));
        assert_eq!(Desc::new(1920, 16_385, Format::R8G8B8A8Unorm), Err(Error::ExtentTooLarge));
    }

    #[test]
    fn output_size_estimate_is_exact_for_8k_formats() {
        let rgba8 = Desc::new(7680, 4320, Format::R8G8B8A8Unorm).unwrap();
        let rgba16f = Desc::new(7680, 4320, Format::R16G16B16A16Float).unwrap();
        assert_eq!(rgba8.estimated_bytes, 132_710_400);
        assert_eq!(rgba16f.estimated_bytes, 265_420_800);
    }
}


#[cfg(test)]
mod dlss_output_allocation_policy_tests {
    use super::{
        DlssOutputAllocationAction as Action, DlssOutputAllocationError as Error,
        DlssOutputAllocationPlan as Plan, DlssOutputFormat as Format,
        DlssOutputTargetDesc as Desc,
    };

    fn target() -> Desc {
        Desc::new(1920, 1080, Format::R8G8B8A8Unorm).unwrap()
    }

    #[test]
    fn reuses_an_identical_target_without_needing_budget_information() {
        let desc = target();
        let plan = Plan::new(Some(desc), desc, None).unwrap();
        assert_eq!(plan.action, Action::ReuseExisting);
        assert_eq!(plan.estimated_required_bytes, 0);
    }

    #[test]
    fn requires_a_known_budget_before_new_allocation() {
        assert_eq!(
            Plan::new(None, target(), None),
            Err(Error::BudgetUnavailable)
        );
    }

    #[test]
    fn rejects_allocation_when_headroom_would_exceed_budget() {
        let desc = target();
        let required = desc.estimated_bytes * 5 / 4;
        assert_eq!(
            Plan::new(None, desc, Some(required - 1)),
            Err(Error::InsufficientBudget {
                required_bytes: required,
                available_bytes: required - 1,
            })
        );
    }

    #[test]
    fn allows_new_allocation_when_budget_covers_headroom() {
        let desc = target();
        let required = desc.estimated_bytes * 5 / 4;
        let plan = Plan::new(None, desc, Some(required)).unwrap();
        assert_eq!(plan.action, Action::AllocateNew);
        assert_eq!(plan.estimated_required_bytes, required);
    }

    #[test]
    fn reallocates_when_extent_or_format_changes() {
        let current = target();
        let requested = Desc::new(2560, 1440, Format::R16G16B16A16Float).unwrap();
        let required = requested.estimated_bytes * 5 / 4;
        let plan = Plan::new(Some(current), requested, Some(required)).unwrap();
        assert_eq!(plan.action, Action::AllocateNew);
        assert_eq!(plan.estimated_required_bytes, required);
    }
}


#[cfg(test)]
mod descriptor_layout_tests {
    use super::{DlssDescriptorSlot, DlssDescriptorTableLayout};

    #[test]
    fn descriptor_table_has_one_slot_per_required_resource() {
        let layout = DlssDescriptorTableLayout;
        assert_eq!(DlssDescriptorTableLayout::DESCRIPTOR_COUNT, 4);
        assert_eq!(layout.slot(DlssDescriptorSlot::SceneColor), 0);
        assert_eq!(layout.slot(DlssDescriptorSlot::Depth), 1);
        assert_eq!(layout.slot(DlssDescriptorSlot::MotionVectors), 2);
        assert_eq!(layout.slot(DlssDescriptorSlot::Output), 3);
    }

    #[test]
    fn descriptor_byte_offsets_use_device_increment() {
        let layout = DlssDescriptorTableLayout;
        assert_eq!(layout.byte_offset(DlssDescriptorSlot::SceneColor, 32), Some(0));
        assert_eq!(layout.byte_offset(DlssDescriptorSlot::Depth, 32), Some(32));
        assert_eq!(layout.byte_offset(DlssDescriptorSlot::MotionVectors, 32), Some(64));
        assert_eq!(layout.byte_offset(DlssDescriptorSlot::Output, 32), Some(96));
    }

    #[test]
    fn descriptor_byte_offsets_reject_zero_increment() {
        assert_eq!(
            DlssDescriptorTableLayout.byte_offset(DlssDescriptorSlot::Output, 0),
            None
        );
    }

    #[test]
    fn descriptor_layout_checks_slot_bounds() {
        let layout = DlssDescriptorTableLayout;
        assert!(layout.contains(0));
        assert!(layout.contains(3));
        assert!(!layout.contains(4));
        assert!(!layout.contains(u32::MAX));
    }

    #[test]
    fn descriptor_slots_are_unique_and_contiguous() {
        let layout = DlssDescriptorTableLayout;
        let slots = [
            layout.slot(DlssDescriptorSlot::SceneColor),
            layout.slot(DlssDescriptorSlot::Depth),
            layout.slot(DlssDescriptorSlot::MotionVectors),
            layout.slot(DlssDescriptorSlot::Output),
        ];
        let mut sorted = slots;
        sorted.sort_unstable();
        assert_eq!(sorted, [0, 1, 2, 3]);
    }
}


#[cfg(test)]
mod request_config_tests {
    use super::{parse_hdr_config, parse_request_config, Quality};

    #[test]
    fn hdr_config_is_explicit_and_defaults_to_sdr() {
        assert!(!parse_hdr_config(None));
        assert!(!parse_hdr_config(Some("")));
        assert!(!parse_hdr_config(Some("0")));
        assert!(!parse_hdr_config(Some("false")));
        assert!(parse_hdr_config(Some("1")));
        assert!(parse_hdr_config(Some("TRUE")));
        assert!(parse_hdr_config(Some(" yes ")));
        assert!(parse_hdr_config(Some("On")));
    }

    #[test]
    fn dlss_request_is_disabled_when_variable_is_missing_empty_or_zero() {
        for value in [None, Some(""), Some("0")] {
            let config = parse_request_config(value, None);
            assert!(!config.enabled);
            assert_eq!(config.quality, Quality::Quality);
            assert!(!config.invalid_quality);
        }
    }

    #[test]
    fn dlss_request_accepts_enabled_values_and_each_quality_preset() {
        for (value, expected) in [
            ("quality", Quality::Quality),
            ("balanced", Quality::Balanced),
            ("performance", Quality::Performance),
            ("ultra-performance", Quality::UltraPerformance),
            ("ultra_performance", Quality::UltraPerformance),
            ("BALANCED", Quality::Balanced),
        ] {
            let config = parse_request_config(Some("1"), Some(value));
            assert!(config.enabled);
            assert_eq!(config.quality, expected);
            assert!(!config.invalid_quality);
        }
    }

    #[test]
    fn invalid_quality_is_reported_and_uses_safe_default() {
        let config = parse_request_config(Some("1"), Some("ultra"));
        assert!(config.enabled);
        assert_eq!(config.quality, Quality::Quality);
        assert!(config.invalid_quality);
    }

    #[test]
    fn invalid_quality_is_irrelevant_when_dlss_is_disabled() {
        let config = parse_request_config(Some("0"), Some("not-a-preset"));
        assert!(!config.enabled);
        assert!(!config.invalid_quality);
    }
}

#[cfg(test)]
mod temporal_jitter_conversion_tests {
    use super::{temporal_jitter_to_ndc, TemporalJitter};

    #[test]
    fn converts_pixel_jitter_to_d3d_viewport_ndc() {
        let ndc = temporal_jitter_to_ndc(
            TemporalJitter { x_pixels: 0.25, y_pixels: -0.25 },
            1920,
            1080,
        ).unwrap();
        assert!((ndc.x - (0.5 / 1920.0)).abs() < 1.0e-8);
        assert!((ndc.y - (0.5 / 1080.0)).abs() < 1.0e-8);
    }

    #[test]
    fn rejects_invalid_extent_and_non_finite_or_out_of_range_jitter() {
        let valid = TemporalJitter { x_pixels: 0.0, y_pixels: 0.0 };
        assert!(temporal_jitter_to_ndc(valid, 0, 1080).is_none());
        assert!(temporal_jitter_to_ndc(valid, 1920, 0).is_none());
        assert!(temporal_jitter_to_ndc(
            TemporalJitter { x_pixels: f32::NAN, y_pixels: 0.0 }, 1920, 1080
        ).is_none());
        assert!(temporal_jitter_to_ndc(
            TemporalJitter { x_pixels: 0.5, y_pixels: 0.0 }, 1920, 1080
        ).is_none());
        assert!(temporal_jitter_to_ndc(
            TemporalJitter { x_pixels: 0.0, y_pixels: 0.5 }, 1920, 1080
        ).is_none());
    }
}

