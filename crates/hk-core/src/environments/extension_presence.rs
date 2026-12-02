//! Presence-only inventory: never transfer MCP commands, arguments or environment values.
use super::{registry::Registry, transport::Connection};
use crate::{HkError, adapter::AgentAdapter, models::ConfigScope};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub kind: String,
    pub agent: String,
    pub enabled: bool,
}
#[derive(Serialize)]
pub struct Presence {
    pub environment: String,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
}
pub(super) fn local(adapters: &[&dyn AgentAdapter]) -> Vec<Entry> {
    let mut result = Vec::new();
    for a in adapters {
        if let Some(path) = a.mcp_config_path_for(&ConfigScope::Global) {
            result.extend(a.read_mcp_servers_from(&path).into_iter().map(|e| Entry {
                name: e.name,
                kind: "mcp".into(),
                agent: a.name().into(),
                enabled: e.enabled,
            }));
        }
        result.extend(a.read_plugins().into_iter().map(|e| Entry {
            name: e.name,
            kind: "plugin".into(),
            agent: a.name().into(),
            enabled: e.enabled,
        }));
    }
    result
}
pub fn collect(home: &Path, r: &Registry) -> Vec<Presence> {
    r.environments
        .iter()
        .filter_map(|e| {
            let Connection::Peer {
                device,
                environment,
            } = &e.connection
            else {
                return None;
            };
            let response = if e.paused {
                Err(HkError::Validation("Environment paused".into()))
            } else {
                super::peer::run(
                    home,
                    device,
                    environment,
                    json!({"action":"extension_presence"}),
                )
                .and_then(|v| serde_json::from_value::<Vec<Entry>>(v).map_err(Into::into))
            };
            Some(match response {
                Ok(entries) => Presence {
                    environment: e.id.clone(),
                    entries,
                    error: None,
                },
                Err(err) => Presence {
                    environment: e.id.clone(),
                    entries: vec![],
                    error: Some(err.to_string()),
                },
            })
        })
        .collect()
}
pub(super) fn response(adapters: &[&dyn AgentAdapter]) -> Result<Value, HkError> {
    Ok(serde_json::to_value(local(adapters))?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_existing_global_mcp_without_exporting_configuration_values() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".codex")).unwrap();
        std::fs::write(home.path().join(".codex/config.toml"),"[mcp_servers.node_repl]\ncommand = 'private-command'\n[mcp_servers.node_repl.env]\nTOKEN = 'private-value'\n").unwrap();
        let adapter = crate::adapter::codex::CodexAdapter::with_home(home.path().to_owned());
        let value = response(&[&adapter]).unwrap();
        assert_eq!(value[0]["name"], "node_repl");
        assert_eq!(value[0]["kind"], "mcp");
        assert!(!value.to_string().contains("private-"));
        assert!(!value.to_string().contains("TOKEN"));
    }
}
