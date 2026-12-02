//! Native endpoint for the existing transport protocol, restricted to configured components.
use super::*;
use crate::environments::{self, folders, managed_files, nested};
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str, HkError> {
    v[key]
        .as_str()
        .ok_or_else(|| invalid("Invalid file request"))
}
fn clean(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !path.contains(['*', '?', '['])
        && !path.replace('\\', "/").split('/').any(|p| p == "..")
        && (Path::new(path).is_absolute() || path.as_bytes().get(1) == Some(&b':'))
}
// Check every ancestor, including those above an approved root. Missing leaves
// are allowed for stale-checked creation, but symlinks never widen authorization.
pub(super) fn safe(path: &Path) -> Result<(), HkError> {
    if !clean(&path.to_string_lossy()) {
        return Err(invalid("Invalid absolute path"));
    }
    for p in path.ancestors() {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(invalid("Symlink paths are not shared"));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}
fn same(a: &str, b: &str) -> bool {
    a.replace('\\', "/").trim_end_matches('/') == b.replace('\\', "/").trim_end_matches('/')
}
fn within(path: &str, root: &str) -> bool {
    if !clean(path) || !clean(root) {
        return false;
    }
    let p = path.replace('\\', "/");
    let r = root.replace('\\', "/");
    same(&p, &r) || p.starts_with(&format!("{}/", r.trim_end_matches('/')))
}
fn source_allows(source: &Value, path: &str) -> bool {
    let root = source["root"].as_str().unwrap_or("");
    if !within(path, root) {
        return false;
    }
    let pattern = source["pattern"].as_str().unwrap_or("");
    if pattern.is_empty() {
        return true;
    }
    let full = format!(
        "{}/{}",
        root.replace('\\', "/").trim_end_matches('/'),
        pattern
    );
    let path = path.replace('\\', "/");
    glob::Pattern::new(&full).is_ok_and(|p| {
        p.matches_with(
            &path,
            glob::MatchOptions {
                case_sensitive: true,
                require_literal_separator: true,
                require_literal_leading_dot: false,
            },
        )
    }) || (!pattern.contains(['*', '?', '[']) && within(&path, &full))
}
pub(super) fn execute(
    home: &Path,
    adapters: &[Box<dyn AgentAdapter>],
    environment: &str,
    req: &Value,
) -> Result<Value, HkError> {
    let config = load(home)?;
    let r = published_registry(home)?;
    let e = r
        .environments
        .iter()
        .find(|e| e.id == environment && exported(e))
        .ok_or_else(|| invalid("Environment is not shared by this device"))?;
    if e.paused || config.excluded.contains(environment) {
        return Err(invalid(
            "Environment is excluded or paused on its owning device",
        ));
    }
    let catalog: Vec<_> = r
        .catalog
        .iter()
        .filter(|c| c.environment == environment && c.home_enabled && c.enabled)
        .collect();
    let sources: Vec<Value> = catalog
        .iter()
        .flat_map(|c| managed_files::sources(c, adapters))
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()?;
    let roots: Vec<&str> = catalog
        .iter()
        .flat_map(|c| [c.home.as_str(), c.root.as_str()])
        .chain(
            r.projects
                .iter()
                .filter(|p| p.environment == environment && p.enabled)
                .map(|p| p.root.as_str()),
        )
        .collect();
    let metadata_allowed = |path: &str| roots.iter().any(|root| within(path, root));
    let provider = |root: &str| {
        e.providers
            .iter()
            .find(|p| !p.disabled && !p.paused && same(&p.root, root))
    };
    let action = string(req, "action")?;
    if action == "skill_identities" {
        let entries = serde_json::from_value(req["entries"].clone())?;
        let c = environments::registry::Coordinator::new(home.join(".harnesskit/environments"));
        return c.transaction(|r| {
            environments::skill_sources::receive_identities(r, entries);
            Ok(serde_json::to_value(environments::skill_sources::shared_identities(r, environment))?)
        });
    }
    if action == "extension_presence" {
        if !matches!(e.connection, Connection::Local) { return Err(invalid("Global installation inventory requires the native device environment")); }
        let allowed: Vec<&dyn AgentAdapter> = adapters.iter().filter(|a| catalog.iter().any(|c| c.name == a.name() && c.project.is_none() && same(&c.home, &a.base_dir().to_string_lossy()))).map(|a|a.as_ref()).collect();
        return environments::extension_presence::response(&allowed);
    }
    if action.starts_with("agent_install_") {
        if !matches!(e.connection, Connection::Local) { return Err(invalid("Queue installs on the native device environment")); }
        let job = &req["job"];
        let agents = job["agents"].as_array().ok_or_else(|| invalid("Target agents required"))?;
        for name in agents.iter().chain(std::iter::once(&job["installer"])) {
            let name = name.as_str().ok_or_else(|| invalid("Invalid agent"))?;
            let adapter = adapters.iter().find(|a| a.name() == name).ok_or_else(|| invalid("Agent unavailable"))?;
            let base = adapter.base_dir().to_string_lossy().into_owned();
            if !catalog.iter().any(|c| c.name == name && c.project.is_none() && same(&c.home, &base)) {
                return Err(invalid("Queue requires an enabled native agent home shared by the target"));
            }
        }
        return environments::agent_installs::receive(home, adapters, req);
    }
    if action == "extension_install" {
        if !matches!(e.connection, Connection::Local) { return Err(invalid("Install onto this environment from its native HarnessKit instance")); }
        if !catalog.iter().any(|c| Some(c.name.as_str()) == req["agent"].as_str() && c.project.is_none()) { return Err(invalid("Destination agent is not enabled for sharing")); }
        let adapter = adapters.iter().find(|a| Some(a.name()) == req["agent"].as_str())
            .ok_or_else(|| invalid("Destination agent is unavailable"))?;
        let base = adapter.base_dir().to_string_lossy().into_owned();
        if !catalog.iter().any(|c| Some(c.name.as_str()) == req["agent"].as_str() && c.project.is_none() && same(&c.home, &base)) {
            return Err(invalid("Device installation does not yet support this agent’s custom home. Install from the destination device instead."));
        }
        return environments::extension_installs::receive(adapters, req);
    }
    match action {
        "probe" => {}
        "expand_path" => {}
        "path_access" => {
            let paths = req["paths"]
                .as_array()
                .filter(|a| a.len() <= 4096)
                .ok_or_else(|| invalid("Too many paths"))?;
            for p in paths {
                let path = string(p, "path")?;
                // Metadata for disabled entries is permitted; contents are not.
                if !r
                    .catalog
                    .iter()
                    .filter(|c| c.environment == environment)
                    .any(|c| same(path, &c.home) || same(path, &c.root))
                    && !metadata_allowed(path)
                {
                    return Err(invalid("Path is not configured on the owning device"));
                }
            }
        }
        "browse_paths" => {
            if !metadata_allowed(string(req, "path")?) {
                return Err(invalid("Choose a path configured on the owning device"));
            }
        }
        "discover_projects" => {
            if !r.projects.iter().any(|p| {
                p.environment == environment
                    && p.enabled
                    && within(req["root"].as_str().unwrap_or(""), &p.root)
            }) {
                return Err(invalid(
                    "Add this project on its owning device before sharing it",
                ));
            }
        }
        "list" | "read" | "write" | "origins" => {
            let root = string(req, "root")?;
            if provider(root).is_none() {
                return Err(invalid(
                    "Skills directory is not enabled on the owning device",
                ));
            }
            if matches!(action, "read" | "write") {
                let name = string(req, "name")?;
                if name.is_empty()
                    || name.contains(['/', '\\', ':'])
                    || name == "."
                    || name == ".."
                    || name.starts_with(".hk-")
                {
                    return Err(invalid("Invalid skill name"));
                }
            }
        }
        "managed_scan" => {
            let requested = req["sources"]
                .as_array()
                .filter(|a| a.len() <= 4096)
                .ok_or_else(|| invalid("Invalid file inventory request"))?;
            for s in requested {
                if !sources.iter().any(|allowed| {
                    same(
                        allowed["root"].as_str().unwrap_or(""),
                        s["root"].as_str().unwrap_or(""),
                    ) && allowed["pattern"] == s["pattern"]
                        && allowed["category"] == s["category"]
                }) {
                    return Err(invalid(
                        "File inventory changed on the owning device; wait for discovery to refresh",
                    ));
                }
            }
        }
        "managed_read" | "managed_save" => {
            let path = string(req, "path")?;
            if !sources.iter().any(|s| source_allows(s, path)) {
                return Err(invalid("File is not a configured agent component"));
            }
        }
        "text_read" | "text_save" => {
            let root = string(req, "root")?;
            let file = string(req, "file")?;
            if file.contains(['/', '\\']) {
                return Err(invalid("Invalid configuration filename"));
            }
            let path = Path::new(root)
                .parent()
                .ok_or_else(|| invalid("Invalid skills directory"))?
                .join(file);
            if provider(root).is_none()
                || !sources
                    .iter()
                    .any(|s| source_allows(s, &path.to_string_lossy()))
            {
                return Err(invalid("File is not a configured agent component"));
            }
        }
        _ => return Err(invalid("Unsupported peer file operation")),
    }
    if !matches!(e.connection, Connection::Local) {
        // Only host-owned WSL is reachable here, never SSH or another peer.
        return super::super::transport::run(&e.connection, req.clone());
    }
    match action {
        "probe" => Ok(json!({"home":r.path_homes.get(environment),"os":e.os,
            "providers":e.providers.iter().map(|p| (&p.name,&p.root)).collect::<Vec<_>>(),
            "catalog":catalog,"disabled_providers":e.providers.iter().filter(|p| p.disabled).map(|p| &p.name).collect::<Vec<_>>() })),
        "expand_path" => {
            let path = string(req, "path")?;
            let home = r
                .path_homes
                .get(environment)
                .ok_or_else(|| invalid("Environment home unavailable"))?;
            Ok(json!(if path == "~" {
                home.clone()
            } else if let Some(tail) = path.strip_prefix("~/") {
                Path::new(home).join(tail).to_string_lossy().into_owned()
            } else {
                path.into()
            }))
        }
        "path_access" => Ok(json!(
            req["paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    let path = p["path"].as_str().unwrap();
                    if p["count"] == true {
                        nested::access(path, true)
                    } else if p["is_directory"] == false {
                        nested::component_access(path, "config", false)
                    } else {
                        nested::access(path, false)
                    }
                })
                .collect::<Vec<_>>()
        )),
        "browse_paths" => {
            let path = Path::new(string(req, "path")?);
            safe(path)?;
            // No fallback to an unshared parent when the requested directory is missing.
            let mut entries = vec![];
            for item in std::fs::read_dir(path)?.take(1000) {
                let item = item?;
                let ft = item.file_type()?;
                if ft.is_symlink() {
                    continue;
                }
                entries.push(json!({"name":item.file_name().to_string_lossy(),"path":item.path().to_string_lossy(),"is_directory":ft.is_dir()}));
            }
            Ok(
                json!({"path":path.to_string_lossy(),"parent":path.parent().filter(|p| metadata_allowed(&p.to_string_lossy())).map(|p|p.to_string_lossy()),"entries":entries,"truncated":false}),
            )
        }
        "discover_projects" => {
            // Shared project descriptors are authoritative, avoiding a second, broader scan.
            let found: Vec<Value> = r
                .projects
                .iter()
                .filter(|p| {
                    p.environment == environment
                        && p.enabled
                        && within(&p.root, req["root"].as_str().unwrap_or(""))
                })
                .map(|p| json!({"root":p.root,"agent":p.agent,"components":p.components}))
                .collect();
            Ok(json!(found))
        }
        "managed_scan" => {
            let requested = req["sources"].as_array().unwrap();
            for source in requested {
                safe(Path::new(string(source, "root")?))?;
            }
            let requested =
                serde_json::from_value::<Vec<managed_files::Source>>(req["sources"].clone())?;
            Ok(serde_json::to_value(managed_files::local_observe(
                &requested,
            ))?)
        }
        "managed_read" | "managed_save" | "text_read" | "text_save" => {
            let path = if action.starts_with("text_") {
                Path::new(string(req, "root")?)
                    .parent()
                    .unwrap()
                    .join(string(req, "file")?)
            } else {
                PathBuf::from(string(req, "path")?)
            };
            safe(&path)?;
            let allowed = [path.clone()];
            let text = if action.ends_with("save") {
                environments::save_text(
                    &path,
                    string(req, "expected")?,
                    string(req, "content")?,
                    &allowed,
                    &home.join(".harnesskit/comparison-history"),
                )?
            } else {
                environments::read_text(&path, &allowed)?
            };
            Ok(serde_json::to_value(text)?)
        }
        "list" => {
            let root = string(req, "root")?;
            safe(Path::new(root))?;
            Ok(json!(super::super::registry::list_provider(
                e,
                provider(root).unwrap()
            )?))
        }
        "origins" => Ok(json!({})),
        "read" | "write" => {
            let root = Path::new(string(req, "root")?);
            let path = root.join(string(req, "name")?);
            safe(&path)?;
            if action == "read" {
                return Ok(serde_json::to_value(folders::read_folder(&path)?)?);
            }
            let folder: Option<folders::Folder> = serde_json::from_value(req["folder"].clone())?;
            folders::replace_folder(
                &path,
                req["expected"].as_str(),
                folder.as_ref(),
                &home.join(".harnesskit/environments/history"),
            )?;
            Ok(json!(folder.as_ref().map(|f| &f.fingerprint)))
        }
        _ => Err(invalid("Unsupported peer operation")),
    }
}
