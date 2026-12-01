# Device-code connections implementation plan

Goal: pair running HarnessKit apps over Tailscale without SSH credentials, discover environments automatically, and preserve exclusions.

Architecture: a versioned native peer API on the device's Tailscale IPv4 address, port 47831. Discovery uses Tailscale's local peer list. Explicit single-use codes authorize a mutual device relationship; persistent outgoing tokens use the existing OS credential vault, incoming tokens are stored only as hashes. No public relay, wildcard listener, or remote Python requirement for native environments.

Decisions: generate a five-minute code on one app, select the automatically discovered device on the other and enter its code. Pairing starts discovery and existing synchronization policies. Local and host-owned WSL environments are shared; SSH/peer connections are not relayed. Settings can exclude each environment and revoke each pairing. File operations remain limited to locally configured agent/project components, with existing stale-write and history protection. Offline inventories remain cached and are not interpreted as deletion. No usernames, passwords, codes or tokens in source/logs.

Execution: direct implementation, no additional agents or iterative review. One relevant validation pass, at most one correction/retry, per user instructions.

- [x] Add peer lifecycle, discovery, pairing/expiry/rate limits, vault tokens and revocation; bounded requests and protocol checks.
- [x] Integrate peer transport, scoped native filesystem operations and automatic registry reconciliation preserving environment exclusions.
- [x] Add device connection panel with automatic discovery, code generation/entry, clear progress/errors, paired-device removal and environment exclusion controls.
- [x] Validate pairing and path authorization, exclusions/reconnect and UI flow with focused tests and production build; commit and push.
- [x] Rebuild Windows/macOS portable snapshots, update Desktop launch targets and report revision/build results.

Scanning progress UX remains a separate backlog task.
