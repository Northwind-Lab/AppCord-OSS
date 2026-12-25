# AppCord Local Web Remote — implementation contract

Design and regression requirements for the optional local web remote. This is not proof of implementation or test results; consult the source and release checklist.

## Product goal

Allow the Windows PC already running AppCord to expose a small local web control surface for the same running AppCord state.

Remote access uses the user's own Tailscale network. AppCord must not introduce:
- an AppCord-hosted cloud relay
- a hosted account/control backend
- router port-forwarding requirements
- a default public or broad-LAN listener

## V1 API

Required:
- `GET /api/v1/status`
- `POST /api/v1/pause`
- `POST /api/v1/mode`
- `PUT /api/v1/custom-presence`
- `GET /healthz`

Preset quick switching (shared desktop presets only):
- Authenticated `GET /api/v1/status` includes `presetNames` (names only).
- `POST /api/v1/presets/apply` accepts `{"name":"saved preset"}`, uses the same validated/persisted service as desktop Use, switches to Custom mode and resumes publication.
- No remote preset creation, editing, deletion or separate storage. Existing host, session and same-origin guards apply.

The HTTP layer must call the same application service/state transitions used by the Tauri desktop UI.

Do not create parallel presence rules or directly mutate configuration behind the running application.

## Web UI

The first mobile-friendly UI should show:
- Discord connected state
- whether activity is currently published
- Automatic / Custom mode
- paused/running state
- current public activity
- current Custom Presence
- Automatic / Custom switch
- Pause / Resume
- Custom Presence editor + apply
- Saved desktop presets, one-tap Use, empty state
- local-only vs Tailscale-remote state
- the actual current access URL

Do not add analytics, history, cloud login, or unrelated administration in V1.

## Listener policy

Default:
- feature off
- when enabled locally, bind only `127.0.0.1:<port>`
- suggested initial port: `37421`

Remote mode:
- explicit opt-in
- bind specifically to the selected Tailscale interface/address
- never silently fall back to `0.0.0.0`, Wi-Fi/Ethernet-wide binding, or public exposure
- if Tailscale disappears, close remote exposure or fall back safely to loopback-only
- no router port forwarding

## Authentication/browser security

Remote mode should use local pairing/session authentication.

Required properties:
- high-entropy local secret
- short PIN or one-time pairing token only for pairing
- opaque browser session after pairing
- no token/secret in URL query parameters
- no secret material in normal logs
- protected reads/writes require valid remote session
- no wildcard CORS
- accept only the local AppCord UI origin
- reject cross-origin state-changing requests
- bounded body/request sizes
- bounded pairing/auth retry behavior

If cookies are used, prefer `HttpOnly` and `SameSite=Strict` scoped to the AppCord origin.

## Shared application service layer

Refactor only as much as necessary so both Tauri IPC and HTTP handlers share the same internal behavior for:
- snapshot/status
- pause/resume
- presence mode
- custom-presence validation/persistence

The existing Automatic, Custom, privacy, timeout, pause, and Discord publication semantics remain authoritative.

## Implementation phases

### Phase A — shared service + disabled server

- factor shared state mutations out of Tauri command wrappers
- add off-by-default server lifecycle
- implement status/pause/mode/custom endpoints
- add unit/integration coverage

### Phase B — loopback web UI

- mobile-friendly control page
- loopback-only behavior
- API/UI integration tests

### Phase C — Tailscale + auth

- native Tailscale-address/interface selection where practical
- strict bind policy
- pairing/session auth
- CORS/origin/request hardening
- network/security tests

### Phase D — live Windows validation

On an isolated test account, with the maintainer's authorization:
- real loopback access
- available Tailscale path
- pause/resume reconciles with the same running AppCord instance
- Custom Presence reconciles with the same running AppCord instance
- listener shutdown/rebind behaves correctly

## Automated acceptance

Must prove:
1. no listener when disabled
2. loopback-only local mode
3. no broad-network fallback
4. safe closure/fallback on Tailscale loss
5. API status derives from desktop state
6. pause parity
7. mode parity
8. custom validation parity
9. invalid payload causes no mutation
10. remote auth enforcement
11. CORS/origin protection
12. settings persistence
13. clean shutdown/restart
14. no new private window-title/document/browser-URL inspection
15. existing AppCord Rust/Tauri/frontend tests remain green



