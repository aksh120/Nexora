# v1.9 privacy and stability review

This source review covers public tab isolation, profile policy, cookie metadata, engine handoff and release selection. Desktop testing is scheduled for Phase 6.

- Shields excludes private windows. Temporary exceptions are scoped to a window. Cookie inspection requests metadata in Standard and requires confirmation for individual deletion.
- Automatic routing skips query strings, fragments, credential-bearing URLs, common authentication paths and long path components. No heuristic identifies every sensitive URL. Keep automatic routing off for sensitive origins.
- The password generator does not save its output. Runtime credentials remain outside the browser's own data export. Windows Hello and passkey behavior depend on the provider.
- Stable update detection skips drafts and previews. SHA-256 comes from the release service. Independent publisher verification, delta updates and rollback remain open.
- Protection limits include opt-in tracking URL cleanup, packaged filter updates and engine-specific filtering. Avoid assuming all websites, consent prompts or fingerprinting methods are covered.

Before promotion check deleted windows during modal actions, concurrent private and regular profiles, account state after cookie changes, permission revocation, update interruptions and all rendering modes.
