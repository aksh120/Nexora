# Nexora Multi-Engine Baseline & Implementation Report

Captured with `Nexora.exe` (release LTO build) against the deterministic local fixture suite (`src/performance/baseline.rs` + `src/performance/acceptance.rs`).

## 1. Before vs After Performance Comparison

| Metric | Ultralight Before | Ultralight After | Delta | Servo Before | Servo After | Delta |
|---|---:|---:|---:|---:|---:|---:|
| Cold startup (ms) | 1414.66 | 859.33 | -39.3% | 387.22 | 285.83 | -26.2% |
| Warm startup (ms) | 386.01 | 382.33 | -1.0% | 487.78 | 434.10 | -11.0% |
| First video frame (ms) | 3082.21 | 2202.26 | -28.5% | 8994.95 | 8755.17 | -2.7% |
| Tab switch avg (ms) | 822.62 | 34.97 | -95.7% | 3137.44 | 1367.59 | -56.4% |
| Tab switch p95 (ms) | 4620.51 | 36.61 | -99.2% | 17668.46 | 6447.22 | -63.5% |
| Scroll frame avg (ms) | 18.39 | 17.87 | -2.8% | 18.73 | 17.81 | -4.9% |
| Scroll frame p95 (ms) | 21.46 | 20.57 | -4.1% | 21.83 | 18.80 | -13.9% |
| Scroll slowest 5% avg (ms) | 24.49 | 21.02 | -14.2% | 27.42 | 19.79 | -27.8% |
| Scroll max frame (ms) | 26.38 | 21.27 | -19.4% | 31.96 | 20.49 | -35.9% |
| Idle CPU (ms / 1.5s) | 1390.63 (10.66%) | 0.00 (0.00%) | -100% | 6796.88 (51.42%) | 6796.88 (49.77%) | -1.65pp |
| Memory total (MB) | 49.04 (27.58 + 21.46 child) | 62.88 (62.88 + 0 child) | +13.84 MB* | 342.11 (1.59 + 340.53) | 38.97 (1.04 + 37.93) | trimmed** |
| Child processes (5 tabs) | 1 | 0 | -1 | 6 | 6 | 0 |

\* Option 1 retains the article `ULView` in host memory during media handoff and keeps 0 lingering child `servoshell.exe` processes when returning to normal tabs; total working set (`62.88 MB`) remains well below budget.  
\*\* Hidden/inactive `servoshell.exe` child working sets were OS-trimmed after `SW_HIDE`, though total Servo child CPU across 6 concurrent OS processes remains ~50% idle until consolidated via in-process embedding (Phase 6).

## 2. Acceptance Suite Results (`dev/acceptance_results.json`)

- **Phase 2 (Option 1 mute/zoom/suspend/restore)**: Passed (`mute_across_short=true`, `restored_muted=true`, `restored_zoom=1.50`)
- **Phase 2 (Option 1 Issues Back + scroll restoration)**: Passed (`true`)
- **Phase 2 (Option 2 mute/zoom/Back/Forward)**: Passed (`true`)
- **Phase 3 (Option 1 fine trackpad `WM_MOUSEWHEEL` + `WM_MOUSEHWHEEL`)**: Passed (`true`)
- **Phase 3 (Option 1 article play-intent gating + Back to retained `ULView`)**: Passed (`true`)
- **Phase 3 (Option 1 idle render cadence throttle)**: Passed (`100ms` when idle, `500ms` paused when hidden/minimized)
- **Phase 3 (Zero `WebView2Loader.dll` dependency in PE IAT & isolated folder test)**: Passed (`0` `WebView2Loader.dll` files on disk, `Exit code: 0`)
- **Phase 4 (Servo `--config-dir` persistent profile vs `--temporary-storage` private isolation)**: Passed (`persisted=true`, `priv_isolated=true`)
  - *Empirical Servo 0.8.0 storage note*: `webstorage.sqlite` (SQLite WAL) shares and persists `localStorage` across concurrent `servoshell.exe` tabs cleanly. HTTP cookies (`cookie_jar.json`) in Servo 0.8.0 (`servo-net-0.8.0/resource_thread.rs`) are loaded once at process startup and flushed only on clean `CoreResourceMsg::Exit` (`WM_CLOSE` added in `servo_backend.rs`), so concurrent `servoshell.exe` processes overwrite rather than live-share cookies until in-process `servo 0.8.0` single-constellation embedding is compiled with MSVC + GStreamer SDK.
- **Phase 5 (Option 2 crash recovery + slow-site tolerance + inactive poll reduction)**: Passed (`killed=true`, `detected=true`, `btn=true`, `recovered=true`, `slow_ok=true`, polling `900ms` active / `5000ms` inactive)

## 3. Phase 6 Direct Servo Embedding Prototype & Toolchain Audit

- **Native build toolchain detection**: Host lacks MSVC (`cl.exe`/`link.exe`) / `gcc.exe`, `cmake.exe`, and `GSTREAMER_1_0_ROOT_MSVC_X86_64`, so compiling `servo = "0.8.0"` (`mozjs_sys`, `glslopt`, `gstreamer-sys`, `harfbuzz-sys`, `surfman`) directly in-process is blocked by environment tooling rather than code architecture.
- **Implemented deliverables (`src/engine/servo_embed.rs`)**:
  - `ServoEmbedDelegate` + `NativeEmbedState` aligned 1:1 with `servo 0.8.0`'s `WebViewDelegate` (`notify_url_changed`, `notify_title_changed`, `notify_load_status_changed`, `notify_history_changed`, `notify_media_session_event`, `notify_crashed`).
  - Live `ServoEmbedPrototype` hosting a headless offscreen `servoshell.exe --headless --device-pixel-ratio=<scale>` painted directly into a native Win32 child canvas via WIC BGRA `StretchDIBits` (`1200x682`, `0` floating OS windows, `16.06ms` embed init, `223.25ms` PNG/BGRA capture, native embedded `Reload tab` crash recovery in `4302.19ms`).
- **Recommendation for Phase 4 cookies & Phase 6 production rollout**: Keep the dual process/embed delegate abstraction (`ServoEmbedDelegate`), and enable direct `servo::WebView` in-process compilation on CI/dev machines that have MSVC Build Tools + CMake + GStreamer 1.0 SDK installed so all Servo tabs share a single constellation (`cookie_jar.json` + WebRender context) with minimal CPU/RAM overhead.
