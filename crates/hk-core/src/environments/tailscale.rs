//! Resolve desktop-bundled and standalone Tailscale clients without a login shell.
use crate::HkError;
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
fn candidates(platform: &str, home: Option<PathBuf>, program_files: Option<PathBuf>, local_app_data: Option<PathBuf>) -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(if platform == "windows" { "tailscale.exe" } else { "tailscale" })];
    match platform {
        "macos" => {
            paths.extend(["/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale", "/Applications/Tailscale.app/Contents/MacOS/Tailscale"].map(PathBuf::from));
            if let Some(home) = home { paths.push(home.join("Applications/Tailscale.app/Contents/MacOS/Tailscale")); }
        }
        "windows" => {
            paths.push(program_files.unwrap_or_else(|| PathBuf::from(r"C:\Program Files")).join("Tailscale/tailscale.exe"));
            if let Some(local) = local_app_data { paths.push(local.join("Tailscale/tailscale.exe")); }
        }
        _ => {
            paths.extend(["/usr/bin/tailscale", "/usr/local/bin/tailscale", "/snap/bin/tailscale", "/mnt/c/Program Files/Tailscale/tailscale.exe"].map(PathBuf::from));
        }
    }
    paths.dedup();
    paths
}
fn select_status(paths: Vec<PathBuf>, mut run: impl FnMut(&std::path::Path) -> Result<Value, HkError>) -> Result<Value, HkError> {
    let mut last = None;
    for path in paths {
        match run(&path) {
            Ok(value) if value["BackendState"].is_string() => return Ok(value),
            Ok(_) => last = Some(HkError::Network("Tailscale returned an unrecognized status response".into())),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| HkError::Network("Install Tailscale (desktop app or CLI) and connect it before pairing.".into())))
}
pub(super) fn status() -> Result<Value, HkError> {
    let paths = candidates(std::env::consts::OS, dirs::home_dir(), std::env::var_os("ProgramFiles").map(PathBuf::from), std::env::var_os("LOCALAPPDATA").map(PathBuf::from));
    // Skip absent absolute candidates; PATH lookup is performed by Command.
    let paths = paths.into_iter().filter(|p| !p.is_absolute() || p.is_file()).collect();
    select_status(paths, |path| {
        let mut cmd = crate::command(path);
        // Supported by the macOS desktop binary; harmless for standalone clients.
        cmd.env("TAILSCALE_BE_CLI", "true");
        let out = super::transport::bounded_output(cmd.args(["status", "--json"]), Duration::from_secs(5))
            .map_err(|_| HkError::Network("Tailscale could not be queried. Install its desktop app or CLI and ensure its service is running.".into()))?;
        if !out.status.success() { return Err(HkError::Network("Tailscale status failed. Open Tailscale and check its connection.".into())); }
        serde_json::from_slice(&out.stdout).map_err(|_| HkError::Network("Tailscale status output was not JSON. No usable desktop or CLI client responded.".into()))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_native_install_locations_without_shell_path() {
        let mac = candidates("macos",Some("/Users/test".into()),None,None);
        assert!(mac.contains(&"/opt/homebrew/bin/tailscale".into()));
        assert!(mac.contains(&"/Users/test/Applications/Tailscale.app/Contents/MacOS/Tailscale".into()));
        let win = candidates("windows",None,Some("D:/Programs".into()),Some("D:/Local".into()));
        assert!(win.contains(&PathBuf::from("D:/Programs/Tailscale/tailscale.exe")));
        assert!(win.contains(&PathBuf::from("D:/Local/Tailscale/tailscale.exe")));
        assert!(candidates("linux",None,None,None).contains(&"/usr/bin/tailscale".into()));
    }
    #[test]
    fn falls_back_after_invalid_client_but_preserves_disconnected_status() {
        let mut calls=0;
        let result=select_status(vec!["broken".into(),"working".into(),"unused".into()], |_| {
            calls+=1;
            if calls==1 { Err(HkError::Network("bad output".into())) } else { Ok(serde_json::json!({"BackendState":"NeedsLogin"})) }
        }).unwrap();
        assert_eq!(calls,2); assert_eq!(result["BackendState"],"NeedsLogin");
    }
}
