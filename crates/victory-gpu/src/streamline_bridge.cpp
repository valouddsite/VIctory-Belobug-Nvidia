// Minimal native boundary around the official Streamline headers.
// The SDK remains an external dependency; only its documented exports are used.
#include <windows.h>
#include <wintrust.h>
#include <softpub.h>
#include <wincrypt.h>

#include <sl.h>
#include <sl_consts.h>
#include <sl_dlss.h>

#include <cmath>
#include <cstdint>
#include <mutex>
#include <string>

namespace {
HMODULE g_module = nullptr;
std::wstring g_plugin_dir;
using InitFn = sl::Result (*)(const sl::Preferences&, uint64_t);
using CheckFn = sl::Result (*)(sl::Feature, const sl::AdapterInfo&);
using SetDeviceFn = sl::Result (*)(void*);
using ShutdownFn = sl::Result (*)();
using GetFeatureFunctionFn = sl::Result (*)(sl::Feature, const char*, void*&);
InitFn g_init = nullptr;
CheckFn g_check = nullptr;
SetDeviceFn g_set_device = nullptr;
ShutdownFn g_shutdown = nullptr;
GetFeatureFunctionFn g_get_feature_function = nullptr;
using GetNewFrameTokenFn = sl::Result (*)(sl::FrameToken*&, const uint32_t*);
using SetTagForFrameFn = sl::Result (*)(const sl::FrameToken&, const sl::ViewportHandle&, const sl::ResourceTag*, uint32_t, sl::CommandBuffer*);
using SetConstantsFn = sl::Result (*)(const sl::Constants&, const sl::FrameToken&, const sl::ViewportHandle&);
using EvaluateFeatureFn = sl::Result (*)(sl::Feature, const sl::FrameToken&, const sl::BaseStructure**, uint32_t, sl::CommandBuffer*);
GetNewFrameTokenFn g_get_new_frame_token = nullptr;
SetTagForFrameFn g_set_tag_for_frame = nullptr;
SetConstantsFn g_set_constants = nullptr;
EvaluateFeatureFn g_evaluate_feature = nullptr;
using SetDlssOptionsFn = sl::Result (*)(const sl::ViewportHandle&, const sl::DLSSOptions&);
SetDlssOptionsFn g_set_dlss_options = nullptr;
std::mutex g_dlss_api_mutex;
const sl::ViewportHandle g_dlss_viewport{0};
const sl::Feature g_dlss_feature = sl::kFeatureDLSS;
const wchar_t* g_plugin_paths[1] = {};

bool finite_values(const float* values, size_t count) {
    if (!values) return false;
    for (size_t i = 0; i < count; ++i) {
        if (!std::isfinite(values[i])) return false;
    }
    return true;
}

bool invertible_matrix(const float* matrix) {
    if (!finite_values(matrix, 16)) return false;
    double work[4][4]{};
    for (size_t row = 0; row < 4; ++row) {
        for (size_t column = 0; column < 4; ++column) {
            work[row][column] = static_cast<double>(matrix[row * 4 + column]);
        }
    }
    for (size_t pivot = 0; pivot < 4; ++pivot) {
        size_t best = pivot;
        for (size_t row = pivot + 1; row < 4; ++row) {
            if (std::fabs(work[row][pivot]) > std::fabs(work[best][pivot])) best = row;
        }
        if (std::fabs(work[best][pivot]) <= 1.0e-8) return false;
        if (best != pivot) {
            for (size_t column = 0; column < 4; ++column) {
                const double temporary = work[pivot][column];
                work[pivot][column] = work[best][column];
                work[best][column] = temporary;
            }
        }
        const double divisor = work[pivot][pivot];
        for (size_t column = pivot; column < 4; ++column) work[pivot][column] /= divisor;
        for (size_t row = 0; row < 4; ++row) {
            if (row == pivot) continue;
            const double factor = work[row][pivot];
            for (size_t column = pivot; column < 4; ++column) {
                work[row][column] -= factor * work[pivot][column];
            }
        }
    }
    return true;
}

bool binary_flag(int32_t value) { return value == 0 || value == 1; }

bool trusted_nvidia_binary(const std::wstring& path) {
    WINTRUST_FILE_INFO file_info{};
    file_info.cbStruct = sizeof(file_info);
    file_info.pcwszFilePath = path.c_str();

    WINTRUST_DATA trust{};
    trust.cbStruct = sizeof(trust);
    trust.dwUIChoice = WTD_UI_NONE;
    trust.fdwRevocationChecks = WTD_REVOKE_NONE;
    trust.dwUnionChoice = WTD_CHOICE_FILE;
    trust.pFile = &file_info;
    trust.dwStateAction = WTD_STATEACTION_VERIFY;
    trust.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;

    GUID policy = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    const LONG status = WinVerifyTrust(nullptr, &policy, &trust);
    bool publisher_ok = false;
    if (status == ERROR_SUCCESS) {
        CRYPT_PROVIDER_DATA* provider = WTHelperProvDataFromStateData(trust.hWVTStateData);
        CRYPT_PROVIDER_SGNR* signer = provider ? WTHelperGetProvSignerFromChain(provider, 0, FALSE, 0) : nullptr;
        if (signer && signer->csCertChain != 0 && signer->pasCertChain[0].pCert) {
            wchar_t name[512]{};
            CertGetNameStringW(
                signer->pasCertChain[0].pCert,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                nullptr,
                name,
                static_cast<DWORD>(sizeof(name) / sizeof(name[0])));
            publisher_ok = std::wstring(name) == L"NVIDIA Corporation";
        }
    }
    if (status == ERROR_SUCCESS) {
        trust.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(nullptr, &policy, &trust);
    }
    return status == ERROR_SUCCESS && publisher_ok;
}

template <typename T>
T load_export(HMODULE module, const char* name) {
    return reinterpret_cast<T>(GetProcAddress(module, name));
}

// Release the interposer only after a successful Streamline shutdown, or when
// initialization failed before the host can use any of its exports.
void unload_interposer() noexcept {
    g_set_dlss_options = nullptr;
    g_get_feature_function = nullptr;
    g_get_new_frame_token = nullptr;
    g_set_tag_for_frame = nullptr;
    g_set_constants = nullptr;
    g_evaluate_feature = nullptr;
    g_shutdown = nullptr;
    g_set_device = nullptr;
    g_check = nullptr;
    g_init = nullptr;
    g_plugin_paths[0] = nullptr;
    g_plugin_dir.clear();
    if (g_module) {
        FreeLibrary(g_module);
        g_module = nullptr;
    }
}
}

extern "C" int32_t victory_streamline_init(const wchar_t* plugin_dir) {
    if (!plugin_dir || !*plugin_dir) return -10001;
    if (g_module) return -10002;

    g_plugin_dir = plugin_dir;
    std::wstring dll_path = g_plugin_dir;
    if (dll_path.back() != L'\\' && dll_path.back() != L'/') dll_path += L'\\';
    dll_path += L"sl.interposer.dll";

    // Reject unsigned or non-NVIDIA interposer binaries before loading code.
    if (!trusted_nvidia_binary(dll_path)) return -10003;
    g_module = LoadLibraryExW(
        dll_path.c_str(),
        nullptr,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    if (!g_module) return -10004;

    g_init = load_export<InitFn>(g_module, "slInit");
    g_check = load_export<CheckFn>(g_module, "slIsFeatureSupported");
    g_set_device = load_export<SetDeviceFn>(g_module, "slSetD3DDevice");
    g_shutdown = load_export<ShutdownFn>(g_module, "slShutdown");
    g_get_feature_function = load_export<GetFeatureFunctionFn>(g_module, "slGetFeatureFunction");
    g_get_new_frame_token = load_export<GetNewFrameTokenFn>(g_module, "slGetNewFrameToken");
    g_set_tag_for_frame = load_export<SetTagForFrameFn>(g_module, "slSetTagForFrame");
    g_set_constants = load_export<SetConstantsFn>(g_module, "slSetConstants");
    g_evaluate_feature = load_export<EvaluateFeatureFn>(g_module, "slEvaluateFeature");
    if (!g_init || !g_check || !g_set_device || !g_shutdown || !g_get_feature_function ||
        !g_get_new_frame_token || !g_set_tag_for_frame || !g_set_constants || !g_evaluate_feature) {
        unload_interposer();
        return -10005;
    }

    g_plugin_paths[0] = g_plugin_dir.c_str();
    sl::Preferences preferences{};
    preferences.showConsole = false;
    preferences.pathsToPlugins = g_plugin_paths;
    preferences.numPathsToPlugins = 1;
    preferences.featuresToLoad = &g_dlss_feature;
    preferences.numFeaturesToLoad = 1;
    preferences.engine = sl::EngineType::eCustom;
    preferences.engineVersion = "0.1.0";
    preferences.renderAPI = sl::RenderAPI::eD3D12;
    // Keep OTA updates disabled so the packaged SDK/runtime stays pinned.
    // Use Streamline's default automatic global hooking: this host currently
    // calls the ordinary D3D12/DXGI entry points and does not upgrade every
    // hooked COM interface. eUseManualHooking would silently leave those
    // calls unintercepted until the full proxy/native interface split exists.
    // Command-list state tracking is disabled (the SDK default); the host
    // must restore state after any future slEvaluateFeature call.
    // The upcoming renderer integration uses frame-scoped resource tags. Enable
    // the matching Streamline mode now so slSetTagForFrame is the only tagging
    // API used when verified inputs become available.
    preferences.flags = static_cast<sl::PreferenceFlags>(
        sl::PreferenceFlags::eDisableCLStateTracking |
        sl::PreferenceFlags::eUseFrameBasedResourceTagging);

    const sl::Result result = g_init(preferences, sl::kSDKVersion);
    if (result != sl::Result::eOk) {
        // A failed bootstrap must not leave the interposer mapped while the
        // host continues on its normal-renderer fallback path.
        unload_interposer();
    }
    return static_cast<int32_t>(result);
}

extern "C" int32_t victory_streamline_check_dlss(const uint8_t* luid, uint32_t luid_size) {
    if (!g_check) return -10006;
    sl::AdapterInfo adapter{};
    if (luid && luid_size != 0) {
        adapter.deviceLUID = const_cast<uint8_t*>(luid);
        adapter.deviceLUIDSizeInBytes = luid_size;
    }
    return static_cast<int32_t>(g_check(sl::kFeatureDLSS, adapter));
}

extern "C" int32_t victory_streamline_set_device(void* device) {
    if (!g_set_device || !device) return -10007;
    return static_cast<int32_t>(g_set_device(device));
}

// Query the render extent recommended by the loaded DLSS plugin. This is a
// settings query only: the host must still resize its scene render targets and
// provide matching temporal inputs before it can evaluate DLSS.
extern "C" int32_t victory_streamline_dlss_optimal_settings(
    int32_t mode, uint32_t output_width, uint32_t output_height, int32_t hdr,
    uint32_t* render_width, uint32_t* render_height,
    uint32_t* min_width, uint32_t* min_height,
    uint32_t* max_width, uint32_t* max_height) {
    if (!g_get_feature_function || !render_width || !render_height ||
        !min_width || !min_height || !max_width || !max_height) return -10009;
    if (output_width == 0 || output_height == 0) return -10010;
    if (hdr != 0 && hdr != 1) return -10013;
    std::lock_guard<std::mutex> lock(g_dlss_api_mutex);
    void* raw_function = nullptr;
    const sl::Result lookup = g_get_feature_function(sl::kFeatureDLSS, "slDLSSGetOptimalSettings", raw_function);
    if (lookup != sl::Result::eOk || !raw_function) return static_cast<int32_t>(lookup);
    sl::DLSSOptions options{};
    switch (mode) {
        case 0: options.mode = sl::DLSSMode::eMaxQuality; break;
        case 1: options.mode = sl::DLSSMode::eBalanced; break;
        case 2: options.mode = sl::DLSSMode::eMaxPerformance; break;
        case 3: options.mode = sl::DLSSMode::eUltraPerformance; break;
        default: return -10011;
    }
    options.outputWidth = output_width;
    options.outputHeight = output_height;
    options.colorBuffersHDR = hdr ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    // The host does not currently expose a verified exposure texture, so ask
    // Streamline to use its documented automatic-exposure path.
    options.useAutoExposure = sl::Boolean::eTrue;

    if (!g_set_dlss_options) {
        void* raw_set_options = nullptr;
        const sl::Result set_lookup = g_get_feature_function(
            sl::kFeatureDLSS, "slDLSSSetOptions", raw_set_options);
        if (set_lookup != sl::Result::eOk || !raw_set_options) {
            return static_cast<int32_t>(set_lookup);
        }
        g_set_dlss_options = reinterpret_cast<SetDlssOptionsFn>(raw_set_options);
    }
    const sl::Result set_result = g_set_dlss_options(g_dlss_viewport, options);
    if (set_result != sl::Result::eOk) return static_cast<int32_t>(set_result);

    using OptimalSettingsFn = sl::Result (*)(const sl::DLSSOptions&, sl::DLSSOptimalSettings&);
    auto get_optimal = reinterpret_cast<OptimalSettingsFn>(raw_function);
    sl::DLSSOptimalSettings settings{};
    const sl::Result result = get_optimal(options, settings);
    if (result != sl::Result::eOk) return static_cast<int32_t>(result);
    if (settings.optimalRenderWidth == 0 || settings.optimalRenderHeight == 0) return -10012;
    *render_width = settings.optimalRenderWidth;
    *render_height = settings.optimalRenderHeight;
    *min_width = settings.renderWidthMin;
    *min_height = settings.renderHeightMin;
    *max_width = settings.renderWidthMax;
    *max_height = settings.renderHeightMax;
    return 0;
}

/// Frame-scoped DLSS SR submission. All resources, states, matrices and camera
/// values must describe the same completed guest frame.
extern "C" int32_t victory_streamline_evaluate_dlss(
    uint32_t frame_index, int32_t mode, int32_t hdr,
    void* command_list,
    void* color_native, uint32_t color_state,
    void* depth_native, uint32_t depth_state,
    void* motion_native, uint32_t motion_state,
    void* output_native, uint32_t output_state,
    uint32_t render_width, uint32_t render_height,
    uint32_t output_width, uint32_t output_height,
    const float* camera_view_to_clip,
    const float* clip_to_camera_view,
    const float* clip_to_prev_clip,
    const float* prev_clip_to_clip,
    float jitter_x, float jitter_y,
    float mvec_scale_x, float mvec_scale_y,
    const float* camera_position,
    const float* camera_up,
    const float* camera_right,
    const float* camera_forward,
    float camera_near, float camera_far, float camera_fov, float camera_aspect,
    int32_t depth_inverted, int32_t camera_motion_included,
    int32_t motion_vectors_3d, int32_t reset_history,
    int32_t orthographic, int32_t motion_vectors_dilated,
    int32_t motion_vectors_jittered) {
    if (!g_module || !g_get_new_frame_token || !g_set_tag_for_frame ||
        !g_set_constants || !g_evaluate_feature || !g_get_feature_function ||
        !command_list || !color_native || !depth_native || !motion_native || !output_native ||
        !camera_view_to_clip || !clip_to_camera_view || !clip_to_prev_clip ||
        !prev_clip_to_clip || !camera_position || !camera_up || !camera_right || !camera_forward ||
        render_width == 0 || render_height == 0 || output_width <= render_width ||
        output_height <= render_height || render_width > 16384 || render_height > 16384 ||
        output_width > 16384 || output_height > 16384 ||
        hdr < 0 || hdr > 1 || mode < 0 || mode > 3 ||
        color_native == depth_native || color_native == motion_native ||
        color_native == output_native || depth_native == motion_native ||
        depth_native == output_native || motion_native == output_native ||
        command_list == color_native || command_list == depth_native ||
        command_list == motion_native || command_list == output_native ||
        !invertible_matrix(camera_view_to_clip) ||
        !invertible_matrix(clip_to_camera_view) ||
        !invertible_matrix(clip_to_prev_clip) ||
        !invertible_matrix(prev_clip_to_clip) ||
        !finite_values(camera_position, 3) || !finite_values(camera_up, 3) ||
        !finite_values(camera_right, 3) || !finite_values(camera_forward, 3) ||
        !std::isfinite(jitter_x) || !std::isfinite(jitter_y) ||
        jitter_x < -0.5f || jitter_x >= 0.5f ||
        jitter_y < -0.5f || jitter_y >= 0.5f ||
        !std::isfinite(mvec_scale_x) || !std::isfinite(mvec_scale_y) ||
        mvec_scale_x == 0.0f || mvec_scale_y == 0.0f ||
        !std::isfinite(camera_near) || !std::isfinite(camera_far) ||
        !std::isfinite(camera_fov) || !std::isfinite(camera_aspect) ||
        camera_near <= 0.0f || camera_far <= camera_near ||
        camera_fov <= 0.0f || camera_fov >= 3.14159265358979323846f ||
        camera_aspect <= 0.0f ||
        !binary_flag(depth_inverted) || !binary_flag(camera_motion_included) ||
        !binary_flag(motion_vectors_3d) || !binary_flag(reset_history) ||
        !binary_flag(orthographic) || !binary_flag(motion_vectors_dilated) ||
        !binary_flag(motion_vectors_jittered)) {
        return -10020;
    }

    std::lock_guard<std::mutex> lock(g_dlss_api_mutex);
    sl::FrameToken* frame = nullptr;
    const sl::Result token_result = g_get_new_frame_token(frame, &frame_index);
    if (token_result != sl::Result::eOk || !frame) return static_cast<int32_t>(token_result);

    void* raw_set_options = nullptr;
    const sl::Result option_lookup = g_get_feature_function(
        sl::kFeatureDLSS, "slDLSSSetOptions", raw_set_options);
    if (option_lookup != sl::Result::eOk || !raw_set_options) return static_cast<int32_t>(option_lookup);
    auto set_options = reinterpret_cast<SetDlssOptionsFn>(raw_set_options);
    sl::DLSSOptions options{};
    switch (mode) {
        case 0: options.mode = sl::DLSSMode::eMaxQuality; break;
        case 1: options.mode = sl::DLSSMode::eBalanced; break;
        case 2: options.mode = sl::DLSSMode::eMaxPerformance; break;
        case 3: options.mode = sl::DLSSMode::eUltraPerformance; break;
    }
    options.outputWidth = output_width;
    options.outputHeight = output_height;
    options.colorBuffersHDR = hdr ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    options.useAutoExposure = sl::Boolean::eTrue;
    const sl::ViewportHandle viewport{0};
    const sl::Result option_result = set_options(viewport, options);
    if (option_result != sl::Result::eOk) return static_cast<int32_t>(option_result);

    sl::Constants constants{};
    const auto copy_matrix = [](sl::float4x4& dst, const float* src) {
        for (uint32_t row = 0; row < 4; ++row) {
            dst[row] = sl::float4(src[row * 4], src[row * 4 + 1], src[row * 4 + 2], src[row * 4 + 3]);
        }
    };
    copy_matrix(constants.cameraViewToClip, camera_view_to_clip);
    copy_matrix(constants.clipToCameraView, clip_to_camera_view);
    copy_matrix(constants.clipToPrevClip, clip_to_prev_clip);
    copy_matrix(constants.prevClipToClip, prev_clip_to_clip);
    constants.jitterOffset = sl::float2(jitter_x, jitter_y);
    constants.mvecScale = sl::float2(mvec_scale_x, mvec_scale_y);
    constants.cameraPos = sl::float3(camera_position[0], camera_position[1], camera_position[2]);
    constants.cameraUp = sl::float3(camera_up[0], camera_up[1], camera_up[2]);
    constants.cameraRight = sl::float3(camera_right[0], camera_right[1], camera_right[2]);
    constants.cameraFwd = sl::float3(camera_forward[0], camera_forward[1], camera_forward[2]);
    constants.cameraNear = camera_near;
    constants.cameraFar = camera_far;
    constants.cameraFOV = camera_fov;
    constants.cameraAspectRatio = camera_aspect;
    constants.depthInverted = depth_inverted ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    constants.cameraMotionIncluded = camera_motion_included ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    constants.motionVectors3D = motion_vectors_3d ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    constants.reset = reset_history ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    constants.orthographicProjection = orthographic ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    constants.motionVectorsDilated = motion_vectors_dilated ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    constants.motionVectorsJittered = motion_vectors_jittered ? sl::Boolean::eTrue : sl::Boolean::eFalse;
    const sl::Result constants_result = g_set_constants(constants, *frame, viewport);
    if (constants_result != sl::Result::eOk) return static_cast<int32_t>(constants_result);

    sl::Resource color(sl::ResourceType::eTex2d, color_native, color_state);
    sl::Resource depth(sl::ResourceType::eTex2d, depth_native, depth_state);
    sl::Resource motion(sl::ResourceType::eTex2d, motion_native, motion_state);
    sl::Resource output(sl::ResourceType::eTex2d, output_native, output_state);
    const sl::Extent render_extent{0, 0, render_width, render_height};
    const sl::Extent output_extent{0, 0, output_width, output_height};
    sl::ResourceTag tags[] = {
        sl::ResourceTag{&color, sl::kBufferTypeScalingInputColor, sl::ResourceLifecycle::eOnlyValidNow, &render_extent},
        sl::ResourceTag{&depth, sl::kBufferTypeDepth, sl::ResourceLifecycle::eOnlyValidNow, &render_extent},
        sl::ResourceTag{&motion, sl::kBufferTypeMotionVectors, sl::ResourceLifecycle::eOnlyValidNow, &render_extent},
        sl::ResourceTag{&output, sl::kBufferTypeScalingOutputColor, sl::ResourceLifecycle::eOnlyValidNow, &output_extent},
    };
    auto* cmd = reinterpret_cast<sl::CommandBuffer*>(command_list);
    const sl::Result tag_result = g_set_tag_for_frame(*frame, viewport, tags, 4, cmd);
    if (tag_result != sl::Result::eOk) return static_cast<int32_t>(tag_result);

    const sl::BaseStructure* inputs[] = {&viewport};
    return static_cast<int32_t>(g_evaluate_feature(sl::kFeatureDLSS, *frame, inputs, 1, cmd));
}

extern "C" int32_t victory_streamline_shutdown() {
    if (!g_shutdown) return -10008;
    std::lock_guard<std::mutex> lock(g_dlss_api_mutex);
    const sl::Result result = g_shutdown();
    if (result == sl::Result::eOk) {
        // The host calls this only after its GPU work has completed. Drop
        // cached function pointers before releasing the interposer module.
        unload_interposer();
    }
    return static_cast<int32_t>(result);
}
