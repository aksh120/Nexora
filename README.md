<div align="center">

<img src="assets/branding/app_icon.png" width="96" height="96" alt="Nexora logo"/>

# Nexora

**A Windows x64 browser built in Rust and Win32 with three rendering modes.**

[![Release](https://img.shields.io/badge/preview-v3.5.1-crimson.svg)](https://github.com/aksh120/Nexora/releases/tag/v3.5.1)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078d4.svg)](#install-or-update)
[![License](https://img.shields.io/badge/license-MIT-gray.svg)](LICENSE)

[**Download v3.5.1 preview for Windows**](https://github.com/aksh120/Nexora/releases/download/v3.5.1/Nexora-Setup-v3.5.1.exe) · [Changelog](CHANGELOG.md) · [Benchmarks](#benchmarks) · [Build](#build-from-source) · [Roadmap](#roadmap)

</div>

Nexora combines a native tab bar, address bar and window controls with a choice of WebView2, Ultralight or Servo. Start with **Standard** for everyday browsing. If you want to browse without WebView2, choose **Option 1** for Ultralight pages with Servo video playback, or **Option 2** to use Servo for every page.

## Install or update

1. Download [Nexora-Setup-v3.5.1.exe](https://github.com/aksh120/Nexora/releases/download/v3.5.1/Nexora-Setup-v3.5.1.exe) from [GitHub Releases](https://github.com/aksh120/Nexora/releases). Setup includes both optional runtimes. Standard requires the Microsoft Edge WebView2 Runtime.
2. Close Nexora and run the installer. The default installation folder is `%LOCALAPPDATA%\Programs\Nexora`. Phase 6 previews run the Windows regression suite before publication. See [coverage and limits](VALIDATION.md). For automatic stable updates use [v1.6.2](https://github.com/aksh120/Nexora/releases/tag/v1.6.2). After that, save your work and choose **Relaunch to update** when it appears in the main menu. You can also check progress under Settings → About Nexora.
3. To switch engines, open `nexora://settings`, find **Browser Engine Architecture**, choose a mode and restart Nexora. The choice applies to the whole browser.

<details>
<summary>Verify the v3.5.1 installer with PowerShell</summary>

Run this in the folder containing the download.

```powershell
(Get-FileHash .\Nexora-Setup-v3.5.1.exe -Algorithm SHA256).Hash
```

Compare the output with the SHA-256 in the [release notes](https://github.com/aksh120/Nexora/releases/tag/v3.5.1).

</details>

## Choose an engine

| Mode | How it runs | Main trade-off |
| --- | --- | --- |
| **Standard** · default | WebView2 controllers inside the native window | Offers integrated download controls and HTTP cache clearing. Requires WebView2. |
| **Option 1** · Ultralight + Servo | Ultralight renders pages. Supported media opens in Servo, with the original article retained when possible. | Runs without WebView2. Starting the media engine adds memory and startup time. Some modern sites need another mode. |
| **Option 2** · Servo | Nexora hosts a separate `servoshell.exe` process for each live tab and uses WebDriver for navigation and page commands. | Runs without WebView2. Several active tabs can use substantial memory and CPU. |

The Rust host manages the Win32 interface, tab state, bookmarks, history and session recovery. SQLite stores browsing records. Nexora can release inactive views and recreate them when selected. A reloaded page may lose unsaved state.

## What changed in v3.5.1 — Local model response reliability

- Use a direct answer from the installed LFM model and cap its response to reduce timeouts. Partial responses are rejected. Select shorter excerpts for translation or long articles.
- Prefer this patch over v3.5.0 for local AI. The previous request timed out twice in a synthetic test.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.5.1/VALIDATION.md)

## Previous release (3.5.0) — Optional local AI tools

- Choose Shields → Local AI. Every request needs confirmation. Nexora contacts only the local Ollama endpoint at 127.0.0.1 port 11434 and requests lfm2.5-thinking:latest. No automatic model installation or cloud fallback. Private and guest sessions are excluded.
- Standard can summarize or translate readable page text, explain a selection, extract facts or summarize selected PDF text when exposed by the viewer. Input is capped at 12,000 characters. Across modes, suggest tab groups or enter a natural language query after `:history ` to search up to 100 history entries. Suggestions do not change tabs automatically.
- See [preview coverage and limitations](PHASE_2_6_STATUS.md) before choosing a release. Use v3.0.0 or newer for the media panel.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.5.0/VALIDATION.md)

## Previous release (3.4.0) — Mouse gestures and command bindings

- Enable right-button gestures in Customize toolbar → Keyboard shortcuts. Drag left or right to navigate, down for a new tab, up to reload or draw a closed loop to reopen a tab. Direction bindings remain configurable. Existing custom assignments are kept. Gestures start on the browser toolbar.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.4.0/VALIDATION.md)

## Previous release (3.3.0) — Network inspector and developer tools

- Open Shields → Developer tools on a public web page. Filter recent resource timings by host and path or refresh to see new requests. Query strings and response bodies are omitted. Standard can open the runtime DevTools window on request.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.3.0/VALIDATION.md)

## Previous release (3.2.0) — Session time machine

- The session timeline now retains up to 48 dated snapshots and can record changed public tab sets every 15 minutes. Scheduled snapshots are opt-in per window and skip guest, private and secondary split windows. Select an individual page or reopen the saved set. Duplicate periodic snapshots are skipped.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.2.0/VALIDATION.md)

## Previous release (3.1.0) — Website application windows

- Shields → Website app creates a Windows desktop shortcut, opens a dedicated profile, or adds a shortcut to Startup after a separate confirmation. Choose the regular-window option to keep shared storage. The isolated shortcut preserves engine selection, removes query strings and fragments and uses a cached site icon when available.
- App windows retain the address and site permission controls. Notifications depend on site permission and engine support. Remove shortcuts from the Desktop or Windows Startup folder to stop launching.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.1.0/VALIDATION.md)

## Previous release (3.0.0) — Intelligent engine recommendations

- Fix the media panel script error in previews v1.7.6 through v2.6.0. Frame stall monitoring and frame rate reporting now keep separate samples.
- Shields → Recommend an engine combines the active renderer, article or app URL patterns, detected media, frame drops, saved engine preferences and repeated failure signals. Review the reason, remember a working choice or launch a compatible engine in a separate profile.
- Recommendations never hand off private or container pages. Option 1 excludes WebView2. Address automation remains opt-in. Handoffs send the URL, not cookies, forms or video state.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v3.0.0/VALIDATION.md)

## Previous release (2.6.0) — Browser data migration

**Preview.** Functional testing is scheduled for Phase 6.

- Shields → Import bookmarks reads the Bookmarks file from a selected Chromium profile directory. Review the number of new addresses before importing. Up to 10,000 web links are flattened at the top level. Cookies, logins and history are left untouched.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.6.0/VALIDATION.md)

## Previous release (2.5.0) — Encrypted device tab exchange

**Preview.** Functional testing is scheduled for Phase 6.

- Shields → Encrypted sync offers sending the active regular tab by adding its URL to the encrypted reading list. Opt in to merge regular open addresses and sidebar web apps. Imported tabs remain in a review list and never open automatically. The original key must be transferred separately. Passwords, cookies and private browsing are excluded.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.5.0/VALIDATION.md)

## Previous release (2.4.0) — Command palette actions

**Preview.** Functional testing is scheduled for Phase 6.

- Ctrl+K now searches more browser commands including private browsing, tab layout, performance profiles, controls, reload, mute, customization, downloads, history, bookmarks and restore. Private sessions keep their restricted command set.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.4.0/VALIDATION.md)

## Previous release (2.3.0) — Split layout controls

**Preview.** Functional testing is scheduled for Phase 6.

- The split view menu now offers 35/65, 50/50 and 65/35 ratios, plus swapping secondary panes. Layouts keep the existing two to four independent windows, drag-to-split, linked scroll and workspace restoration.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.3.0/VALIDATION.md)

## Previous release (2.2.0) — Workspace focus and cleanup

**Preview.** Functional testing is scheduled for Phase 6.

- Focus one workspace by collapsing other groups, expand every group again, or sleep eligible idle members of one group. Existing saved layouts and pinned or protected work stay intact.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.2.0/VALIDATION.md)

## Previous release (2.1.0) — Pinned sidebar applications

**Preview.** Functional testing is scheduled for Phase 6.

- Open Web apps in the tools sidebar for WhatsApp, Discord, Spotify, Telegram, Gmail and Calendar. Pin the current regular web address, remove pins and launch in a tab or split pane. Private tabs cannot create pins.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.1.0/VALIDATION.md)

## Previous release (2.0.0) — Nexora 2 desktop interface

**Preview.** Functional testing is scheduled for Phase 6.

- Updated graphite browser surfaces, softer tab separation, consistent selection colors across menus and sidebar, and an optional centered address field in Customize toolbar. Compact layouts retain full input width. Existing Home widgets, wallpapers and vertical tabs remain available.
- A two-column setup screen shows labeled progress on wide windows and adapts to narrower displays. Home has a wider search field, keyboard focus outlines and reduced-motion support.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v2.0.0/VALIDATION.md)

## Previous release (1.9.9) — Privacy and stability review

**Preview.** Functional testing is scheduled for Phase 6.

- Harden Shields and permissions against stale window handles, keep preview releases opt-in and skip common sensitive paths during automatic engine handoff. Review scope and remaining security work are in PHASE4_19.md.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.9/VALIDATION.md)

## Previous release (1.9.8) — Website compatibility center

**Preview.** Functional testing is scheduled for Phase 6.

- Shields → Compatibility center lists open regular websites with the reported renderer, navigation issue, blocked requests, playback quality and page timing. Choose a page to switch to its diagnostic controls. Private tabs are excluded.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.8/VALIDATION.md)

## Previous release (1.9.7) — Update channels and download preferences

**Preview.** Functional testing is scheduled for Phase 6.

- Choose Stable or Beta and turn background installer downloads on or off from Shields → Update preferences. Changes take effect after restart. Stable ignores previews. Beta includes GitHub prereleases and can be ahead of Stable until a newer stable release appears.
- Downloads retain size and SHA-256 checks. Publisher signing, delta delivery and automatic rollback are not enabled.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.7/VALIDATION.md)

## Previous release (1.9.6) — Privacy overview

**Preview.** Functional testing is scheduled for Phase 6.

- Open Shields → Privacy overview to review request blocking totals, persistent and session exceptions and filtered website counts. A shortcut opens permission controls. Private windows are excluded.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.6/VALIDATION.md)

## Previous release (1.9.5) — Private window controls

**Preview.** Functional testing is scheduled for Phase 6.

- Use Ctrl+Shift+Delete inside a private window to close every Nexora private window in this process after confirmation. Ordinary windows remain open. Private tabs now suppress title and content previews on hover.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.5/VALIDATION.md)

## Previous release (1.9.4) — Extension access review

**Preview.** Functional testing is scheduled for Phase 6.

- Unpacked Manifest V3 extension review now includes content script match patterns and broad host warnings, labels background workers, and highlights browser API permissions that may lack runtime support. Review the source before installation.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.4/VALIDATION.md)

## Previous release (1.9.3) — Password and autofill tools

**Preview.** Functional testing is scheduled for Phase 6.

- Standard → Shields → Passwords and autofill includes a native 24-character password generator. It uses operating system randomness and displays the result only on request. Avoid sharing the screen when generating a password.
- Saved logins and addresses remain managed by the WebView2 profile. This preview cannot inspect, deduplicate or export the runtime password database and does not implement a separate Hello vault.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.3/VALIDATION.md)

## Previous release (1.9.2) — Site permission dashboard

**Preview.** Functional testing is scheduled for Phase 6.

- Website permissions shows counts of allowed and blocked rules by origin. Review or revoke saved grants for a single site without deleting explicit blocks. Current site appears first.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.2/VALIDATION.md)

## Previous release (1.9.1) — Site cookie manager

**Preview.** Functional testing is scheduled for Phase 6.

- Standard → Shields → Cookies for this page shows the names, domains and protection flags of matching cookies. Values are never requested. Remove individual cookies after confirmation. Deleting a domain cookie may sign you out of related sites.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.1/VALIDATION.md)

## Previous release (1.9.0) — Nexora Shields 2.0

**Preview.** Functional testing is scheduled for Phase 6.

- In Standard, open Shields → Site controls for separate ad and tracker totals, recent block details, a window-only origin exception and a persistent exception. Counts restart with navigation.
- Extended protection removes common tracking parameters from typed HTTPS addresses unless a signature parameter is present. Bundled filters refresh with the browser. No universal fingerprint protection is claimed.
- Aggressive mode requests strict runtime tracking prevention when supported. Advanced filtering can hide common consent banners for the current page without clicking any consent buttons.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.9.0/VALIDATION.md)

## Previous release (1.8.7) — Startup and shutdown persistence

**Preview.** Functional testing is scheduled for Phase 6.

- Skip an extra display adapter query at launch. At shutdown wait for the outstanding session writer, then skip duplicate writes only if its completed public snapshot still matches. Changed tabs or failed writes trigger a full save before the clean exit marker.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.7/VALIDATION.md)

## Previous release (1.8.6) — Laptop power adaptation

**Preview.** Functional testing is scheduled for Phase 6.

- When the on-battery option is enabled, adjust the warm tab budget for normal battery use, low charge and Windows energy saver. Existing RAM and gaming limits remain in effect. Unknown power status leaves the current policy alone.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.6/VALIDATION.md)

## Previous release (1.8.5) — Servo background scheduling

**Preview.** Functional testing is scheduled for Phase 6.

- Reduce unnecessary worker wakeups after a background tab passes its idle checks. Activation and queued commands still wake the monitor. Keep frequent sampling for visible tabs and skip redundant idle probes while processing commands.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.5/VALIDATION.md)

## Previous release (1.8.4) — Network cache tuning

**Preview.** Functional testing is scheduled for Phase 6.

- In Storage and Cache choose automatic sizing for Standard to adjust disk and media cache budgets to free memory at startup. Manual sizes remain available. No speculative third-party requests are made. Task manager shows per-page transfer totals where reported by the runtime.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.4/VALIDATION.md)

## Previous release (1.8.3) — Task manager trends and quick cleanup

**Preview.** Functional testing is scheduled for Phase 6.

- Click a task manager column heading to sort, then click again to reverse. CPU and memory cards show recent samples. The process card sleeps eligible idle tabs on click. Renderer IDs distinguish dedicated processes from shared resources. High CPU or private memory readings are flagged when attributable. GPU and network counters are not available per tab.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.3/VALIDATION.md)

## Previous release (1.8.2) — Warm controller switching

**Preview.** Functional testing is scheduled for Phase 6.

- Skip redundant WebView2 bounds changes on warm switches. Keep the controller bounds current across resize events, retain the visible controller until the destination is shown and prioritize the renderer switch before refreshing the bookmark star.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.2/VALIDATION.md)

## Previous release (1.8.1) — Download aware tab hibernation

**Preview.** Functional testing is scheduled for Phase 6.

- Standard tracks the originating regular tab for each live transfer. Automatic sleep and manual cleanup preserve these tabs along with edited forms, pinned pages, media and sites marked Keep awake. Completed transfers release protection. Private transfers remain under the runtime's control.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.1/VALIDATION.md)

## Previous release (1.8.0) — Adaptive memory budgets

**Preview.** Functional testing is scheduled for Phase 6.

- Balanced mode adapts its warm view budget to installed memory. Around 4, 8, 16 and 32 GiB it targets 2, 4, 6 and 10 warm views respectively. Low free memory, elevated pressure and user limits can reduce these counts. Battery Saver and Streaming retain their separate profiles.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.8.0/VALIDATION.md)

## Previous release (1.7.6) — Streaming recovery and playback memory

**Preview.** Functional testing is scheduled for Phase 6.

- In Player controls enable stall recovery to monitor both playback time and decoded frames. Visible stalled videos get at most two recovery attempts per source. The live display reports dropped frames and buffered seconds. A low buffer can request additional preloading where the player allows it.
- On regular HTTPS pages opt in to remember a playback position in site storage. Reopening Player controls offers resume for matching page paths and durations. Sites can read their own storage. Private windows and live or encrypted streams are excluded.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.6/VALIDATION.md)

## Previous release (1.7.5) — Video tuning and frame navigation

**Preview.** Functional testing is scheduled for Phase 6.

- Choose playback speed from 0.25× to 4×. Step through paused seekable video with an estimated frame interval from presented frames, or a manual 24, 25, 30 or 60 fps target. Keyframe accuracy depends on the player.
- Adjust brightness, contrast and saturation, reset to the original style, use Cinema or save a still on supported videos. Closing the panel restores visual filters.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.5/VALIDATION.md)

## Previous release (1.7.4) — Audio mix and output controls

**Preview.** Functional testing is scheduled for Phase 6.

- Add Dialogue, Cinema and Night equalizer profiles, stereo balance, reset mix and an adjustable compressor to the existing volume, normalization and output controls. Effects are opt-in for compatible same-origin players. Output selection depends on browser support and permissions.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.4/VALIDATION.md)

## Previous release (1.7.3) — Acceleration settings and playback diagnostics

**Preview.** Functional testing is scheduled for Phase 6.

- The software-rendering setting now suppresses competing ANGLE and GPU tuning flags while retaining background-network restrictions. Standard still defers decoder support to the installed runtime.
- Open Player controls → Check decoding to query smooth and power-efficient playback estimates for H.264, VP9 and AV1 at the selected video size. These estimates are not proof of the decoder in use.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.3/VALIDATION.md)

## Previous release (1.7.2) — Global media center and media keys

**Preview.** Functional testing is scheduled for Phase 6.

- Media center now includes Play, Pause, seek, mute, solo, pause others and floating playback actions for regular tabs. Solo leaves already-muted tabs alone.
- When Nexora receives Windows playback keys, it targets the active playing tab or the first playing tab in this window. Stop pauses playback. Previous and next seek ten seconds on accessible players.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.2/VALIDATION.md)

## Previous release (1.7.1) — Embedded player focus and interaction

**Preview.** Functional testing is scheduled for Phase 6.

- Open Media center → Player controls to focus or expand an embedded player, including visible cross-origin frames. Select the frame by title and dimensions. The site retains control of its video, permissions and sign-in.
- Press Escape in the parent page or use Restore frame to return the frame to its original styles. Focus mode dismisses the panel before handing keyboard control to the frame.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.1/VALIDATION.md)

## Previous release (1.7.0) — Floating video and window controls

- Choose **Page actions → Picture in picture** or Ctrl+Shift+P. Float the largest playing video where supported, or keep the current browser window above other apps for cross-origin players and optional engines. Repeat the command to restore its size and position.
- The window fallback keeps the entire page visible and resizable. It does not extract a protected stream. The Media center offers automatic video PiP on supported players.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.7.0/VALIDATION.md)

## Previous release (1.6.9) — Personalize the toolbar and Home

**Untested preview.** Testing is deferred to the final phase.

- Right-click the toolbar and choose **Customize toolbar** for a Windows accent color picker, three button spacings, and rounded, square or pill-shaped horizontal tabs. Combine these with the theme presets including AMOLED Black and the existing button visibility and order controls.
- Assign Picture in picture, Page actions, Customize toolbar, Downloads, Bookmarks or History to Ctrl+Shift+1–9 or toolbar gestures. Library shortcuts are restricted to regular windows.
- In **Customize Home**, pick a solid color, Sunset or AMOLED Black. Adjust photo alignment and dimming or remove the saved photo. Local photos require file selection and storage support in the active engine.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.9/VALIDATION.md)

## Previous release (1.6.8) — Context menus and page actions

**Untested preview.** Testing is deferred to the final phase.

- Right-click a toolbar area for page actions, tab search, appearance and shortcuts. Right-click a tab to open its page actions. Media controls, mute, picture-in-picture and reload are available across modes where supported.
- Standard adds Nexora commands alongside WebView2’s built-in page menu. Regular web pages also offer reading-list, split view, permission, engine and add-on commands.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.8/VALIDATION.md)

## Previous release (1.6.7) — Browsing sessions in History

**Untested preview.** Testing is deferred to the final phase.

- Group history by browsing session, local date or website. Search within a rolling time range, collapse groups or restore up to 12 entries into separate tabs.
- A gap of more than 30 minutes starts a new group. Nexora stores the latest visit per address, so the groups approximate past sessions.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.7/VALIDATION.md)

## Previous release (1.6.6) — Bookmark folders and quick access

**Untested preview.** Testing is deferred to the final phase.

- Choose a folder on the bookmarks bar to browse its links. The last slot opens the full manager when space runs out. Cached site icons appear beside saved links.
- Find repeated URLs, sort by name or recency, move selected links together, rename folders and remove empty ones. Choose Top level to place links on the bar.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.6/VALIDATION.md)

## Previous release (1.6.5) — Download queue and file categories

**Untested preview.** Testing is deferred to the final phase.

- Use Ctrl+J for file categories, possible duplicate indicators, speed, estimated time remaining and folder access. The toolbar and Ctrl+Shift+J open the Standard download flyout.
- In Standard mode choose one, two, four or unlimited concurrent transfers and optional per-transfer speed targets. Queue and speed settings are window-local. Pacing uses pause and resume, so short transfers can burst and server support is required. Retry is offered for resumable interruptions.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.5/VALIDATION.md)

## Previous release (1.6.4) — Tab organization and window moves

**Untested preview.** Testing is deferred to the final phase.

- Drag a regular web tab outside the window or onto another Nexora window in this process. Choose whether to keep the original. Moving reopens the address, so save forms first. Private and locked tabs cannot move.
- Ctrl+Shift+A opens tab search with duplicate labels. Right-click a tab to group sites, sleep an eligible tab or open another window. Group colors and refreshing hover cards show activity and dedicated renderer memory where available. Recently closed windows remain available through the existing restore menu.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.4/VALIDATION.md)

## Previous release (1.6.3) — Address bar suggestions

**Untested preview.** Testing is deferred to the final phase.

- Search open tabs, bookmarks and recent history as you type. Select rows with the mouse or arrow keys and Enter. Type % to limit results to tabs. Icons use the current window’s cache. Paste a web address to preview it before opening.
- Try 12 * 8 or 5 km to mi. Use !yt, !w, !gh or !ddg followed by a query. Add HTTPS shortcuts to search-shortcuts.json in the profile folder, such as {"docs":"https://docs.rs/releases/search?query={q}"}. Suggestions stay local until you submit.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.3/VALIDATION.md)

## Previous release (1.6.2) — Relaunch to update, site icons and privacy settings

- Installed copies check for stable updates in the regular default window and download the verified setup in the background. Use Relaunch to update in the main menu or Settings → About Nexora when ready. Save work in every window first. Setup closes windows for this installation, updates it in place and reopens the browser.
- Standard tabs use WebView2 site icons. Ultralight and Servo try the active HTTPS site's /favicon.ico without sending cookies or page paths. Private tabs skip that extra lookup. A letter remains when no supported icon loads.
- Privacy & Security now separates web protection, browsing data and custom filters. Session statistics have a proper switch, compact controls and a status area.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.2/VALIDATION.md)

## Previous release (1.6.1) — Stable update center

- Open Settings → About Nexora to check for updates. A dot beside About marks a newer stable version. Update notices no longer cover websites or show raw changelog text.
- Download the exact Windows setup with real progress and retry controls. Nexora checks its size and GitHub SHA-256 digest before saving it to Downloads. Close Nexora and run setup yourself. The browser never replaces itself with a setup executable.
- Checks use the public GitHub API without access to personal GitHub tokens. Drafts, prereleases, malformed versions and older builds are ignored. If verification is unavailable, open Release notes to review the release manually.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.1/VALIDATION.md)

## Previous release (1.6.0) — Engine automation and compatibility guide

- Under Shields and tools → Engine automation, save an exact HTTPS origin, inspect the compatibility guide or remove individual rules. Address bar visits send the URL including its path to the selected engine’s separate profile. Cookies and forms stay in the original window. A launch failure falls back to normal navigation.
- Rules are off by default and skip queries, fragments, credentials, page-initiated links, private browsing, named profiles, containers and destination windows. Ultralight cannot automatically launch WebView2. Manual website engine preferences still apply outside automation.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.6.0/VALIDATION.md)

## Previous release (1.5.0) — Optional encrypted library sync

- In a regular profile choose Shields and tools → Encrypted sync. Select a dedicated shared folder to merge bookmarks and the reading list on demand. Sync one device at a time and wait for the folder to finish updating. Only URLs and bookmark titles are included. Saved URLs can contain sensitive query strings.
- Nexora writes an authenticated AES-256-GCM file (Nexora.nxsync). Open the local key folder and securely copy nexora.key to the same menu location on the other device before its first merge. The local key is a raw file. Keep it private and backed up separately from your shared folder. Losing it prevents access to the encrypted file.
- Sync adds missing items. Deletions, folder structure and title changes do not propagate. No automatic uploads, accounts, private or guest sync. The merge stops if the combined reading list exceeds 50 items or the combined bookmark list exceeds 10,000.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.5.0/VALIDATION.md)

## Previous release (1.4.0) — Cross-engine Nexora add-ons

- Choose Page add-ons in Shields and tools on a website. Apply Comfort reading, Reduce motion or a custom style manifest. Restore site styles removes the active add-on. Actions run once on the current page.
- The [add-on format](https://github.com/aksh120/Nexora/blob/v1.4.0/ADDONS.md) works across all three engines. It allows limited style changes for one exact origin, with no script execution, network or storage API for add-on authors.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.4.0/VALIDATION.md)

## Previous release (1.3.0) — Extension manager and compatibility

- Open Shields and tools → Extensions in a regular Standard profile. Put each trusted, unpacked Manifest V3 extension in its own subfolder of the opened Extensions directory. Review its manifest before installing. Enable, disable or remove installed extensions from the profile.
- Compatibility depends on WebView2. Store installation, browser toolbar popups and every Chrome API are not supported. The manager is unavailable in Guest, private, Ultralight and Servo windows. Unpacked folders must remain in place.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.3.0/VALIDATION.md)

## Previous release (1.2.0) — Profile password management and autofill

- In Shields and tools → Passwords and autofill, use Standard's WebView2 profile to offer saving and updating logins, suggest saved credentials, and control form autofill independently. Clear passwords or form data separately with confirmation. Nexora does not export or sync credentials.
- Turning off password saving can leave previous login suggestions available. Guest, private and optional-engine windows do not expose the manager. The runtime controls the prompts and credentials. Individual login editing is not available in this panel.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.2.0/VALIDATION.md)

## Previous release (1.1.0) — Profiles and guest browsing

- Open Profiles in the browser menu. Select New profile and type a short lowercase name after `:profile ` in the address bar. Reopen a named profile from the same menu. Each profile has separate cookies, settings, history, bookmarks and engine storage. Opening another profile does not transfer the current URL.
- Guest uses a fresh session directory with best-effort cleanup at shutdown and another cleanup attempt on the next Guest launch. Guest windows share the running guest session. Downloaded files remain.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.1.0/VALIDATION.md)

## Previous release (1.0.0) — Stable Windows release

- Added a second check for Servo window attachment during startup. Validate renderer ownership before embedding a child window. Standard remains the default, with Ultralight and Servo available as optional modes.
- Expanded desktop checks for actual frame presentation, cache clearing from Settings, isolated media handoff and tab suspension grace periods. An intermittent Servo display issue was observed during development.

[Desktop test scope](https://github.com/aksh120/Nexora/blob/v1.0.0/VALIDATION.md)

## Previous release (0.9.9) — Accessibility, security and stability review

- [Phase 4 source review](https://github.com/aksh120/Nexora/blob/v0.9.9/PHASE4_REVIEW.md) documents the scope, changes and remaining checks. Improved keyboard focus, menu grouping and download status announcements.
- Preserve container identity on restart, restrict settings operations to settings tabs, retire the unused file-opening message and keep only the source origin for public download metadata. Website zoom profiles take priority on Standard page restore.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.8) — Website browsing profiles

- Open Website profiles under Nexora Shields and tools. Save current zoom and mute settings or choose Reading, Focus or Streaming. Streaming also protects tabs from ordinary suspension. Engine and permissions shortcuts are available here.
- Profiles use exact origins and exclude private tabs. Changes apply immediately to loaded tabs in this window and on the next five-second maintenance pass after navigation. Audio can start before that pass.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.7) — Engine recommendations

- Select Recommend an engine for a local suggestion based on renderer issues, media activity, known video hosts and the current frame sample. A drop rate of at least 5% over 300 or more frames prompts a compatibility suggestion.
- Review the reason and decide whether to reopen the address or remember a website engine. No automatic switches, no WebView2 suggestion from Option 1 and no container handoff.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.6) — Notes, annotations and screenshots

- In Shields → Notes, highlights and screenshots, add local notes, highlight selected text in three colors and attach comments. Reopen the panel to jump to highlights or remove them.
- Highlights live in the webpage, can be read by that site and disappear on reload. Keep sensitive text out of comments. Area capture opens Windows Snipping Tool and leaves selection and saving to you.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.5) — Reader view, translation and reading list

- Open Shields → Reader, translation and reading list for a plain-text reading view with font, size, column width and paper controls. Close it to return to the original page. Reading list uses your local saved pages.
- Translation asks before sending the HTTPS host and path to Google Translate in another tab. Query strings and fragments are removed. Use only on public pages. Dynamic content and signed-in pages may not translate.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.4) — Advanced download manager

- In Downloads, filter by transfer status and filename or host, sort by size, name or recency and view estimated time remaining, known file sizes and the number of matching transfers.
- Pause or resume visible transfers together in Standard. Only paused, resumable downloads are included in bulk resume. Other engines retain read-only history.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.3) — Secure DNS preferences, HTTPS-only mode and grant expiry

- In Shields → Secure DNS, HTTPS and grants, Standard can reject top-level HTTP navigation and expire Nexora’s saved Allow rules after one hour, a day, a week or 30 days. Expired grants are removed on access. Existing connections and separate runtime permissions are unaffected.
- Choose system DNS or request Cloudflare or Google DNS over HTTPS at Standard startup. Restart to apply. The runtime can ignore these switches, so encrypted resolution is unconfirmed. Windows network settings are available from the same menu.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.2) — Cookie containers and automatic cleanup

- Send the active address to Work, Personal or Temporary from Nexora Shields and tools. Each container uses its own process, cookies, browser data and tab labels. A running container receives subsequent links in its existing engine.
- Temporary sessions get a fresh data directory. Nexora attempts cleanup on normal exit and retries leftover files on the next Temporary launch. Files saved outside the profile, including downloads, remain. Engine handoff inside containers is disabled.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.1) — Advanced ad and tracker blocking

- In Nexora Shields and tools → Advanced filtering, turn on extra ad exchange and behavioral tracking rules for Standard. Review up to ten recent blocked hostnames and categories per regular tab. No paths or query strings are kept in this list.
- Replacing custom rules rebuilds the ruleset from defaults so deleted rules do not accumulate. Extended filtering is opt-in and respects the global blocker controls.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.9.0) — Nexora Shields

- Open the browser menu → Nexora Shields and tools → Site controls for filtering status, the current tab’s blocked count and window totals by category. Add or remove an exact-origin exception and reload to apply it.
- Network filtering requires Standard. The menu keeps private windows out of persistent site controls.

**Validation pending.** Untested Phase 4 prerelease. Functional testing and benchmarks are deferred to the final phase.

## Previous release (0.8.5) — Media sidebar and playback recovery

- Open Media sidebar from the browser menu or tools rail. Switch regular web tabs by title, play, pause, mute or open player tools. Playing tabs appear first, with paging for longer lists.
- In Tools, enable Auto-recover stalls for an accessible player. After 8 seconds without progress, then another 16 seconds, Nexora can move slightly into buffered media and request playback. It skips paused, seeking, encrypted and live capture sources and never reloads the page. Site restrictions can prevent recovery.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.8.4) — Subtitle controls and playback statistics

- Select native subtitle tracks in Player controls, adjust size, text and background colors, and move loaded cues up to ten seconds earlier or later. Reset restores original cue times for accessible tracks. Custom captions remain site-controlled.
- See resolution, estimated presented FPS, frame totals, drop rate, buffered seconds ahead and observed waiting time for the selected player. Measurements depend on the engine and page.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.8.3) — Equalizer and speaker selection

- In Media center → Player controls → Sound and output, adjust bass, voice and treble by up to 12 dB, choose a preset, bypass effects or use compression to even out volume.
- Effects require Web Audio and accessible same-origin media. A page reload detaches the audio graph. Speaker selection uses engine-supported output permissions without requesting microphone input.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.8.2) — Cinema mode and playback controls

- In Player controls, use Cinema to expand video in place. Escape restores the page. Seek, loop, mute, choose 0.25× to 3× speed and request fullscreen for the selected player.
- Save frame downloads a PNG when canvas access is allowed. Protected content, cross-origin restrictions and site layout can limit these features.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.8.1) — Tab volume and audio focus

- Open Media center with Ctrl+Shift+M and select Player controls on a regular tab. Volume follows accessible players as they start in this document. Restore site volume returns players to their previous levels where the media bridge is available.
- Turn on Audio focus per window to pause other playing regular tabs when foreground playback starts. Muted tabs and reported PiP sessions are excluded. Playback signals may include silent videos. Resume paused players manually.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.8.0) — Picture-in-Picture and automatic PiP

- Ctrl+Shift+P targets a playing video first, including accessible embedded videos. If the engine needs a click, use the on-page prompt.
- Open Media center → a regular tab → Player controls and automatic PiP to opt in for the selected video. Leaving the tab requests PiP. Returning closes only the automatically opened player. Page changes reset the choice.
- Requires the renderer’s Picture-in-Picture API and permission. Some engines, cross-origin frames and sites block automatic entry.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.8) — Workspace preferences and session timeline

- Save and reopen workspaces with tab names, locks, groups, pane layout, search provider, homepage, toolbar theme, sidebar and performance profile. Restoring applies these settings to the current window. Workspaces share browser storage.
- Session timeline keeps up to 12 local snapshots of regular website tabs, manually or when closing the main window. Preview and restore individual addresses or an entire session. Clear history also clears the timeline.
- Drag a regular website tab into the page area and confirm to open its address in another pane. The original remains open.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.7) — Mouse gestures and custom shortcuts

- Assign Ctrl+Shift+1 through Ctrl+Shift+9 to browser actions in Shortcuts and gestures. Built-in shortcuts remain available.
- Enable right-button gestures on the tab strip or toolbar. Drag at least 42 pixels to trigger one of four configurable directions. Ordinary right clicks still open the context menu. Website gestures remain under site control. Optional engines may consume keys when a webpage has focus.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.6) — Multi-pane split view

- Open Split view from a regular window to add up to three independently navigable companion windows from public tab addresses. Two panes can stack or sit side by side. Three and four use a tiled layout.
- Resize the first window from its inner edge to redistribute space. Save workspace snapshots to retain pane addresses and proportions. Linked scrolling forwards mouse-wheel input received by the host. Engine-owned input and nested scroll areas can behave independently.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.5) — Universal tools sidebar

- Toggle tools sidebar opens a right-hand rail for tabs, resource monitoring, downloads, a simple two-number calculator and a monthly calendar. Narrow windows use icons.
- Regular windows also offer bookmarks, history, workspaces, media, local notes and a reading list of up to 50 pinned addresses. Notes and pins are stored locally in your profile.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.4) — Vertical layouts and site islands

- Tab layout offers three vertical widths, an auto-hide option, wheel scrolling and a return to horizontal tabs. Collapsed workspace rows no longer occupy space in the vertical list.
- Group similar sites into islands gathers ungrouped regular tabs by hostname. Use the tab context menu to fold or expand an island. Pinned and active tabs stay visible. Dissolve islands removes these temporary groupings.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.3) — Tab previews, names and locks

- Hover a regular tab for its title, site, activity and available text excerpt. The preview never takes focus. Tab dragging redraws browser controls only.
- Right-click to rename a tab using the address field or lock it against tab-close commands, including bulk close. Clear the name to restore the website title. Closing the entire window still works.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.2) — Personalized Home and widgets

- Customize Home offers a search-only layout, 12- or 24-hour clock, font choices, a daily focus field and independent visibility controls for shortcuts, bookmarks, date and browser status.
- Drag shortcuts to reorder them and use the folder action to group them. Choose Carina, a solid or gradient background, or a local photo under 1.8 MB where the renderer supports local storage.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.1) — Toolbar customization and themes

- Open Customize browser to choose Nexora Original, Midnight, OLED Black, Carbon, Arctic, Forest or Amethyst. Follow Settings restores the configured light or dark appearance.
- Show or hide Downloads, Private window and Task Manager, reverse their order or use compact spacing. Toolbar preferences persist for regular windows. Private changes last only for the window.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.7.0) — Unified browser surfaces

- Internal pages now use the same graphite surfaces, text hierarchy and selection colors as native panels. Menu selections have a visible edge marker, and supported Windows 11 windows request rounded corners.
- Built-in controls inherit page typography. Hover transitions respect the existing reduced-motion rules.

**Validation pending.** This build has not been tested. Benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.12) — Gaming mode, battery saver and resource limits

- Open Performance profile → Resource limits to enable window-only Gaming mode, automatic fullscreen detection, battery saving, a soft RAM target or a warm tab cap. Automatic gaming mode also triggers for other applications covering a full monitor.
- These controls reduce background view budgets when Smart suspension is enabled. RAM is sampled off the UI thread. Active tabs and protected work may exceed targets. Saved limits apply to the current and newly opened windows. Private changes stay local to that window.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.11) — Website performance and renderer recovery

- Open site controls → Website performance for available page load timing, reported transfer size, resource counts, blocked requests and video counters. These are page-reported measurements, not a complete network trace.
- Choose Rebuild this tab to recreate the current view after confirmation. The browser reopens the address and requests scroll restoration where supported. Unsaved page state and playback can be lost.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.10) — Streaming and embedded media

- Embedded players refresh their playback state after iframe navigation. The media bridge batches DOM cleanup and skips identical playback reports to reduce work on busy pages without redirecting clicks.
- A grace period protects tabs during media transitions. Servo serializes background mute updates with direct user changes to reduce stale audio commands. Playback results remain unmeasured.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.9) — Background rendering and CPU use

- Standard applies the warm-view budget to eligible background controllers using native soft suspension. Media, pinned tabs, edited forms and active work keep their exemptions.
- Ultralight slows hidden and long-idle viewport ticks. Servo checks long-idle background pages less often while retaining wakeups for activation and queued commands. No CPU reduction has been measured yet.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.8) — Tab previews and restoration

- The host paints a noninteractive restore card with the saved title and scroll position while the renderer is missing. Standard can also display a short, in-memory article excerpt captured on hide. No desktop screenshots are taken. Private tabs display only the status.
- Reselecting the current live tab skips redundant switching. Preview availability depends on how quickly the engine attaches its own window.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.7) — Adaptive memory and tab sleep

- Warm tab budgets now scale with available RAM. Idle time starts when a tab leaves the foreground. Frequently revisited tabs earn up to three minutes of protection, and pressure sweeps release at most two candidates at a time.
- Standard mode protects pages after a trusted top-level form edit until navigation. This does not cover every embedded editor or guarantee recovery of unsaved work.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.6) — Tab activation metrics

- Diagnostics and its export report median and 95th percentile host activation times for the last 128 warm switches and 128 create or restore requests. Private windows are excluded. These timings exclude asynchronous rendering.
- Run `scripts/phase1_benchmarks.ps1` during final validation to collect all three engine reports in `target/phase1-benchmarks.json`. Existing benchmark numbers are historical.

**Validation pending.** This build has not been tested. Phase 1 benchmarks and functional testing are deferred to the final phase.

## Previous release (0.6.5) — Private windows, Task Manager and menus

- **Private windows.** Press Ctrl+Shift+N to open a separate window with a purple Private badge and a dedicated start page. Ctrl+T and the plus button keep new tabs in that private window. Closing it leaves regular windows open.
- **Toolbar.** Home now sits beside Reload. The tab strip no longer displays the engine name. Engine selection remains available in Settings.
- **Task Manager.** Press Shift+Esc to see resource totals and search tabs by title, site or status. Select a row to switch, wake, mute or sleep a tab. Active and protected tabs cannot be put to sleep.
- **Menus.** The main menu, tab context menu and submenus now share light and dark themes, icons and grouped actions. Workspace counts align on the right, and checkmarks show selected profiles and permission choices.

## Previous release (0.6.4) — Command palette and window previews

- Ctrl+K opens native search for commands, tabs, bookmarks and history. Type to filter, use the arrow keys and press Enter or Escape. Ctrl+L still selects the address.
- Duplicate labels compare exact URLs in the active group and privacy context. Private search omits history and bookmarks. Preview a closed window’s addresses before restoring it, or use Ctrl+Shift+T to restore directly.
- The native top bar now uses rounded tabs, a compact address field and shortcuts to downloads, private browsing and Task Manager. The first-run guide uses five steps with Back and Skip setup. Layout and colors follow Gunwale’s design with Nexora branding and settings.

## Previous release (0.6.3) — Workspaces and split view

- Rename the six workspace slots, collect tabs from one origin, collapse groups and save a group or all public website tabs. Saved layouts keep group state and selection. Existing URL slots migrate when saved.
- Open a public address beside the main window with independent controls. A matching restored session can reopen the adjacent window. Snapshots exclude private tabs and form contents.
- Task Manager now samples individual Servo processes in the background as well as process totals.

## Previous release (0.6.2) — Live Task Manager

- Shift+Esc opens a live process and tab list. CPU is measured over each interval with 100% per core. Working set and private memory are shown separately. Shared engine costs stay in the process tree total.
- Switch, wake, mute or sleep regular tabs. Protected work and playing tabs stay awake. Warm tab budgets respond to memory pressure. Sampling stops when the window closes.

## Previous release (0.6.1) — Media center

- Use Ctrl+Shift+M to choose a regular tab, switch profiles or open its player selector. Play, pause and seek the selected player, adjust volume across accessible players in the tab and inspect resolution and dropped frames.
- The panel checks picture-in-picture availability and explains limitations. Cross-origin frames retain their own controls. Streaming keeps background playback under the existing media protection policy.

## Previous release (0.6.0) — Site engine handoff

- Active tabs identify their renderer. The site panel shows the current engine, remembered choice and an option to reopen a public URL in another engine after confirmation.
- Address entry and new-window links offer the remembered engine. In-page links and redirects stay in place and show the suggested renderer in the tab. Original tabs retain history and scroll. Only the address crosses profiles. Private tabs skip handoff and Option 1 excludes Standard.

## Previous release (0.5.5) — First launch and local statistics

- Silent uninstall now honors --no-shortcuts and --no-reg for isolated installations.
- New profiles get skippable Home setup for appearance, engine, tracking protection and optional session counters, with directions for importing a backup. Existing profiles keep their choices.
- In Settings → Privacy & Security, turn on local statistics, show or clear counts for visits, blocked resources and download starts. Counts exclude private records, stay in memory and reset on exit or disable. The current memory reading includes the entire process tree. Filtering and download counts require Standard.

Local five-tab test, Default / Option 1 / Option 2 · switch p95 125 / 52 / 1512 ms. One test-profile run per engine, 5 / 5 / 5 samples. This small sample measures the local fixture, not live-site responsiveness. The first Servo run overlapped installer compilation. Two isolated repeats peaked at 229 and 374 ms respectively over five switches each. Occasional Servo stalls remain an issue.

Windows verification included 148 unit tests and nine desktop checks per engine, covering local navigation, short iframe playback, address completion, private search, the bookmarks bar, folder creation, filters, setup and session statistics. The packaged build passed the profile isolation and renderer recovery checks. Setup, upgrade, simulated rollback and isolated uninstall were also verified. Live streaming sites, large tab sets, manual IME input and the full network failure matrix remain unverified.

## Previous release (0.5.4) — Bookmarks and profile transfer

- Servo restores the requested internal page if startup lands on a blank document.
- Servo keeps a single in-memory scroll fallback for Back navigation. It checks the exact URL and respects manual scroll restoration. The test now waits for command readiness and measures the restored page.
- Ctrl+B opens bookmark search, folders and editing. Ctrl+Shift+B shows bookmark shortcuts, a window-level bookmarks bar toggle and transfer commands in regular tabs.
- Export a Nexora JSON archive in Exchange. To import, place it there as import.json and preview the merge. Existing URLs win. Public HTTP(S) bookmarks and visits, folders, theme and search provider are supported. Archives are plain text, limited to 32 MiB and exclude private activity. Keep them somewhere safe.

Local five-tab test, Default / Option 1 / Option 2 · switch p95 40 / 50 / 216 ms. One test-profile run per engine, 5 / 5 / 5 samples. This small sample measures the local fixture, not live-site responsiveness.

## Previous release (0.5.3) — Page errors and recovery

- The site panel offers an on-demand host lookup, reload and renderer recovery. Standard shows a per-tab count of requests blocked by filter rules.
- Nexora error pages explain common network and certificate failures and link back to valid web destinations. Standard and Servo retain runtime error pages and trust warnings for network failures.

Local five-tab test, Default / Option 1 / Option 2 · switch p95 77 / 50 / 292 ms. One test-profile run per engine, 5 / 5 / 5 samples. This small sample measures the local fixture, not live-site responsiveness.

## Previous release (0.5.2) — Site controls and filter lists

- Open the site panel from the address bar for zoom, a storage estimate where available, and engine selection. Standard also supports permissions and per-origin filtering exceptions. Private tabs have a distinct label and ignore public filtering exceptions.
- In Privacy & Security, append local text lists, review them and apply. Changes are saved before filtering is refreshed. Private tabs cannot update shared lists. Native file selection depends on the runtime.

Local five-tab test, Default / Option 1 / Option 2 · switch p95 93 / 51 / 295 ms. One test-profile run per engine, 5 / 5 / 5 samples. This small sample measures the local fixture, not live-site responsiveness. An isolated Servo repeat peaked at 206 ms over five switches.

## Previous release (0.5.1) — Downloads and transfer history

- Search downloads by name, size or status with Ctrl+J. Open the containing folder for completed Standard transfers. Ctrl+Shift+J opens the Standard download flyout.
- The WebView2 runtime handles resuming and retrying eligible transfers. Private downloads stay in the runtime flyout. Optional engines show public history only. Per-transfer bandwidth and connection limits are unavailable.

## Previous release (0.5.0) — Local address and tab search

- Type a website prefix in the address bar for inline completion. Use Up and Down to cycle local matches, Enter to accept and Backspace to dismiss. Paste and IME composition stay literal.
- Type % followed by a title to find a tab, or start local search from Home. Private tabs only search themselves and other private tabs in the same window.

## Previous release (0.3.4) — Settings and session recovery

- Settings now replace the saved configuration atomically. The page waits for confirmation before reporting a save or asking for a restart, with a retry option on failure.
- Engine settings distinguish the running browser from the saved next-launch engine. Site rules continue to use the running engine.
- Balanced honors the custom idle timeout. Performance, Battery Saver and Streaming retain their profile limits. Settings show the effective pressure-adjusted timeout. Increased pressure cannot extend a timer.
- Restoring a saved window removes the matching entry from Recently Closed. Idle renderer eviction updates tab suspension state.

### Windows test results

All 141 v0.3.4 unit tests passed. Default, Option 1 and Option 2 each confirmed a settings save in the page and passed the local browsing workload when run separately. With three simultaneous playback tests running, Servo missed paint and scroll signals in an earlier workload. Responsiveness under that load remains an open issue.

In the v0.3.3 playback retest, Default completed 171 scripted iframe control cycles in 30 minutes. Option 1 and Option 2 each completed 166. Separate Windows audio meter checks detected the test tone and measured zero or near-zero levels after mute. These tests used local pages. Live streaming sites and manual fullscreen interaction still need verification.

## Previous release (0.3.3) — Playback state and background rendering

- Track active media independently across players and embedded frames. Paused, removed and ended players no longer supply stale frame counts or hold the Streaming profile awake solely through old statistics.
- Servo checks for missing media hooks after reloads and separates a hidden Option 1 player from the active view. Avoid redundant mute and zoom commands on switches.
- Ultralight coalesces wheel events into an earlier render request. Servo checks for new renderer windows and control sessions sooner.
- Extended the local cross-origin playback test with delayed controls, a second player, volume changes, periodic reloads and optional Windows audio metering.

## Previous release (0.3.2) — Navigation and tab recovery

- Tab close buttons, keyboard close and group close actions share one activation path for the surviving page, title and address.
- Servo preserves foreground visibility when replacing a lost renderer and processes navigation commands on its per-tab worker. History traversal waits for the destination before changing the displayed URL.
- Optional engines record web visits from page events. Removed the premature startup visit labeled Nexora Home.
- Added a Windows toolbar paint test and made incomplete engine benchmark results fail the benchmark command.

## Previous release (0.3.1) — Privacy and safer updates

- Private zoom stays in the tab. Regular browsing restores saved zoom by website origin.
- History writes and clearing run in order, with rollback on failed batches and confirmation after clearing.
- Memory pressure uses reversible WebView2 suspension. Ultralight checks for drafts and active players before discarding a page. Disabling automatic suspension also disables the idle view sweep.
- Setup stages files before closing only the matching Nexora installation. File replacement failures trigger rollback. Uninstall leaves unrelated files in place.

## Architecture review (0.3.0)

**Native Servo migration is deferred.** Option 2 and the media player in Option 1 still use separate `servoshell.exe` processes. Standard stays on WebView2. You can keep your current engine selection.

Open **Diagnostics** to review the migration checks. **Task manager** shows actual private memory and cumulative CPU time for individual Servo processes. Public renderer startup now stops if Nexora cannot create its profile directory. Private renderers request temporary storage.

| Native requirement | v0.3.0 decision |
| --- | --- |
| Compatibility | Unverified. The standalone probe uses generated pages and lacks native input routing. |
| Isolation | Unmet. The probe lacks separate private contexts and renderer crash containment. |
| Performance | Unverified. There is no comparable five-tab native result with a live player. |
| Playback | Unmet. The native probe has no GStreamer media backend. |

Desktop workloads and the screenshot prototype use servoshell. Their results cannot qualify native Servo. The [native experiment](experiments/servo-native/README.md) documents the build and retest procedure.

See the [full changelog](CHANGELOG.md) for earlier releases.

## Benchmarks

### Phase 3 local switch measurements

Five switches per engine per version in a Windows test build with five local tabs. Values are the slowest of five switches in milliseconds. The test uses a page paint signal. It does not measure startup or live-site latency.

| Version | Default | Option 1 | Option 2 |
| --- | ---: | ---: | ---: |
| 0.5.0 | 70 | 59 | 153 |
| 0.5.1 | 177 | 52 | 201 |
| 0.5.2 | 93 | 51 | 295 |
| 0.5.3 | 77 | 50 | 292 |
| 0.5.4 | 40 | 50 | 216 |
| 0.5.5 | 125 | 52 | 1512 |

The v0.5.5 Servo sample overlapped a build. Independent Servo repeats peaked at 229 and 374 ms. Treat these as small samples.

### Earlier measurements

**v0.1.12 Servo follow-up.** In one five-tab run during a release build, the 78-second idle period reduced child processes from five to three and total working set from 911 to 577 MiB. Private commit fell from 1,125 to 684 MiB. The edited draft survived. One switch exceeded 250 ms. These are before and after samples within one run.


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

### Keyboard access and interface refinements

- Use Ctrl+L or F6 to focus the address bar, Shift+Esc for Task manager and Ctrl+Shift+M for Media controls in browser chrome and Standard pages. Native menu commands remain available when a site or optional engine owns keyboard focus.
- Internal pages support reduced motion, stronger focus outlines and Windows contrast colors. The shortcut dialog keeps keyboard focus inside. Settings controls expose descriptions to assistive technology.


### Tab groups and workspaces

- Menu → Groups and workspaces assigns the active tab to a group, shows its label on the tab strip and lets you jump between members. Choose Ungroup active tab to remove the label.
- Save a group or all public website tabs in one of six workspace slots. Open a saved workspace alongside current tabs, loading pages as you select them. Snapshots store public addresses and workspace preferences. They exclude cookies, form contents and private pages. Delete saved workspaces independently of the session timeline.

### Recently closed tabs and windows

- Press Ctrl+Shift+T in browser chrome or WebView2 to reopen the latest public website tab. Menu → Recently closed lists up to 25 tabs for this session and five previous window snapshots for this profile.
- Restore a window as a set of tabs in the current window. Only HTTP(S) addresses are retained. Private pages, forms and page history are excluded. Clear the lists from the same menu.

### Website permissions

- In Standard, open Menu → Website permissions to review saved rules or change camera, microphone, location, notification, autoplay and clipboard access for the current site. Reset one rule or all rules for an origin.
- This manages WebView2 permission requests. Optional engines use their runtime policies. Private requests bypass saved Nexora grants.

### Per-site engine selection

- Use Menu → Website engine on a public HTTP(S) tab to remember a host and open it with the chosen engine. The main address bar applies saved choices to direct destinations. Clear a choice with Use browser default.
- A different engine opens a dedicated window with its own profile, cookies and session. Page links and redirects stay in their current engine. Private tabs bypass routing. Option 1 never routes to WebView2.

### Global media controls

- Open Menu → Media center to switch to a player, mute a tab, play, pause or seek ten seconds in either direction. Pause all targets non-private tabs.
- Playing tabs appear first. Other loaded pages remain selectable when the engine supplies no playback signal. Script controls reach accessible HTML audio and video. Cross-origin players may require their own controls.

### Performance profiles

- Choose Menu → Performance profile to change the idle timeout and warm-tab budget immediately. Balanced follows your configured timeout. Performance sets a 30-minute suspension timeout, Battery Saver uses two minutes and Streaming uses 15 minutes with extra protection for playback tabs.
- Memory pressure can shorten these limits. Switching profiles preserves your custom timeout.

### Browser task manager

- Open Menu → Task manager or press Shift+Esc. Search by title, site or status to inspect tabs in the current window. Private tabs appear only in their private window. Select a tab to switch, toggle mute or suspend eligible background work.
- Resource totals refresh automatically. Where a separate Servo process is available, the row shows its CPU and memory use. Shared resources are not divided among tabs.


| Address | What you can do |
| --- | --- |
| `nexora://home` | Search the web, open shortcuts and access bookmarks. |
| `nexora://settings` | Choose an engine, theme and search provider. Configure tab suspension, filtering and media preferences. |
| `nexora://diagnostics` | Inspect tab activity, navigation failures, Servo process IDs and private commit, adapter and available playback counters. |
| `nexora://downloads` | Manage public transfers in Standard. The other modes show saved history only. |
| `nexora://bookmarks` | Search and manage saved pages. |
| `nexora://history` | Find and remove previous visits. |

Drag tabs to reorder them. Right-click a tab to pin, duplicate, mute or close it. Standard keeps private downloads out of the public transfer list.

<details>
<summary>Keyboard shortcuts</summary>

| Shortcut | Action |
| --- | --- |
| `Ctrl+T` / `Ctrl+W` | Open / close a tab |
| `Ctrl+Shift+N` | Open a separate private window |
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

- **Private browsing.** Option 1 stops opening a new private view if its private session cannot be created. Public session and recovery records exclude private tabs. Save important work before closing a tab.
- **Playback.** Short iframe tests passed, but earlier extended Servo runs intermittently lost a seek event or a frame response. Codec support, protected streaming, fullscreen and hardware decoding vary by runtime, site and device. A requested GPU setting does not confirm which decoder is active.
- **Engine features.** Standard offers HTTP cache clearing without deleting cookies or site storage. The optional engines lack this control. URL and title updates in Servo can lag behind the page.

## Build from source

Use Windows x64, PowerShell, Git and a current stable Rust toolchain with Cargo. The [build script](build.ps1) expects Cargo under `%USERPROFILE%\.cargo\bin`. Node.js is needed for the standalone JavaScript checks.

```powershell
git clone https://github.com/aksh120/Nexora.git
Set-Location Nexora
git switch --detach v3.5.1
```

The repository excludes the runtime binaries. Before building, supply the WebView2 loader and the runtime folders for the modes you plan to use. A matching v3.5.1 installation contains these files. Keep the DLLs and resource subfolders together.

| Project path | Required for |
| --- | --- |
| `assets/dll/x64/WebView2Loader.dll` | WebView2 loader copied by the Windows build |
| `runtimes/ultralight/bin/Ultralight.dll` and the rest of the Ultralight bundle | Option 1 |
| `runtimes/servo/servo/servoshell.exe` and its supporting files | Options 1 and 2 |

```powershell
.\build.ps1 -Release
.\target\release\Nexora.exe
```

To package both optional engines, close the browser and run `.\build_installer.ps1 -SkipAppBuild` after the release build. The script stamps the icon and version resources and writes `dist/Nexora-Setup-v0.9.9.exe`.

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
| **Phases 2 and 3** | Interface and media builds through 0.8.5 are available as prereleases. |
| **Phase 4** | Privacy and browsing tools through v0.9.9. |
| **Phase 5** | Stable v1.6.2 and previews through v3.5.1. |
| **Native Servo** | Reassess when one native candidate passes all four checks above. |

## License

Nexora is licensed under the [MIT License](LICENSE). Bundled third-party runtimes have their own licenses.
