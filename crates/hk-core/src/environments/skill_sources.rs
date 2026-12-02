use super::registry::{Coordinator, Registry};
use crate::HkError;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub name: String,
    pub folder: String,
    pub url: String,
    pub content: String,
}
fn content_id(bytes: &[u8]) -> String {
    super::digest(
        String::from_utf8_lossy(bytes)
            .replace("\r\n", "\n")
            .as_bytes(),
    )
}
fn index(root: &Path, base: &str) -> Result<Vec<Candidate>, HkError> {
    let mut entries = vec![];
    for entry in walkdir::WalkDir::new(root).max_depth(8).follow_links(false) {
        let entry = entry.map_err(|e| HkError::Internal(e.to_string()))?;
        if !entry.file_type().is_file() || entry.file_name() != "SKILL.md" {
            continue;
        }
        let dir = entry.path().parent().unwrap();
        let folder = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let name = crate::scanner::parse_skill_name(entry.path()).unwrap_or_else(|| folder.clone());
        let relative = dir
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        entries.push(Candidate {
            name,
            folder,
            url: if relative.is_empty() {
                base.into()
            } else {
                format!("{base}/{relative}")
            },
            content: content_id(&std::fs::read(entry.path())?),
        });
    }
    Ok(entries)
}
// Only confirm cached automatic matches when every observed copy has matching
// SKILL.md content. A shared folder name alone is not provenance.
pub fn apply_cached(r: &mut Registry) {
    for skill in &mut r.skills {
        if skill.identity_confirmed || skill.original.is_some() {
            continue;
        }
        let members: Vec<_> = skill
            .members
            .iter()
            .filter(|m| !m.excluded && m.fingerprint.is_some())
            .collect();
        if members.is_empty() {
            continue;
        }
        let matches: std::collections::BTreeSet<_> = r
            .skill_source_index
            .iter()
            .filter(|candidate| {
                (candidate.name == skill.name || candidate.folder == skill.name)
                    && members.iter().all(|m| {
                        skill
                            .revisions
                            .iter()
                            .rev()
                            .find_map(|revision| {
                                revision
                                    .snapshot
                                    .as_ref()
                                    .filter(|s| Some(&s.fingerprint) == m.fingerprint.as_ref())
                            })
                            .and_then(|s| s.files.get("SKILL.md"))
                            .is_some_and(|bytes| content_id(bytes) == candidate.content)
                    })
            })
            .map(|c| c.url.clone())
            .collect();
        if matches.len() == 1 {
            skill.identity_confirmed = true;
            r.skill_identity_sources
                .insert(skill.id.clone(), matches.into_iter().next().unwrap());
        }
    }
}
fn checkout(url: &str) -> Result<(tempfile::TempDir, std::path::PathBuf, String), HkError> {
    if !url.starts_with("https://github.com/") {
        return Err(HkError::Validation(
            "Updating requires a GitHub source URL".into(),
        ));
    }
    let parts: Vec<_> = url
        .trim_start_matches("https://github.com/")
        .split('/')
        .collect();
    if parts.len() < 2
        || parts
            .iter()
            .any(|p| p.is_empty() || *p == ".." || p.contains(['?', '#', '\\']))
        || (parts.len() > 2 && (parts.len() < 4 || parts[2] != "tree"))
    {
        return Err(HkError::Validation(
            "Use a GitHub repository or tree URL".into(),
        ));
    }
    let git_url = format!("https://github.com/{}/{}", parts[0], parts[1]);
    let temp = tempfile::tempdir()?;
    let repo = temp.path().join("repo");
    let dest = repo.to_string_lossy();
    if parts.len() > 2 {
        crate::git::run(
            None,
            &[
                "clone", "--depth", "1", "--branch", parts[3], "--", &git_url, &dest,
            ],
        )?;
    } else {
        crate::manager::shallow_clone(&git_url, &repo)?;
    }
    let branch = if parts.len() > 2 {
        parts[3].to_string()
    } else {
        crate::git::run(Some(&repo), &["rev-parse", "--abbrev-ref", "HEAD"])?
            .trim()
            .to_string()
    };
    let subpath = if parts.len() > 4 {
        parts[4..].join("/")
    } else {
        String::new()
    };
    let root = repo.join(&subpath);
    let base = format!(
        "{git_url}/tree/{branch}{}",
        if subpath.is_empty() {
            String::new()
        } else {
            format!("/{subpath}")
        }
    );
    // The clone is disposable; repository internals are never part of a skill update.
    std::fs::remove_dir_all(repo.join(".git"))?;
    Ok((temp, root, base))
}
fn unindexed_sources(r: &Registry) -> Vec<String> {
    r.skill_identity_sources.values().chain(r.recent_skill_sources.iter())
        .filter(|url| url.starts_with("https://github.com/") && !r.skill_source_index.iter().any(|entry| entry.url == **url || entry.url.starts_with(&format!("{}/", url.trim_end_matches('/')))))
        .cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}
// Older versions saved identity URLs without building a repository index.
// Fetch them outside the registry lock; failure preserves the saved identity.
pub fn backfill(c: &Coordinator) -> Result<(), HkError> {
    let sources = unindexed_sources(&c.overview()?.registry);
    for source in sources {
        let loaded = (|| {
            let (_temp, root, base) = checkout(source.trim_end_matches('/'))?;
            index(&root, &base)
        })();
        match loaded {
            Ok(entries) => c.transaction(|r| {
                for entry in entries {
                    r.skill_source_index.retain(|old| old.url != entry.url);
                    r.skill_source_index.push(entry);
                }
                if !r.recent_skill_sources.contains(&source) { r.recent_skill_sources.insert(0, source.clone()); r.recent_skill_sources.truncate(20); }
                apply_cached(r);
                Ok(())
            })?,
            Err(error) => eprintln!("Saved skill source lookup: {error}"),
        }
    }
    Ok(())
}
pub fn confirm(c: &Coordinator, id: &str, source: Option<String>) -> Result<(), HkError> {
    let source = source.map(|s| s.trim().trim_end_matches('/').to_owned());
    if source
        .as_ref()
        .is_some_and(|s| s.is_empty() || s.len() > 2048 || s.chars().any(char::is_control))
    {
        return Err(HkError::Validation(
            "Supply a source URL or canonical skill ID (up to 2048 characters)".into(),
        ));
    }
    let mut candidates = vec![];
    if let Some(url) = source
        .as_deref()
        .filter(|s| s.starts_with("https://github.com/"))
    {
        let (_temp, root, base) = checkout(url)?;
        candidates = index(&root, &base)?;
    }
    c.transaction(|r| {
        let skill = r.skills.iter_mut().find(|s| s.id == id).ok_or_else(|| HkError::NotFound("Skill".into()))?;
        let resolved = if source.as_ref().is_some_and(|s| s.starts_with("https://github.com/")) {
            let matches: Vec<_> = candidates.iter().filter(|entry| entry.name == skill.name || entry.folder == skill.name).collect();
            if matches.len() != 1 { return Err(HkError::Validation(format!("Found {} matches for {}. Supply the specific skill folder URL or a canonical ID.", matches.len(), skill.name))); }
            Some(matches[0].url.clone())
        } else { source.clone() };
        skill.identity_confirmed = true;
        if let Some(resolved) = resolved { r.skill_identity_sources.insert(id.into(), resolved); }
        if let Some(source) = source.as_ref().filter(|s| s.starts_with("https://")) {
            r.recent_skill_sources.retain(|s| s != source);
            r.recent_skill_sources.insert(0, source.clone());
            r.recent_skill_sources.truncate(20);
        }
        for candidate in &candidates {
            r.skill_source_index.retain(|old| old.url != candidate.url);
            r.skill_source_index.push(candidate.clone());
        }
        apply_cached(r);
        Ok(())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_parent_urls_are_backfilled_once_and_deduplicated() {
        let mut r = Registry::default();
        let root = "https://github.com/owner/repo/tree/main/skills".to_string();
        r.skill_identity_sources.insert("one".into(), root.clone());
        r.skill_identity_sources.insert("two".into(), root.clone());
        assert_eq!(unindexed_sources(&r), vec![root.clone()]);
        r.skill_source_index.push(Candidate { name: "one".into(), folder: "one".into(), url: format!("{root}/one"), content: "digest".into() });
        assert!(unindexed_sources(&r).is_empty());
    }
    #[test]
    fn indexes_nested_skills_without_installing_or_collapsing_duplicate_names() {
        let temp = tempfile::tempdir().unwrap();
        for path in ["one/example", "two/example"] {
            std::fs::create_dir_all(temp.path().join(path)).unwrap();
            std::fs::write(
                temp.path().join(path).join("SKILL.md"),
                "---\nname: example\n---\nBody",
            )
            .unwrap();
        }
        let entries = index(temp.path(), "https://github.com/owner/repo/tree/main").unwrap();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].url, entries[1].url);
        assert_eq!(entries[0].content, entries[1].content);
        assert_eq!(content_id(b"a\r\nb"), content_id(b"a\nb"));
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct UpdatePreview {
    pub source: String,
    pub snapshot: super::folders::Folder,
    pub expected: std::collections::BTreeMap<String, String>,
}
pub fn preview_update(c: &Coordinator, id: &str, source: Option<String>) -> Result<(), HkError> {
    let registry = c.overview()?.registry;
    let skill = registry
        .skills
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| HkError::NotFound("Skill".into()))?;
    let source = source
        .or_else(|| registry.skill_identity_sources.get(id).cloned())
        .ok_or_else(|| HkError::Validation("Supply a source URL for this identity".into()))?;
    let (_temp, root, base) = checkout(source.trim().trim_end_matches('/'))?;
    let candidates = index(&root, &base)?;
    let matches: Vec<_> = candidates
        .iter()
        .filter(|entry| entry.name == skill.name || entry.folder == skill.name)
        .collect();
    if matches.len() != 1 {
        return Err(HkError::Validation(
            "Source must contain one matching skill; choose its folder URL".into(),
        ));
    }
    let resolved = &matches[0].url;
    let relative = resolved
        .strip_prefix(&base)
        .unwrap()
        .trim_start_matches('/');
    let snapshot = super::folders::read_folder(&root.join(relative))?
        .ok_or_else(|| HkError::NotFound("Source skill folder".into()))?;
    let expected = skill
        .members
        .iter()
        .filter_map(|m| m.fingerprint.as_ref().map(|f| (m.id.clone(), f.clone())))
        .collect();
    let preview = UpdatePreview {
        source: resolved.clone(),
        snapshot,
        expected,
    };
    c.transaction(|r| {
        r.skill_update_previews.insert(id.into(), preview);
        Ok(())
    })
}
pub fn apply_update(
    c: &Coordinator,
    id: &str,
    member_id: &str,
    fingerprint: &str,
) -> Result<(), HkError> {
    c.transaction(|r| {
        let preview = r.skill_update_previews.get(id).cloned().ok_or_else(|| HkError::NotFound("Update preview".into()))?;
        if preview.snapshot.fingerprint != fingerprint { return Err(HkError::Conflict("Preview changed; review it again".into())); }
        let skill = r.skills.iter().find(|s| s.id == id).cloned().ok_or_else(|| HkError::NotFound("Skill".into()))?;
        let member = skill.members.iter().find(|m| m.id == member_id).ok_or_else(|| HkError::NotFound("Installation".into()))?;
        let expected = preview.expected.get(member_id).ok_or_else(|| HkError::Conflict("Installation was not in this preview".into()))?;
        if member.fingerprint.as_ref() != Some(expected) { return Err(HkError::Conflict("Installation changed; fetch a new preview".into())); }
        let env = r.environments.iter().find(|e| e.id == member.environment).ok_or_else(|| HkError::NotFound("Environment".into()))?;
        let provider = env.providers.iter().find(|p| p.id == member.provider).ok_or_else(|| HkError::NotFound("Provider".into()))?;
        if env.paused || provider.paused || provider.disabled || member.excluded || member.error.is_some() { return Err(HkError::Validation("Select an available, participating installation".into())); }
        if matches!(env.connection, super::transport::Connection::Local) {
            let path = super::registry::local_installation_path(provider, &skill.name, &member.path)?;
            super::folders::replace_folder(&path, Some(expected), Some(&preview.snapshot), &c.root.join("history"))?;
        } else {
            super::transport::run(&env.connection, serde_json::json!({"action":"write","root":provider.root,"name":skill.name,"expected":expected,"folder":preview.snapshot}))?;
        }
        let skill = r.skills.iter_mut().find(|s| s.id == id).unwrap();
        skill.revisions.push(super::registry::Revision { number: skill.revisions.last().map(|r| r.number + 1).unwrap_or(1), environment: member.environment.clone(), path: Some(member.path.clone()), captured_at: chrono::Utc::now().to_rfc3339(), snapshot: Some(preview.snapshot.clone()) });
        skill.members.iter_mut().find(|m| m.id == member_id).unwrap().fingerprint = Some(preview.snapshot.fingerprint);
        r.skill_identity_sources.insert(id.into(), preview.source);
        r.skill_update_previews.remove(id);
        Ok(())
    })
}

#[cfg(test)]
mod matching_tests {
    use super::super::{
        folders::Folder,
        registry::{Member, Revision, Skill},
    };
    use super::*;
    #[test]
    fn remembers_sources_but_only_confirms_unique_matching_content() {
        let snapshot = Folder::new(std::collections::BTreeMap::from([(
            "SKILL.md".into(),
            b"example".to_vec(),
        )]));
        let make = |id: &str| Skill {
            id: id.into(),
            name: id.into(),
            scope: "global".into(),
            original: None,
            stopped: false,
            identity_confirmed: false,
            members: vec![Member {
                id: id.into(),
                environment: "env".into(),
                provider: "codex".into(),
                path: "/unused".into(),
                excluded: false,
                fingerprint: Some(snapshot.fingerprint.clone()),
                previous: None,
                error: None,
                scanned_at: None,
                provenance: None,
            }],
            revisions: vec![Revision {
                number: 1,
                environment: "env".into(),
                path: None,
                captured_at: "now".into(),
                snapshot: Some(snapshot.clone()),
            }],
        };
        let mut registry = Registry { version: 1, ..Registry::default() };
        registry.skills = vec![
            make("one"),
            make("two"),
            make("ambiguous"),
            make("different"),
        ];
        for name in ["one", "two", "ambiguous", "different"] {
            registry.skill_source_index.push(Candidate {
                name: name.into(),
                folder: name.into(),
                url: format!("https://example.test/{name}"),
                content: content_id(if name == "different" {
                    b"other"
                } else {
                    b"example"
                }),
            });
        }
        let mut duplicate = registry.skill_source_index[2].clone();
        duplicate.url.push_str("/duplicate");
        registry.skill_source_index.push(duplicate);
        apply_cached(&mut registry);
        assert!(registry.skills[0].identity_confirmed && registry.skills[1].identity_confirmed);
        assert!(!registry.skills[2].identity_confirmed && !registry.skills[3].identity_confirmed);
        let temp = tempfile::tempdir().unwrap();
        let c = Coordinator::new(temp.path().into());
        c.transaction(|r| {
            *r = registry;
            r.skill_update_previews.insert(
                "one".into(),
                UpdatePreview {
                    source: "source".into(),
                    snapshot: snapshot.clone(),
                    expected: std::collections::BTreeMap::from([("one".into(), "stale".into())]),
                },
            );
            Ok(())
        })
        .unwrap();
        assert!(matches!(
            apply_update(&c, "one", "one", &snapshot.fingerprint),
            Err(HkError::Conflict(_))
        ));
    }
}

pub fn shared_identities(r: &Registry, environment: &str) -> Vec<Candidate> {
    let mut result = vec![];
    for skill in r.skills.iter().filter(|s| s.identity_confirmed && !s.stopped) {
        let Some(source) = r.skill_identity_sources.get(&skill.id) else { continue; };
        for member in skill.members.iter().filter(|m| m.environment == environment && !m.excluded && m.error.is_none()) {
            if let Some(bytes) = skill.revisions.iter().rev().filter_map(|v| v.snapshot.as_ref()).find(|f| Some(&f.fingerprint) == member.fingerprint.as_ref()).and_then(|f| f.files.get("SKILL.md")) {
                result.push(Candidate { name: skill.name.clone(), folder: skill.name.clone(), url: source.clone(), content: content_id(bytes) });
            }
        }
    }
    result
}
pub fn receive_identities(r: &mut Registry, entries: Vec<Candidate>) {
    for entry in entries.into_iter().filter(|e| !e.url.is_empty() && e.url.len() <= 2048 && e.content.len() == 64) {
        if !r.skill_source_index.iter().any(|old| old.url == entry.url && old.name == entry.name && old.content == entry.content) { r.skill_source_index.push(entry); }
    }
    apply_cached(r);
}
pub fn sync_identities(home: &Path) -> Result<(), HkError> {
    let c = Coordinator::new(home.join(".harnesskit/environments"));
    let r = c.overview()?.registry;
    let entries: Vec<_> = r.environments.iter().filter(|e| matches!(e.connection, super::transport::Connection::Local) && !e.paused).flat_map(|e| shared_identities(&r, &e.id)).collect();
    for env in r.environments.iter().filter(|e| !e.paused) {
        if let super::transport::Connection::Peer { device, environment } = &env.connection {
            let response = super::peer::run(home, device, environment, serde_json::json!({"action":"skill_identities","entries":entries}));
            if let Ok(value) = response {
                let incoming: Vec<Candidate> = serde_json::from_value(value)?;
                c.transaction(|r| { receive_identities(r, incoming); Ok(()) })?;
            }
        }
    }
    Ok(())
}
