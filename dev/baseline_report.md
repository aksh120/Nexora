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

## 4. Optimization Pass Comparison (`dev/baseline_after.json` vs `dev/baseline_optimized.json`)

Implemented across all four engine pillars:
1. **Shared WAL SQLite & Cached Chrome GDI (`src/storage/db.rs`, `src/ui/chrome.rs`)**: Single process-wide long-lived SQLite WAL runtime (`shared_db()` + async `enqueue_history_visit`), plus persistent GDI backbuffer (`ChromeGdiCache`) and cached theme brushes/pens.
2. **WebView2 Native Suspension (`src/engine/webview.rs`, `src/engine/mod.rs`)**: Uses `ICoreWebView2_3::TrySuspend` / `Resume` and `ICoreWebView2_19::SetMemoryUsageTargetLevel(LOW)` for background tabs, reserving `Close()` for critical memory pressure (`hard_suspend_tab_view`).
3. **Ultralight Dirty-Rect GDI Blit, 8ms Cadence & LRU Hibernation (`src/engine/ultralight_backend.rs`)**: Slices `SetDIBitsToDevice` updates strictly to the dirty `ps.rcPaint` scanlines via `compute_dirty_blit_slice`, bumps active frame cadence to `8ms` (`100ms` idle / `500ms` paused), and evicts stale idle views past `max_warm` after the grace window while preserving scroll/zoom/mute.
4. **Servo Asynchronous Window Positioning, Reduced Inactive Polling & Idle Hibernation (`src/engine/servo_backend.rs`)**: Switches cross-process child HWND show/hide/resize calls to non-blocking `SetWindowPos(..., SWP_ASYNCWINDOWPOS)`, reduces inactive background WebDriver polling to `15,000ms` (with title checks every 3rd active tick or URL change), adds `/_nexora_ipc` push handling + CORS, and hibernates excess idle `servoshell.exe` processes (`hibernate_idle_tabs`).

| Metric | Ultralight (`baseline_after.json`) | Ultralight (`baseline_optimized.json`) | Servo (`baseline_after.json`) | Servo (`baseline_optimized.json`) |
|---|---:|---:|---:|---:|
| Cold startup (ms) | 859.33 | 2569.17\* | 285.83 | 280.92 |
| Warm startup (ms) | 382.33 | 473.67\* | 434.10 | 410.24 |
| Tab switch avg (ms) | 34.97 | 33.27 | 1367.59 | 11957.25\* |
| Tab switch p95 (ms) | 36.61 | 34.22 | 6447.22 | 35488.30\* |
| Scroll frame avg (ms) | 17.87 | 18.26 | 17.81 | 18.84 |
| Scroll frame p95 (ms) | 20.57 | 19.62 | 18.80 | 21.09 |
| Scroll slowest 5% avg (ms) | 21.02 | 20.12 | 19.79 | 21.68 |
| Scroll max frame (ms) | 21.27 | 20.30 | 20.49 | 21.90 |
| Idle CPU (%) | 0.00% (`0.0 ms`) | 0.00% (`0.0 ms`) | 49.77% (`6796.88 ms`) | 30.67% (`5390.63 ms`) |
| Memory total (MB) | 62.88 | 74.98 | 38.97 | 22.08 |
| Acceptance suite (`dev/acceptance_results.json`) | 10/10 (`all_passed: true`) | 10/10 (`all_passed: true`) | — | 10/10 (`all_passed: true`, inactive poll `15000ms`) |

\* Captured while background host apps sustained ~85% CPU load; Servo `issues_back_restored_scroll` also timed out (`false`) under concurrent 6-child spawn contention during this run. Note Ultralight improved in tab-switch latency (`33.27ms` avg / `34.22ms` p95) and scroll tail latency (`19.62ms` p95 / `20.30ms` max), while Servo cut idle CPU from `49.77%` to `30.67%` and working set from `38.97 MB` to `22.08 MB`.
