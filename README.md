<div align="center">

<img src="assets/branding/app_icon.png" width="96" height="96" alt="Nexora logo"/>

# Nexora

**A Windows x64 browser built in Rust and Win32 with three rendering modes.**

[![Release](https://img.shields.io/badge/release-v0.1.8-crimson.svg)](https://github.com/aksh120/Nexora/releases/tag/v0.1.8)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078d4.svg)](#install-or-update)
[![License](https://img.shields.io/badge/license-MIT-gray.svg)](LICENSE)

[**Download v0.1.8 for Windows**](https://github.com/aksh120/Nexora/releases/download/v0.1.8/Nexora-Setup-v0.1.8.exe) · [Changelog](CHANGELOG.md) · [Benchmarks](#benchmarks) · [Build](#build-from-source) · [Roadmap](#roadmap)

</div>

Nexora combines a native tab bar, address bar and window controls with a choice of WebView2, Ultralight or Servo. Start with **Standard** for everyday browsing. If you want to browse without WebView2, choose **Option 1** for Ultralight pages with Servo video playback, or **Option 2** to use Servo for every page.

## Install or update

1. Download [Nexora-Setup-v0.1.8.exe](https://github.com/aksh120/Nexora/releases/download/v0.1.8/Nexora-Setup-v0.1.8.exe) (**131.63 MiB**) from [GitHub Releases](https://github.com/aksh120/Nexora/releases). Setup includes both optional runtimes. Standard requires the Microsoft Edge WebView2 Runtime.
2. Close Nexora and run the installer. The default installation folder is `%LOCALAPPDATA%\Programs\Nexora`. If upgrading from v0.1.4 or earlier, use the downloaded installer directly and skip the old in-app updater.
3. To switch engines, open `nexora://settings`, find **Browser Engine Architecture**, choose a mode and restart Nexora. The choice applies to the whole browser.

<details>
<summary>Verify the v0.1.8 installer with PowerShell</summary>

Run this in the folder containing the download.

```powershell
(Get-FileHash .\Nexora-Setup-v0.1.8.exe -Algorithm SHA256).Hash
```

Expected SHA-256

```text
A480D1BB5E37D79EB6ABFB107D60A0D752D3A3F4619EC1E9E72E83C3F07D457A
```

</details>

## Choose an engine

| Mode | How it runs | Main trade-off |
| --- | --- | --- |
| **Standard** · default | WebView2 controllers inside the native window | Offers integrated download controls and HTTP cache clearing. Requires WebView2. |
| **Option 1** · Ultralight + Servo | Ultralight renders pages. Supported media opens in Servo, with the original article retained when possible. | Runs without WebView2. Starting the media engine adds memory and startup time. Some modern sites need another mode. |
| **Option 2** · Servo | Nexora hosts a separate `servoshell.exe` process for each live tab and uses WebDriver for navigation and page commands. | Runs without WebView2. Several active tabs can use substantial memory and CPU. |

The Rust host manages the Win32 interface, tab state, bookmarks, history and session recovery. SQLite stores browsing records. Nexora can release inactive views and recreate them when selected. A reloaded page may lose unsaved state.

## What changed in v0.1.8

- **Background tabs.** Servo starts the idle timer when you leave a tab. Before unloading an eligible view it checks for media, embedded players, editable content and changed form fields. If the check fails, the tab stays open.
- **Tab switching.** Ordinary Servo switches update the outgoing and incoming windows. Background metadata polling now runs every 30 seconds.
- **Performance measurements.** The benchmark records private commit, summed working set, median tab-switch time and switches longer than 250 ms. An optional delayed measurement checks whether an unsaved draft survives cleanup.
- **Also included since v0.1.6.** Standard tracks public downloads, shows progress and offers supported transfer controls. Diagnostics includes per-tab media statistics where available and distinguishes requested acceleration from a detected decoder.

See the [full changelog](CHANGELOG.md) for earlier releases.

## Benchmarks

The v0.1.8 audit ran one local five-tab workload per engine on Windows using the Rust test build at [`a37480d`](https://github.com/aksh120/Nexora/commit/a37480db45b4c272b081a736265d0f535f417ab8). Each run exercised article scrolling, local WebM playback and seeking, mute state, Back navigation and five tab switches.

| Mode | Median switch | Slowest switch | Switches >250 ms | Working set | Private commit | CPU sample |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Standard | 77 ms | 143 ms | 0/5 | 288 MiB | 269 MiB | 0.51% |
| Option 1 | 51 ms | 52 ms | 0/5 | 67 MiB | 51 MiB | 0.13% |
| Option 2 | 61 ms | 402 ms | 1/5 | 921 MiB | 1,129 MiB | 34.73% |

**Option 1 had already returned from playback** when memory was sampled. The 67 MiB figure excludes the Servo player. Option 2 still had five child processes. Its median hides one 402 ms switch.

- Switch timing includes two animation callbacks and the local reporting round trip. Five samples describe this run only.
- Working set sums resident pages across the host and its descendants and can count shared pages more than once. Private commit includes private allocations that may be paged out.
- CPU covers roughly 1.5 seconds after switching tabs. Background media can still be running. Use a longer quiet sample to measure idle CPU.

### What happens after Servo tabs go idle?

In a separate Option 2 run, Nexora left the foreground tab selected for 78 seconds and checked that an edited background text field kept its contents.

| Measurement | Before cleanup | After 78 seconds |
| --- | ---: | ---: |
| Servo child processes | 5 | 3 |
| Summed working set | 906 MiB | 574 MiB |
| Private commit | 1,122 MiB | 682 MiB |

The draft survived and working set fell by about **37%** within that run. Two views had been unloaded. This result measures idle cleanup and cannot establish a speedup over an earlier release.

## Browser tools

| Address | What you can do |
| --- | --- |
| `nexora://home` | Search the web, open shortcuts and access bookmarks. |
| `nexora://settings` | Choose an engine, theme and search provider. Configure tab suspension, filtering and media preferences. |
| `nexora://diagnostics` | Check host and child memory, tab state, display adapter and available playback counters. |
| `nexora://downloads` | Manage public transfers in Standard. The other modes show saved history only. |
| `nexora://bookmarks` | Search and manage saved pages. |
| `nexora://history` | Find and remove previous visits. |

Drag tabs to reorder them. Right-click a tab to pin, duplicate, mute or close it. Standard keeps private downloads out of the public transfer list.

<details>
<summary>Keyboard shortcuts</summary>

| Shortcut | Action |
| --- | --- |
| `Ctrl+T` / `Ctrl+W` | Open / close a tab |
| `Ctrl+Shift+N` | Open a private tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+L` | Focus the address bar |
| `Alt+Left` / `Alt+Right` | Back / forward |
| `Ctrl+R` / `F5` | Reload |
| `Ctrl+F` | Find in page |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `F9` / `F11` | Toggle reader mode / fullscreen |
| `Ctrl+D` | Toggle bookmark |
| `Ctrl+B` / `Ctrl+H` | Bookmarks / history |
| `Ctrl+,` / `Ctrl+Shift+D` | Settings / diagnostics |

</details>

## Known limitations

- **Private browsing in Option 1.** If Ultralight fails to create a private session, the current code can pass the ordinary session argument to view creation. Avoid Option 1 for sensitive private browsing until this is fixed. The audit identified the code path but did not observe a data leak.
- **Recovery.** A failed database write or an interruption during checkpoint replacement can compromise session restoration. Save important drafts independently.
- **Playback.** Short iframe tests passed, but earlier extended Servo runs intermittently lost a seek event or a frame response. Codec support, protected streaming, fullscreen and hardware decoding vary by runtime, site and device. A requested GPU setting does not confirm which decoder is active.
- **Engine features.** Standard offers HTTP cache clearing without deleting cookies or site storage. The optional engines lack this control. URL and title updates in Servo can lag behind the page.

## Build from source

Use Windows x64, PowerShell, Git and a current stable Rust toolchain with Cargo. The [build script](build.ps1) expects Cargo under `%USERPROFILE%\.cargo\bin`. Node.js is needed for the standalone JavaScript checks.

```powershell
git clone https://github.com/aksh120/Nexora.git
Set-Location Nexora
git switch --detach v0.1.8
```

The repository excludes the runtime binaries. Before building, supply the WebView2 loader and the runtime folders for the modes you plan to use. A matching v0.1.8 installation contains these files. Keep the DLLs and resource subfolders together.

| Project path | Required for |
| --- | --- |
| `assets/dll/x64/WebView2Loader.dll` | WebView2 loader copied by the Windows build |
| `runtimes/ultralight/bin/Ultralight.dll` and the rest of the Ultralight bundle | Option 1 |
| `runtimes/servo/servo/servoshell.exe` and its supporting files | Options 1 and 2 |

```powershell
.\build.ps1 -Release
.\target\release\Nexora.exe
```

To package both optional engines, close the browser and run `.\build_installer.ps1 -SkipAppBuild` after the release build. The script stamps the icon and version resources and writes `dist/Nexora-Setup-v0.1.8.exe`.

## Tests and reproduction

The v0.1.8 re-audit passed **120 regular Rust tests** and **10 JavaScript idle checks**. The five desktop test cases ran separately across applicable engines, with all nine executions passing. Each engine completed four scripted iframe pause, seek and resume cycles in 32–35 seconds. The tests checked mute state without recording speaker output. The Option 1 YouTube test checked handoff and return, not sustained playback on the live service.

Run the regular tests first to populate Cargo’s dependency cache. The [desktop runner](scripts/engine_matrix.ps1) uses offline Cargo, isolated profiles and separate processes on an interactive Windows desktop.

```powershell
cargo test --locked -j 1 -- --test-threads=1
node tests/servo_idle.cjs

# One local workload and a short iframe check for each mode
.\scripts\engine_matrix.ps1 -Runs 1 -SoakSeconds 30

# Five workloads per mode and ten minutes of iframe checks per mode
.\scripts\engine_matrix.ps1 -Runs 5 -SoakSeconds 600
.\scripts\check_servo_targets.ps1 -Runs 5
```

Results go to `target/run-*.json` and `target/run-*.log`. Archive them before repeating a run number. For a clean comparison, finish other builds first and hold the machine load and playback state constant.

<details>
<summary>Repeat the delayed memory check and sample a running browser</summary>

```powershell
$env:NEXORA_TEST_ENGINE = 'servo'
$env:NEXORA_MEASURE_SETTLED = '1'
try {
    cargo test --locked --offline -j 1 engine_workloads -- --ignored --nocapture --test-threads=1
} finally {
    Remove-Item Env:NEXORA_TEST_ENGINE, Env:NEXORA_MEASURE_SETTLED
}
Get-Content .\target\bench-Servo.json
```

With one Nexora instance running, use `.\scripts\servo_resources.ps1 -Seconds 60` to sample process-tree memory, CPU and available Windows GPU counters. Missing GPU readings remain blank.

</details>

## Roadmap

These are **proposed milestones**. Release scope depends on testing.

| Version | Focus |
| --- | --- |
| **v0.1.9** | Private session isolation, transaction rollback and crash-safe recovery |
| **v0.1.10** | Background playback, iframe input, media handoff and per-player diagnostics |
| **v0.1.11** | Navigation responsiveness, first paint, tab switching and accurate page metadata |
| **v0.1.12** | Resource limits, background activity and native Servo feasibility |
| **v0.1.13** | Site compatibility diagnostics and process attribution |
| **v0.2.0–v0.2.2** | Browser task manager, performance profiles, streaming mode and global media controls |
| **v0.2.3–v0.2.5** | Per-site engine choices, permissions management and reopening closed tabs and windows |
| **v0.2.6–v0.2.7** | Tab groups, workspaces, accessibility and interface refinements |
| **v0.3.0 candidate** | Native Servo embedding, conditional on compatibility, isolation, playback and performance checks |

The [native Servo experiment](experiments/servo-native/README.md) is separate from the browser. Its Windows GNU build currently stops in `glslopt`. The v0.1.8 installer uses `servoshell`.

## License

Nexora is licensed under the [MIT License](LICENSE). Bundled third-party runtimes have their own licenses.
