use super::{
    apply_custom_preset_service, save_custom_presence_service, set_paused_service,
    set_presence_mode_service, snapshot_service, AppState,
};
use appcord::config::{CustomPresence, PresenceMode, WebRemoteSettings};
use if_addrs::get_if_addrs;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const MAX_REQUEST_BODY_BYTES: u64 = 64 * 1024;
const SERVER_POLL_INTERVAL: Duration = Duration::from_millis(100);
#[cfg(not(test))]
const NETWORK_RECHECK_INTERVAL: Duration = Duration::from_secs(2);
#[cfg(test)]
const NETWORK_RECHECK_INTERVAL: Duration = Duration::from_millis(100);
const AUTH_FAILURE_WINDOW: Duration = Duration::from_secs(60);
const MAX_AUTH_FAILURES: usize = 5;
const WEB_REMOTE_HTML: &str = include_str!("web_remote.html");
const SESSION_COOKIE: &str = "appcord_session";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteStatus {
    version: &'static str,
    connected: bool,
    published: bool,
    mode: PresenceMode,
    paused: bool,
    current_name: Option<String>,
    current_detail: String,
    custom_presence: CustomPresence,
    preset_names: Vec<String>,
    server: RemoteServerStatus,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteServerStatus {
    access: &'static str,
    url: String,
}

#[derive(Debug, Deserialize)]
struct PauseRequest {
    paused: bool,
}

#[derive(Debug, Deserialize)]
struct ModeRequest {
    mode: PresenceMode,
}

#[derive(Debug, Deserialize)]
struct ApplyPresetRequest {
    name: String,
}

#[derive(Debug, Serialize)]
struct ApplyPresetResponse {
    applied: bool,
}

#[derive(Debug, Deserialize)]
struct PairRequest {
    code: String,
}

#[derive(Debug, Serialize)]
struct PairResponse {
    paired: bool,
}

trait NetworkProvider: Send + Sync {
    fn tailscale_addresses(&self) -> Result<Vec<IpAddr>, String>;
    fn lan_addresses(&self) -> Result<Vec<IpAddr>, String>;
}

struct SystemNetworkProvider;

impl NetworkProvider for SystemNetworkProvider {
    fn tailscale_addresses(&self) -> Result<Vec<IpAddr>, String> {
        get_if_addrs()
            .map_err(|error| format!("Could not enumerate network interfaces: {error}"))
            .map(|interfaces| {
                interfaces
                    .into_iter()
                    .filter(|interface| interface.name.to_ascii_lowercase().contains("tailscale"))
                    .map(|interface| interface.ip())
                    .filter(|address| is_tailnet_address(*address))
                    .collect()
            })
    }

    fn lan_addresses(&self) -> Result<Vec<IpAddr>, String> {
        get_if_addrs()
            .map_err(|error| format!("Could not enumerate network interfaces: {error}"))
            .map(|interfaces| {
                interfaces
                    .into_iter()
                    .filter(|interface| is_physical_lan_interface(&interface.name))
                    .map(|interface| interface.ip())
                    .filter(|address| is_private_lan_address(*address))
                    .collect()
            })
    }
}

struct AuthState {
    pairing_code: String,
    sessions: HashSet<String>,
    failed_attempts: VecDeque<Instant>,
}

impl AuthState {
    fn new() -> Result<Self, String> {
        Ok(Self {
            pairing_code: new_pairing_code()?,
            sessions: HashSet::new(),
            failed_attempts: VecDeque::new(),
        })
    }

    fn pair(&mut self, code: &str) -> Result<String, PairError> {
        let now = Instant::now();
        while self
            .failed_attempts
            .front()
            .is_some_and(|attempt| now.duration_since(*attempt) >= AUTH_FAILURE_WINDOW)
        {
            self.failed_attempts.pop_front();
        }
        if self.failed_attempts.len() >= MAX_AUTH_FAILURES {
            return Err(PairError::RateLimited);
        }
        if !constant_time_eq(code.as_bytes(), self.pairing_code.as_bytes()) {
            self.failed_attempts.push_back(now);
            return Err(PairError::InvalidCode);
        }

        let token = random_hex(32).map_err(PairError::Internal)?;
        self.sessions.insert(token.clone());
        self.failed_attempts.clear();
        self.pairing_code = new_pairing_code().map_err(PairError::Internal)?;
        Ok(token)
    }
}

enum PairError {
    InvalidCode,
    RateLimited,
    Internal(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemoteAccess {
    Loopback,
    Lan,
    Tailscale,
}

impl RemoteAccess {
    fn requires_auth(self) -> bool {
        self != Self::Loopback
    }

    fn status_label(self) -> &'static str {
        match self {
            Self::Loopback => "local_only",
            Self::Lan => "lan_remote",
            Self::Tailscale => "tailscale_remote",
        }
    }

    fn addresses(self, network: &dyn NetworkProvider) -> Result<Vec<IpAddr>, String> {
        match self {
            Self::Loopback => Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]),
            Self::Lan => network.lan_addresses(),
            Self::Tailscale => network.tailscale_addresses(),
        }
    }
}

pub(crate) struct WebRemoteControl {
    running: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
    local_addr: Arc<Mutex<Option<SocketAddr>>>,
    auth: Arc<Mutex<Option<AuthState>>>,
    last_error: Arc<Mutex<Option<String>>>,
    network: Arc<dyn NetworkProvider>,
}

impl Default for WebRemoteControl {
    fn default() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: Mutex::new(None),
            local_addr: Arc::new(Mutex::new(None)),
            auth: Arc::new(Mutex::new(None)),
            last_error: Arc::new(Mutex::new(None)),
            network: Arc::new(SystemNetworkProvider),
        }
    }
}

impl WebRemoteControl {
    pub(crate) fn start_if_enabled(
        &self,
        settings: &WebRemoteSettings,
        state: AppState,
    ) -> Result<bool, String> {
        let result = self.try_start_if_enabled(settings, state);
        if let Ok(mut last_error) = self.last_error.lock() {
            *last_error = result.as_ref().err().cloned();
        }
        result
    }

    fn try_start_if_enabled(
        &self,
        settings: &WebRemoteSettings,
        state: AppState,
    ) -> Result<bool, String> {
        if !settings.enabled {
            return Ok(false);
        }
        if settings.port == 0 {
            return Err("Local Web Remote port must be between 1 and 65535".to_owned());
        }
        if settings.remote_mode_enabled && settings.lan_mode_enabled {
            return Err("Choose either LAN or Tailscale access, not both".to_owned());
        }
        if (settings.remote_mode_enabled || settings.lan_mode_enabled) && !settings.auth_enabled {
            return Err("LAN and Tailscale access require session authentication".to_owned());
        }

        let (listen_addr, access) = resolve_listen_addr(settings, self.network.as_ref())?;
        self.start_on_addr(listen_addr, access, state)
    }

    fn start_on_addr(
        &self,
        listen_addr: SocketAddr,
        access: RemoteAccess,
        state: AppState,
    ) -> Result<bool, String> {
        let server = Server::http(listen_addr).map_err(|error| {
            format!("Could not bind Local Web Remote to {listen_addr}: {error}")
        })?;

        let mut thread_slot = self.thread.lock().map_err(|error| error.to_string())?;
        if thread_slot.is_some() {
            return Err("Local Web Remote is already running".to_owned());
        }

        let auth_state = if access.requires_auth() {
            Some(AuthState::new()?)
        } else {
            None
        };
        *self.auth.lock().map_err(|error| error.to_string())? = auth_state;

        self.running.store(true, Ordering::Release);
        *self.local_addr.lock().map_err(|error| error.to_string())? = Some(listen_addr);
        let running = Arc::clone(&self.running);
        let local_addr = Arc::clone(&self.local_addr);
        let auth = Arc::clone(&self.auth);
        let network = Arc::clone(&self.network);
        *thread_slot = Some(thread::spawn(move || {
            serve_loop(
                server,
                listen_addr,
                access,
                state,
                running,
                local_addr,
                auth,
                network,
            );
        }));
        Ok(true)
    }

    pub(crate) fn stop(&self) {
        self.running.store(false, Ordering::Release);
        if let Ok(mut thread_slot) = self.thread.lock() {
            if let Some(handle) = thread_slot.take() {
                let _ = handle.join();
            }
        }
        if let Ok(mut local_addr) = self.local_addr.lock() {
            *local_addr = None;
        }
        if let Ok(mut auth) = self.auth.lock() {
            *auth = None;
        }
    }

    pub(crate) fn local_addr(&self) -> Option<SocketAddr> {
        self.local_addr.lock().ok().and_then(|addr| *addr)
    }

    pub(crate) fn pairing_code(&self) -> Option<String> {
        self.auth
            .lock()
            .ok()
            .and_then(|auth| auth.as_ref().map(|state| state.pairing_code.clone()))
    }

    pub(crate) fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|error| error.clone())
    }

    pub(crate) fn reconfigure(
        &self,
        previous: &WebRemoteSettings,
        next: &WebRemoteSettings,
        state: AppState,
    ) -> Result<(), String> {
        if previous == next && (!next.enabled || self.local_addr().is_some()) {
            return Ok(());
        }

        self.stop();
        if let Err(error) = self.start_if_enabled(next, state.clone()) {
            let rollback_error = self.start_if_enabled(previous, state).err();
            return Err(match rollback_error {
                Some(rollback) => {
                    format!("{error}. Previous listener also failed to restart: {rollback}")
                }
                None => error,
            });
        }
        Ok(())
    }
}

impl Drop for WebRemoteControl {
    fn drop(&mut self) {
        self.stop();
    }
}

fn loopback_addr(port: u16) -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
}

fn resolve_listen_addr(
    settings: &WebRemoteSettings,
    network: &dyn NetworkProvider,
) -> Result<(SocketAddr, RemoteAccess), String> {
    if settings.remote_mode_enabled && settings.lan_mode_enabled {
        return Err("Choose either LAN or Tailscale access, not both".to_owned());
    }
    if settings.lan_mode_enabled {
        let addresses = network.lan_addresses()?;
        let selected = select_configured_or_single_address(
            &addresses,
            settings.selected_lan_address.as_deref(),
            "LAN",
            is_private_lan_address,
        )?;
        return Ok((SocketAddr::new(selected, settings.port), RemoteAccess::Lan));
    }
    if !settings.remote_mode_enabled {
        return Ok((loopback_addr(settings.port), RemoteAccess::Loopback));
    }

    let addresses = network.tailscale_addresses()?;
    let selected = match settings.selected_tailscale_address.as_deref() {
        Some(configured) => select_configured_or_single_address(
            &addresses,
            Some(configured),
            "Tailscale",
            is_tailnet_address,
        )?,
        None => select_tailscale_address(&addresses)?,
    };
    Ok((
        SocketAddr::new(selected, settings.port),
        RemoteAccess::Tailscale,
    ))
}

fn select_configured_or_single_address(
    addresses: &[IpAddr],
    configured: Option<&str>,
    label: &str,
    is_allowed: fn(IpAddr) -> bool,
) -> Result<IpAddr, String> {
    if let Some(configured) = configured {
        let configured = configured
            .parse::<IpAddr>()
            .map_err(|_| format!("The selected {label} address is invalid"))?;
        if !is_allowed(configured) || !addresses.contains(&configured) {
            return Err(format!(
                "The selected {label} address is not present on a safe {label} interface"
            ));
        }
        return Ok(configured);
    }
    match addresses {
        [address] => Ok(*address),
        [] => Err(format!("No safe {label} interface address was detected")),
        _ => Err(format!(
            "Multiple safe {label} addresses were detected; select one explicitly"
        )),
    }
}

fn select_tailscale_address(addresses: &[IpAddr]) -> Result<IpAddr, String> {
    let ipv4: Vec<IpAddr> = addresses
        .iter()
        .copied()
        .filter(|address| matches!(address, IpAddr::V4(_)))
        .collect();
    if ipv4.len() == 1 {
        return Ok(ipv4[0]);
    }
    if ipv4.len() > 1 {
        return Err(
            "Multiple Tailscale IPv4 addresses were detected; select one explicitly".to_owned(),
        );
    }

    let ipv6: Vec<IpAddr> = addresses
        .iter()
        .copied()
        .filter(|address| matches!(address, IpAddr::V6(_)))
        .collect();
    match ipv6.as_slice() {
        [address] => Ok(*address),
        [] => Err("No safe Tailscale interface address was detected".to_owned()),
        _ => {
            Err("Multiple Tailscale IPv6 addresses were detected; select one explicitly".to_owned())
        }
    }
}

fn is_tailnet_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.octets()[0] == 100 && (64..=127).contains(&address.octets()[1])
        }
        IpAddr::V6(address) => {
            let segments = address.segments();
            segments[0] == 0xfd7a && segments[1] == 0x115c && segments[2] == 0xa1e0
        }
    }
}

fn is_private_lan_address(address: IpAddr) -> bool {
    matches!(address, IpAddr::V4(address) if address.is_private())
}

fn is_physical_lan_interface(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ![
        "tailscale",
        "loopback",
        "vethernet",
        "hyper-v",
        "docker",
        "wsl",
        "virtualbox",
        "vmware",
    ]
    .iter()
    .any(|marker| name.contains(marker))
}

fn new_pairing_code() -> Result<String, String> {
    let mut bytes = [0_u8; 4];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("Could not create pairing code: {error}"))?;
    Ok(format!("{:08}", u32::from_le_bytes(bytes) % 100_000_000))
}

fn random_hex(byte_count: usize) -> Result<String, String> {
    let mut bytes = vec![0_u8; byte_count];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("Could not create session secret: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

fn serve_loop(
    server: Server,
    listen_addr: SocketAddr,
    access: RemoteAccess,
    state: AppState,
    running: Arc<AtomicBool>,
    local_addr: Arc<Mutex<Option<SocketAddr>>>,
    auth: Arc<Mutex<Option<AuthState>>>,
    network: Arc<dyn NetworkProvider>,
) {
    let mut last_network_check = Instant::now();
    while running.load(Ordering::Acquire) {
        if access.requires_auth() && last_network_check.elapsed() >= NETWORK_RECHECK_INTERVAL {
            let address_still_present = access
                .addresses(network.as_ref())
                .is_ok_and(|addresses| addresses.contains(&listen_addr.ip()));
            if !address_still_present {
                break;
            }
            last_network_check = Instant::now();
        }
        match server.recv_timeout(SERVER_POLL_INTERVAL) {
            Ok(Some(request)) => {
                // A network can disappear while recv_timeout is waiting. Never
                // dispatch a queued request after the selected interface is lost.
                if !running.load(Ordering::Acquire)
                    || (access.requires_auth()
                        && !access
                            .addresses(network.as_ref())
                            .is_ok_and(|addresses| addresses.contains(&listen_addr.ip())))
                {
                    let _ = send_error(request, StatusCode(503), "Remote listener stopped");
                    break;
                }
                handle_request(request, &state, listen_addr, access, &auth);
            }
            Ok(None) => {}
            Err(error) => {
                eprintln!("Local Web Remote request error: {error}");
                break;
            }
        }
    }
    running.store(false, Ordering::Release);
    if let Ok(mut current_auth) = auth.lock() {
        *current_auth = None;
    }
    // tiny_http's Drop signals its separate accept thread; socket closure is
    // asynchronous. Revoke auth and initiate shutdown before clearing status.
    drop(server);
    if let Ok(mut current_addr) = local_addr.lock() {
        *current_addr = None;
    }
}

fn handle_request(
    mut request: Request,
    state: &AppState,
    listen_addr: SocketAddr,
    access: RemoteAccess,
    auth: &Arc<Mutex<Option<AuthState>>>,
) {
    let remote_mode = access.requires_auth();
    let method = request.method().clone();
    let path = request
        .url()
        .split('?')
        .next()
        .unwrap_or(request.url())
        .to_owned();
    let result = if let Err(error) = validate_host(&request, listen_addr) {
        send_error(request, StatusCode(421), &error)
    } else {
        match (method, path.as_str()) {
            (Method::Get, "/") | (Method::Get, "/index.html") => {
                send_html(request, WEB_REMOTE_HTML)
            }
            (Method::Get, "/healthz") => send_json(
                request,
                StatusCode(200),
                &HealthResponse {
                    status: "ok",
                    version: env!("CARGO_PKG_VERSION"),
                },
            ),
            (Method::Post, "/api/v1/pair") if remote_mode => {
                if let Err(error) = validate_mutation_origin(&request, listen_addr, true) {
                    send_error(request, StatusCode(403), &error)
                } else {
                    match read_json::<PairRequest>(&mut request) {
                        Err(error) => send_error(request, StatusCode(400), &error),
                        Ok(body) => match pair_remote(auth, &body.code) {
                            Ok(token) => send_pair_success(request, &token),
                            Err(PairFailure::InvalidCode) => {
                                send_error(request, StatusCode(401), "Invalid pairing code")
                            }
                            Err(PairFailure::RateLimited) => send_error(
                                request,
                                StatusCode(429),
                                "Too many pairing attempts; try again in one minute",
                            ),
                            Err(PairFailure::Internal(error)) => {
                                send_error(request, StatusCode(500), &error)
                            }
                        },
                    }
                }
            }
            (Method::Get, "/api/v1/status") if !remote_mode || is_authorized(&request, auth) => {
                match snapshot_service(state) {
                    Ok(snapshot) => send_json(
                        request,
                        StatusCode(200),
                        &RemoteStatus {
                            version: env!("CARGO_PKG_VERSION"),
                            connected: snapshot.connected,
                            published: snapshot.published,
                            mode: snapshot.mode,
                            paused: snapshot.paused,
                            current_name: snapshot.current_name,
                            current_detail: snapshot.current_detail,
                            custom_presence: snapshot.custom_presence,
                            preset_names: snapshot.custom_presets.into_iter().map(|preset| preset.name).collect(),
                            server: RemoteServerStatus {
                                access: access.status_label(),
                                url: format!("http://{listen_addr}/"),
                            },
                        },
                    ),
                    Err(error) => send_error(request, StatusCode(500), &error),
                }
            }
            (Method::Get, "/api/v1/status") => {
                send_error(request, StatusCode(401), "Pair with AppCord to continue")
            }
            (Method::Post, "/api/v1/pause") => {
                if remote_mode && !is_authorized(&request, auth) {
                    send_error(request, StatusCode(401), "Pair with AppCord to continue")
                } else if let Err(error) =
                    validate_mutation_origin(&request, listen_addr, remote_mode)
                {
                    send_error(request, StatusCode(403), &error)
                } else {
                    match read_json::<PauseRequest>(&mut request)
                        .and_then(|body| set_paused_service(state, body.paused))
                    {
                        Ok(snapshot) => send_json(request, StatusCode(200), &snapshot),
                        Err(error) => send_error(request, StatusCode(400), &error),
                    }
                }
            }
            (Method::Post, "/api/v1/mode") => {
                if remote_mode && !is_authorized(&request, auth) {
                    send_error(request, StatusCode(401), "Pair with AppCord to continue")
                } else if let Err(error) =
                    validate_mutation_origin(&request, listen_addr, remote_mode)
                {
                    send_error(request, StatusCode(403), &error)
                } else {
                    match read_json::<ModeRequest>(&mut request)
                        .and_then(|body| set_presence_mode_service(state, body.mode))
                    {
                        Ok(snapshot) => send_json(request, StatusCode(200), &snapshot),
                        Err(error) => send_error(request, StatusCode(400), &error),
                    }
                }
            }
            (Method::Post, "/api/v1/presets/apply") => {
                if remote_mode && !is_authorized(&request, auth) {
                    send_error(request, StatusCode(401), "Pair with AppCord to continue")
                } else if let Err(error) =
                    validate_mutation_origin(&request, listen_addr, remote_mode)
                {
                    send_error(request, StatusCode(403), &error)
                } else {
                    match read_json::<ApplyPresetRequest>(&mut request)
                        .and_then(|body| apply_custom_preset_service(state, &body.name))
                    {
                        Ok(_) => send_json(request, StatusCode(200), &ApplyPresetResponse { applied: true }),
                        Err(error) => send_error(request, StatusCode(400), &error),
                    }
                }
            }
            (Method::Put, "/api/v1/custom-presence") => {
                if remote_mode && !is_authorized(&request, auth) {
                    send_error(request, StatusCode(401), "Pair with AppCord to continue")
                } else if let Err(error) =
                    validate_mutation_origin(&request, listen_addr, remote_mode)
                {
                    send_error(request, StatusCode(403), &error)
                } else {
                    match read_json::<CustomPresence>(&mut request)
                        .and_then(|body| save_custom_presence_service(state, body))
                    {
                        Ok(snapshot) => send_json(request, StatusCode(200), &snapshot),
                        Err(error) => send_error(request, StatusCode(400), &error),
                    }
                }
            }
            (Method::Get, _) | (Method::Post, _) | (Method::Put, _) => {
                send_error(request, StatusCode(404), "Not found")
            }
            _ => send_error(request, StatusCode(405), "Method not allowed"),
        }
    };

    if let Err(error) = result {
        eprintln!("Local Web Remote response error: {error}");
    }
}

enum PairFailure {
    InvalidCode,
    RateLimited,
    Internal(String),
}

fn pair_remote(auth: &Arc<Mutex<Option<AuthState>>>, code: &str) -> Result<String, PairFailure> {
    let mut auth = auth
        .lock()
        .map_err(|error| PairFailure::Internal(error.to_string()))?;
    let auth = auth
        .as_mut()
        .ok_or_else(|| PairFailure::Internal("Remote authentication is unavailable".to_owned()))?;
    auth.pair(code).map_err(|error| match error {
        PairError::InvalidCode => PairFailure::InvalidCode,
        PairError::RateLimited => PairFailure::RateLimited,
        PairError::Internal(error) => PairFailure::Internal(error),
    })
}

fn is_authorized(request: &Request, auth: &Arc<Mutex<Option<AuthState>>>) -> bool {
    let token = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Cookie"))
        .and_then(|header| {
            header.value.as_str().split(';').find_map(|cookie| {
                let (name, value) = cookie.trim().split_once('=')?;
                (name == SESSION_COOKIE).then_some(value)
            })
        });
    let Some(token) = token else {
        return false;
    };
    auth.lock()
        .ok()
        .and_then(|auth| auth.as_ref().map(|state| state.sessions.contains(token)))
        .unwrap_or(false)
}

fn validate_host(request: &Request, listen_addr: SocketAddr) -> Result<(), String> {
    let expected = listen_addr.to_string();
    let host = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Host"))
        .map(|header| header.value.as_str())
        .ok_or_else(|| "A Host header is required".to_owned())?;
    if host != expected {
        return Err("The request Host does not match the bound AppCord address".to_owned());
    }
    Ok(())
}

fn read_json<T: for<'de> Deserialize<'de>>(request: &mut Request) -> Result<T, String> {
    let is_json = request.headers().iter().any(|header| {
        header.field.equiv("Content-Type")
            && header
                .value
                .as_str()
                .to_ascii_lowercase()
                .starts_with("application/json")
    });
    if !is_json {
        return Err("Content-Type must be application/json".to_owned());
    }
    if request.body_length().unwrap_or(0) as u64 > MAX_REQUEST_BODY_BYTES {
        return Err("Request body is too large".to_owned());
    }

    let mut body = Vec::new();
    request
        .as_reader()
        .take(MAX_REQUEST_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_REQUEST_BODY_BYTES {
        return Err("Request body is too large".to_owned());
    }
    serde_json::from_slice(&body).map_err(|error| format!("Invalid JSON body: {error}"))
}

fn validate_mutation_origin(
    request: &Request,
    listen_addr: SocketAddr,
    require_origin: bool,
) -> Result<(), String> {
    let expected_origin = format!("http://{listen_addr}");
    let origin = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Origin"))
        .map(|header| header.value.as_str());
    if let Some(origin) = origin {
        if origin != expected_origin {
            return Err("Cross-origin mutations are not allowed".to_owned());
        }
    } else if require_origin {
        return Err("Remote mutations require the AppCord origin".to_owned());
    }
    if let Some(fetch_site) = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Sec-Fetch-Site"))
    {
        if !matches!(fetch_site.value.as_str(), "same-origin" | "none") {
            return Err("Cross-origin mutations are not allowed".to_owned());
        }
    }
    Ok(())
}

fn send_json<T: Serialize>(
    request: Request,
    status: StatusCode,
    value: &T,
) -> Result<(), std::io::Error> {
    let body = serde_json::to_string(value)
        .unwrap_or_else(|_| "{\"error\":\"Could not serialize response\"}".to_owned());
    let content_type = Header::from_bytes("Content-Type", "application/json; charset=utf-8")
        .expect("static content-type header");
    let cache_control =
        Header::from_bytes("Cache-Control", "no-store").expect("static cache-control header");
    let nosniff =
        Header::from_bytes("X-Content-Type-Options", "nosniff").expect("static nosniff header");
    request.respond(
        Response::from_string(body)
            .with_status_code(status)
            .with_header(content_type)
            .with_header(cache_control)
            .with_header(nosniff),
    )
}

fn send_pair_success(request: Request, token: &str) -> Result<(), std::io::Error> {
    let body = serde_json::to_string(&PairResponse { paired: true })
        .unwrap_or_else(|_| "{\"paired\":true}".to_owned());
    let content_type = Header::from_bytes("Content-Type", "application/json; charset=utf-8")
        .expect("static content-type header");
    let cache_control =
        Header::from_bytes("Cache-Control", "no-store").expect("static cache-control header");
    let cookie = Header::from_bytes(
        "Set-Cookie",
        format!("{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=86400"),
    )
    .expect("generated session cookie header");
    request.respond(
        Response::from_string(body)
            .with_status_code(StatusCode(200))
            .with_header(content_type)
            .with_header(cache_control)
            .with_header(cookie),
    )
}

fn send_html(request: Request, body: &str) -> Result<(), std::io::Error> {
    let content_type = Header::from_bytes("Content-Type", "text/html; charset=utf-8")
        .expect("static content-type header");
    let cache_control =
        Header::from_bytes("Cache-Control", "no-store").expect("static cache-control header");
    let content_security_policy = Header::from_bytes("Content-Security-Policy", "default-src 'self'; connect-src 'self'; img-src 'self' data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'").expect("static content-security-policy header");
    let nosniff =
        Header::from_bytes("X-Content-Type-Options", "nosniff").expect("static nosniff header");
    request.respond(
        Response::from_string(body)
            .with_status_code(StatusCode(200))
            .with_header(content_type)
            .with_header(cache_control)
            .with_header(content_security_policy)
            .with_header(nosniff),
    )
}

fn send_error(request: Request, status: StatusCode, message: &str) -> Result<(), std::io::Error> {
    #[derive(Serialize)]
    struct ErrorResponse<'a> {
        error: &'a str,
    }
    send_json(request, status, &ErrorResponse { error: message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InnerState, SeenRecord};
    use appcord::config::Settings;
    use appcord::icon_discovery::IconResolver;
    use std::collections::HashMap;
    use std::io::Write as _;
    use std::net::{Shutdown, TcpListener, TcpStream};

    #[derive(Clone)]
    struct TestNetwork {
        addresses: Arc<Mutex<Vec<IpAddr>>>,
    }

    impl TestNetwork {
        fn new(addresses: Vec<IpAddr>) -> Self {
            Self {
                addresses: Arc::new(Mutex::new(addresses)),
            }
        }

        fn replace(&self, addresses: Vec<IpAddr>) {
            *self.addresses.lock().expect("network lock") = addresses;
        }
    }

    impl NetworkProvider for TestNetwork {
        fn tailscale_addresses(&self) -> Result<Vec<IpAddr>, String> {
            Ok(self.addresses.lock().expect("network lock").clone())
        }

        fn lan_addresses(&self) -> Result<Vec<IpAddr>, String> {
            Ok(self.addresses.lock().expect("network lock").clone())
        }
    }

    fn control_with_network(network: TestNetwork) -> WebRemoteControl {
        WebRemoteControl {
            running: Arc::new(AtomicBool::new(false)),
            thread: Mutex::new(None),
            local_addr: Arc::new(Mutex::new(None)),
            auth: Arc::new(Mutex::new(None)),
            last_error: Arc::new(Mutex::new(None)),
            network: Arc::new(network),
        }
    }

    fn test_state() -> AppState {
        AppState(
            Arc::new(Mutex::new(InnerState {
                settings: Settings::default(),
                paused: false,
                connected: true,
                published: true,
                current_name: Some("Visual Studio Code".to_owned()),
                current_detail: "Using Visual Studio Code".to_owned(),
                current_icon: None,
                seen_apps: HashMap::<String, SeenRecord>::new(),
                dashboard_active: true,
            })),
            Arc::new(IconResolver::new()),
        )
    }

    fn available_loopback_port() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("ephemeral loopback");
        listener.local_addr().expect("loopback address").port()
    }

    fn http_request(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(loopback_addr(port)).expect("connect to loopback");
        stream.write_all(request.as_bytes()).expect("write request");
        stream.shutdown(Shutdown::Write).expect("finish request");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set read timeout");
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read response");
        response
    }

    #[test]
    fn disabled_remote_does_not_start_a_listener() {
        let control = WebRemoteControl::default();
        assert!(!control
            .start_if_enabled(&WebRemoteSettings::default(), test_state())
            .expect("disabled remote"));
        assert!(control.thread.lock().expect("thread lock").is_none());
    }

    #[test]
    fn remote_mode_rejects_missing_tailscale_instead_of_broadening_the_bind() {
        let control = control_with_network(TestNetwork::new(Vec::new()));
        let settings = WebRemoteSettings {
            enabled: true,
            port: available_loopback_port(),
            remote_mode_enabled: true,
            ..WebRemoteSettings::default()
        };
        let error = control
            .start_if_enabled(&settings, test_state())
            .expect_err("remote mode must fail closed");
        assert!(error.contains("No safe Tailscale"));
        assert!(control.thread.lock().expect("thread lock").is_none());
        assert_eq!(control.last_error().as_deref(), Some(error.as_str()));

        control
            .start_if_enabled(&WebRemoteSettings::default(), test_state())
            .expect("disabling the listener should recover cleanly");
        assert!(control.last_error().is_none());
    }

    #[test]
    fn health_and_status_are_served_from_loopback_only() {
        let port = available_loopback_port();
        let control = WebRemoteControl::default();
        let settings = WebRemoteSettings {
            enabled: true,
            port,
            remote_mode_enabled: false,
            ..WebRemoteSettings::default()
        };
        assert!(control
            .start_if_enabled(&settings, test_state())
            .expect("start loopback remote"));

        let mut stream = TcpStream::connect(loopback_addr(port)).expect("connect to loopback");
        stream
            .write_all(
                format!("GET /api/v1/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes(),
            )
            .expect("write request");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set read timeout");
        let mut response_bytes = [0_u8; 8192];
        let response_len = stream.read(&mut response_bytes).expect("read response");
        let response = String::from_utf8_lossy(&response_bytes[..response_len]);

        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(response.contains("\"connected\":true"), "{response}");
        assert!(response.contains("\"access\":\"local_only\""), "{response}");
        assert!(!response.contains("seenApps"), "{response}");
        control.stop();
    }

    #[test]
    fn root_serves_the_mobile_same_origin_control_ui() {
        let port = available_loopback_port();
        let control = WebRemoteControl::default();
        let settings = WebRemoteSettings {
            enabled: true,
            port,
            remote_mode_enabled: false,
            ..WebRemoteSettings::default()
        };
        control
            .start_if_enabled(&settings, test_state())
            .expect("start loopback remote");

        let response = http_request(
            port,
            &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
        );
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(response.contains("text/html; charset=utf-8"), "{response}");
        assert!(response.contains("Content-Security-Policy"), "{response}");
        assert!(response.contains("AppCord Local Remote"), "{response}");
        assert!(response.contains("/api/v1/status"), "{response}");
        assert!(response.contains("id=\"custom-form\""), "{response}");
        assert!(response.contains("id=\"preset-list\""), "{response}");
        assert!(response.contains("/api/v1/presets/apply"), "{response}");
        assert!(response.contains("id=\"small-icon\""), "{response}");
        assert!(response.contains("smallIcon"), "{response}");
        control.stop();
    }

    #[test]
    fn same_origin_ui_controls_mutate_the_shared_state() {
        let port = available_loopback_port();
        let state = test_state();
        let control = WebRemoteControl::default();
        let settings = WebRemoteSettings {
            enabled: true,
            port,
            remote_mode_enabled: false,
            ..WebRemoteSettings::default()
        };
        control
            .start_if_enabled(&settings, state.clone())
            .expect("start loopback remote");

        let body = r#"{"paused":true}"#;
        let response = http_request(port, &format!("POST /api/v1/pause HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(snapshot_service(&state).expect("snapshot").paused);

        control.stop();
    }

    #[test]
    fn preset_names_and_switching_share_desktop_state() {
        use appcord::config::CustomPreset;
        let port = available_loopback_port();
        let state = test_state();
        let mut saved = CustomPresence::default();
        saved.activity_name = "Watching".to_owned();
        saved.details = "Saved show".to_owned();
        saved.state = "Episode 4".to_owned();
        saved.small_text = "Saved artwork text".to_owned();
        {
            let mut inner = state.0.lock().expect("state");
            inner.settings.custom_presets.push(CustomPreset {
                name: "Anime / 日本語".to_owned(),
                presence: saved.clone(),
            });
            inner.paused = true;
        }
        let control = WebRemoteControl::default();
        control.start_if_enabled(&WebRemoteSettings {
            enabled: true, port, ..WebRemoteSettings::default()
        }, state.clone()).expect("start loopback");
        let status = http_request(port, &format!("GET /api/v1/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"));
        assert!(status.starts_with("HTTP/1.1 200"), "{status}");
        assert!(status.contains("\"presetNames\":[\"Anime / 日本語\"]"), "{status}");
        assert!(!status.contains("Saved artwork text"), "{status}");
        let post = |origin: &str, body: &str| http_request(port, &format!(
            "POST /api/v1/presets/apply HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
        let origin = format!("http://127.0.0.1:{port}");
        let before = snapshot_service(&state).expect("before");
        assert!(post(&origin, r#"{"name":"missing"}"#).starts_with("HTTP/1.1 400"));
        assert!(post("https://example.invalid", r#"{"name":"Anime / 日本語"}"#).starts_with("HTTP/1.1 403"));
        let unchanged = snapshot_service(&state).expect("unchanged");
        assert_eq!(before.custom_presence, unchanged.custom_presence);
        assert_eq!(before.mode, unchanged.mode);
        assert_eq!(before.paused, unchanged.paused);
        let response = post(&origin, r#"{"name":"Anime / 日本語"}"#);
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(response.contains("\"applied\":true"), "{response}");
        let after = snapshot_service(&state).expect("after");
        assert_eq!(after.custom_presence, saved);
        assert_eq!(after.mode, PresenceMode::Custom);
        assert!(!after.paused);
        assert_eq!(after.custom_presets.len(), 1);
        control.stop();
    }

    #[test]
    fn reconfigure_moves_the_listener_and_can_disable_it() {
        let first_port = available_loopback_port();
        let mut second_port = available_loopback_port();
        while second_port == first_port {
            second_port = available_loopback_port();
        }
        let state = test_state();
        let control = WebRemoteControl::default();
        let first = WebRemoteSettings {
            enabled: true,
            port: first_port,
            remote_mode_enabled: false,
            ..WebRemoteSettings::default()
        };
        let second = WebRemoteSettings {
            enabled: true,
            port: second_port,
            remote_mode_enabled: false,
            ..WebRemoteSettings::default()
        };
        control
            .start_if_enabled(&first, state.clone())
            .expect("start first listener");
        control
            .reconfigure(&first, &second, state.clone())
            .expect("move listener");
        assert!(TcpStream::connect(loopback_addr(first_port)).is_err());
        assert!(TcpStream::connect(loopback_addr(second_port)).is_ok());

        let disabled = WebRemoteSettings::default();
        control
            .reconfigure(&second, &disabled, state)
            .expect("disable listener");
        assert!(control.local_addr().is_none());
        assert!(TcpStream::connect(loopback_addr(second_port)).is_err());
    }

    #[test]
    fn cross_origin_mutation_is_rejected_without_state_change() {
        let port = available_loopback_port();
        let state = test_state();
        let control = WebRemoteControl::default();
        let settings = WebRemoteSettings {
            enabled: true,
            port,
            remote_mode_enabled: false,
            ..WebRemoteSettings::default()
        };
        assert!(control
            .start_if_enabled(&settings, state.clone())
            .expect("start loopback remote"));

        let body = r#"{"paused":true}"#;
        let request = format!("POST /api/v1/pause HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://example.invalid\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let mut stream = TcpStream::connect(loopback_addr(port)).expect("connect to loopback");
        stream
            .write_all(request.as_bytes())
            .expect("write mutation request");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set read timeout");
        let mut response_bytes = [0_u8; 4096];
        let response_len = stream.read(&mut response_bytes).expect("read response");
        let response = String::from_utf8_lossy(&response_bytes[..response_len]);

        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
        assert!(!snapshot_service(&state).expect("snapshot").paused);
        control.stop();
    }

    #[test]
    fn tailscale_selection_accepts_only_tailnet_ranges_and_prefers_ipv4() {
        let v4 = IpAddr::V4(Ipv4Addr::new(100, 100, 20, 30));
        let v6 = IpAddr::V6("fd7a:115c:a1e0::1234".parse().expect("tailnet IPv6"));
        assert!(is_tailnet_address(v4));
        assert!(is_tailnet_address(v6));
        assert!(!is_tailnet_address(IpAddr::V4(Ipv4Addr::new(
            192, 168, 1, 2
        ))));
        assert!(!is_tailnet_address(IpAddr::V6(
            "fd00::1".parse().expect("private IPv6")
        )));
        assert_eq!(
            select_tailscale_address(&[v6, v4]).expect("select IPv4"),
            v4
        );
    }

    #[test]
    fn selected_tailscale_address_must_still_exist_on_the_interface() {
        let detected = IpAddr::V4(Ipv4Addr::new(100, 90, 1, 5));
        let settings = WebRemoteSettings {
            enabled: true,
            remote_mode_enabled: true,
            selected_tailscale_address: Some("100.90.1.6".to_owned()),
            ..WebRemoteSettings::default()
        };
        let network = TestNetwork::new(vec![detected]);
        let error = resolve_listen_addr(&settings, &network)
            .expect_err("stale address selection must fail closed");
        assert!(error.contains("not present"));
    }

    #[test]
    fn lan_selection_accepts_only_private_ipv4_addresses() {
        let private = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
        assert!(is_private_lan_address(private));
        assert!(is_private_lan_address(IpAddr::V4(Ipv4Addr::new(
            10, 0, 0, 5
        ))));
        assert!(!is_private_lan_address(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(!is_private_lan_address(IpAddr::V4(Ipv4Addr::new(
            100, 100, 1, 4
        ))));
        assert!(!is_private_lan_address(IpAddr::V4(Ipv4Addr::new(
            8, 8, 8, 8
        ))));
    }

    #[test]
    fn selected_lan_address_must_exist_on_a_safe_interface() {
        let detected = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5));
        let settings = WebRemoteSettings {
            enabled: true,
            lan_mode_enabled: true,
            selected_lan_address: Some("192.168.1.6".to_owned()),
            ..WebRemoteSettings::default()
        };
        let error = resolve_listen_addr(&settings, &TestNetwork::new(vec![detected]))
            .expect_err("stale LAN address selection must fail closed");
        assert!(error.contains("not present"));
    }

    #[test]
    fn remote_modes_are_mutually_exclusive_and_require_authentication() {
        let network = TestNetwork::new(vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5))]);
        let control = control_with_network(network);
        let both_modes = WebRemoteSettings {
            enabled: true,
            lan_mode_enabled: true,
            remote_mode_enabled: true,
            auth_enabled: true,
            ..WebRemoteSettings::default()
        };
        let error = control
            .start_if_enabled(&both_modes, test_state())
            .expect_err("two remote modes must fail closed");
        assert!(error.contains("either LAN or Tailscale"));

        let no_auth = WebRemoteSettings {
            enabled: true,
            lan_mode_enabled: true,
            auth_enabled: false,
            ..WebRemoteSettings::default()
        };
        let error = control
            .start_if_enabled(&no_auth, test_state())
            .expect_err("LAN mode without authentication must fail closed");
        assert!(error.contains("require session authentication"));
    }

    #[test]
    fn remote_status_requires_pairing_and_uses_an_http_only_session() {
        let port = available_loopback_port();
        let address = loopback_addr(port);
        let network = TestNetwork::new(vec![address.ip()]);
        let control = control_with_network(network);
        control
            .start_on_addr(address, RemoteAccess::Tailscale, test_state())
            .expect("start test remote");

        let unauthenticated = http_request(
            port,
            &format!("GET /api/v1/status HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
        );
        assert!(
            unauthenticated.starts_with("HTTP/1.1 401"),
            "{unauthenticated}"
        );
        let preset_body = r#"{"name":"missing"}"#;
        let unauthenticated_apply = http_request(port, &format!(
            "POST /api/v1/presets/apply HTTP/1.1\r\nHost: {address}\r\nOrigin: http://{address}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{preset_body}", preset_body.len()));
        assert!(unauthenticated_apply.starts_with("HTTP/1.1 401"), "{unauthenticated_apply}");

        let pairing_code = control.pairing_code().expect("pairing code");
        let body = format!(r#"{{"code":"{pairing_code}"}}"#);
        let paired = http_request(
            port,
            &format!("POST /api/v1/pair HTTP/1.1\r\nHost: {address}\r\nOrigin: http://{address}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
        );
        assert!(paired.starts_with("HTTP/1.1 200"), "{paired}");
        assert!(paired.contains("HttpOnly; SameSite=Strict"), "{paired}");
        assert!(!paired.contains("Access-Control-Allow-Origin"), "{paired}");
        assert_ne!(
            control.pairing_code().as_deref(),
            Some(pairing_code.as_str())
        );

        let cookie = paired
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("set-cookie:"))
            .and_then(|line| line.split_once(':').map(|(_, value)| value.trim()))
            .and_then(|value| value.split(';').next())
            .expect("session cookie");
        let authenticated = http_request(
            port,
            &format!("GET /api/v1/status HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"),
        );
        assert!(authenticated.starts_with("HTTP/1.1 200"), "{authenticated}");
        assert!(
            authenticated.contains("\"access\":\"tailscale_remote\""),
            "{authenticated}"
        );
        assert!(authenticated.contains("\"presetNames\":[]"), "{authenticated}");
        let forbidden_apply = http_request(port, &format!(
            "POST /api/v1/presets/apply HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie}\r\nOrigin: https://example.invalid\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{preset_body}", preset_body.len()));
        assert!(forbidden_apply.starts_with("HTTP/1.1 403"), "{forbidden_apply}");
        let authenticated_apply = http_request(port, &format!(
            "POST /api/v1/presets/apply HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie}\r\nOrigin: http://{address}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{preset_body}", preset_body.len()));
        assert!(authenticated_apply.starts_with("HTTP/1.1 400"), "{authenticated_apply}");
        assert!(authenticated_apply.contains("Preset not found"), "{authenticated_apply}");
        control.stop();
    }

    #[test]
    fn remote_pairing_requires_same_origin_and_rate_limits_failures() {
        let mut auth = AuthState::new().expect("auth state");
        let wrong_code = if auth.pairing_code == "00000000" {
            "11111111"
        } else {
            "00000000"
        };
        for _ in 0..MAX_AUTH_FAILURES {
            assert!(matches!(auth.pair(wrong_code), Err(PairError::InvalidCode)));
        }
        assert!(matches!(auth.pair(wrong_code), Err(PairError::RateLimited)));

        let port = available_loopback_port();
        let address = loopback_addr(port);
        let control = control_with_network(TestNetwork::new(vec![address.ip()]));
        control
            .start_on_addr(address, RemoteAccess::Tailscale, test_state())
            .expect("start test remote");
        let code = control.pairing_code().expect("pairing code");
        let body = format!(r#"{{"code":"{code}"}}"#);
        let missing_origin = http_request(
            port,
            &format!("POST /api/v1/pair HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
        );
        assert!(
            missing_origin.starts_with("HTTP/1.1 403"),
            "{missing_origin}"
        );
        control.stop();
    }

    #[test]
    fn remote_listener_closes_when_the_tailscale_address_disappears() {
        let port = available_loopback_port();
        let address = loopback_addr(port);
        let network = TestNetwork::new(vec![address.ip()]);
        let control = control_with_network(network.clone());
        control
            .start_on_addr(address, RemoteAccess::Tailscale, test_state())
            .expect("start test remote");
        network.replace(Vec::new());

        let deadline = Instant::now() + Duration::from_secs(2);
        while control.local_addr().is_some() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            control.local_addr().is_none(),
            "remote listener remained exposed"
        );
        // The accept thread may take a scheduling tick to release the socket
        // after Server::drop. Require actual closure within a bounded deadline.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err() {
                break;
            }
            assert!(Instant::now() < deadline, "remote socket remained open");
            thread::sleep(Duration::from_millis(20));
        }
        assert!(control.pairing_code().is_none());
        control.stop();
    }

    #[test]
    fn bind_policy_is_fixed_to_ipv4_loopback() {
        let addr = loopback_addr(37_421);
        assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(addr.ip(), Ipv4Addr::UNSPECIFIED);
    }
}
