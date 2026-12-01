use super::*;
use crate::environments::{catalog::CatalogEntry, folders::Folder, registry::Provider};
fn peer() -> Peer {
    Peer {
        id: "device-a".into(),
        name: "Test device".into(),
        address: "100.90.1.2".into(),
        credential: uuid::Uuid::new_v4().to_string(),
        incoming_hash: super::super::digest("a".repeat(64).as_bytes()),
    }
}
fn env() -> Environment {
    Environment {
        connection: Connection::Local,
        id: "local".into(),
        machine: "Fixture".into(),
        name: "Native".into(),
        os: "linux".into(),
        paused: false,
        providers: vec![],
    }
}
fn inventory_fixture() -> Inventory {
    Inventory {
        protocol: PROTOCOL,
        environments: vec![env()],
        catalog: vec![],
        projects: vec![],
        homes: BTreeMap::new(),
    }
}
fn fixture() -> (tempfile::TempDir, String, String) {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let base = home.join(".codex");
    let root = base.join("skills");
    std::fs::create_dir_all(root.join("example")).unwrap();
    std::fs::write(root.join("example/SKILL.md"), "old skill").unwrap();
    std::fs::write(base.join("config.toml"), "model = 'test'").unwrap();
    std::fs::write(base.join("auth.json"), "not shared").unwrap();
    let root = root.to_string_lossy().into_owned();
    let base = base.to_string_lossy().into_owned();
    coordinator(home)
        .transaction(|r| {
            let mut e = env();
            e.providers.push(Provider {
                id: "codex:0".into(),
                name: "codex".into(),
                root: root.clone(),
                scope: "global".into(),
                paused: false,
                disabled: false,
                last_error: None,
                last_scanned: None,
            });
            r.environments.push(e);
            r.catalog.push(CatalogEntry {
                id: "codex:0".into(),
                environment: "local".into(),
                name: "codex".into(),
                home: base.clone(),
                root: root.clone(),
                home_enabled: true,
                enabled: true,
                provider: Some("codex:0".into()),
                ..Default::default()
            });
            Ok(())
        })
        .unwrap();
    update(home, |_| Ok(())).unwrap();
    (t, base, root)
}
#[test]
fn device_codes_expire_lock_and_are_single_use() {
    let mut i = Invitation {
        code: "ABCDEF012345".into(),
        expires: Instant::now() + Duration::from_secs(60),
        attempts: 0,
    };
    assert!(i.accept("abcd-ef01-2345").is_ok());
    assert!(i.accept("ABCDEF012345").is_err());
    i.expires = Instant::now() + Duration::from_secs(60);
    i.attempts = 0;
    for _ in 0..5 {
        assert!(i.accept("wrong").is_err());
    }
    assert!(i.accept("ABCDEF012345").is_err());
    i.attempts = 0;
    i.expires = Instant::now();
    assert!(i.accept("ABCDEF012345").is_err());
}
#[test]
fn discovery_addresses_cannot_escape_tailscale() {
    for addr in [
        "127.0.0.1",
        "10.1.2.3",
        "example.com",
        "100.128.1.2",
        "100.63.1.2",
        "100.90.1.2:80",
    ] {
        assert!(tail_ip(addr).is_err());
    }
    assert!(tail_ip("100.64.0.1").is_ok());
    assert!(tail_ip("100.127.255.254").is_ok());
}
#[test]
fn tokens_require_pairing_source_address_and_revocation_takes_effect() {
    let t = tempfile::tempdir().unwrap();
    let p = peer();
    update(t.path(), |c| {
        c.peers.push(p.clone());
        Ok(())
    })
    .unwrap();
    let mut h = HeaderMap::new();
    let addr = p.address.parse().unwrap();
    assert!(authorized(t.path(), addr, &h).is_err());
    h.insert(
        "authorization",
        format!("Bearer {}", "a".repeat(64)).parse().unwrap(),
    );
    assert!(authorized(t.path(), addr, &h).is_ok());
    assert!(authorized(t.path(), "100.90.1.3".parse().unwrap(), &h).is_err());
    update(t.path(), |c| {
        c.peers.clear();
        Ok(())
    })
    .unwrap();
    assert!(authorized(t.path(), addr, &h).is_err());
    assert!(
        !std::fs::read_to_string(config_path(t.path()))
            .unwrap()
            .contains(&"a".repeat(64))
    );
}
#[test]
fn discovery_preserves_exclusion_rename_and_pause_on_reconnect() {
    let mut r = Registry::default();
    let p = peer();
    let id = format!("peer:{}:local", p.id);
    let excluded = BTreeSet::from([id.clone()]);
    merge_inventory(&mut r, &p, inventory_fixture(), &excluded).unwrap();
    assert!(r.environments[0].paused);
    r.environments[0].name = "My environment".into();
    merge_inventory(&mut r, &p, inventory_fixture(), &excluded).unwrap();
    assert_eq!(r.environments.len(), 1);
    assert!(r.environments[0].paused);
    assert_eq!(r.environments[0].name, "My environment");
    let mut incompatible = inventory_fixture();
    incompatible.protocol = 999;
    assert!(merge_inventory(&mut r, &p, incompatible, &excluded).is_err());
}
#[test]
fn exported_inventory_excludes_credentials_other_peers_and_user_exclusions() {
    let (t, _, _) = fixture();
    coordinator(t.path())
        .transaction(|r| {
            let mut e = env();
            e.id = "remote".into();
            e.connection = Connection::SshPassword {
                host: "host".into(),
                user: "private-account".into(),
                port: 22,
                credential: "private-reference".into(),
                host_key: "key".into(),
            };
            r.environments.push(e);
            Ok(())
        })
        .unwrap();
    let v = inventory(t.path()).unwrap();
    assert_eq!(v["environments"].as_array().unwrap().len(), 1);
    assert!(!v.to_string().contains("private-"));
    update(t.path(), |c| {
        c.excluded.insert("local".into());
        Ok(())
    })
    .unwrap();
    assert_eq!(inventory(t.path()).unwrap()["environments"], json!([]));
    assert!(files::execute(t.path(), &[], "local", &json!({"action":"probe"})).is_err());
}
#[test]
fn native_peer_reads_saves_and_rejects_stale_and_unapproved_files() {
    let (t, base, root) = fixture();
    let path = format!("{base}/config.toml");
    let old = files::execute(
        t.path(),
        &[],
        "local",
        &json!({"action":"managed_read","path":path,"root":base}),
    )
    .unwrap();
    let save = json!({"action":"managed_save","path":path,"root":base,"expected":old["revision"],"content":"model = 'updated'"});
    let next = files::execute(t.path(), &[], "local", &save).unwrap();
    assert_ne!(old["revision"], next["revision"]);
    assert!(files::execute(t.path(), &[], "local", &save).is_err());
    for path in [
        format!("{base}/auth.json"),
        format!("{root}/../auth.json"),
        t.path()
            .join(".harnesskit/peers.json")
            .to_string_lossy()
            .into_owned(),
    ] {
        assert!(
            files::execute(
                t.path(),
                &[],
                "local",
                &json!({"action":"managed_read","path":path,"root":base})
            )
            .is_err()
        );
    }
    assert!(files::execute(t.path(),&[],"local",&json!({"action":"managed_scan","sources":[{"root":base,"pattern":"*","category":"config"}]})).is_err());
}
#[test]
fn native_peer_skill_round_trip_uses_folder_conflicts_and_rejects_traversal() {
    let (t, _, root) = fixture();
    let read = json!({"action":"read","root":root,"name":"example"});
    let folder = files::execute(t.path(), &[], "local", &read).unwrap();
    let next = Folder::new(BTreeMap::from([(
        "SKILL.md".into(),
        b"updated skill".to_vec(),
    )]));
    let write = json!({"action":"write","root":root,"name":"example","expected":folder["fingerprint"],"folder":next});
    files::execute(t.path(), &[], "local", &write).unwrap();
    assert!(files::execute(t.path(), &[], "local", &write).is_err());
    assert_eq!(
        files::execute(t.path(), &[], "local", &read).unwrap()["fingerprint"],
        json!(next.fingerprint)
    );
    assert!(
        files::execute(
            t.path(),
            &[],
            "local",
            &json!({"action":"write","root":root,"name":"../escape","expected":null,"folder":next})
        )
        .is_err()
    );
}
#[cfg(unix)]
#[test]
fn native_peer_rejects_symlink_ancestors() {
    let (t, base, _) = fixture();
    let file = Path::new(&base).join("config.toml");
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(t.path().join(".harnesskit/peers.json"), &file).unwrap();
    assert!(
        files::execute(
            t.path(),
            &[],
            "local",
            &json!({"action":"managed_read","path":file,"root":base})
        )
        .is_err()
    );
}

#[test]
fn malformed_inputs_identify_source_without_disclosing_payload() {
    for source in ["Tailscale status output", "Saved device pairing settings (peers.json)"] {
        let err = parse_json::<Value>(b"private payload", source).unwrap_err().to_string();
        assert!(err.contains(source));
        assert!(!err.contains("private payload"));
    }
}
