//! Destination-validated MCP installs and durable, conflict-checked one-way sync.
use super::{
    registry::{Coordinator, Registry},
    transport::Connection,
};
use crate::{
    HkError,
    adapter::{AgentAdapter, McpServerEntry, McpTransport},
    models::{ConfigScope, ExtensionKind},
    store::Store,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
fn invalid(s: &str) -> HkError {
    HkError::Validation(s.into())
}
fn yes() -> bool {
    true
}
#[derive(Default, Deserialize)]
pub struct Request {
    pub installer: Option<String>,
    pub agents: Option<Vec<String>>,
    pub action: String,
    pub extension_id: Option<String>,
    pub environment: Option<String>,
    pub agent: Option<String>,
    pub id: Option<String>,
    pub keep_synced: Option<bool>,
    pub command_override: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Deployment {
    pub id: String,
    pub extension_id: String,
    pub environment: String,
    pub agent: String,
    #[serde(default = "yes")]
    pub keep_synced: bool,
    pub command_override: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub name: String,
    pub accepted: Option<String>,
    pub source_revision: Option<String>,
}
fn coordinator(home: &Path) -> Coordinator {
    Coordinator::new(home.join(".harnesskit/environments"))
}
fn fingerprint(entry: &McpServerEntry) -> String {
    super::digest(
        json!({"entry":entry,"enabled":entry.enabled,"name":entry.name})
            .to_string()
            .as_bytes(),
    )
}
fn portable(entry: &McpServerEntry) -> Result<(), HkError> {
    // A known boolean launcher flag is portable; unknown environment values
    // still require destination setup and are never printed in errors.
    let blocked: Vec<_> = entry.env.iter().filter(|(key, value)| {
        !(key.as_str() == "BMD_IS_MCPB" && matches!(value.as_str(), "0" | "1"))
    }).map(|(key, _)| key.as_str()).collect();
    if !blocked.is_empty() {
        return Err(invalid(&format!(
            "These MCP environment settings need destination-specific setup: {}. Their values were not copied. Known non-secret launch flags can be synchronized.", blocked.join(", ")
        )));
    }
    if !entry.headers.is_empty() {
        return Err(invalid("MCP request headers may contain credentials. Configure authentication on the destination; header values were not copied."));
    }
    if entry.transport == McpTransport::Stdio {
        // Only package references and launcher flags are portable without inspecting or copying secrets.
        if entry.args.iter().any(|a| {
            !matches!(a.as_str(), "-y" | "--yes")
                && (a.is_empty()
                    || a.starts_with('-')
                    || a.starts_with('/')
                    || a.contains("..")
                    || !a
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "@/._-".contains(c)))
        }) {
            return Err(invalid(
                "MCP arguments contain paths, options, or values requiring destination-specific setup. Only portable package references and -y/--yes are supported.",
            ));
        }
    } else {
        let url = entry
            .url
            .as_deref()
            .ok_or_else(|| invalid("MCP URL missing"))?;
        if !url.starts_with("https://") || url.contains(['@', '?', '#']) {
            return Err(invalid(
                "Only HTTPS MCP URLs without embedded credentials, query parameters, or fragments can be installed on another device.",
            ));
        }
    }
    Ok(())
}
fn source(
    store: &Store,
    adapters: &[Box<dyn AgentAdapter>],
    id: &str,
    override_command: Option<&str>,
) -> Result<McpServerEntry, HkError> {
    let ext = store
        .get_extension(id)?
        .ok_or_else(|| invalid("Source extension no longer exists"))?;
    if ext.kind != ExtensionKind::Mcp {
        return Err(invalid(
            "Device installation currently supports MCP servers. Vendor plugins have no portable deployment adapter; install them with the destination agent's plugin manager.",
        ));
    }
    for a in adapters
        .iter()
        .filter(|a| ext.agents.iter().any(|n| n == a.name()))
    {
        if let Some(path) = a.mcp_config_path_for(&ext.scope) {
            for mut entry in a.read_mcp_servers_from(&path) {
                if crate::scanner::stable_id_with_scope_for(
                    &entry.name,
                    "mcp",
                    a.name(),
                    &ext.scope,
                ) == id
                {
                    portable(&entry)?;
                    if let Some(command) = override_command.filter(|s| !s.trim().is_empty()) {
                        entry.command = command.into();
                    } else if entry.command.contains(['/', '\\', ':']) {
                        // Resolve the launcher on the destination, never reuse a source-machine path.
                        entry.command = entry.command.rsplit(['/', '\\']).next().unwrap_or_default().into();
                    }
                    return Ok(entry);
                }
            }
        }
    }
    Err(invalid("Source MCP entry was not found"))
}
fn remote(
    home: &Path,
    r: &Registry,
    d: &Deployment,
    entry: &McpServerEntry,
    install: bool,
) -> Result<Value, HkError> {
    let env = r
        .environments
        .iter()
        .find(|e| e.id == d.environment && !e.paused)
        .ok_or_else(|| invalid("Target environment is missing or paused"))?;
    let Connection::Peer {
        device,
        environment,
    } = &env.connection
    else {
        return Err(invalid(
            "Choose an environment on a paired HarnessKit device",
        ));
    };
    super::peer::run(
        home,
        device,
        environment,
        json!({"action":"extension_install","agent":d.agent,"name":entry.name,"entry":entry,"install":install,"expected":d.accepted}),
    )
}
fn deliver(
    home: &Path,
    r: &Registry,
    d: &mut Deployment,
    store: &Store,
    adapters: &[Box<dyn AgentAdapter>],
) -> Result<(), HkError> {
    let entry = source(
        store,
        adapters,
        &d.extension_id,
        d.command_override.as_deref(),
    )?;
    let result = remote(home, r, d, &entry, true)?;
    d.accepted = result["revision"].as_str().map(str::to_owned);
    d.source_revision = Some(fingerprint(&entry));
    d.status = "installed".into();
    d.error = None;
    Ok(())
}
pub fn execute(
    home: &Path,
    adapters: &[Box<dyn AgentAdapter>],
    store: &Store,
    req: Request,
) -> Result<Value, HkError> {
    let c = coordinator(home);
    if matches!(req.action.as_str(), "queue" | "queue_retry" | "queue_cancel" | "queue_list") {
        return super::agent_installs::execute(home, store, &req);
    }
    if req.action == "list" {
        return c.transaction(|r| Ok(json!({"deployments":r.extension_deployments,"supported":true,"warnings":[],"requires_command_override":false})));
    }
    if req.action == "set_sync" {
        return c.transaction(|r| {
            let d = r.extension_deployments.iter_mut().find(|d| Some(&d.id) == req.id.as_ref()).ok_or_else(|| invalid("Deployment not found"))?;
            d.keep_synced = req.keep_synced.unwrap_or(true);
            Ok(json!({"deployments":r.extension_deployments,"supported":true,"warnings":[],"requires_command_override":false}))
        });
    }
    if !["preview", "install"].contains(&req.action.as_str()) {
        return Err(invalid("Unknown extension device action"));
    }
    let mut d = Deployment {
        id: String::new(),
        extension_id: req.extension_id.unwrap_or_default(),
        environment: req.environment.unwrap_or_default(),
        agent: req.agent.unwrap_or_default(),
        keep_synced: req.keep_synced.unwrap_or(true),
        command_override: req.command_override,
        status: "pending".into(),
        error: None,
        name: String::new(),
        accepted: None,
        source_revision: None,
    };
    d.id = super::digest(format!("{}:{}:{}", d.extension_id, d.environment, d.agent).as_bytes());
    let r = c.transaction(|r| Ok(r.clone()))?;
    if let Some(old) = r.extension_deployments.iter().find(|old| old.id == d.id) {
        d.accepted = old.accepted.clone();
    }
    let prepared = source(
        store,
        adapters,
        &d.extension_id,
        d.command_override.as_deref(),
    )
    .and_then(|entry| {
        d.name = entry.name.clone();
        remote(home, &r, &d, &entry, false)?;
        Ok(entry)
    });
    if req.action == "preview" {
        let reason = prepared.err().map(|e| e.to_string());
        return Ok(
            json!({"deployments":r.extension_deployments,"supported":reason.is_none(),"requires_command_override":reason.as_ref().is_some_and(|s|s.contains("command override")),"reason":reason,"warnings":["Global MCP configuration only. Required launcher must already be installed on the destination.","Synchronization runs while the source HarnessKit is running; target edits stop updates with a conflict."]}),
        );
    }
    prepared?;
    // Record intent before network write, so retries can recognize already-applied content.
    c.transaction(|r| {
        r.extension_deployments.retain(|old| old.id != d.id);
        r.extension_deployments.push(d.clone());
        Ok(())
    })?;
    if let Err(e) = deliver(home, &r, &mut d, store, adapters) {
        d.status = "error".into();
        d.error = Some(e.to_string());
    }
    c.transaction(|r| { if let Some(old)=r.extension_deployments.iter_mut().find(|old|old.id==d.id) { *old=d.clone(); } Ok(json!({"deployments":r.extension_deployments,"supported":true,"warnings":[],"requires_command_override":false})) })
}
pub fn tick(home: &Path, adapters: &[Box<dyn AgentAdapter>], store: &Store) -> Result<(), HkError> {
    let c = coordinator(home);
    let r = c.transaction(|r| Ok(r.clone()))?;
    for old in r.extension_deployments.iter().filter(|d| d.keep_synced) {
        let mut d = old.clone();
        if let Err(e) = deliver(home, &r, &mut d, store, adapters) {
            d.status = "error".into();
            d.error = Some(e.to_string());
        }
        c.transaction(|r| {
            if let Some(current) = r
                .extension_deployments
                .iter_mut()
                .find(|v| v.id == old.id && v.keep_synced && v.accepted == old.accepted)
            {
                *current = d;
            }
            Ok(())
        })?;
    }
    Ok(())
}
fn command_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.is_absolute() {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            return meta.permissions().mode() & 0o111 != 0;
        }
        #[cfg(not(unix))]
        {
            return true;
        }
    }
    crate::scanner::run_which(command).is_some()
}
/// Called only after the peer endpoint verifies the agent and native local environment.
pub(super) fn receive(adapters: &[Box<dyn AgentAdapter>], req: &Value) -> Result<Value, HkError> {
    let a = adapters
        .iter()
        .find(|a| Some(a.name()) == req["agent"].as_str())
        .ok_or_else(|| invalid("Destination agent is unavailable"))?;
    let mut entry: McpServerEntry = serde_json::from_value(req["entry"].clone())?;
    entry.name = req["name"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() < 256 && !s.contains(['\0', '\n', '\r']))
        .ok_or_else(|| invalid("Invalid MCP name"))?
        .into();
    portable(&entry)?;
    if entry.transport == McpTransport::Stdio && !entry.command.contains(['/', '\\', ':']) {
        #[cfg(not(windows))]
        if let Some(name) = entry.command.strip_suffix(".exe").or_else(|| entry.command.strip_suffix(".cmd")) {
            entry.command = name.into();
        }
        if let Some(path) = crate::scanner::run_which(&entry.command) {
            entry.command = path;
        }
    }
    if entry.transport == McpTransport::Stdio && !command_exists(&entry.command) {
        return Err(invalid(
            "Required MCP command is not installed on the destination; install it there or supply its destination path.",
        ));
    }
    let path = a
        .mcp_config_path_for(&ConfigScope::Global)
        .ok_or_else(|| invalid("Agent does not support global MCP installation"))?;
    super::peer::safe_install_path(&path)?;
    let _guard = super::WRITES.lock();
    let current = a
        .read_mcp_servers_from(&path)
        .into_iter()
        .find(|e| e.name == entry.name);
    let actual = current.as_ref().map(fingerprint);
    let desired = fingerprint(&entry);
    if actual.as_deref() != req["expected"].as_str() && actual.as_deref() != Some(&desired) {
        return Err(invalid(
            "Destination MCP entry changed or already exists; it was not overwritten.",
        ));
    }
    // Validate format compatibility with the real adapter without modifying destination files.
    let temp = tempfile::tempdir()?;
    crate::deployer::deploy_mcp_server(
        &temp.path().join(
            path.file_name()
                .ok_or_else(|| invalid("Invalid config path"))?,
        ),
        &entry,
        a.as_ref(),
    )?;
    if req["install"] == true && actual.as_deref() != Some(&desired) {
        crate::deployer::deploy_mcp_server(&path, &entry, a.as_ref())?;
    }
    let revision = if req["install"] == true {
        a.read_mcp_servers_from(&path)
            .iter()
            .find(|e| e.name == entry.name)
            .map(fingerprint)
            .ok_or_else(|| {
                invalid("Destination adapter did not read back the installed MCP entry")
            })?
    } else {
        desired
    };
    Ok(json!({"revision":revision}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_install_retry_and_conflict() {
        let home = tempfile::tempdir().unwrap();
        let adapters: Vec<Box<dyn AgentAdapter>> = vec![Box::new(
            crate::adapter::claude::ClaudeAdapter::with_home(home.path().to_owned()),
        )];
        let path = home.path().join(".claude.json");
        let mut req = json!({"agent":"claude","name":"example","entry":{"command":"","transport":"http","url":"https://example.test/mcp"},"expected":null,"install":false});
        receive(&adapters, &req).unwrap();
        assert!(!path.exists());
        req["install"] = json!(true);
        let result = receive(&adapters, &req).unwrap();
        receive(&adapters, &req).unwrap(); // interrupted caller can retry an applied install
        req["expected"] = result["revision"].clone();
        req["entry"]["url"] = json!("https://example.test/v2");
        receive(&adapters, &req).unwrap();
        let before = std::fs::read(&path).unwrap();
        req["entry"]["url"] = json!("https://example.test/v3");
        assert!(receive(&adapters, &req).is_err());
        assert_eq!(before, std::fs::read(&path).unwrap());
    }
    #[test]
    fn rejects_secrets_and_nonportable_arguments() {
        let mut e = McpServerEntry::default();
        e.args = vec!["-y".into(), "@example/server".into()];
        assert!(portable(&e).is_ok());
        e.env.insert("BMD_IS_MCPB".into(), "1".into());
        assert!(portable(&e).is_ok());
        e.env.insert("BMD_IS_MCPB".into(), "unexpected-value".into());
        assert!(portable(&e).is_err());
        e.env.insert("BMD_IS_MCPB".into(), "1".into());
        e.env.insert("TOKEN".into(), "secret".into());
        assert!(portable(&e).is_err());
        e.env.clear();
        e.args = vec!["--token=secret".into()];
        assert!(portable(&e).is_err());
        e.transport = McpTransport::Http;
        e.url = Some("https://example.test/mcp?token=secret".into());
        assert!(portable(&e).is_err());
        e.url = Some("https://example.test/mcp".into());
        assert!(portable(&e).is_ok());
    }
}
