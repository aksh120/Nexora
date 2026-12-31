# Preview coverage for v1.7.0 through v3.5.0

These builds are GitHub prereleases. Use v3.0.0 or newer for the media panel. A duplicate JavaScript declaration can prevent it from opening in v1.7.6 through v2.6.0.

| Phase | Available in these previews | Limits and follow-up work |
| --- | --- | --- |
| 2 · Media | Floating playback, embedded player controls, media shortcuts and optional playback preferences | Native picture-in-picture depends on the engine. The fallback floats the browser window. Some timing and decoder information is estimated. Automatic resume varies by site. |
| 3 · Performance | Memory policies, activity protection, task trends, cache and power controls | No comprehensive GPU accounting or guarantee of speed improvements on a particular computer. |
| 4 · Privacy | Shields controls, bundled filters, permissions, password generation and preview updates | See [Phase 4 coverage](PHASE4_19.md). No automatic filter subscription updates, installer publisher signing, delta updates or automatic rollback. |
| 5 · Everyday browsing | Appearance, onboarding, sidebar, workspaces, split layouts, commands, encrypted shared-folder exchange and bookmark import | Sync covers tabs, pins, bookmarks and the reading list. Key transfer is manual. Migration covers Chromium bookmarks. |
| 6 · Advanced tools | Engine suggestions, website windows, session snapshots, network timings, toolbar gestures and local AI | Website notifications and icons depend on runtime support. Resource timings depend on page APIs. Gestures start on the toolbar. AI requires a local Ollama model, explicit consent and Standard for page text. PDF support is for selectable excerpts. |

## Verification

Testing was deferred for v1.7.1 through v2.6.0. The Phase 6 checks include the Rust suite, JavaScript media and idle checks, an updater smoke check and 37 desktop cases across Standard, Ultralight and Servo. Setup verification extracts to a disposable directory and compares the executable to the packaged build.

The suite uses local fixtures. Some display, Servo playback, settings and recovery checks have needed retries. These checks do not certify every streaming site, audible speaker output, every installed shortcut, real model inference, or all combinations of settings and extensions. Keep a separate copy of important profile data before preview testing.
