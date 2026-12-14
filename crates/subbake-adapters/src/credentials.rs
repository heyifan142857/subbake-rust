//! Secret Service references are scoped to the provider and its destinations.
//! Neither the secret nor a config-supplied command is passed on the command line.
use crate::{AdapterError, AdapterResult, BackendConfig};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const PREFIX: &str = "secret-service:";

pub fn is_reference(value: &str) -> bool {
    value.starts_with(PREFIX)
}

fn scope(config: &BackendConfig) -> String {
    let mut digest = Sha256::new();
    for value in [
        config.id.as_str(),
        config.base_url.as_deref().unwrap_or_default(),
        config.endpoint_url.as_deref().unwrap_or_default(),
        config.api_format.map(|f| f.as_str()).unwrap_or_default(),
    ] {
        digest.update(value.as_bytes());
        digest.update([0]);
    }
    hex(&digest.finalize())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
pub fn new_reference() -> AdapterResult<String> {
    let mut bytes = [0; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{PREFIX}{}", hex(&bytes)))
}

fn unavailable() -> AdapterError {
    AdapterError::invalid_input(
        "Cannot access the system keyring. Install secret-tool and unlock Secret Service, or use an environment variable.",
    )
}

pub fn access(
    config: &BackendConfig,
    reference: &str,
    store: Option<&str>,
) -> AdapterResult<String> {
    let id = reference
        .strip_prefix(PREFIX)
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(unavailable)?;
    let mut cmd = Command::new("/usr/bin/secret-tool");
    if store.is_some() {
        cmd.args(["store", "--label=SubBake API key"]);
    } else {
        cmd.arg("lookup");
    }
    let mut child = cmd
        .args([
            "application",
            "subbake",
            "credential",
            id,
            "scope",
            &scope(config),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unavailable())?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let result = (|| {
        if let Some(mut input) = child.stdin.take()
            && let Some(key) = store
        {
            input.write_all(key.as_bytes()).map_err(|_| unavailable())?;
        }
        while child.try_wait().map_err(|_| unavailable())?.is_none() {
            if Instant::now() >= deadline {
                return Err(unavailable());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let output = child.wait_with_output().map_err(|_| unavailable())?;
    result?;
    if !output.status.success() {
        return Err(unavailable());
    }
    let text = String::from_utf8(output.stdout).map_err(|_| unavailable())?;
    if store.is_none() && text.trim().is_empty() {
        return Err(unavailable());
    }
    Ok(text.trim().to_owned())
}

#[test]
fn changing_destinations_invalidates_keyring_scope() {
    let mut b = BackendConfig::new("demo", "test");
    let first = scope(&b);
    b.endpoint_url = Some("https://example.org".into());
    assert_ne!(first, scope(&b));
}
