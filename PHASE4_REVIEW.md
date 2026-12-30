# Phase 4 source review · v0.9.9

Scope covers the v0.9 series, the native Windows shell and shared page controls. This is a source review only. No tests, security certification or benchmark results are claimed.

## Accessibility

- Reader now exposes a visible keyboard focus indicator and restores focus after closing. Annotations return focus to the previous control. Downloads announces changes in filtered counts without repeating unchanged values.
- The Shields menu groups site protection, reading and engine preferences. Screen reader labels, keyboard-only operation, high contrast and 200% scaling remain unverified on Windows. Annotations require selectable page text.

## Privacy and security

- The settings command handler checks the owning tab before applying settings and checks the sender for Standard. The unused generic file-opening message has been removed. Standard download metadata retains an origin instead of a full request URL.
- Container restarts preserve their launch context. Temporary directories are isolated by session, with deletion attempted at shutdown and again at next use. Locked files can remain on disk. This is not secure erasure.
- HTTPS-only currently blocks top-level HTTP in Standard. Encrypted DNS is requested through runtime switches. Effective DNS routing has not been measured. Nexora grant expiry does not revoke active streams or independent OS permissions.
- Reading view and highlights use page DOM. Treat comments as visible to that page. Translation discloses the HTTPS host and path to the selected service after confirmation. Avoid sensitive paths.
- Optional engines have separate request and permission paths. Do not assume WebView2 filtering or DNS preferences apply there.

## Stability and final validation

- Reapply website zoom preferences when Standard restores its per-origin zoom. Guard private address handling during shutdown and stop restart if the new process cannot launch.
- Exercise clean install, upgrade and uninstall, container isolation after crashes, settings persistence, grant expiry and redirects. Check keyboard navigation, interrupted transfers, inactive tabs, site changes and playback on all three engines. Confirm that the optional WebView2-free mode stays independent.
- Test concurrent windows and engine handoffs, including saved preferences and edits during navigation. Check the page tools on sites with restrictive content policies. Confirm transfer actions and speaker controls with real devices. These checks are deferred.
