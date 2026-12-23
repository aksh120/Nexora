# Native Servo experiment

Build status for Nexora 0.1.8 — the Windows GNU check stopped in glslopt 0.1.14 at a pointer-to-long conversion in ir_print_glsl_visitor.cpp. The probe has not been verified or included in the browser.

For v0.1.12 the x64 GNU compiler passed the following ABI check. A pointer cannot safely round-trip through a Windows long. Keep servoshell until the dependency uses a pointer-sized representation or an alternative supported toolchain passes the five-view probe. Do not suppress the narrowing error.

    'static_assert(sizeof(void*) == 8 && sizeof(long) == 4, "LLP64");' | g++.exe -x c++ -fsyntax-only -

This standalone Rust project is a local feasibility test for a single Servo instance with five views and one software drawing surface. It uses generated documents only. Its event loop wakes via a thread notification. It checks each title before painting the selected view. The browser and installer do not build this project.

Use a Windows Rust toolchain with Python 3 and native C/C++ build tools available. The GNU Rust toolchain's bundled linker alone cannot compile the C sources. From the repository root, run

```powershell
# Optional local overrides when the compiler and Python aren't on PATH.
if (Test-Path ./target/native-toolchain/mingw64/bin/gcc.exe) {
    $env:PATH = "$PWD\target\native-toolchain\mingw64\bin;$env:PATH"
    $env:LIBCLANG_PATH = "$PWD\target\native-toolchain\mingw64\bin"
}
if (Test-Path "$env:LOCALAPPDATA\Programs\Python\Python312\python.exe") {
    $env:PYTHON3 = "$env:LOCALAPPDATA\Programs\Python\Python312\python.exe"
}
cargo check --locked --manifest-path experiments/servo-native/Cargo.toml
cargo run --locked --manifest-path experiments/servo-native/Cargo.toml
```

This is not a replacement for the production browser yet. The probe has no GStreamer media feature, profile integration, native input routing, or production sandbox. Do not use it to open external pages. Before adoption, validate native rendering and input, separate private storage, renderer crash containment, media codecs, fullscreen and cross-origin playback. Compare against the same five-page workload in the current backend. Measure both modes with an active player, then repeat after the player closes.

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
