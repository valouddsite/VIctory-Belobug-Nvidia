# DLSS integration status

## Current implementation status

**DLSS Super Resolution is not active.** The current code provides an optional Streamline bootstrap/device-binding path and several CPU-side planning/validation contracts, but it does not yet submit a DLSS evaluation or present a DLSS result.

| Work item | State | Remaining requirement |
|---|---|---|
| Early Streamline initialization | ACTIVE (optional SDK build) | Runs before the first DXGI/D3D12 API use |
| Runtime signature verification/loading | ACTIVE (optional SDK/runtime) | Supply the signed NVIDIA runtime and validate on target hardware |
| D3D12 device binding / adapter support | ACTIVE (optional SDK/runtime) | Validate runtime support on the target RTX 5060 |
| Viewport options / optimal-settings query | ACTIVE (diagnostic only) | Apply the recommended render extent to the actual guest scene targets |
| Temporal history continuity/reset detection | PARTIAL | CPU tracker and Streamline reset constant are implemented; connect them to the live guest frame loop |
| Exact presented color/depth capture | PARTIAL | Exact pair identity, descriptor and submission/fence telemetry exist; no verified guest depth is yet passed to the live DLSS path |
| Motion-vector format validation | ACTIVE (CPU-side only) | Accepts R16G16_FLOAT/R32G32_FLOAT; format compatibility does not prove vector semantics |
| Float2 candidate readback statistics | ACTIVE (diagnostics build only) | Raw values are measurable; controlled captures are still required to establish units, sign, direction and actual motion-vector semantics |
| Motion vectors | PARTIAL | Float2 candidate discovery/readback exists; identify a verified game buffer or generate correct per-pixel camera/object motion |
| Pixel-to-NDC jitter conversion | ACTIVE (CPU-only) | Unit conversion is tested; it is not yet applied to the guest camera projection |
| Projection-matrix jitter application | PARTIAL | Streamline constants accept per-frame pixel jitter; the game projection and matching frame values remain unwired |
| DLSS temporal accumulation/reset | PARTIAL | DLSS SR owns its internal temporal accumulation; host frame-continuity tracking/reset signalling exists but is not connected to the live frame loop |
| Render-graph insertion | NOT ACTIVE | Insert the DLSS pass after scene rendering and before final composition/UI |
| Internal/output resolution separation | PARTIAL | Optimal-settings query, separate input/output extents and a dedicated output allocator exist; actual guest scene targets are not resized |
| Output UAV descriptor and command-list helpers | PARTIAL | A shader-visible output UAV descriptor and helpers for heap binding, caller-supplied transitions and UAV barriers exist; the live renderer does not call them yet |
| Output texture allocator | PARTIAL | D3D12 allocation/budget checks, typed-UAV format validation and a dedicated output UAV descriptor exist; input SRVs, render-graph lifetime and presenter consumption remain unconnected |
| Frame tokens and resource tagging | PARTIAL | Native frame-token/constants/tagging bridge compiles; the live renderer supplies no verified resource set yet |
| D3D12 state handoff | PARTIAL | Output UAV command-list helpers now exist, but the live renderer does not bind the heap, record transitions/barriers or re-establish post-evaluation states |
| DLSS evaluation | PARTIAL (API bridge only) | Native bridge calls the pinned SDK evaluation API; it is not invoked by the live renderer until verified inputs and command-list placement are available |
| Output presentation | NOT ACTIVE | Present/composite the DLSS output instead of the original guest color texture |
| Safe fallback | ACTIVE | Normal presentation remains unchanged when Streamline is unavailable or inputs are incomplete |
| CI / hardware validation | PARTIAL | Software/SDK build validation is automated; physical RTX 5060 runtime validation remains outstanding |

## Latest completed CI validation

The latest merged revision is commit `87fbbe53f2bc73a0c30f10342364f90f8f596332` on `a-publier`. It includes the DLSS output/descriptor groundwork and the Windows package launcher-path correction.

[CI run 46843976807](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46843976807) completed successfully with all jobs green: default workspace tests, diagnostics/all-features tests, Clippy, Windows launcher validation, Streamline SDK 2.14.16 bridge compilation and aggregate check. The default suite recorded 1,198 passed, 0 failed and 45 ignored; the diagnostics suite recorded 1,259 passed, 0 failed and 46 ignored across the test binaries.

[Windows package run 46843976702](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46843976702) completed successfully, including workspace tests, optimized Windows x64 build, D3D12 Agility SDK retrieval, package assembly and artifact upload. It validates both `victory.exe` at the package root and `target/release/victory.exe` for `scripts/play.ps1 -Build release`. Artifact `VIctory-RTX5060-Windows-x64` (ID `15585978857`) has SHA-256 `e2ef25d9041ee1147646e677f156b97fb193ca09454d1ec760ef19de664910f5`.

These checks validate source/build/package paths only; they do not demonstrate runtime DLL loading, a real `slEvaluateFeature` call from the live renderer, DLSS output presentation or operation on physical RTX 5060 hardware. `main` was not modified.

## What exists today

The Windows host renderer creates a Direct3D 12 device, a host direct queue, a window and a DXGI swap chain. Its current `Host::present_planes` path takes the completed guest output texture (and optionally a second Series S plane), copies or composites it into the swap-chain back buffer, and calls `Present`.

That is a presentation path, not a DLSS integration. At this boundary the renderer does not yet expose a verified temporal input set for the guest scene.

**Verified blocker at the current host boundary:** `Host::present_planes` receives only the completed guest color texture and an optional Series S overlay. It has no parameters for a verified scene depth texture, per-pixel motion vectors, projection/jitter constants or previous-frame GPU history. Those data must be captured/generated at the actual guest rendering/resource-submission stage. They cannot be reconstructed reliably by treating the final color image as if it contained them. Consequently, no `slSetTagForFrame` or `slEvaluateFeature` call is inserted at presentation: doing so with guessed or missing inputs would produce invalid results and could corrupt the rendered output.


## Safe groundwork in this branch

`crates/victory-gpu/src/dlss.rs` adds:

- named DLSS quality presets and planning-only render-resolution scales;
- a `FrameInputs` contract requiring scene color, depth, motion vectors and sub-pixel jitter (exposure is optional for SDR);
- a CPU-only temporal metadata validator requiring motion-vector extent to match render extent, finite nonzero vector scales, finite pixel-space jitter, explicit vector units/direction and valid previous-frame history; it does not generate vectors, alter the projection matrix or provide history textures;
- a CPU-only temporal history lifecycle tracker that invalidates continuity on first frame, render-extent changes, final-output-extent changes, camera cuts, explicit resets and non-consecutive frame indices; the new `begin_frame_for_resolution` entry point accepts the same `ResolutionPlan` used by DLSS planning and rejects zero output dimensions without advancing state; it does not allocate, clear or validate GPU history textures;
- a deterministic Halton(2,3) sub-pixel jitter sequence generator returning centered render-pixel offsets, plus `temporal_jitter_to_ndc` to convert those samples into D3D viewport NDC offsets with the correct Y-axis sign; the half-pixel boundary case is covered by regression tests. This remains a tested unit conversion only, not projection-matrix application, and matching Streamline constants remain unwired;
- a `TemporalFramePlan` that advances history tracking and returns the same frame's render extent, Halton jitter, history-validity flag and reset reason as one CPU-side value; it does not apply projection jitter or create GPU history;
- a strict resolved-input gate that rejects multisampled color, depth or motion-vector textures until the renderer supplies single-sample inputs; this prevents passing an MSAA render target directly into the future DLSS SR evaluation path;
- a motion-vector format gate that captures the actual DXGI resource format and accepts only `DXGI_FORMAT_R16G16_FLOAT` (34) or `DXGI_FORMAT_R32G32_FLOAT` (16), the two-channel floating-point formats specified by NVIDIA for DLSS SR; it rejects other formats but does not prove that the vectors contain correct camera and object motion;
- an ordinary-2D-resource gate that rejects texture arrays until the renderer exposes an explicit, validated array-slice/SRV selection, avoiding implicit or ambiguous slice selection;
- a shader-resource eligibility gate that reads the actual host D3D12 resource flags and rejects color, depth or motion-vector inputs carrying `D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE`; it does not prove that the current resource state is synchronized or that a usable SRV has been created;
- a final-output contract requiring a distinct, final-resolution, single-sample 2D texture with one array slice and `D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS`; it rejects aliasing with scene inputs. The current swap-chain back buffer is not assumed to satisfy this contract;
- a cross-platform `DlssOutputTargetDesc` validator for non-zero dimensions, the D3D12 2D texture extent limit, three explicit DXGI output formats (RGBA8, RGB10A2 and RGBA16F), and checked estimated allocation size;
- a CPU-side output-target lifetime planner that distinguishes immediate reuse, waiting for the last submission on the host fence timeline, and replacement with deferred retirement of the old target; this is a planning contract only and does not perform waits or COM-resource retirement;
- a CPU-side output-allocation policy that reuses an identical target, otherwise requires a known available local-memory budget and reserves 25% headroom over the pixel payload estimate; this prevents blind allocation planning but does not guarantee driver residency or replace handling D3D12 allocation failures;
- a fixed four-slot descriptor-table layout contract assigning stable slots to scene color, depth, motion vectors and output. D3D12 allows one CBV/SRV/UAV heap to be bound at a time, so the future implementation must populate these slots in one shared heap; this type creates no descriptors and performs no resource-state or lifetime management. The CPU layout helper also computes checked byte offsets using the D3D12 device's descriptor increment and validates slot bounds; it does not allocate or populate a descriptor heap.
- a Windows host bridge that samples the adapter's current DXGI local-memory budget (`Budget - CurrentUsage`) immediately before allocation, feeds that live value into the CPU-side policy, reuses the existing COM resource when the descriptor is unchanged, and refuses a new allocation if the budget cannot be queried or the conservative estimate does not fit; DXGI budget changes after the query and real driver allocation failures remain possible;
- a Windows host allocator (`Host::create_dlss_output_target`) that creates a dedicated default-heap 2D texture with `D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS`, one mip, one array slice and one sample, initially in `D3D12_RESOURCE_STATE_COMMON`; before allocation it queries `D3D12_FEATURE_FORMAT_SUPPORT` and refuses formats unless the active adapter/driver advertises both `D3D12_FORMAT_SUPPORT1_TEXTURE2D` and `D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW`; it also checks the live DXGI local-memory budget and can reuse an existing matching COM resource; each target now owns a one-entry shader-visible CBV/SRV/UAV descriptor heap with a typed Texture2D UAV, and reuse clones both the resource and heap handles so the descriptor stays alive; the host now has explicit command-list helpers to bind the UAV heap (with an optional sampler heap), record a caller-supplied resource-state transition and record a UAV ordering barrier; these helpers are not yet used by the normal renderer, do not manage state or cross-queue synchronization, and do not issue a DLSS dispatch or connect the target to presentation/Streamline;
- a CPU-only output transition planner that checks the output resource identity, exact recording-list identity, submission completion and known source state before proposing `D3D12_RESOURCE_STATE_UNORDERED_ACCESS`; it does not record a barrier or prove cross-queue ownership;
- a unified `plan_dlss_evaluation` gate that validates required input availability, render/output extents, exact frame-jitter and history consistency, non-aliased color/depth/motion-vector resource identities, and completed-submission shader-read transition proposals; it is still CPU-only and issues no barriers or Streamline calls;
- a resolution-plan type with zero-size validation;
- an explicit `NotIntegrated` backend state;
- a one-time warning when `VICTORY_DLSS` is requested, while leaving the existing presentation path unchanged;
- a pure color/depth compatibility validator for 2D extent, sample count and typed DSV format;
- frame-scoped retention of compatible color/depth candidates, keyed by the exact guest color-resource identity and the upcoming present frame;
- consumption only when that exact color resource is presented with the matching host-present serial; ambiguous color targets paired with different depth resources are rejected, and retained host resources live through the presentation call;
- one-time-per-unique-pair presentation telemetry now records the exact color/depth host texture serials, extents, formats, resource flags, DSV format/dimension and tracked D3D12 states after the submission and global-quiescence gates; it remains observation-only and performs no barriers, tagging or evaluation;
- exact recording-list association: `draw::set_targets` records the host-list identity, `Host::submit` binds candidates on the submitted list to its monotonically increasing submission token, and presentation accepts the candidate only after `FINISHED` has reached that token (the host updates `FINISHED` after the queue fence wait); candidates on lists never submitted are rejected;
- a CPU-only shader-read transition planner that rejects null identities, mismatched recording lists, unsubmitted/incomplete submission tokens, unknown source states and non-shader-readable targets; it returns a barrier proposal only and never emits a D3D12 command;
- diagnostic sampling of the existing `HostTexture.state` values after candidate completion, with conservative distinction between shader-resource-readable states, other read-only states, render-target, depth-write, UAV and copy states; mixed write/read and unknown bits are rejected by the classifier. The shader-readability flags are diagnostics only and do not issue barriers or authorize evaluation;
- a conservative global quiescence gate that additionally discards a candidate if title submissions are still queued or any host GPU submission remains in flight;
- optional native bridge lifecycle cleanup: unload the signed Streamline interposer after missing required exports, failed `slInit`, or successful `slShutdown`; retain the module if SDK shutdown reports failure so potentially live SDK state is not invalidated;
- a generic frame-candidate registry with unit tests for exact identity, serial mismatch, conflicting pairs, sticky invalidation and stale-entry pruning.

Request parsing is covered by a pure, deterministic configuration function. Missing, empty or explicit false-like values (`0`, `false`, `no`, or `off`, case-insensitive and whitespace-trimmed) in `VICTORY_DLSS` disable the request; any other non-empty value requests DLSS. Recognized quality names are case-insensitive; an unknown quality falls back to `quality` and is explicitly warned about instead of being silently accepted. Regression tests cover the false-like and affirmative forms. This remains request validation only: it does not initialize Streamline, change render resolution or enable DLSS.

Environment variables:

| Variable | Meaning at this stage |
|---|---|
| `VICTORY_DLSS=1` | Request DLSS; logs that it is unavailable and falls back to normal presentation |
| `VICTORY_DLSS_QUALITY=quality` | Store the future target preset name |
| `VICTORY_DLSS_QUALITY=balanced` | Store the future target preset name |
| `VICTORY_DLSS_QUALITY=performance` | Store the future target preset name |
| `VICTORY_DLSS_QUALITY=ultra-performance` | Store the future target preset name |
| `VICTORY_DLSS_HDR=1` | Treat the tagged DLSS color input as HDR; default is SDR |

These variables do not activate upscaling. The resolution scales in the preflight module are planning values only and are not applied to guest rendering resources.

The unified evaluation preflight additionally requires texture metadata for the exact frame: color/depth must pass the 2D extent, sample-count and typed depth-format check, and both textures must independently match the render extent recorded in the same temporal frame plan (a mutually matching but stale/wrong-sized color/depth pair is rejected); the motion-vector texture must also match that render extent. All inputs must be single-sample, each must have exactly one array slice, and none may set `D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE`. A regression test covers the internally matching but frame-mismatched color/depth case. The latter check uses the host resource descriptor flags; it does not prove that a shader-resource view exists or that the GPU resource is currently in a synchronized read state. Texture arrays are rejected until the renderer can select and validate an explicit slice/SRV view. This validates declared metadata only; it does not prove that the textures contain valid scene data or that their GPU states are synchronized.

The unified evaluation preflight now requires a separate final-resolution UAV-capable output texture, distinct from color, depth and motion vectors. This is a contract only: the presenter does not yet allocate or supply that intermediate output texture. The preflight now also requires a known tracked source state and completed exact submission before proposing the output's transition to UAV state; no D3D12 barrier is emitted.

The unified evaluation preflight is intentionally stricter than the standalone metadata checks: it rejects a frame until all required inputs are declared, render extents and jitter match the same temporal frame, previous-frame history is valid, all three GPU resource identities are distinct, and the associated submission has completed. It returns transition proposals for color, depth and motion vectors, plus a separate output proposal into UAV state. None of these proposals are recorded D3D12 barriers and they do not prove cross-queue ownership. No evaluation can run from this contract alone.

## Streamline SDK integration contract

The current upstream Streamline repository reports **2.14.16**. Treat this as the candidate SDK baseline, not as a vendored or linked dependency. Before implementation, pin the exact SDK revision used by the build and record its package/license provenance.

The official DLSS SR path requires the following lifecycle and API sequence:

1. Call `slInit` **before any DXGI or D3D12 API is invoked**. The current host path already creates/uses D3D12 and DXGI objects before `Host::present_planes`; therefore initialization cannot safely be bolted onto the present function. It requires a process/renderer startup hook that runs before device and factory creation.
2. After the host device is created, call `slSetD3DDevice` with that exact device and query the selected adapter with `slIsFeatureSupported(sl::kFeatureDLSS, adapterInfo)`.
3. For each frame/viewport, provide matching frame token and viewport data; tag the actual scene color, depth, motion-vector and output resources with `slSetTagForFrame` (or local tags passed to evaluation), including accurate extents, resource lifecycle and D3D12 states.
4. Call `slEvaluateFeature(sl::kFeatureDLSS, ...)` on the correct rendering command list at the upscaling point, then restore the command-list state as required by Streamline.
5. Call `slShutdown` before destroying DXGI/D3D12 devices and related objects.

The executable now has an early Streamline startup hook before D3D12 Agility and other DXGI/D3D12 calls. However, the existing `Host::present_planes` function remains a copy/composite-to-swap-chain path: it is too late in the frame to provide the required scene inputs and run DLSS SR at the correct point. Do not call evaluation with guessed or presentation-only inputs.

### SDK packaging and runtime requirements

The SDK integration must supply the official headers/import libraries and runtime components for the pinned release. NVIDIA's programming guide lists `sl.interposer.dll` and `sl.common.dll` as mandatory runtime modules, and `sl.dlss.dll` plus `nvngx_dlss.dll` for DLSS SR. Production packaging must verify the NVIDIA signature/certificate of the supplied interposer and follow the SDK's security guidance. Do not copy unsigned development binaries into a release package.

The official SDK is not vendored in this repository, no Streamline import library is linked, and no runtime DLL is packaged by default. The optional native bridge and early initialization/device-binding path are implemented when an external SDK is supplied. The remaining integration blockers are (a) an approved/pinned SDK package and runtime deployment path, (b) renderer-owned temporal resources and correct render-graph insertion, and (c) complete resource tagging/evaluation and output presentation. Merely adding headers or a dynamic-library existence check would not constitute integration.

Official references:
- [NVIDIA Streamline repository — current SDK release and package layout](https://github.com/NVIDIA-RTX/Streamline)
- [NVIDIA Streamline programming guide — initialization, feature support, tagging, evaluation and security](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuide.md)
- [NVIDIA DLSS Super Resolution programming guide](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideDLSS.md)

## Pixel-shader MRT export correlation

When `VICTORY_DLSS_MRT_TRACE=1` is enabled, pipeline creation also decodes the native pixel shader's export metadata and logs its MRT slot bit mask with the shader hash. The draw layer separately logs the actual RTV view/resource signatures. Together these records help correlate the shader's declared output slots with the host's bound render targets.

This correlation remains structural, not semantic. The export mask does not establish that a target contains motion vectors, nor their encoding, units, direction, jitter relationship or previous-frame validity. It must not be used by itself to tag a Streamline motion-vector resource.

## Render-target discovery diagnostics

The draw layer can optionally trace the actual D3D12 render-target views bound by the guest. Set `VICTORY_DLSS_MRT_TRACE=1` before launch to log each distinct signature once: RTV slot, view format/dimension, resource format/dimension, width/height, sample count, array size and resource flags. The trace is capped at 128 distinct signatures per process and is disabled by default.

This is intended to answer a concrete discovery question before implementing motion-vector tagging: does the title bind a separate render target alongside scene color/depth, and what are its actual resource properties? It does **not** identify semantic meaning. A plausible format, slot or resolution is not proof of motion vectors; the guest shader writes and render-pass usage must be traced and verified before the resource can be passed to Streamline. For signatures whose RTV view format is `R16G16_FLOAT` (DXGI 34) or `R32G32_FLOAT` (DXGI 16), the trace now emits an additional **format candidate** record. It also reports whether the underlying resource is a single-sample, single-slice 2D texture and does not set `D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE`. This narrows the manual investigation list, but it is not semantic detection: only tracing the guest shader writes and verifying vector units, direction, camera/object motion and frame correspondence can establish a usable motion-vector input.

The accepted-format predicate is shared with the DLSS evaluation preflight and has a platform-independent unit test covering both supported formats and representative rejected formats. This prevents the diagnostic path and the later input gate from drifting apart.

The trace does not alter resource states, add GPU work, or enable DLSS.

### Resource-level MRT/shader correlation

The bounded MRT trace now deduplicates by both descriptor signature and resource identity, and records the guest resource pointer, host texture pointer and host recording-list identity for each distinct candidate. Native pixel-shader export-mask events carry the upcoming frame index and shader hash. Together, these records provide a better capture trail for correlating a shader's output slots with the exact textures bound during a frame. Identities are pointer values valid only within that process; they are not stable IDs.

**Evidence still required:** a real run of the target title with `VICTORY_DLSS_MRT_TRACE=1`, plus shader/disassembly or GPU-capture evidence showing what the candidate shader writes and how those values change between frames. A two-channel floating-point format and an MRT export slot alone cannot establish motion-vector semantics, encoding, direction or units. Until that evidence exists, the candidate remains diagnostic-only and cannot be passed to Streamline.

The frame candidate now retains a unique float2 resource only if it was bound alongside the color/depth pair in the same render-target set and recording list. The existing submission-token and exact-presented-color checks apply to the combined candidate. A CPU-side shape validator covers supported view format, 2D extent, matching dimensions, single-sample inputs, one array slice and shader-resource eligibility. Its result is explicitly structural only; it does not inspect texture contents or shader arithmetic.

The latest output-command-list helper branch has passed its full CI matrix (default tests, all-features tests, Clippy, Windows launcher validation and the aggregate check). The next descriptor step is deliberately separated: populate one shared shader-visible heap with SRVs for the exact color/depth/motion-vector inputs and the output UAV, then bind it with a matching root signature. The slot layout added here does not itself make those descriptors or enable evaluation.

## Remaining implementation gates

1. **Presentation/depth association:** the draw layer now validates the first bound color target against its DSV for matching 2D dimensions, sample count and a supported typed depth-view format. This is a binding-time diagnostic only: it does not prove that the pair belongs to the final presented plane, and it does not yet bridge that pair to `Host::present_planes`. The draw layer now retains compatible candidates by exact guest color-resource identity and upcoming present frame. At presentation, the candidate is consumed only if that exact color resource is the one being shown in the same frame; ambiguous pairs are discarded, and the host color/depth resources are retained through the presentation call. This establishes a conservative host-present-serial association and resource lifetime, but it is not yet a GPU submission/fence token and does not transition or bind depth for a DLSS evaluation. It must not be used as proof that the depth contents are synchronized with the presented color until command-list submission ordering and resource states are explicitly tracked. The candidate is now associated with the exact host command-list object and the submission token assigned when that list is sent. Presentation rejects unsubmitted candidates and requires that the token has completed (`FINISHED` is advanced only after the host fence wait). The global quiescence gate remains as an extra conservative restriction. A CPU-only transition planner now validates resource/list identity and host submission completion before describing a possible shader-read transition. It does not own or mutate resource state, does not submit barriers, and cannot prove that other queues have not changed the resource. Remaining work is to establish authoritative per-resource state ownership across every recording list and queue, connect that ownership to actual D3D12 transition/barrier recording, and prove that the final presented color and depth contents correspond to the same render pass. The newly added state snapshot reads the existing atomic tracker only after completion and classifies it for diagnostics; it is not a synchronization proof, does not account for all possible cross-queue transitions, and does not emit a barrier. The diagnostic classifier now distinguishes actual PIXEL/NON_PIXEL shader-resource read bits from other read-only states, and rejects write/read mixtures or unknown bits. The pair is still not exposed to an upscaler. This token is the host's ordered submission serial; it is not itself the numeric D3D12 fence value, although completion is published only after the associated fence wait.
2. **Temporal data:** identify whether the guest provides a usable motion-vector render target or whether the renderer can generate correct per-pixel vectors for all geometry; add sub-pixel projection jitter and preserve previous-frame transforms. The metadata contract checks extent, finite scales/jitter, explicit units/direction and previous-frame validity, but it does not verify vector accuracy or produce the actual inputs. A CPU-only history tracker now detects first frame, resize, camera cuts, explicit resets and frame-index gaps; it does not manage GPU history textures or previous transforms. A deterministic Halton(2,3) sequence generator now produces centered sub-pixel offsets in render-pixel units. The new `temporal_jitter_to_ndc` helper converts the same sample to D3D viewport NDC offsets and rejects invalid extents, non-finite values and out-of-range offsets; this is covered by regression tests but does not apply the offset to a camera matrix. `TemporalHistoryTracker::plan_frame` now packages the matching frame index, render extent, jitter sample and history reset/validity result into one CPU-side plan, with tests for first frame, consecutive frames, resize, camera cuts, explicit resets, frame discontinuities and zero extents. This avoids mismatching temporal metadata, but the renderer still does not apply the offset to the guest projection matrix or pass matching jitter constants to Streamline. Do not substitute guessed vectors or frame differencing.
3. **Render graph / ordering:** expose scene color before tone mapping and UI composition; run the upscaler at the correct point, then composite UI at output resolution.
4. **Resolution management:** separate guest internal render dimensions from output/swap-chain dimensions; handle resize, aspect ratio, dynamic resolution and history invalidation.
5. **Streamline backend:** select and pin a compatible NVIDIA Streamline SDK release; integrate the official headers/import libraries and runtime DLLs with signature verification and license/package review; initialize it at the required point in device startup; query adapter/feature support; tag the actual D3D12 resources and constants; evaluate DLSS SR; and clean up feature/device resources on shutdown.
6. **Fallback and UI:** distinguish requested from actually active state. If initialization, resource tagging, evaluation or support checks fail, log the reason and continue with the normal renderer. Never label DLSS active unless evaluation really ran.
7. **Validation:** add deterministic tests for candidate association, recording-list/submission identity, fence-completion gating, quiescence, input validation, resolution transitions, history resets and fallback; run Windows CI; then test on a physical supported RTX GPU and compare image quality, frame time and VRAM use against the same scene without upscaling.

## Why this is not enabled yet

NVIDIA's DLSS integration guidance requires accurate scene color, depth, motion vectors, compatible jitter and correct resource tagging. The existing final presentation texture alone does not provide those inputs. The optional Streamline bridge can now initialize and bind the host device when built with the official SDK, but the SDK is not bundled by default and the renderer still lacks the complete per-frame evaluation path. Enabling an upscaler without these pieces could produce unstable output or corrupt the render path.

Official references:

- [NVIDIA Streamline SDK and integration checklist](https://developer.nvidia.com/rtx/streamline/get-started)
- [NVIDIA Streamline repository and programming guides](https://github.com/NVIDIA-RTX/Streamline)
- [NVIDIA DLSS programming guide](https://github.com/NVIDIA/DLSS)

## Verification boundary

A passing CI run can validate Rust code, unit tests and Windows compilation. It cannot certify DLSS operation on the user's RTX 5060. That requires the official runtime components, a complete renderer integration and a physical hardware test.

## Streamline bootstrap and device binding

The executable now detects whether the selected command will use the host GPU. For those commands only, it calls `victory_gpu::streamline::prepare()` **before** `victory_gpu::agility::prepare()`. The latter calls `D3D12GetInterface`, so reversing this order would violate NVIDIA's requirement that `slInit` precede all DXGI/D3D12 API calls. The translation-only, inspection and configuration commands do not initialize Streamline.

When built on Windows with `VICTORY_STREAMLINE_SDK_DIR` set to an official SDK root (the directory containing `include/sl.h`), the build compiles a small C++ bridge against the official headers. The bridge loads `sl.interposer.dll` from the runtime directory, checks its Windows Authenticode chain and exact NVIDIA publisher name before loading it, then requests only `sl::kFeatureDLSS`. It disables OTA plugin downloads so the selected SDK/runtime remains pinned, and uses Streamline's automatic global hooking mode. Manual hooking is deliberately disabled: this renderer still calls ordinary Windows D3D12/DXGI interfaces and has not implemented the complete proxy/native COM-interface split. Enabling `eUseManualHooking` before upgrading all relevant interfaces would leave the renderer's graphics calls outside Streamline's hooks.

At runtime, `VICTORY_STREAMLINE_DIR` must point to the folder containing the signed runtime binaries (normally the SDK's `bin/x64` folder). If unset, the executable also checks `Streamline/bin/x64` and `bin/x64` beside itself. Once the host D3D12 device exists, `Host::create` calls `slSetD3DDevice` and checks DLSS support for that device's adapter LUID. The process calls `slShutdown` after the GPU command completes. Missing SDK/runtime, signature failure, initialization failure or unsupported adapter all keep the existing renderer path available.

This bridge establishes **real Streamline initialization and device binding only**. Automatic hooking is used for now. A future switch to manual hooking requires a carefully ordered `slUpgradeInterface` path for the device, DXGI factory/swap chain, command queues and any other hooked interfaces, while using native interfaces for non-hooked calls and ensuring `presentCommon()` runs exactly once per frame. The bridge can configure the DLSS viewport options and query the plugin's recommended render extent, but it does not yet tag color/depth/motion-vector resources, set frame constants, evaluate DLSS, or present a DLSS output. The renderer therefore must not report DLSS as active yet. The optional native C++ bridge is compiled only when the SDK path is configured; CI without the SDK validates the Rust fallback and lifecycle logic but does not compile or exercise NVIDIA binaries.


## Streamline hooking mode correction

The native bridge intentionally uses automatic global hooking for the current renderer. The previous experimental configuration set `eUseManualHooking` but did not yet call `slUpgradeInterface` for the renderer's hooked COM interfaces. That combination was incomplete: manual hooking is not a request to automatically wrap ordinary D3D12 calls. It requires the host to upgrade the relevant interfaces and to use the proxy only for intercepted methods, while retaining native interfaces for other APIs.

The bridge now leaves `eUseManualHooking` unset and keeps OTA plugin loading disabled. This matches the current architecture, which creates and uses ordinary D3D12/DXGI interfaces. Before enabling manual hooking in a later change, the renderer must implement and test the full proxy/native interface ownership model for its device, factory, command queue, command lists and swap chain, and verify that the common plugin's `presentCommon()` path runs exactly once per frame. See [NVIDIA's manual-hooking guide](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideManualHooking.md).

This correction does not activate DLSS Super Resolution. Resource tagging, frame constants, DLSS options, `slEvaluateFeature`, command-list state restoration, final-output presentation and physical RTX hardware validation remain outstanding.


## DLSS optimal-resolution query groundwork

The optional native bridge now resolves Streamline's `slDLSSGetOptimalSettings` function through the documented `slGetFeatureFunction` API after the selected D3D12 device has been bound. The Rust wrapper maps the project's Quality, Balanced, Performance and Ultra Performance presets to the matching Streamline modes and returns the recommended render width/height plus the plugin's min/max bounds. Invalid zero-sized outputs, unsupported adapters, missing SDK/runtime and failed plugin queries return no settings; the normal renderer remains unchanged.

This is an API integration step, not yet dynamic-resolution integration. The presenter/guest renderer does not consume these dimensions, recreate scene render targets, or guarantee that depth and motion-vector resources match the chosen extent. The SDK-enabled C++ bridge still requires a Windows build with the official Streamline SDK path; standard CI without that SDK only validates the Rust-side mode mapping and fallback.


## Using the optimal-resolution query at presentation

When `VICTORY_DLSS=1` is set, the host presenter passes the actual presented texture dimensions to the request diagnostic. If Streamline was initialized, the selected D3D12 adapter reports DLSS support, and the native SDK bridge is present, the plugin's `slDLSSGetOptimalSettings` result is logged for the selected quality preset. The query is repeated when output dimensions or quality change, and the recommended render dimensions plus min/max bounds are reported. This avoids applying the project's approximate scale table as if it were NVIDIA's actual mode calculation.

This remains an observation-only integration. The configured viewport options are supplied to Streamline, and the successful optimal-settings result is cached for an unchanged output extent, quality preset and HDR selection; calls into Streamline are serialized because its feature functions are not thread-safe. No render targets are resized, no scene rendering is redirected, and the original present path is unchanged. If the SDK/runtime is absent or the adapter/plugin query fails, no recommendation is logged and normal presentation continues. The remaining work is still the actual scene input pipeline (color/depth/motion vectors), camera jitter and history, frame resource tagging, constants, evaluation, state restoration and output presentation.


## Validation of NVIDIA optimal-settings results

The Rust Streamline boundary now rejects malformed plugin output before the recommended render extent can be used by later renderer work. All six dimensions (recommended, minimum and maximum) must be non-zero and within the D3D12 2D texture dimension limit; minimum bounds must not exceed maximum bounds; and the recommended width/height must lie within the reported bounds. Rejected results are logged and treated as unavailable, leaving normal presentation untouched.

This protects the next resolution-management stage from invalid native-plugin values. It does not prove that the selected extent is supported by every guest render target, and it does not allocate, resize or transition any GPU resource.


## Presented color/depth identity gate

The frame-local depth candidate now carries the DSV format and view dimension that were used when the title bound the color/depth pair. At the presentation boundary, the candidate is consumed only after its recording submission has completed, its host color resource identity matches the exact ID3D12Resource selected for presentation, and its color/depth descriptors pass a second compatibility check. Mismatches are rejected and logged; the normal copy/composite presentation path is unchanged. The queue now emits bounded, one-time-per-unique-pair telemetry for the accepted candidate (resource serials, extents, formats, flags, DSV view metadata and tracked resource states) and retains the candidate through the host presentation call. This makes the selected depth input observable without claiming it is ready for Streamline: tracked states remain diagnostic only and no transition barriers, resource tags or DLSS evaluation are issued.

This closes an association gap between a previously bound render-target pair and the actual image sent to the host window. It does not provide motion vectors or temporal history, does not create a DLSS output target, and does not call slSetTagForFrame or slEvaluateFeature.


## Streamline DLSS viewport options

The native bridge now resolves and calls the official `slDLSSSetOptions` function for viewport 0 when a DLSS request is active and a valid output extent is available. It supplies the requested quality mode, final output dimensions, explicit SDR/HDR interpretation, and automatic exposure (no verified exposure resource is currently available). The options are set before querying the plugin's optimal render extent.

`VICTORY_DLSS_HDR` defaults to SDR. Set it to `1`, `true`, `yes`, or `on` only if the game's input color buffer is HDR. This option setup is not an evaluation: frame tokens, verified camera constants, motion-vector discovery, resource tags, output allocation, `slEvaluateFeature`, and result presentation remain unimplemented.


## Frame-based Streamline tagging mode

The native initialization preferences now include
`eUseFrameBasedResourceTagging` alongside `eDisableCLStateTracking`.
This selects Streamline's frame-token-based resource-tagging contract before
the renderer begins using `slSetTagForFrame`. The legacy global `slSetTag`
path will not be introduced.

This is configuration groundwork only. The host does not yet obtain a
`sl::FrameToken`, provide verified `sl::Constants`, tag resources, or call
`slEvaluateFeature`. The preference does not make DLSS active and does not
change the current presentation path.

The next implementation step still requires a renderer-owned frame boundary
and authoritative temporal inputs. NVIDIA's Streamline 2.14.16 guide states
that frame tokens are obtained at the start of the frame, frame-based tags
must use the matching token and viewport, and all tagged resource states must
match the command list that uses them. See the
[official Streamline programming guide](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuide.md#29-tagging-resources).


The host caches successful optimal-settings results using the full configuration tuple (output width/height, quality mode, and HDR flag). This avoids calling Streamline's non-thread-safe feature functions on every presented frame when the configuration is unchanged. Access is serialized; failed queries are deliberately not cached, allowing a later retry. Platform-independent unit tests cover exact key matching and cache replacement.


## Pinned Streamline SDK bridge compile validation

The Windows CI includes a dedicated job that checks out the official NVIDIA Streamline SDK v2.14.16 source at commit `625db07d4bca5abc67d781c42af7e7fb0761f1b6` and sets `VICTORY_STREAMLINE_SDK_DIR` before running:

```powershell
cargo test -p victory-gpu --all-features --locked -- --test-threads=1
```

This compiles the optional native C++ bridge against the real SDK headers and exercises the crate's Rust tests with `victory_streamline_sdk` enabled. The SDK checkout is a build-time CI dependency only; no NVIDIA runtime DLLs or DLSS plugins are included in the test package. The standard SDK-free CI jobs remain useful for validating the fallback path.

**Latest verification — 2026-12-01, branch `a-publier`, commit `120660c`, validated through isolated draft PR #69 (closed without merge):**

- [CI run 46626105265](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46626105265) completed successfully: all six jobs passed — Clippy, default workspace tests, diagnostics workspace tests, Windows launcher validation, optional Streamline SDK 2.14.16 bridge compile/test, and aggregate check. This was a CI-only validation run, not a Windows package build.
- The latest regression coverage includes render-pixel Halton jitter conversion to D3D viewport NDC, vertical-axis sign handling and half-pixel boundary validation. The helper remains CPU-only; it does not apply jitter to the guest projection matrix.
- The previously recorded [Windows package run 46600478256](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46600478256) remains the latest package validation; run 46624032554 did not create a new package artifact.

- [CI run 46600484762](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46600484762) completed successfully: all six jobs passed, including Clippy (normal and diagnostics), default and diagnostics workspace tests, Windows launcher validation, SDK-enabled Streamline 2.14.16 bridge compile/test, and aggregate validation.
- The SDK-enabled `victory-gpu` suite reported **552 passed, 34 ignored and 0 failed**. The default workspace suite reported **503 passed, 34 ignored and 0 failed**. The motion-vector format regression test passed in default, diagnostics and SDK-enabled configurations.
- [Windows test package run 46600478256](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46600478256) completed successfully: all nine steps passed, including workspace tests, optimized Windows x64 build, D3D12 Agility SDK retrieval, package assembly and upload. Artifact `VIctory-RTX5060-Windows-x64`: **8,179,542 bytes**, SHA-256 `e140ed7552c75d3a26712f174c7e7e59baea95e1ef9c64625e7c934bad6ab0fd`.

This confirms compile/test/package validation only. It does not initialize the NVIDIA runtime, provide valid per-frame scene inputs, call `slEvaluateFeature`, present an upscaled output, or validate the result on an RTX 5060. No CI errors remained in this revision.
- [Windows test package run 46468918271](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46468918271) completed successfully, including workspace tests, optimized Windows x64 build and package upload.

The first SDK-enabled run exposed a Windows-only Rust pointer type-inference error when passing the selected adapter LUID to the native bridge. It was corrected by using `std::ptr::from_ref(&luid).cast::<u8>()`; the subsequent SDK-enabled build and tests passed.

This establishes compile-time API/header compatibility with the pinned SDK and automated software/build validation. It does not initialize the NVIDIA runtime, provide valid per-frame scene inputs, call `slEvaluateFeature`, present an upscaled output, or validate the result on an RTX 5060.


## Float2 candidate readback for motion-vector investigation

In a diagnostics build, enable target dumps and choose several adjacent frames while the camera and visible objects move:

```powershell
$env:VICTORY_DUMP_TARGETS = "1"
$env:VICTORY_CAPTURE_FRAMES = "120,121,122,123"
$env:VICTORY_CAPTURE = "$PWD\\victory-capture"
```

For each captured `R16G16_FLOAT` or `R32G32_FLOAT` target, the log reports raw channel extrema and means, mean absolute displacement, non-finite texel count, near-zero percentage and a sparse sample grid. The existing target PNG remains useful for spatial patterns; the numeric log preserves signed values.

A format match and finite float2 values do not prove motion-vector semantics. A mostly-zero target may be a mask, unused MRT, or a motion-vector buffer in a static frame. Direction and units must be established by comparing the same resource over adjacent frames with known camera/object motion. Do not tag or submit the candidate to Streamline until its encoding, sign convention, scale, jitter inclusion and frame correspondence are verified. This is diagnostic readback only and does not activate DLSS.

The statistics helper has CPU unit tests for raw R32G32_FLOAT decoding, R16G16_FLOAT decoding, non-finite values and invalid row pitch.


## Streamline 2.14.16 frame-submission bridge (API plumbing)

The optional native bridge now resolves the official frame-token and evaluation exports and contains a single frame-scoped DLSS SR submission path:
- obtain a frame token using the host frame index;
- set the output mode and extent for the same viewport;
- submit common constants (row-major view/clip transforms, pixel jitter, motion-vector scale, camera basis and clip parameters);
- tag render color, depth, motion vectors and final-resolution output together with their exact extents and D3D12 states using the frame-based tagging API;
- invoke the DLSS feature evaluation on the supplied D3D12 command list.

The Rust boundary rejects null native objects, invalid dimensions, frame indices outside the SDK token range, non-finite matrices/camera values, invalid clip planes/FOV/aspect, zero motion-vector scales and jitter outside the half-pixel interval. The caller contract also requires all resources and metadata to belong to the same completed guest frame.

**Important:** this is compiled API plumbing, not a live game integration. The presentation path does not call it because the title's true motion-vector semantics/camera matrices are not yet established and the host has not yet implemented a complete post-evaluation D3D12 state restoration path. Streamline's programming guide requires the host to restore or re-establish command-list state after feature evaluation; tagged resources must carry accurate states and their generating GPU work must precede tag/evaluate commands. Until those requirements are met, the ordinary presenter remains in use and DLSS is not reported active.


## Latest validation — 2026-12-01 (revision 7822bc3a928230869feebf2845c092518ee90495)

The frame-submission validator now checks that all four supplied camera transforms are finite and invertible before the native Streamline call. A singular transform is rejected as InvalidCameraMetadata; regression coverage is provided by rejects_singular_camera_transforms in crates/victory-gpu/src/streamline.rs.

[CI run 46669240816](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46669240816) completed successfully with **6/6 jobs successful**: default workspace tests, diagnostics workspace tests, Clippy (standard and diagnostics), Windows launcher validation, optional Streamline SDK 2.14.16 native bridge compile/test, and aggregate check.

[Windows package run 46669240675](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46669240675) passed workspace tests. At the time of this documentation update, the optimized Windows executable build was still in progress; the package, Agility SDK retrieval and artifact upload are therefore **not yet validated**. Do not treat this run as a successful package build until it reaches a terminal success state.

The code validation is not evidence of live DLSS operation. The renderer still lacks a verified same-frame color/depth/motion-vector set, proven motion-vector units and direction, game camera matrices and applied jitter, render-graph insertion, post-evaluation state restoration, and DLSS output presentation. These require real title captures and renderer integration; they must not be filled with guessed values. The physical RTX 5060 runtime check is also outstanding. The main branch remains untouched.

## Latest validation and remaining inactive/partial work — 2026-12-02

The latest verified baseline is commit `8b50a6d837b9c02c9fbd990d434b38cea55c1390` on branch `a-publier` (2026-12-02). It includes the previously documented temporal extent/jitter checks and native FFI-boundary hardening, plus the latest Windows test-package launcher fixes.

### Verified CI and package results

- [CI run 46845481215](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46845481215): terminal **success**, **6/6 jobs successful**. The completed jobs include default workspace tests, diagnostics tests, Windows launcher validation, Clippy (including diagnostics), Streamline SDK 2.14.16 native bridge compile/test, and the aggregate check.
- [Windows package run 46845481403](https://github.com/valouddsite/VIctory-Belobug-Nvidia/actions/runs/46845481403): terminal **success**. Workspace tests, optimized Windows executable build, D3D12 Agility SDK retrieval, package assembly and artifact upload all completed successfully.
- Both runs validate the code/package on GitHub-hosted Windows CI. They do not validate runtime Streamline DLL loading, a real DLSS evaluation, output presentation or physical RTX 5060 operation.

### Work completed in the latest code revisions

- Rust temporal metadata now rejects texture extents above 16,384 and jitter outside `[-0.5, 0.5)` pixels.
- The C++ bridge independently rejects invalid/oversized extents, resource or command-list pointer aliasing, non-finite or singular camera transforms, non-finite camera basis vectors, invalid near/far/FOV/aspect values, invalid jitter, zero/non-finite motion-vector scales, and non-binary flags before invoking Streamline.
- The Rust and native boundaries both retain defensive validation; passing these checks means only that supplied metadata is structurally admissible. It does not prove that the values describe the game correctly.

### Remaining work — explicit status

| Work item | Current state | What is still required | Can be completed without a game capture? |
|---|---|---|---|
| Identify true motion-vector buffer and encoding | PARTIAL | PIX evidence that the candidate contains per-pixel camera/object motion; establish units, sign, direction, jitter inclusion and frame correspondence | No |
| Supply motion vectors to Streamline | INACTIVE | Connect the verified same-frame GPU resource and correct scale/flags | No |
| Obtain actual game camera matrices | INACTIVE | Capture the exact view/projection transforms and validate their convention against the rendered frame | No |
| Apply projection jitter to guest rendering | INACTIVE | Modify the guest camera projection at the correct frame boundary and keep it matched to Streamline constants | No |
| Allocate and use temporal history textures | PARTIAL | Persistent GPU history resources, correct lifetime/clears and reset handling in the live frame loop | Partly; GPU integration still needs renderer changes and capture validation |
| Render the scene at DLSS internal resolution | INACTIVE | Apply Streamline's optimal extent to the real scene targets and all dependent viewport/scissor resources | No, not safely without renderer/frame validation |
| Insert DLSS into the render graph | INACTIVE | Place tags/evaluation after source writes and before composition/UI on the correct command list | No |
| Emit D3D12 transitions and restore state after evaluation | PARTIAL | Record real barriers, preserve/restore command-list state and prove queue ordering/fence ownership | No; requires live GPU integration and validation |
| Call `slSetTagForFrame` from the renderer | PARTIAL (bridge only) | Supply the exact validated same-frame resources, states and extents from the guest renderer | No |
| Call `slEvaluateFeature` from the renderer | PARTIAL (bridge only) | Supply all verified inputs/constants and the correct command list; restore state afterward | No |
| Consume and present DLSS output | INACTIVE | Route the completed output texture through the presenter and ensure UI/composition ordering | No |
| Validate on physical RTX 5060 | INACTIVE | Run the built package with official signed runtime DLLs on the target PC and inspect image quality/stability | No |

### Why the remaining items were not force-enabled

The current `Host::present_planes` boundary receives the finished guest color image, not a proven same-frame set of color, depth, motion vectors, camera constants and temporal history. The bridge and output allocator exist, but the live renderer does not yet provide those inputs or the complete D3D12 command-list state handoff. Connecting the bridge with guessed matrices, vector units or resource states would risk corrupting output or GPU synchronization. Therefore the safe fallback remains enabled and DLSS must continue to be reported as **not active**.

### Required capture package to unblock live integration

A diagnostics/PIX capture must cover several consecutive frames with camera and visible-object motion and identify, for each frame: the presented scene-color resource; the matching depth resource and DSV/SRV format; candidate float2 resources with their actual shader writes and resource states; the command list and queue submission/fence; camera view/projection matrices and near/far/FOV; projection jitter; and the resource extents/formats/sample counts. Include shader disassembly or PIX pipeline/resource history for the candidate motion-vector target. This evidence is needed before selecting vector units/direction or wiring tags/evaluation.

No change was made to `main`. The two validation runs above are for `a-publier` only and do not constitute a physical RTX 5060 runtime test.


## PIX capture procedure for live renderer analysis

A real GPU capture is the next required input before wiring Streamline tagging/evaluation into the guest frame loop. Follow Microsoft's [Take captures guide](https://learn.microsoft.com/en-us/windows/pix/get-started/take-captures) and [GPU Captures overview](https://devblogs.microsoft.com/pix/gpu-captures/).

### Capture steps

1. Install and launch PIX on Windows.
2. Prefer **Launch Process** from PIX's local PC connection and choose the actual D3D12 game process. Select **GPU Capture**. This ensures PIX loads its GPU capturer before D3D12 device creation.
3. Avoid attaching to an already-running process for GPU capture unless the matching `WinPixGpuCapturer.dll` was loaded before the application called D3D12 APIs; otherwise PIX may refuse the attach.
4. Capture 3–5 separate frames from the same scene: a static reference frame, frames while moving the camera, and a frame while a visible object moves. Use the PIX capture button or the configured hotkey (F11 is the default for Win32 GPU capture).
5. Open each `.wpix` file and start analysis. Inspect the main graphics queue and events from scene rendering through the frame's Present.
6. For candidate color/depth/float2 resources, record dimensions, DXGI format, sample count, resource flags/state, RTV/DSV/SRV bindings and the event/shader that writes them. Include Pipeline/Resource-view screenshots for candidate `R16G16_FLOAT` or `R32G32_FLOAT` resources.
7. Preserve the original `.wpix` files. If they are too large to upload, send screenshots of the Events list, Pipeline view and resource details first.

### What to provide with the capture

- 3–5 `.wpix` captures, or PIX screenshots if the files are too large;
- game title/build and the exact executable selected in PIX;
- whether the capture was made on the target RTX 5060;
- a note identifying which capture is static, camera motion, or object motion.

Do not send executables, ROMs, account credentials, save files or unrelated personal data. A GPU capture may contain copyrighted game visuals and resource contents; share it only if you have permission to do so.

### Analysis targets

The investigation will identify the actual scene-color/depth pair, motion-vector candidates and their writer shaders, same-frame queue/list/fence ordering, viewport/scissor sizes, and camera/jitter constants where PIX exposes them. A float2 DXGI format is not sufficient proof of motion-vector semantics. If camera matrices or usable vectors are not exposed, the renderer must be instrumented at the source of those values; they must not be guessed.

