# Implementation progress — 2026-11-24

The approved multi-environment implementation is present on `feat/multi-environment-skills`. It has not been deployed or pushed.

Implemented:
- Persistent environment inventory and coordinator, local/SSH/WSL transports, background synchronization while HarnessKit runs, host-driven/bidirectional policies, machine/environment/provider pauses and explicit project mappings.
- Full-folder snapshots, revisions, originals/variants, stale-write checks, recoverable writes, provenance-aware identity, offline install queues and cancellation, registry export/restore and revision pruning.
- Environment icons and separate Sync status, intentional exclusion rows, combined collapsed settings tree, editable paths, Marketplace targeting and Notifications resolution/removal flows.
- Shared editable linked comparisons with named environments, paths, revisions and hunk transfers; directory matrix across multiple environments; Agents config/instruction comparisons.
- Original application metadata and agent icons retained. Native tracked skill actions route through coordinator stale-content checks.

Cleanup: retired skill solution source and installed ai-tooling-manager were archived at `/home/example-user/.local/share/harnesskit-retired/2026-11-24-skill-solution/`. Legacy session data and unrelated skills were retained.

Final review: one independent reviewer identified five important issues: imported member path validation, local custom-path/provider reconciliation, environment-filtered action scope, native action bypass of coordinator, and dirty comparison panes resetting on catalog updates. All five were fixed with regression tests.

Verification:
- Frontend: 52 files, 390 tests passed (`/tmp/hk-final-frontend-after-review.log`).
- Rust core/web: 878 tests passed; one live SSH test excluded from the normal suite (`/tmp/hk-final-rust-clean.log`). A clean system PATH was needed for existing missing-command tests under WSL.
- Production TypeScript/Vite build passed (`/tmp/hk-final-build.log`). Vite reports a large-bundle advisory.
- MacBook Air: actual Rust `ssh_round_trip_and_stale_write` test passed as `example-user`, including binary folder round trip and stale-write rejection. Temporary fixture removed, authenticated multiplex session closed and password file deleted. No installed skills were changed.

Operational limits:
- SSH requires Python 3, a trusted host and usable key/authenticated session. The temporary Mac password session used for testing is not persistent application enrollment.
- Automatic synchronization requires the HarnessKit process to remain running. Stopped WSL distributions require explicit start.
- Automatic synchronization is skills-only; config/instruction comparisons use explicit saves.
- Full desktop packaging/build was not validated in this Linux environment; core/web and frontend were verified.
- Revision pruning retains current/baseline revisions; recovery backup files are retained separately.

## Connection discovery follow-up

- Windows profile discovery from WSL reads Windows HarnessKit custom provider paths/enabled settings without writing the Windows database. Windows is registered paused and grouped under the same physical host as WSL.
- Windows-side WSL discovery registers installed distributions, probes only running distributions, keeps new environments paused, and preserves existing pause choices. Native Windows runtime execution still needs validation on Windows; registration logic is covered by tests.
- Local path inputs resolve drive-letter and WSL mounted-drive aliases; Windows WSL UNC spelling is normalized. SSH paths stay in their remote namespace. WSL drive conversion uses wslpath for local Windows paths, including configured drive mounts. Native Windows /mnt/<drive> input assumes the standard WSL mount spelling.
- WSL/SSH probes read custom provider paths from their own HarnessKit settings and include Codex shared skills. Separate connections remain scoped by environment; this does not share the Windows and WSL HarnessKit databases or make two simultaneous coordinators a single process.
- Contextual connection help is an interactive throwaway prototype at mockups/connection-setup-prototype.html, pending interaction approval. It demonstrates new-connection, discovery and unavailable-warning entry points, with stronger blue guide framing, ordered step cards, amber current actions and contextual key setup. Production help controls are not yet changed.
- Core/web full suite passed (884 tests); subsequent affected environment suite passed (37 tests, one live SSH test ignored). Prototype DOM checks cover all five connection types, discovery, warnings, retry and close. CLI rebuild passed.

## Contextual help integrated — 2026-11-24

Approved interactive guide is now implemented in production. New connections show compact type-specific guidance with expandable ordered steps; discovery reuses selected addresses and distinguishes network presence from SSH access. Existing environment, inventory and notification warnings expose the same targeted troubleshooting guide. Failed forms retain their values. Existing SSH aliases/authentication can supply user and port when overrides are blank. Host identity verification and BatchMode remain enforced. New SSH/WSL/mounted connections stay paused until reviewed; connections with no detected providers can be added and explicitly mapped afterward.

Validation: 395 frontend tests passed, full core/web suites passed (885 tests, one live SSH test excluded); an additional mounted-connection paused-default regression passed. Changed UI files pass Biome; TypeScript/Vite and CLI builds passed. Review server restarted on 127.0.0.1:7070. Native Windows runtime validation remains outstanding; no new live Mac authentication was claimed or configured.

## Next work — 2026-12-01

- Improve scanning and synchronization progress UX: clearly show when HarnessKit is reading the filesystem or checking synchronization, with environment-level progress and per-file pending/checking/completed/error states. Keep available controls responsive, distinguish ongoing work from a stalled operation, and preserve usable results while scans continue.
- For every change ready for user testing, rebuild the Windows and macOS portable apps, update Desktop launch targets, and report the packaged revision or any build failure.
- Add direct HarnessKit-to-HarnessKit environment connections over Tailscale. Discover running installations, explicitly approve/pair devices, and exchange inventories and sync operations through the app instead of SSH. Pairing UX: generate a short-lived, single-use device code on one instance and enter it on the other. Exchange persistent device credentials after pairing; expire the code, limit guesses, and allow revocation. No remote Python installation or OS username/password should be required. Include revocation, scoped access, offline/reconnect behavior, and version compatibility. Discovery alone must not authorize file access. This is backlog work, not implemented yet.
- Continue improving the diff editor toward the agreed IntelliJ-style two/three-way experience. This pass adds live transfer controls for edits in previously matching blocks and removes identical blocks from change navigation; broader editor work remains.
- Verify live multi-machine scanning after moving background skill and managed-file observations outside the registry lock. Stale scan results are discarded when concurrent settings changes occur.
- Produce portable Tauri snapshot packages for Windows and macOS, with bundled UI/backend and upstream automatic updates disabled. Native platform builds are required.

Validation for this pass: 23 focused frontend tests and the frontend production build passed. Environment suite passed 83 tests with one live test ignored after updating three tests for the previously approved explicit-refresh and agent-home tracking behavior. Native package builds pending.

## Native portable packages delivered — 2026-12-01

Source snapshot: `dc1c8f97b3864b270e0692d3fc41e64f04e7fa5d`.

- macOS arm64 package built successfully; the .app was copied to the Mac Desktop and its ZIP to Downloads. Ad-hoc signed, not Developer ID signed or notarized.
- Windows x64 package built successfully; portable folder and ZIP were copied to Downloads and a Desktop shortcut points to the packaged executable. Installed native MSVC Build Tools/Windows SDK, Rust, Node/npm, NASM and the official Tauri CLI. Rust crashed with STATUS_ACCESS_VIOLATION during the default optimized build; the single retry succeeded with `CARGO_BUILD_JOBS=2` and `CARGO_PROFILE_RELEASE_LTO=false`.
- Native package builds passed. No extra UI launch or verification pass was performed. Portable builds retain existing per-user app settings, contain no copied credentials, and disable upstream automatic updates.

## Device-code connections — 2026-12-01

Implemented native HarnessKit peer connections bound to the Tailscale IPv4 interface on TCP 47831. Running compatible apps are discovered automatically. Five-minute, single-use device codes (five failed attempts maximum) establish mutual tokens; outgoing credentials use the OS vault/WSL DPAPI and only incoming token hashes are persisted. Pairings can be revoked. Native and host-owned WSL environments are discovered automatically, with persistent per-environment exclusions; SSH and other peer inventories are never relayed. Requests are restricted to locally configured agent/project components and reuse existing stale-write checks and backups. Network outages preserve cached inventory. Existing sync policy/conflict decisions continue to apply.

Environment settings now include code generation/entry, detected devices, pairing progress/errors, revocation confirmation, environment inclusion and contextual setup instructions. New project locations must be configured on the device that owns them. Tailscale and the app must remain running; access rules/firewalls must allow TCP 47831. WSL must use its own Tailscale interface or the Windows native app. No remote Python requirement for native environments; host-owned WSL retains its existing transport prerequisites.

Validation: 91 environment tests passed, one live SSH test ignored; 15 focused UI tests passed; production TypeScript/Vite build passed. Live native cross-device pairing remains to be tested in the delivered builds. Native Windows/macOS packaging follows this commit. Scanning-progress UX remains backlog.

Portable delivery: Windows x64 and macOS ARM64 builds both passed for source revision `7989402913f246cb4dceeca0158ad615e0b29d25`. The new `HarnessKit-7989402` Desktop shortcut/app and matching Downloads ZIPs are delivered on each machine. No app launch or live pairing performed. macOS uses an ad-hoc signature, without Developer ID notarization.

## Portable build delivery convention

For future Windows and macOS portable builds, store the packaged executable/app and ZIP under a project-level `build/` folder on each native machine. Keep only the latest HarnessKit launcher/app on that machine's Desktop, updating it after a successful build. Preserve older build artifacts under `build/`, not as accumulating Desktop entries. This supersedes the previous Downloads delivery convention. Do not relocate existing builds solely for this instruction; apply it to future deliveries.
