# Native Servo experiment

## v0.3.0 decision

Retain servoshell. The browser and Windows installer exclude this experiment. Option 1 uses Servo for media and Option 2 uses Servo for browsing. Neither initializes WebView2.

The standalone Rust probe attempts to create one Servo instance, five views and one software drawing surface. It checks generated page titles before requesting paint. It has no production sandbox. Keep the probe restricted to generated local documents.

### Windows GNU build

The original glslopt 0.1.14 build narrowed a pointer to a 32-bit long. The helper uses uintptr_t in a temporary copy of the GLSL variable ID code and selects GCC's built-in bit scan functions for MinGW. This got the Windows GNU check past the original compile error and the missing ffs link symbol in WebRender.

The next blocker was mozjs_sys 153.6.0-1. A compatible prebuilt SpiderMonkey library could not be linked, and the fallback source build could not find MozTools or MozillaBuild. The probe did not run. No native performance figures are available.

Use the x86_64-pc-windows-gnu Rust toolchain, Python 3 and a MinGW distribution with GCC, G++ and libclang under `target/native-toolchain/mingw64/bin`. The source fallback also needs a compatible Mozilla toolchain. The dependency checks `MOZTOOLS_PATH`, its versioned target directory, `MOZILLABUILD` and `MOZILLA_BUILD`. Run from the repository root in a separate PowerShell process.

```powershell
cargo fetch --locked --manifest-path experiments/servo-native/Cargo.toml
powershell -NoProfile -File experiments/servo-native/check-windows-gnu.ps1
```

The helper prints a temporary manifest path under the ignored target directory. Pass `-PrepareOnly` to inspect the patches without compiling. Cargo metadata and dependency build scripts may need network access. The helper does not modify the original Cargo registry sources, probe lockfile or shipping dependencies. After a successful check, use the printed manifest with `cargo run --locked --manifest-path` under the same compiler environment.

### Requirements for a new review

Record the same candidate revision, runtime dependencies and machine configuration for each check. Change the reviewed verdicts in [servo_policy.rs](../../src/engine/servo_policy.rs) only after reviewing native results. The decision is advisory and cannot enable an unlinked backend.

| Check | Evidence required | Current state |
| --- | --- | --- |
| Compatibility | Native painting, input, layout, history, resizing, focus, scrolling and fixture navigation across all five views | Unverified |
| Isolation | Separate private cookies and site storage, cleanup on exit, renderer crash containment and recovery without affecting other tabs | Unmet in probe |
| Performance | Paired five-tab runs with and without playback, including memory, CPU, switch latency and stalls against the shipping backend | Unverified |
| Playback | Native GStreamer support, audio, mute, seeking, fullscreen, sustained cross-origin iframe controls and tab switches | Unmet in probe |

The acceptance suite's screenshot experiment also launches servoshell. Its controller creation and capture timings cannot qualify native embedding. Its results remain separate from the four native checks.

## Existing backend measurements

Run the following on a Windows desktop with installed runtimes. Run the comparisons with other builds stopped.

```powershell
node tests/servo_idle.cjs
.\scripts\engine_matrix.ps1 -Runs 5 -SkipSoak
.\scripts\check_servo_targets.ps1
$env:NEXORA_MEASURE_SETTLED = '1'
$env:NEXORA_TEST_ENGINE = 'servo'
cargo test --locked engine_workloads -- --ignored --nocapture --test-threads=1
Remove-Item Env:NEXORA_MEASURE_SETTLED, Env:NEXORA_TEST_ENGINE
```

The opt-in pass stores a draft and leaves the foreground tab selected for 78 seconds. Compare the two process counts and memory snapshots in target/bench-Servo.json. Private commit includes paged-out memory. Summed working sets include shared pages. Neither value alone measures unique resident memory. The CPU interval in the benchmark is a short post-switch sample with media loaded. For a separate quiet measurement, open a resting browser and run scripts/servo_resources.ps1. Unavailable GPU counters are left blank.
