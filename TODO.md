# Next session: environment management

Requested 2026-12-01. Plan these changes next session; this list does not authorize changing existing connection or pause settings during handoff.

- Reorganize environment settings: group discovery and new-environment setup. Keep “Connect HarnessKit devices” as a self-contained section inside the new-environment area.
- Reconcile duplicate environments left by the migration from SSH to Tailscale device connections, especially on macOS. Preserve tracked skills, identity metadata, project associations, and user settings when consolidating connections.
- Provide an explicit disconnect action for an existing connection, with clear effects on pairing, cached inventory, and synchronization.
- Investigate repeated macOS Keychain prompts for SSH keys after each new build; retain appropriate authorization where supported. Do not access SSH keys or prompt for Keychain when no current SSH environment connection requires them. Distinguish SSH credentials from device-pairing credentials.
- Show Ubuntu’s paused state in environment management and keep it consistent with extension icons and parent status labels.
- Separate intentional pause from connectivity failures: sleeping/offline device, Tailscale stopped or disconnected, HarnessKit not running, local listener/address bind failure, port conflict, authentication failure, and other transport errors. Report only diagnoses supported by evidence; use an unknown/unreachable state otherwise.
- Improve the “Cannot listen on the Tailscale address” error: distinguish local bind/port 47831 problems from remote connectivity and WSL networking constraints. Do not label those failures “paused.”
- Main sidebar “New project”: first choose an existing environment, default to the current host environment, then navigate directly to that environment’s new-project section.

## Handoff context

- Latest delivered Windows and Mac portable revision: a8d5854. Both Desktop apps relaunched.
- Skill identities/source URLs exchange between unpaused paired devices when name and content match. End-to-end propagation has not been independently verified.
- Ubuntu was explicitly paused in the Windows registry; preserve that setting unless the user resumes it.
- Mac build requests briefly failed with provider service HTTP 400 after a Codex update; restarting T3 allowed the native Mac build to complete.
- Existing discovery UI edits were pending alongside this work; keep them distinct from the larger redesign above.
- Follow the user's execution limits: minimal agents, direct scoped changes, one relevant validation pass, at most one correction/rerun, no iterative review.
