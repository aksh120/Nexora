# Windows release validation

The desktop checks use isolated test profiles, local HTTP fixtures and the bundled engines on Windows x64. A failure blocks publishing that build. They do not certify every website, every graphics driver or live DRM services.

For every 1.x release, run the regular Rust tests, the JavaScript media and idle checks, and three desktop cases in each mode. These cover local navigation, scroll restoration, media play and seek, 100 visible tab switches with screen markers, and saving settings from the page. Run each ignored desktop case in its own process. See scripts/engine_matrix.ps1 for the workload and iframe runner. Use the engine names standard, ultralight and servo with NEXORA_TEST_ENGINE.

The 1.0.0 and 1.6.0 passes also cover onboarding, search, bookmarks, settings counts, filtering, player selection and repeated iframe controls in all three modes. Additional cases cover Standard navigation, cache clearing, downloads and popups, Option 1 media handoff, and the optional engine recovery suite.

During pre-release work on 0.9.9, the Servo visibility check sometimes read the host background even when the title changed. A fresh run passed. The release retains a pixel assertion rather than treating title changes as evidence of presentation. Startup now rechecks window attachment after the control session starts. Intermittent failures on other desktops remain possible.

Installers are extracted into isolated directories without registration or shortcuts and compared with the packaged browser. These checks do not alter the default installation or validate an in-place upgrade.

## Phase 5 feature coverage

- Profiles have path validation checks. The desktop scenarios use isolated test directories. They do not simulate every combination of simultaneous profile and Guest windows.
- Standard checks password and form settings and clears data in an isolated profile. It installs a temporary Manifest V3 fixture, verifies it appears, disables and enables it, removes it and checks that it disappears. These checks do not use real accounts or third-party extensions.
- The workload in each rendering mode injects a reading add-on and checks its stylesheet in the page. Parser tests cover mismatched origins and invalid manifest content.
- Local folder sync tests cover bookmark and reading-list merging, a wrong key and tampering. They do not cover concurrent writes from cloud providers.
- Engine rule tests cover origin normalization, query and fragment exclusion, isolation and prohibited routes. They do not verify every cross-process handoff on a live site.

## Phase 6 prereleases

The v3.x release process runs the regular Rust suite and JavaScript media and idle checks, one local workload and a 30-second iframe run per mode, plus individual desktop checks for tab visibility, settings, search, filters, bookmarks, onboarding, player controls, handoff and recovery. The visibility test observes the screen through 100 switches and requires an unobstructed interactive desktop. The installer comparison uses a fresh folder without shortcuts or registration. The public updater smoke check downloads the stable setup without installing it.

The fixture exercises simulated media objects in addition to local video playback. Ultralight uses the Servo handoff for the player panel. A pass does not certify live streaming providers, DRM, Windows startup integration, microphone or notification grants, metered networks, the appearance on every display or the behavior of third-party extensions. Previews stay out of the stable channel.
