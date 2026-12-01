//! Device pairing over the encrypted Tailscale interface; never exposed on LAN/public IPs.
mod files;
#[cfg(test)]
mod tests;
use super::{
    registry::{Coordinator, Environment, Registry},
    transport::Connection,
};
use crate::{HkError, adapter::AgentAdapter};
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
const PORT: u16 = 47831;
const PROTOCOL: u32 = 1;
const MAX_BODY: usize = 96 * 1024 * 1024;
static CONFIG_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
static RUNTIMES: OnceLock<parking_lot::Mutex<BTreeMap<PathBuf, Arc<Runtime>>>> = OnceLock::new();
#[derive(Clone, Serialize, Deserialize)]
struct Peer {
    id: String,
    name: String,
    address: String,
    credential: String,
    incoming_hash: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Config {
    id: String,
    #[serde(default)]
    peers: Vec<Peer>,
    #[serde(default)]
    excluded: BTreeSet<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Identity {
    id: String,
    name: String,
    protocol: u32,
}
#[derive(Clone, Serialize)]
struct Candidate {
    id: String,
    name: String,
    address: String,
}
struct Invitation {
    code: String,
    expires: Instant,
    attempts: u8,
}
impl Invitation {
    fn accept(&mut self, code: &str) -> Result<(), HkError> {
        if self.expires <= Instant::now() || self.attempts >= 5 {
            return Err(invalid(
                "Device code expired or locked. Generate a new code on the other device.",
            ));
        }
        self.attempts += 1;
        if !constant_eq(
            self.code.as_bytes(),
            code.to_uppercase().replace('-', "").as_bytes(),
        ) {
            return Err(invalid("Device code is incorrect."));
        }
        self.expires = Instant::now();
        Ok(())
    }
}
struct Runtime {
    home: PathBuf,
    adapters: Arc<Vec<Box<dyn AgentAdapter>>>,
    address: parking_lot::Mutex<Option<String>>,
    error: parking_lot::Mutex<Option<String>>,
    invitation: parking_lot::Mutex<Option<Invitation>>,
    candidates: parking_lot::Mutex<Vec<Candidate>>,
    peer_errors: parking_lot::Mutex<BTreeMap<String, String>>,
    slots: Arc<tokio::sync::Semaphore>,
}
#[derive(Deserialize)]
pub struct Command {
    pub action: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub environment: String,
    #[serde(default)]
    pub excluded: bool,
}
fn invalid(s: &str) -> HkError {
    HkError::Validation(s.into())
}
fn network(s: &str) -> HkError {
    HkError::Network(s.into())
}
fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |v, (a, b)| v | (a ^ b)) == 0
}
fn random() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
fn config_path(home: &Path) -> PathBuf {
    home.join(".harnesskit/peers.json")
}
fn load(home: &Path) -> Result<Config, HkError> {
    match std::fs::read(config_path(home)) {
        Ok(bytes) => parse_json(&bytes, "Saved device pairing settings (peers.json)"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config {
            id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        }),
        Err(e) => Err(e.into()),
    }
}
fn update<T>(home: &Path, f: impl FnOnce(&mut Config) -> Result<T, HkError>) -> Result<T, HkError> {
    let _lock = CONFIG_LOCK.lock();
    let mut c = load(home)?;
    let result = f(&mut c)?;
    let path = config_path(home);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut temp, &c)?;
    temp.as_file().sync_all()?;
    temp.persist(path)
        .map_err(|e| HkError::Internal(e.to_string()))?;
    Ok(result)
}
fn coordinator(home: &Path) -> Coordinator {
    Coordinator::new(home.join(".harnesskit/environments"))
}
fn identity(home: &Path) -> Result<Identity, HkError> {
    let c = load(home)?;
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| {
            crate::command("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_else(|| "HarnessKit device".into())
        });
    Ok(Identity {
        id: c.id,
        name,
        protocol: PROTOCOL,
    })
}
fn runtime(home: &Path) -> Result<Arc<Runtime>, HkError> {
    RUNTIMES
        .get()
        .and_then(|m| m.lock().get(home).cloned())
        .ok_or_else(|| network("Device connections are starting. Try again shortly."))
}
fn tail_ip(address: &str) -> Result<Ipv4Addr, HkError> {
    let ip: Ipv4Addr = address
        .parse()
        .map_err(|_| invalid("Use a Tailscale IPv4 address."))?;
    let b = ip.octets();
    if b[0] != 100 || !(64..=127).contains(&b[1]) {
        return Err(invalid("Device connections require a Tailscale address."));
    }
    Ok(ip)
}
fn tailscale() -> Result<Value, HkError> {
    let program = [
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "C:\\Program Files\\Tailscale\\tailscale.exe",
        "/mnt/c/Program Files/Tailscale/tailscale.exe",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
    .unwrap_or("tailscale");
    let mut cmd = crate::command(program);
    // The macOS app executable otherwise inherits GUI mode from a desktop parent
    // and can exit successfully with a non-JSON GUI startup message.
    #[cfg(target_os = "macos")]
    cmd.env("TAILSCALE_BE_CLI", "true");
    let out = super::transport::bounded_output(
        cmd.args(["status", "--json"]),
        Duration::from_secs(5),
    )
    .map_err(|_| network("Install and connect Tailscale on this device to use device codes."))?;
    if !out.status.success() {
        return Err(network(
            "Tailscale is not connected. Open Tailscale and sign in.",
        ));
    }
    let v: Value = parse_json(&out.stdout, "Tailscale status output")?;
    if v["BackendState"] != "Running" {
        return Err(network("Connect Tailscale before pairing devices."));
    }
    Ok(v)
}
fn ipv4(node: &Value) -> Option<String> {
    node["TailscaleIPs"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find(|ip| tail_ip(ip).is_ok())
        .map(str::to_owned)
}
fn request(
    address: &str,
    endpoint: &str,
    token: Option<&str>,
    body: Option<&Value>,
    timeout: u64,
) -> Result<Value, HkError> {
    tail_ip(address)?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(|_| network("Cannot initialize device connection"))?;
    let url = format!("http://{address}:{PORT}/v1/{endpoint}");
    let mut req = if let Some(body) = body {
        client.post(url).json(body)
    } else {
        client.get(url)
    };
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let response = req.send().map_err(|_| network("HarnessKit device is unreachable. Keep the app and Tailscale running; allow TCP 47831 in tailnet rules and the device firewall."))?;
    let success = response.status().is_success();
    let mut bytes = vec![];
    response.take(MAX_BODY as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BODY {
        return Err(invalid("Device response exceeds transfer limit"));
    }
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|_| network("Unexpected device response; check HarnessKit versions."))?;
    if !success {
        return Err(network(
            v["error"].as_str().unwrap_or("Device request failed"),
        ));
    }
    Ok(v)
}
fn authorized(home: &Path, address: IpAddr, headers: &HeaderMap) -> Result<Peer, HkError> {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or_else(|| invalid("Pair this device before accessing environments."))?;
    if token.len() != 64 {
        return Err(invalid("Device authorization is invalid or revoked."));
    }
    let hash = super::digest(token.as_bytes());
    load(home)?
        .peers
        .into_iter()
        .find(|p| {
            p.address == address.to_string()
                && constant_eq(p.incoming_hash.as_bytes(), hash.as_bytes())
        })
        .ok_or_else(|| invalid("Device authorization is invalid or revoked. Pair again."))
}
#[derive(Deserialize)]
struct PairRequest {
    identity: Identity,
    code: String,
    reverse_token: String,
}
fn accept_pair(rt: &Runtime, source: IpAddr, req: PairRequest) -> Result<Value, HkError> {
    let address = source.to_string();
    tail_ip(&address)?;
    if req.identity.protocol != PROTOCOL {
        return Err(invalid(
            "HarnessKit versions are incompatible. Update both devices.",
        ));
    }
    uuid::Uuid::parse_str(&req.identity.id).map_err(|_| invalid("Invalid device identity"))?;
    if req.reverse_token.len() != 64
        || !req.reverse_token.bytes().all(|b| b.is_ascii_hexdigit())
        || req.identity.name.len() > 200
    {
        return Err(invalid("Invalid pairing request"));
    }
    let own = identity(&rt.home)?;
    if req.identity.id == own.id {
        return Err(invalid("Cannot pair a device with itself"));
    }
    // Hold the invitation guard through consumption; even simultaneous requests can use it only once.
    rt.invitation
        .lock()
        .as_mut()
        .ok_or_else(|| invalid("Generate a device code on this device first."))?
        .accept(&req.code)?;
    let token = random();
    let credential = uuid::Uuid::new_v4().to_string();
    super::ssh_credentials::store_peer_token(&credential, &req.reverse_token)?;
    let result = update(&rt.home, |c| {
        if c.peers
            .iter()
            .any(|p| p.id == req.identity.id || p.address == address)
        {
            return Err(invalid(
                "Device is already paired. Remove the old pairing before pairing again.",
            ));
        }
        c.peers.push(Peer {
            id: req.identity.id,
            name: req.identity.name,
            address,
            credential: credential.clone(),
            incoming_hash: super::digest(token.as_bytes()),
        });
        Ok(())
    });
    if let Err(e) = result {
        super::ssh_credentials::forget(&credential);
        return Err(e);
    }
    Ok(json!({"identity":own,"token":token}))
}
async fn handle_identity(
    State(rt): State<Arc<Runtime>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    identity(&rt.home)
        .and_then(|i| Ok(serde_json::to_value(i)?))
        .map(Json)
        .map_err(api_error)
}
fn api_error(e: HkError) -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":e.to_string()})),
    )
}
async fn handle_pair(
    State(rt): State<Arc<Runtime>>,
    ConnectInfo(source): ConnectInfo<SocketAddr>,
    Json(req): Json<PairRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let permit = rt
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| api_error(network("Device busy; retry shortly")))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        accept_pair(&rt, source.ip(), req)
    })
    .await
    .map_err(|_| api_error(network("Pairing could not complete")))?
    .map(Json)
    .map_err(api_error)
}
async fn handle_rpc(
    State(rt): State<Arc<Runtime>>,
    ConnectInfo(source): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let permit = rt
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| api_error(network("Device busy; retry shortly")))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let peer = authorized(&rt.home, source.ip(), &headers)?;
        match req["action"].as_str().unwrap_or("") {
            "inventory" => inventory(&rt.home),
            "revoke" => {
                remove(&rt.home, &peer.id)?;
                Ok(json!({}))
            }
            "operation" => files::execute(
                &rt.home,
                &rt.adapters,
                req["environment"].as_str().unwrap_or(""),
                &req["request"],
            ),
            _ => Err(invalid("Unknown peer operation")),
        }
    })
    .await
    .map_err(|_| api_error(network("Device operation failed")))?
    .map(Json)
    .map_err(api_error)
}
pub fn start(home: PathBuf, adapters: Arc<Vec<Box<dyn AgentAdapter>>>) {
    let mut all = RUNTIMES.get_or_init(Default::default).lock();
    if all.contains_key(&home) {
        return;
    }
    let rt = Arc::new(Runtime {
        home: home.clone(),
        adapters,
        address: Default::default(),
        error: Default::default(),
        invitation: Default::default(),
        candidates: Default::default(),
        peer_errors: Default::default(),
        slots: Arc::new(tokio::sync::Semaphore::new(4)),
    });
    all.insert(home.clone(), rt.clone());
    drop(all);
    let discovery_runtime = rt.clone();
    std::thread::spawn(move || {
        if let Err(e) = update(&home, |_| Ok(())) {
            *rt.error.lock() = Some(e.to_string());
            return;
        }
        loop {
            let setup = tailscale().and_then(|v| {
                ipv4(&v["Self"]).ok_or_else(|| network("Tailscale IPv4 address unavailable"))
            });
            match setup {
                Ok(address) => {
                    let rt2 = rt.clone();
                    let addr2 = address.clone();
                    let result: Result<(), HkError> = (|| {
                        let executor = tokio::runtime::Builder::new_multi_thread()
                            .worker_threads(2)
                            .enable_all()
                            .build()?;
                        executor.block_on(async move {
                            let listener = tokio::net::TcpListener::bind((addr2.as_str(), PORT)).await
                                .map_err(|_| network("Cannot listen on the Tailscale address. Close another HarnessKit instance using port 47831. In WSL, run the native Windows app or install Tailscale inside WSL."))?;
                            *rt2.address.lock() = Some(addr2); *rt2.error.lock() = None;
                            let app = Router::new().route("/v1/identity", get(handle_identity))
                                .route("/v1/pair", post(handle_pair).layer(DefaultBodyLimit::max(4096))).route("/v1/rpc", post(handle_rpc))
                                .layer(DefaultBodyLimit::max(MAX_BODY))
                                .layer(axum::middleware::from_fn(|req: axum::extract::Request, next: axum::middleware::Next| async move {
                                    use axum::response::IntoResponse;
                                    match tokio::time::timeout(Duration::from_secs(35), next.run(req)).await {
                                        Ok(response) => response,
                                        Err(_) => (StatusCode::REQUEST_TIMEOUT, Json(json!({"error":"Device request timed out"}))).into_response(),
                                    }
                                })).with_state(rt2);
                            axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;
                            Ok(())
                        })
                    })();
                    if let Err(e) = result {
                        *rt.error.lock() = Some(e.to_string());
                    }
                    *rt.address.lock() = None;
                }
                Err(e) => *rt.error.lock() = Some(e.to_string()),
            }
            std::thread::sleep(Duration::from_secs(15));
        }
    });
    std::thread::spawn(move || {
        let rt = discovery_runtime;
        loop {
            if rt.address.lock().is_some() {
                if let Ok(v) = discover(&rt.home) {
                    *rt.candidates.lock() = v;
                }
                if let Ok(config) = load(&rt.home) {
                    for peer in config.peers {
                        match refresh_peer(&rt.home, &peer) {
                            Ok(()) => {
                                rt.peer_errors.lock().remove(&peer.id);
                            }
                            Err(e) => {
                                rt.peer_errors.lock().insert(peer.id.clone(), e.to_string());
                            }
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(15));
        }
    });
}
fn discover(home: &Path) -> Result<Vec<Candidate>, HkError> {
    let v = tailscale()?;
    let own = load(home)?.id;
    let addresses: Vec<String> = v["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter(|p| p["Online"] == true)
        .filter_map(ipv4)
        .take(128)
        .collect();
    let mut found = vec![];
    // Bounded fanout keeps an offline peer from delaying all other discoveries.
    for chunk in addresses.chunks(8) {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = chunk
                .iter()
                .map(|address| {
                    scope.spawn(move || {
                        let value = request(address, "identity", None, None, 2).ok()?;
                        let identity: Identity = serde_json::from_value(value).ok()?;
                        (identity.protocol == PROTOCOL).then(|| Candidate {
                            id: identity.id,
                            name: identity.name,
                            address: address.clone(),
                        })
                    })
                })
                .collect();
            for job in jobs {
                if let Ok(Some(c)) = job.join() {
                    if c.id != own {
                        found.push(c);
                    }
                }
            }
        });
    }
    Ok(found)
}
fn exported(env: &Environment) -> bool {
    matches!(env.connection, Connection::Local | Connection::Wsl { .. })
}
#[derive(Serialize, Deserialize)]
struct Inventory {
    protocol: u32,
    environments: Vec<Environment>,
    catalog: Vec<super::catalog::CatalogEntry>,
    projects: Vec<super::nested::Project>,
    homes: BTreeMap<String, String>,
}
fn published_registry(home: &Path) -> Result<Registry, HkError> {
    // The coordinator publishes by atomic rename. Peer reads must not acquire its
    // write lock: two syncing devices can each be waiting for the other's read.
    let path = home.join(".harnesskit/environments/registry.json");
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}
fn inventory(home: &Path) -> Result<Value, HkError> {
    let r = published_registry(home)?;
    let c = load(home)?;
    // Export descriptors only, never connections, credentials, or other peers' inventories.
    let envs: Vec<_> = r
        .environments
        .iter()
        .filter(|e| exported(e) && !c.excluded.contains(&e.id))
        .map(|e| {
            let mut e = e.clone();
            e.connection = Connection::Local;
            e
        })
        .collect();
    let ids: BTreeSet<_> = envs.iter().map(|e| e.id.clone()).collect();
    Ok(serde_json::to_value(Inventory {
        protocol: PROTOCOL,
        environments: envs,
        catalog: r
            .catalog
            .into_iter()
            .filter(|c| ids.contains(&c.environment))
            .collect(),
        projects: r
            .projects
            .into_iter()
            .filter(|p| ids.contains(&p.environment))
            .collect(),
        homes: r
            .path_homes
            .into_iter()
            .filter(|(id, _)| ids.contains(id))
            .collect(),
    })?)
}
fn merge_inventory(
    r: &mut Registry,
    peer: &Peer,
    inventory: Inventory,
    excluded: &BTreeSet<String>,
) -> Result<(), HkError> {
    if inventory.protocol != PROTOCOL {
        return Err(invalid(
            "HarnessKit versions are incompatible. Update both devices.",
        ));
    }
    let prefix = format!("peer:{}:", peer.id);
    let ids: BTreeSet<_> = inventory
        .environments
        .iter()
        .map(|e| format!("{prefix}{}", e.id))
        .collect();
    // Preserve offline/removed environment data without permitting writes to a withdrawn environment.
    for env in r
        .environments
        .iter_mut()
        .filter(|e| e.id.starts_with(&prefix) && !ids.contains(&e.id))
    {
        for p in &mut env.providers {
            p.last_error = Some("Environment no longer shared by this device".into());
        }
    }
    for mut e in inventory.environments {
        let remote_id = e.id.clone();
        e.id = format!("{prefix}{remote_id}");
        e.machine = peer.name.clone();
        for p in &mut e.providers {
            if let Some(project) = p.scope.strip_prefix("project:") {
                p.scope = format!("project:{prefix}{project}");
            }
        }
        e.connection = Connection::Peer {
            device: peer.id.clone(),
            environment: remote_id,
        };
        if let Some(existing) = r.environments.iter_mut().find(|x| x.id == e.id) {
            // User-renamed environments and participation are local choices.
            e.name = existing.name.clone();
            e.paused = existing.paused || excluded.contains(&e.id);
            for p in &mut e.providers {
                if let Some(old) = existing.providers.iter().find(|x| x.id == p.id) {
                    p.paused = old.paused;
                }
            }
            *existing = e;
        } else {
            e.paused = e.paused || excluded.contains(&e.id);
            r.environments.push(e);
        }
    }
    r.catalog.retain(|c| !ids.contains(&c.environment));
    for mut c in inventory.catalog {
        c.environment = format!("{prefix}{}", c.environment);
        if let Some(p) = &mut c.project {
            *p = format!("{prefix}{p}");
            c.scope = format!("project:{p}");
            // Match the identifiers produced by the existing nested reconciler.
            if let Some(index) = c.id.rsplit(':').next() {
                c.id = format!("project:{p}:{index}");
            }
        }
        r.catalog.push(c);
    }
    r.projects.retain(|p| !ids.contains(&p.environment));
    for mut p in inventory.projects {
        p.id = format!("{prefix}{}", p.id);
        p.environment = format!("{prefix}{}", p.environment);
        r.projects.push(p);
    }
    for (id, home) in inventory.homes {
        r.path_homes.insert(format!("{prefix}{id}"), home);
    }
    Ok(())
}
fn refresh_peer(home: &Path, peer: &Peer) -> Result<(), HkError> {
    let token = super::ssh_credentials::load_peer_token(&peer.credential)?;
    let inv: Inventory = serde_json::from_value(request(
        &peer.address,
        "rpc",
        Some(&token),
        Some(&json!({"action":"inventory"})),
        10,
    )?)?;
    let config = load(home)?;
    // A revoked peer cannot be reintroduced by a request that was already in flight.
    if !config
        .peers
        .iter()
        .any(|p| p.id == peer.id && p.credential == peer.credential)
    {
        return Ok(());
    }
    coordinator(home).transaction(|r| merge_inventory(r, peer, inv, &config.excluded))
}
fn remove(home: &Path, id: &str) -> Result<(), HkError> {
    let removed = update(home, |c| {
        let p = c.peers.iter().find(|p| p.id == id).cloned();
        c.peers.retain(|p| p.id != id);
        Ok(p)
    })?;
    if let Some(p) = removed {
        super::ssh_credentials::forget(&p.credential);
    }
    coordinator(home).transaction(|r| {
        for env in &mut r.environments {
            if matches!(&env.connection, Connection::Peer { device, .. } if device == id) {
                env.paused = true;
            }
        }
        Ok(())
    })
}
pub fn run(home: &Path, device: &str, environment: &str, req: Value) -> Result<Value, HkError> {
    let config = load(home)?;
    if config
        .excluded
        .contains(&format!("peer:{device}:{environment}"))
    {
        return Err(invalid("Environment excluded in settings"));
    }
    let peer = config
        .peers
        .iter()
        .find(|p| p.id == device)
        .ok_or_else(|| invalid("Device pairing removed. Pair again to reconnect."))?;
    let token = super::ssh_credentials::load_peer_token(&peer.credential)?;
    request(
        &peer.address,
        "rpc",
        Some(&token),
        Some(&json!({"action":"operation","environment":environment,"request":req})),
        30,
    )
}
pub fn command(home: &Path, req: Command) -> Result<Value, HkError> {
    let rt = runtime(home)?;
    match req.action.as_str() {
        "status" => {}
        "generate" => {
            if rt.address.lock().is_none() {
                return Err(network(
                    rt.error
                        .lock()
                        .as_deref()
                        .unwrap_or("Device service is starting"),
                ));
            }
            let code = uuid::Uuid::new_v4().simple().to_string()[..12].to_uppercase();
            *rt.invitation.lock() = Some(Invitation {
                code,
                expires: Instant::now() + Duration::from_secs(300),
                attempts: 0,
            });
        }
        "cancel" => {
            *rt.invitation.lock() = None;
        }
        "pair" => {
            if rt.address.lock().is_none() {
                return Err(network(
                    "This device must be reachable over Tailscale before pairing.",
                ));
            }
            tail_ip(&req.address)?;
            let remote: Identity =
                serde_json::from_value(request(&req.address, "identity", None, None, 5)?)?;
            if remote.protocol != PROTOCOL || remote.id != req.device {
                return Err(invalid(
                    "Device identity changed or version incompatible. Refresh discovery.",
                ));
            }
            let own = identity(home)?;
            if own.id == remote.id
                || load(home)?
                    .peers
                    .iter()
                    .any(|p| p.id == remote.id || p.address == req.address)
            {
                return Err(invalid("Device already paired or is this device."));
            }
            let reverse = random();
            let response = request(
                &req.address,
                "pair",
                None,
                Some(&json!({"identity":own,"code":req.code.trim(),"reverse_token":reverse})),
                20,
            )?;
            let accepted: Identity = serde_json::from_value(response["identity"].clone())?;
            if accepted.id != remote.id || accepted.protocol != PROTOCOL {
                return Err(invalid("Device identity changed during pairing"));
            }
            let token = response["token"]
                .as_str()
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(|| invalid("Invalid pairing response"))?;
            let credential = uuid::Uuid::new_v4().to_string();
            if let Err(e) = super::ssh_credentials::store_peer_token(&credential, token) {
                let _ = request(
                    &req.address,
                    "rpc",
                    Some(token),
                    Some(&json!({"action":"revoke"})),
                    5,
                );
                return Err(e);
            }
            let peer = Peer {
                id: remote.id,
                name: remote.name,
                address: req.address,
                credential: credential.clone(),
                incoming_hash: super::digest(reverse.as_bytes()),
            };
            if let Err(e) = update(home, |c| {
                c.peers.push(peer.clone());
                Ok(())
            }) {
                super::ssh_credentials::forget(&credential);
                let _ = request(
                    &peer.address,
                    "rpc",
                    Some(token),
                    Some(&json!({"action":"revoke"})),
                    5,
                );
                return Err(e);
            }
            if let Err(e) = refresh_peer(home, &peer) {
                rt.peer_errors.lock().insert(peer.id, e.to_string());
            }
        }
        "revoke" => {
            if let Some(peer) = load(home)?.peers.iter().find(|p| p.id == req.device) {
                if let Ok(token) = super::ssh_credentials::load_peer_token(&peer.credential) {
                    let _ = request(
                        &peer.address,
                        "rpc",
                        Some(&token),
                        Some(&json!({"action":"revoke"})),
                        5,
                    );
                }
            }
            remove(home, &req.device)?;
        }
        "exclude" => {
            coordinator(home).transaction(|r| {
                let env = r
                    .environments
                    .iter_mut()
                    .find(|e| e.id == req.environment)
                    .ok_or_else(|| invalid("Environment not found"))?;
                env.paused = req.excluded;
                update(home, |c| {
                    if req.excluded {
                        c.excluded.insert(req.environment.clone());
                    } else {
                        c.excluded.remove(&req.environment);
                    }
                    Ok(())
                })
            })?;
        }
        _ => return Err(invalid("Unknown device command")),
    }
    let config = load(home)?;
    let peers: Vec<Value> = config.peers.iter().map(|p| json!({"id":p.id,"name":p.name,"address":p.address,"error":rt.peer_errors.lock().get(&p.id)})).collect();
    let invitation = rt.invitation.lock();
    let code = invitation.as_ref().filter(|i| i.expires > Instant::now() && i.attempts < 5).map(|i| json!({"code":format!("{}-{}-{}",&i.code[..4],&i.code[4..8],&i.code[8..]),"seconds":i.expires.saturating_duration_since(Instant::now()).as_secs()}));
    Ok(
        json!({"address":*rt.address.lock(),"error":*rt.error.lock(),"candidates":*rt.candidates.lock(),"peers":peers,"invitation":code,"excluded":config.excluded}),
    )
}

fn parse_json<T: serde::de::DeserializeOwned>(bytes: &[u8], source: &str) -> Result<T, HkError> {
    serde_json::from_slice(bytes).map_err(|e| network(&format!("{source} could not be read as JSON (line {}, column {}). Retry; if this persists, report this message. No settings were reset.", e.line(), e.column())))
}
