// Minimal native boundary around the official Streamline headers.
// The SDK remains an external dependency; only its documented exports are used.
#include <windows.h>
#include <wintrust.h>
#include <softpub.h>
#include <wincrypt.h>

#include <sl.h>
#include <sl_consts.h>

#include <cstdint>
#include <string>

namespace {
HMODULE g_module = nullptr;
std::wstring g_plugin_dir;
using InitFn = sl::Result (*)(const sl::Preferences&, uint64_t);
using CheckFn = sl::Result (*)(sl::Feature, const sl::AdapterInfo&);
using SetDeviceFn = sl::Result (*)(void*);
using ShutdownFn = sl::Result (*)();
InitFn g_init = nullptr;
CheckFn g_check = nullptr;
SetDeviceFn g_set_device = nullptr;
ShutdownFn g_shutdown = nullptr;
const sl::Feature g_dlss_feature = sl::kFeatureDLSS;
const wchar_t* g_plugin_paths[1] = {};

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
    if (!g_init || !g_check || !g_set_device || !g_shutdown) return -10005;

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
    preferences.flags = sl::PreferenceFlags::eDisableCLStateTracking;

    return static_cast<int32_t>(g_init(preferences, sl::kSDKVersion));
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

extern "C" int32_t victory_streamline_shutdown() {
    if (!g_shutdown) return -10008;
    return static_cast<int32_t>(g_shutdown());
}
