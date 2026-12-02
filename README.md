<div align="center">

<img src="assets/branding/xboxx-logo.svg" alt="Xboxx — NVIDIA RTX 5060" width="680" />

### NVIDIA RTX 5060 · WINDOWS x64 · DIRECT3D 12

**Xboxx — a community compatibility project focused on NVIDIA support, GPU diagnostics and lower CPU overhead.**

<img alt="Platform" src="https://img.shields.io/badge/PLATFORM-WINDOWS%2010%2F11-00C8FF?style=for-the-badge&logo=windows&logoColor=white" />
<img alt="Language" src="https://img.shields.io/badge/RUST-2021-DEA584?style=for-the-badge&logo=rust&logoColor=white" />
<img alt="Graphics" src="https://img.shields.io/badge/GRAPHICS-DIRECT3D%2012-9B5DE5?style=for-the-badge" />
<img alt="Target" src="https://img.shields.io/badge/TARGET-RTX%205060-76B900?style=for-the-badge&logo=nvidia&logoColor=white" />
<img alt="Status" src="https://img.shields.io/badge/STATUS-EXPERIMENTAL-FFB347?style=for-the-badge" />

[Quick start](#-quick-start) · [RTX 5060 status](#-rtx-5060-status) · [Optimisations](#-cpu--pipeline-optimisations) · [Testing](#-build--validation) · [Credits](#-credits)

</div>

---

> [!IMPORTANT]
> **RTX 5060 compatibility and playable performance are not yet demonstrated.**
> The project has automated Windows CI coverage, but CI does not run on a physical RTX 5060. No FPS, frame-time or VRAM improvement is claimed without measurements from real hardware.

## ✦ Project overview

Xboxx is based on [VIctory](https://github.com/Marvisak/VIctory), a compatibility layer for running an Xbox Series title on Windows from files supplied by the user.

This fork concentrates on:

- NVIDIA GeForce support and accurate adapter/capability diagnostics.
- Direct3D 12 and shader-path compatibility.
- Memory-conscious behaviour for GPUs with 8 GB of VRAM.
- Reducing avoidable CPU-side contention in pipeline loading and diagnostics.
- Reproducible Windows builds, automated regression tests and a simpler test launcher.

The work is experimental. It does not turn every Xbox title into a working Windows game, and this repository does not include game files or copyrighted game assets.

## ✦ Windows launcher

The Windows test package now includes `VIctory-Launcher.exe`, a self-contained native WinForms application. It replaces the old `.cmd` entry point and does not invoke Windows PowerShell to display the launcher or start the game. It provides the Xboxx-themed game picker, Normal/Safe profiles, direct invocation of `victory.exe run <game.exe> --execute`, and session logs under `logs/`.

Extract the complete package, then double-click `VIctory-Launcher.exe`. Keep `VIctory-Launcher.exe`, `victory.exe`, and `victory.example.toml` together in the extracted folder. The selected game remains in its original folder.

**Windows Smart App Control note:** the launcher is currently an unsigned experimental build. Removing the CMD/PowerShell bootstrap avoids the previous script-based launch path, but it does **not** guarantee that Smart App Control will allow the new executable. A trusted code-signing certificate and a signed release are still required for a properly identified publisher. Do not disable Windows security protections to test this build.

## ◈ RTX 5060 status

| Area | Current status |
|---|---|
| Host graphics API | Direct3D 12 |
| Adapter discovery | Generic DXGI selection with startup diagnostics |
| NVIDIA RDNA translation path | Explicitly disabled; AMD-only path remains gated |
| NVIDIA RTX 5060 runtime | Not yet validated on physical hardware |
| 8 GB VRAM policy | Regression-tested thresholds; not yet tuned from RTX 5060 measurements |
| Windows x64 build | Automated package workflow available |
| Real game performance | No RTX 5060 FPS/frame-time result published |

### Hardware evidence — keep the results separate

The inherited VIctory reference measurements were collected on an Intel Core i9-12900K, 64 GB RAM and a Radeon RX 7900 XTX (24 GB VRAM), with ray tracing disabled. They are **not RTX 5060 results**.

| Reference scene / configuration | Reported result |
|---|---:|
| City street, Series S profile, patches 1, 2, 5, 6 and 7 | ~44.9 ms/frame (~22 FPS) |
| Same scene, patches 1, 2, 5 and 6 | 45.6 ms/frame, p95 47 ms |
| Same scene, patches 1, 2 and 5 | 47.3 ms/frame, p95 49 ms |
| Series X profile, patches 1 and 2 | ~53 ms/frame (~19 FPS) |

An inherited RTX 3090 report showed partial execution at approximately 0.53–0.55 seconds per frame. That does not establish RTX 5060 compatibility.

## ◈ DLSS status

**Integration state: groundwork and optional Streamline bootstrap exist; DLSS Super Resolution is NOT active.** A request through `VICTORY_DLSS=1` must continue to use the normal renderer until the full scene-input, tagging, evaluation and output path is connected.

**Current live-renderer blocker:** `Host::present_planes` still receives only the completed guest color texture and optional Series S overlay. The frame-submission bridge now supports Streamline frame tokens, constants, tagging and evaluation, but the live renderer does not call it. The game-specific motion-vector contents/conventions, camera matrices and projection jitter are not verified, and the renderer has not yet connected its output texture to the post-evaluation presentation path. DLSS therefore remains disabled; the normal presenter is unchanged. DLSS SR maintains its temporal accumulation internally, while the host must provide correct frame continuity and reset metadata rather than inventing a separate history input texture.

**Streamline frame submission bridge:** the optional SDK bridge now exposes the pinned 2.14.16 frame-token, constants, frame-scoped resource-tagging and feature-evaluation sequence. Its typed Rust submission contract requires four row-major camera matrices, per-frame jitter and motion-vector scale, camera basis/clip parameters, exact D3D12 resources and tracked states. It validates finite metadata and extents before crossing the FFI boundary. This is intentionally not called by the game's presentation path yet: game-specific camera/motion-vector data and command-list state restoration are not available, so DLSS remains disabled and the normal renderer is unchanged.

**Float2 candidate readback diagnostics:** diagnostics builds can now report raw per-channel min/max, mean, mean absolute value, non-finite texel count, near-zero percentage and a sparse sample grid for selected `R16G16_FLOAT` and `R32G32_FLOAT` render targets. This helps investigate possible motion-vector contents without assuming their units, sign or direction. Compare the same resource across adjacent frames while moving the camera and a visible object before selecting Streamline constants. See [DLSS integration status](docs/dlss-integration-status.md) for the capture procedure.



| Integration item | State | Meaning |
|---|---|---|
| D3D12 host device and swap chain | ACTIVE | Existing host presentation path is available; it currently copies/composites guest output |
| Early Streamline bootstrap | ACTIVE (optional SDK build) | `Host::create` calls `streamline::prepare()` before D3D12 debug/device creation and before adapter selection can enter DXGI |
| Streamline runtime loading and signature checks | ACTIVE (optional SDK/runtime) | Signed NVIDIA interposer and required runtime are checked before loading |
| Streamline device binding and adapter support query | ACTIVE (optional SDK/runtime) | Host D3D12 device is bound and DLSS support is queried |
| DLSS viewport options and optimal render-size query | ACTIVE (diagnostic/configuration only) | Quality/HDR options and plugin-recommended extents are queried/cached; guest render targets are not resized |
| DLSS request and quality parsing | ACTIVE | Configuration is validated; this does not enable upscaling |
| Exact presented color/depth capture | PARTIAL | Exact resource/frame/list/submission/fence matching and descriptor revalidation are active; unique-pair telemetry now reports descriptors and tracked states, but authoritative cross-queue state ownership and barriers remain missing |
| Real scene color/depth/motion-vector inputs | NOT ACTIVE | No verified complete per-frame input set is delivered to Streamline |
| Motion-vector semantics and generation | PARTIAL (diagnostics only) | Float2 candidate readback reports raw values; no game capture has yet proved units, sign, direction, jitter inclusion or per-pixel semantics |
| Motion-vector DXGI format preflight | ACTIVE (CPU-only) | The evaluation gate accepts only NVIDIA-documented RG16_FLOAT (DXGI 34) or RG32_FLOAT (DXGI 16); it does not discover or generate actual vectors |
| Projection jitter and temporal continuity | PARTIAL (CPU/API only) | Pixel-to-NDC conversion and reset metadata exist; the game projection is not jittered by the host and DLSS SR's internal accumulation is not connected to the live frame loop |
| Internal render-resolution control | PARTIAL (planning only) | Streamline optimal extents and separate input/output contracts exist; guest color/depth targets are not recreated at the recommended render size |
| Dedicated DLSS output allocation | PARTIAL | A guarded D3D12 UAV texture allocator exists but is not connected to the render path |
| Streamline frame tokens and per-frame resource tagging | PARTIAL (native API only) | The SDK bridge implements frame-token/constants/tagging calls, but the live renderer supplies no verified per-frame resource set |
| `slEvaluateFeature(kFeatureDLSS)` | PARTIAL (native API only) | The pinned SDK bridge exposes frame-token, tagging and evaluation calls; the live renderer does not invoke them or consume an evaluated output |
| DLSS output compositing/presentation | NOT ACTIVE | The original guest copy/composite path remains in use |
| Safe fallback and truthful active-state reporting | ACTIVE | Requests that cannot run DLSS keep normal presentation; DLSS is not reported active |
| Windows CI / unit tests | ACTIVE (software validation only) | Includes a dedicated compile/test job for the optional native bridge against pinned NVIDIA Streamline SDK 2.14.16 headers; does not prove runtime DLSS operation or RTX 5060 performance |
| Physical RTX 5060 validation | NOT DONE | No verified hardware image-quality, latency or VRAM measurements are available |

### DLSS native-bridge build validation

The Windows CI now includes a dedicated job that checks out the official NVIDIA Streamline SDK v2.14.16 source at the pinned commit `625db07d4bca5abc67d781c42af7e7fb0761f1b6`, sets `VICTORY_STREAMLINE_SDK_DIR`, and builds/runs the `victory-gpu` tests with the optional native C++ bridge enabled. This catches C++/Rust FFI and SDK-header compatibility errors that the normal SDK-free jobs cannot see.

Only the SDK source headers are used for this compile/test job. Streamline runtime DLLs and DLSS plugins are not packaged or deployed by CI.

**Latest verified baseline — 2026-12-02, branch `a-publier`, commit `8b50a6d837b9c02c9fbd990d434b38cea55c1390`:**
- [CI run 46845481215](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46845481215) completed with **6/6 jobs successful**: Windows launcher validation, Streamline SDK 2.14.16 bridge compile, default workspace tests, diagnostics workspace tests, Clippy (standard and diagnostics), and aggregate check. Every job is terminal with `success`.
- The SDK-enabled job compiled and tested the optional native bridge against the pinned official SDK headers. This validates compilation and automated software tests only; it does not prove runtime DLL loading, a real DLSS evaluation, output presentation or physical RTX 5060 operation.
- [Windows package run 46845481403](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46845481403) completed successfully: workspace tests, optimized Windows x64 build, D3D12 Agility SDK retrieval, package assembly and artifact upload all passed.
- These runs are associated with commit `8b50a6d837b9c02c9fbd990d434b38cea55c1390` on `a-publier`. They do not establish that DLSS is active in the live renderer; `main` was not modified.

Passing CI validates the software build and optional bridge against SDK headers. It does not activate DLSS at runtime or prove operation on physical RTX 5060 hardware.

The optional Streamline bridge and its configuration queries are useful integration groundwork, not a working upscaler. **Do not mark DLSS active until a frame has completed a real `slEvaluateFeature` call and its output is used for presentation.**

| Component | Current status |
|---|---|
| Host Direct3D 12 swap chain | Implemented in the host presenter |
| Current presentation | Copies the guest output texture, or composites the Series S planes, into the swap-chain back buffer |
| Streamline bootstrap | Optional native bridge initializes before D3D12 Agility, validates the interposer signature/publisher, requests DLSS only, probes support and binds the host device; requires an externally supplied pinned SDK/runtime |
| Streamline frame-tagging mode | Frame-based resource tagging preference is enabled for the future `slSetTagForFrame` path; no frame token, resource tags or evaluation call is active yet |
| DLSS optimal-resolution API | Native bridge can query the recommended render extent for the four quality presets; the host does not yet apply it to guest render targets |
| Streamline SDK | Optional SDK bridge implemented; no SDK binaries are vendored or present in standard CI |
| DLSS Super Resolution | Not active; no DLSS output is claimed |
| Depth resources | Guest draw state records render-target and DSV bindings; binding-time compatibility checks and exact color/depth candidate matching by guest resource identity and present frame are implemented; DLSS evaluation is not yet wired |
| Motion vectors and jitter | Motion-vector metadata contract and pixel-to-NDC jitter conversion are active as CPU-side helpers only; actual per-pixel vectors, projection-matrix application and renderer data are not wired |
| Motion-vector format validation | The CPU-side evaluation gate now checks the actual DXGI resource format and rejects anything except RG16_FLOAT (34) or RG32_FLOAT (16), as required by NVIDIA's DLSS SR guide; this does not establish vector correctness or acquire a real motion-vector resource |
| Temporal history lifecycle | CPU-side tracking now invalidates history on render-extent **or final-output-extent** changes, camera cuts, explicit resets and frame discontinuities; frame index/jitter planning remains CPU-only, while projection application, motion vectors and GPU history remain unwired |
| DLSS evaluation preflight | CPU-side gate checks frame/jitter/history, compatible color/depth, matching 2D motion vectors, single-sample non-array inputs and resources that permit shader-resource views, distinct resources and completed-submission transition proposals; it does not issue barriers or call Streamline |
| DLSS output allocation policy | Windows host now samples the live DXGI local-memory budget (`Budget - CurrentUsage`) before allocating, reuses an identical target, and refuses new allocation if the budget is unavailable or below the 25%-headroom estimate; driver residency and allocation can still fail |
| DLSS output lifetime | CPU-side fence contract prevents reusing a matching output target before its last host-queue submission completes and records the submission after which a replaced target may be retired; the host still needs to wire the wait/retirement into real resource ownership |
| DLSS output target | Validated output descriptors and a Windows D3D12 allocator now create a dedicated default-heap 2D UAV texture in `COMMON`; the allocator is not yet called by the presenter or Streamline, and GPU barriers/evaluation remain unwired |
| Request configuration | Pure parser validates enable/quality values; unknown quality warns and falls back to Quality; it does not activate DLSS |
| Safe fallback | Normal presentation remains unchanged if `VICTORY_DLSS` is requested |

The optional Streamline bridge now performs early initialization and device binding when built with the official SDK. It currently uses automatic hooking because the renderer has not yet implemented the full native/proxy COM-interface split required by manual hooking. A native `slDLSSGetOptimalSettings` query is also exposed for the four configured quality presets, but the renderer does not yet use the returned dimensions to resize guest scene targets. No DLSS evaluation is active.

The host swap chain already exists; the missing work is the temporal upscaling path, not basic window presentation. The output contract now also validates that the dedicated output resource's tracked source state is known and that the exact recording-list submission has completed before proposing the UAV state; this remains a CPU-only proposal and records no barrier. A Windows-only host allocator can now create a dedicated default-heap 2D UAV texture for the three supported output formats (RGBA8, RGB10A2 and RGBA16F), with single-sample dimensions validated up to D3D12's 16,384-pixel texture limit and an estimated allocation size. The resource starts in `COMMON` and is returned with an owning COM reference. The current presenter does not call this allocator yet, so it does not allocate unused VRAM or imply that an evaluation path exists. The evaluation contract now also requires a dedicated output texture at the requested final resolution with UAV capability; the swap-chain back buffer is not assumed to be a valid DLSS output target. The current presenter receives the finished guest texture and copies it to the back buffer. The guest draw layer already tracks render-target and depth-stencil bindings and now rejects incompatible color/depth pairs at binding time (extent, sample count and typed DSV format). The draw layer now retains compatible candidate pairs by guest color-resource identity and upcoming present frame. The presenter consumes a candidate only when that exact color resource is presented with the matching host-present serial; ambiguous pairs are rejected and host resources are retained through the presentation call. Seven unit tests cover exact identity, serial mismatch, conflicting pairs, sticky invalidation, stale-entry pruning, exact recording-list submission association and fence-completion gating. Each candidate is now tied to the host command-list identity that recorded it, assigned the host submission token when that exact list is submitted, and rejected at presentation unless the token has completed after the queue fence wait. The additional global quiescence check remains. At candidate consumption, the current `HostTexture.state` values are sampled and conservatively classified. The diagnostic now distinguishes PIXEL/NON_PIXEL shader-resource-readable states from other read-only states and flags write/read mixtures or unknown bits. These flags are not a synchronization proof, do not emit D3D12 barriers, do not account for every cross-queue transition, and do not prove that the candidate pair corresponds to the final color contents. A new CPU-only transition preflight now checks non-null resource/list identity, exact recording-list match, completed submission token, known source state and a valid shader-read target before producing a barrier proposal; it still emits no D3D12 command. No DLSS pass consumes the depth resource yet. A temporal metadata validator now rejects mismatched motion-vector extents, zero/non-finite vector scales, non-finite pixel-space jitter and invalid previous-frame history, while requiring the renderer to state vector units and direction explicitly. It does not generate or verify actual per-pixel vectors, apply projection jitter or provide history textures. A separate CPU-side history tracker now invalidates temporal continuity on first frame, render-size changes, camera cuts, explicit resets and non-consecutive frame indices; it does not allocate or validate GPU history textures. A deterministic Halton(2,3) generator now supplies centered sub-pixel jitter offsets in render-pixel units. A new `temporal_jitter_to_ndc` helper converts the exact pixel-space sample into D3D viewport NDC offsets (including the downward-pixel-Y sign conversion), rejecting zero extents, non-finite values and out-of-range samples; half-pixel boundary handling has regression coverage. This is unit conversion only and does not modify the guest projection. A new CPU-side `TemporalFramePlan` combines the frame index, render extent, matching jitter sample and history-validity/reset decision, preventing those pieces of metadata from drifting across frame indices. It still does not apply jitter to the guest projection matrix, generate motion vectors or allocate GPU history textures. A unified `plan_dlss_evaluation` gate now assembles the future frame contract: required inputs, matching render/output extents, the exact frame's jitter and valid history, distinct color/depth/motion-vector resources, and completed-submission shader-read transition proposals. It remains a CPU-only preflight and does not record barriers or invoke Streamline. It now also requires texture metadata for the exact frame: color/depth must pass the 2D extent, sample-count and typed depth-format check, motion vectors must match the render extent, all inputs must be single-sample, texture arrays are rejected until explicit slice-view selection is implemented, and resources carrying `D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE` are rejected because Streamline cannot sample them through an SRV. This validates declared metadata only; it does not prove that the textures contain valid scene data or that their GPU states are synchronized.

A preflight module now defines the required input contract, quality names and output-resolution planning, caches the requested state once per process, emits a single warning rather than spamming every frame, and explicitly reports DLSS as unavailable. Setting `VICTORY_DLSS=1` currently produces a warning and keeps normal presentation; it does **not** enable DLSS. `VICTORY_DLSS_QUALITY` accepts `quality`, `balanced`, `performance` or `ultra-performance` for future integration work only.

See [docs/dlss-integration-status.md](docs/dlss-integration-status.md) for the remaining Streamline and renderer work, including the limits of the current present-serial association. Do not treat this groundwork as a working DLSS implementation or as an RTX 5060 hardware test.

The current renderer groundwork also includes a CPU-side temporal frame planner: it tracks frame continuity and history resets against both the internal render extent and final output extent, generates deterministic Halton(2,3) sub-pixel jitter samples, and validates the temporal metadata contract. A final-output resize now invalidates history even when the internal render size stays the same. This still does not create GPU history textures, generate motion vectors, apply projection jitter to the guest camera, or activate Streamline/DLSS.

DLSS request parsing is now deterministic and unit-tested: disabled values are handled explicitly, all four quality presets and aliases are accepted case-insensitively, and invalid preset names are surfaced in logs with a safe Quality fallback. This improves configuration diagnostics only; Streamline and the renderer evaluation path remain unintegrated.

### DLSS shader-to-MRT correlation (diagnostic only)

With `VICTORY_DLSS_MRT_TRACE=1`, the native shader parser also reports the declared pixel-shader MRT export-slot mask alongside the RTV signature trace. This helps correlate which shader export slots correspond to the render targets observed by the host. It is still only structural metadata: an export slot does not prove that the target contains motion vectors, nor establish vector units, direction, jitter convention or frame validity. Those semantics must be confirmed from the shader code and render-pass behavior before Streamline tagging.

### DLSS render-target discovery (diagnostic only)

When investigating whether a title binds a separate motion-vector render target, launch it with `VICTORY_DLSS_MRT_TRACE=1`. The host logs each distinct bound RTV signature (slot, view/resource format, dimensions, sample count, array size and resource flags) once per process, with a hard cap of 128 signatures. For `R16G16_FLOAT` and `R32G32_FLOAT` RTV view formats, the trace now adds a format-candidate record with basic 2D/single-sample/single-slice/shader-resource eligibility. This narrows the resources to inspect, but it is still observation only: a format or MRT slot does **not** establish motion-vector semantics, vector direction/units, or temporal validity. Do not tag any candidate for Streamline until the guest shader/render-pass meaning has been verified.

The trace now records the guest-resource and host-texture identities plus the recording-list identity for each distinct float2 candidate (bounded to 512 identities per process). Pixel-shader export-mask events also include the upcoming frame index, so a captured log can correlate shader hashes/export slots with render-target bindings and the frame/list that recorded them. These pointer identities are process-local diagnostics, not persistent resource IDs or proof of velocity data. To finish task 1, capture a real title run with `VICTORY_DLSS_MRT_TRACE=1` and inspect the shader writes and candidate contents; no game capture or shader evidence is currently present in this repository session.

The draw layer now also associates a *unique structurally eligible* float2 target with the color/depth candidate only when it was bound in the same render-target set and command-list recording. The candidate is retained through the existing frame, submission and exact-presented-color checks. Multiple float2 targets, aliasing with color/depth, incompatible extents, unsupported shape or missing resources leave the motion-vector candidate absent. This tightens task 3's frame/list association without claiming that the texture contains valid velocity values or allowing Streamline tagging.

The optional native bridge now releases the loaded interposer when required exports are missing, when `slInit` fails, and after a successful `slShutdown`. If Streamline shutdown itself fails, the module remains loaded rather than invalidating potentially live SDK state. This is runtime-lifecycle cleanup only; it does not enable DLSS evaluation.

## ✦ CPU & pipeline optimisations

Recent work targets CPU overhead around the host pipeline library and diagnostics:

| Component | Change |
|---|---|
| Pipeline load guards | 256 digest-selected lock stripes instead of 64 |
| Pipeline-call diagnostics | 64 thread-ID-sharded tracking locks instead of one global lock |
| Diagnostic call removal | `swap_remove` avoids shifting the remaining vector entries |
| Early-pipeline tracking | 64 digest-selected shards with an atomic global limit of 100,000 keys |
| Early-pipeline key storage | 128-bit BLAKE3 prefixes stored as `u128`, rather than individually allocated strings |
| Conversion cache publication | Concurrent writers cannot turn a valid cache hit into a Windows rename failure; the first complete entry is retained |
| Shader cache keys | The translator build fingerprint is hashed as a separate prefix, avoiding a full copy of each shader container before cache lookup |
| Texture upload scheduling | Pending ahead-of-list uploads are indexed by host-copy serial for constant-time lookup and removal instead of repeated linear scans |
| Upload worker batches | Each long-lived copy worker reuses its batch vector capacity instead of allocating and freeing a new vector for every submission |
| Upload arena allocation | Reserved blocks are marked under the allocator lock, then zeroed after releasing it so large uploads do not serialize unrelated arena allocations |
| Upload arena search | A per-arena cursor starts first-fit searches near the previous allocation and moves backward when blocks are freed, avoiding repeated scans from the beginning in common reuse patterns |
| Upload arena capacity | A free-block counter skips arenas that cannot satisfy a request before scanning their allocation bitmap; allocation and release update the count together with the bitmap |
| Persistence | Existing 32-character hexadecimal `early-pipelines.txt` format retained |

These changes reduce specific sources of lock contention and allocation overhead. They do **not** prove higher FPS or lower frame times; those effects require controlled measurements on the target GPU.

## ◈ Quick start

### Option A — one-click Windows launcher

1. Download the latest available `VIctory-RTX5060-Windows-x64` artifact (the executable package keeps its original technical filename) from the [GitHub Actions runs](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions).
2. Extract the ZIP to a writable folder.
3. Double-click `VIctory-Launcher.cmd`.
4. Select your own game executable.
5. Choose the normal or safe profile.
6. Read the generated log in `logs/` if startup fails.

The launcher creates `victory.toml` from the example configuration when needed. The selected game directory is passed only to that launch session. PowerShell's temporary execution-policy bypass is scoped to the launcher process; it does not change the machine-wide or user-wide policy.

The desktop launcher now opens with the Xboxx neon/synthwave visual theme: a dark violet interface, magenta and cyan accents, a gradient banner, hardware detection and a dedicated game-selection entry point. After continuing, it keeps the existing executable picker, normal/safe profile choice, configuration check and diagnostic transcript. The launcher does not modify the selected game's files.

### Option B — manual launch

Requirements:

- Windows 10/11 x64.
- An AVX2-capable CPU.
- A Direct3D 12 GPU with Shader Model 6.6 and mesh-shader support.
- The pinned Rust toolchain and Visual Studio C++ build tools when building from source.
- Your own legally obtained game files.

Build and launch:

```powershell
git clone https://github.com/valouddsite/VIctory-Belobug-Nvidia
cd VIctory-Belobug-Nvidia
Copy-Item victory.example.toml victory.toml
# Edit victory.toml and set your own paths.
cargo build --locked --profile diag -p victory --features diagnostics
.scriptsplay.ps1 -Exe "D:\path\to\your\game.exe"
```

For advanced options, see [docs/rtx-5060-test-release.md](docs/rtx-5060-test-release.md).

## ⬡ Windows test package

The [Windows test package workflow](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/workflows/windows-test-package.yml) builds a Windows x64 ZIP containing:

- `victory.exe`
- `victory.example.toml`
- `VIctory-Launcher.cmd`
- PowerShell launch scripts
- `TEST-ON-YOUR-PC.txt`

GitHub Actions artifacts are temporary and expire according to the retention period configured in the workflow. A successful CI build verifies compilation and automated tests only; it is not a GPU hardware certification.

## ◈ Renderer switches

The following experimental renderer patches are opt-in while they are being tested:

| Variable | Purpose |
|---|---|
| `VICTORY_PORT_CONSTANTS=1` | Read the title's constants heap directly on the GPU |
| `VICTORY_PORT_DESCRIPTORS=1` | Track descriptor-table writes rather than scanning the full table |
| `VICTORY_PORT_CBV=1` | Read translated-shader constant buffers in place |
| `VICTORY_PORT_GUARD=1` | Split write-guard work across 64 KiB blocks |
| `VICTORY_PORT_JOURNAL=1` | Shard heap journal records and reduce submission-thread waits |

Do not enable experimental switches blindly. Change one variable at a time and keep the logs and exact configuration for comparison.

## ⌘ Build & validation

The Windows CI pipeline checks:

- `cargo test --workspace --locked -- --test-threads=1`
- `cargo test --workspace --all-features --locked -- --test-threads=1`
- Clippy and diagnostics compilation
- Windows launcher syntax and package-entry validation

Run locally:

```powershell
cargo test --workspace --locked -- --test-threads=1
cargo test --workspace --all-features --locked -- --test-threads=1
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Test results should always be reported with the exact workflow run and commit. A test passing on GitHub's Windows runner must never be described as a successful test on an RTX 5060.

## DLSS integration status

DLSS remains **not integrated** and the normal presentation path remains the fallback. The Windows output-texture allocator now queries the active D3D12 device for both `D3D12_FORMAT_SUPPORT1_TEXTURE2D` and `D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW` before creating a dedicated output texture; unsupported formats are refused instead of being assumed usable. The allocator now also creates and retains a shader-visible CBV/SRV/UAV heap containing a typed Texture2D UAV for each output target. The host now exposes command-list helpers to bind the output UAV heap (optionally alongside a sampler heap), record an explicit caller-supplied state transition, and record a UAV ordering barrier. These helpers are not yet called by the normal renderer or Streamline path; callers remain responsible for truthful before-states, root-signature table binding, submission lifetime and cross-queue synchronization. Real resource barriers, temporal inputs, Streamline initialization/evaluation and RTX hardware validation remain outstanding. See [the detailed DLSS integration status](docs/dlss-integration-status.md). A fixed four-slot descriptor-table layout is now defined for scene color, depth, motion vectors and output; this is a CPU-side binding contract only, not a created or populated D3D12 heap. The layout also computes checked byte offsets from the device-provided descriptor increment and rejects out-of-range slots; these helpers prepare handle arithmetic but do not allocate or populate a heap.

**Latest automated Windows validation (2026-12-02):** [CI run 46843976807](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46843976807) passed all jobs, and [Windows package run 46843976702](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46843976702) produced the validated `VIctory-RTX5060-Windows-x64` artifact (ID `15585978857`). The package checks both the root executable and `target/release/victory.exe`. Automated validation is not a physical RTX 5060 runtime benchmark.

## PIX capture request for DLSS integration

To connect DLSS to the real guest renderer, we need evidence from the D3D12 frame rather than guessed resource formats or camera values. Please follow the [official Microsoft PIX capture guide](https://learn.microsoft.com/en-us/windows/pix/get-started/take-captures).

1. Install and open **PIX on Windows** from Microsoft's official distribution.
2. Start the project/game in the usual way and reach a scene where the camera and visible objects can move.
3. In PIX, select the local PC and choose **Launch Process**. Select the actual game process/executable (not only a launcher), choose **GPU Capture**, then launch. Launching through PIX is preferred because PIX loads its GPU capturer before D3D12 initialization. Attaching to an already-running process may fail unless the matching `WinPixGpuCapturer.dll` was loaded before the app created its D3D12 device.
4. Capture one frame while the scene is static, then take separate captures while moving the camera, and while a visible object moves. Use the PIX **Take Capture** control or the configured capture hotkey (F11 by default in a Win32 capture view). Aim for 3–5 separate `.wpix` captures from the same scene.
5. Open each capture and start analysis. In the Events view, select the main graphics queue and inspect the events around the scene draw calls and `Present`.
6. For likely color, depth and float2 targets, open the Pipeline/Resource views. Record the resource format, dimensions, sample count, resource state, render-target/DSV/SRV binding, and the draw/dispatch event that writes it. If visible, include the shader/pipeline view for candidate `R16G16_FLOAT` or `R32G32_FLOAT` resources.
7. Save the `.wpix` captures. If they are too large to upload, first send screenshots of the Events list, the Pipeline view for candidate resources, and the resource details (format/dimensions/state). Do not convert or rename the original capture files.

**Please send:** the 3–5 `.wpix` files if possible, or those PIX screenshots, plus the game title/build, the exact executable selected, whether the capture was made on the RTX 5060, and a short note describing what moved in each capture. Do not send game executables, ROMs, account credentials, save files, or unrelated personal data. A GPU capture can contain game visuals and resource contents; share it only if you are allowed to do so.

**What I will inspect:** the exact scene-color and depth resources, candidate motion-vector writes and value patterns across frames, command-list/queue/fence ordering, viewport/scissor extents, camera constants and projection jitter where exposed. A float2 format alone is not proof of motion vectors. If PIX does not expose the camera matrices or the title has no usable motion vectors, we will need to instrument the relevant renderer path rather than invent values.

## ◈ Project notes

- [RTX 5060 test-release guide](docs/rtx-5060-test-release.md)
- [Windows test package validation](RELEASE-TEST.md)
- [Package launcher path fix](PACKAGE-LAUNCHER-FIX.md)
- [Findings and performance notes](docs/findings.md)
- [Ray-tracing notes](docs/fork-ray-tracing.md)
- [Asset policy](docs/asset-policy.md)

## ✦ Credits

This repository preserves and builds on work from other projects and contributors:

- [VIctory](https://github.com/Marvisak/VIctory) — original compatibility layer, loader, runtime services, Direct3D 12 backend and shader recompiler.
- [fxceless/victory-fork](https://github.com/fxceless/victory-fork) — upstream fork lineage and contributions.
- [DexNom/VIctory](https://github.com/DexNom/VIctory) — ray-tracing fixes, cube gradients and sparse-texture work.

## License

GPL-3.0-or-later, as VIctory. See [LICENSE](LICENSE). The file excluded from that license is identified in [docs/asset-policy.md](docs/asset-policy.md).

### DLSS Streamline bootstrap (optional SDK)

The Windows GPU path now has an early Streamline bootstrap before D3D12 Agility initialization, Authenticode and exact NVIDIA-publisher verification for `sl.interposer.dll`, DLSS-only feature loading without OTA plugin downloads, general support probing, and `slSetD3DDevice` plus adapter-specific support checking. The bridge uses automatic global hooking; manual hooking is intentionally not enabled until every relevant COM interface can be upgraded and native interfaces are used for non-hooked calls. This path is compiled only when `VICTORY_STREAMLINE_SDK_DIR` points to an NVIDIA Streamline SDK root. At runtime, set `VICTORY_STREAMLINE_DIR` to the SDK's `bin/x64` folder (containing `sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll` and `nvngx_dlss.dll`).

Build-time example (PowerShell):

```powershell
$env:VICTORY_STREAMLINE_SDK_DIR = "C:\SDKs\Streamline"
cargo build --release -p victory
```

Runtime example:

```powershell
$env:VICTORY_STREAMLINE_DIR = "C:\SDKs\Streamline\bin\x64"
victory run ...
```

Without the SDK at build time or signed runtime DLLs at run time, VIctory logs the reason and keeps the normal renderer. **This is not yet active DLSS upscaling:** scene inputs, frame tagging, constants, evaluation and output integration remain unfinished. See [the DLSS integration status](docs/dlss-integration-status.md).


### DLSS optimal-resolution diagnostics

When `VICTORY_DLSS=1` is requested and the optional Streamline SDK/runtime is available, the presentation path asks the loaded NVIDIA DLSS plugin for its recommended internal render extent using the actual output/swap-chain dimensions and selected quality preset. The recommended, minimum and maximum dimensions are logged once per output-size/quality combination. This avoids treating the project's approximate quality scale as NVIDIA's actual mode calculation.

**Important:** this does not change the guest render resolution or activate upscaling. The current presenter still copies/composites the original guest image. The result is diagnostic-only until the renderer can render scene color, depth and motion vectors at the recommended extent, apply matching jitter, tag resources and call `slEvaluateFeature`.


### DLSS optimal-settings validation

The Rust boundary now validates every extent returned by the optional NVIDIA DLSS optimal-settings query before logging or exposing it to future renderer planning. Zero dimensions, dimensions above D3D12's 2D texture limit, inverted min/max bounds and recommended extents outside the plugin's bounds are rejected with a diagnostic; the normal presentation path remains unchanged. This is defensive validation only and does not resize render targets or activate DLSS.


### DLSS presented depth-candidate verification

The frame-local color/depth candidate now retains the exact depth-view format and dimension used by the title. At presentation, the candidate is accepted only if its host color resource is the exact texture being presented, its recording submission has completed, and the color/depth descriptors still pass the depth-pair validation. A mismatch or changed/unsupported descriptor drops the candidate safely. This is still preflight metadata only: it does not create motion vectors, apply camera jitter, tag Streamline resources or evaluate DLSS.


### DLSS viewport option configuration

When the optional official Streamline SDK/runtime is enabled and `VICTORY_DLSS=1` is requested, the host now configures the DLSS viewport through the documented `slDLSSSetOptions` entry point before querying the plugin's recommended render extent. The selected quality mode and output dimensions are passed explicitly. SDR is the default color-buffer interpretation; set `VICTORY_DLSS_HDR=1` only when the game's input color buffer is genuinely HDR. Because no verified exposure texture is currently supplied, Streamline's automatic-exposure option is enabled.

This configures plugin options only. It does not tag color/depth/motion-vector/output resources, provide camera constants, call `slEvaluateFeature`, or replace the normal presentation path.


The successful Streamline optimal-settings result is cached by output width, output height, quality mode, and SDR/HDR selection. Calls into Streamline are serialized because its feature functions are documented as not thread-safe. A new query is made only when one of those settings changes; failed or invalid queries are not cached, so they can be retried. The cache's exact-match and replacement behavior is covered by platform-independent unit tests.


### DLSS validation update — 2026-12-01

Revision 7822bc3a928230869feebf2845c092518ee90495 strengthens the native submission preflight by rejecting singular camera transforms before they cross the Streamline FFI boundary. The regression test rejects_singular_camera_transforms covers this case. CI run [46669240816](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46669240816) completed successfully with all six jobs passing, including diagnostics tests, Clippy, Windows launcher validation and the Streamline SDK 2.14.16 bridge compile/test. The Windows package run [46669240675](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46669240675) has passed workspace tests; its optimized executable build was still running when this note was prepared, so no package success is claimed here.

This remains defensive CPU-side validation. It does not supply verified game camera matrices or motion vectors, invoke DLSS from the live renderer, or establish RTX 5060 runtime operation. See [the detailed DLSS status](docs/dlss-integration-status.md).

### DLSS hardening and validation — 2026-12-02

Latest code revision: `ed1798ad73ef3a3f46352bf6190f21d83c4ec059` on `a-publier`.

- Temporal input validation now rejects render/motion-vector extents above the D3D12 2D limit and pixel jitter outside the documented half-pixel interval.
- The native Streamline boundary independently validates resource/command-list non-aliasing, dimensions, finite and invertible camera transforms, finite camera vectors and clip parameters, valid motion-vector scales, bounded jitter, and boolean flags before calling the SDK.
- [CI run 46671135474](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46671135474) completed successfully: **6/6 jobs passed**, including standard and diagnostics tests, Clippy, Windows launcher validation and the Streamline SDK 2.14.16 bridge compile/test.
- [Windows package run 46671136300](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46671136300) completed successfully. The Windows x64 test package was assembled and uploaded (8,181,294 bytes; SHA-256 `6871f788f4b1df670d1f1f29764404186d4b62f39965304e212f6f24bcc786ec`). [Download the CI artifact](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46671136300/artifacts/15501272689).

These are software, SDK-header, and packaging validations only. DLSS is still **not active in the live renderer**: verified game motion-vector semantics, camera matrices and applied jitter, temporal GPU history, render-graph insertion, D3D12 post-evaluation state restoration, and output presentation are not connected. Do not describe this build as DLSS-enabled or RTX 5060 runtime-validated. See [the detailed status and remaining blockers](docs/dlss-integration-status.md).
