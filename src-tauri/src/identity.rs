use sha2::{Digest, Sha256};

/// This PC's hardware ID: Windows' MachineGuid, hashed so the raw value never
/// leaves the machine. It survives reinstalling Wingest, so one PC always
/// resolves to the same Mapache device.
pub fn hardware_id() -> String {
    match machine_guid() {
        Some(guid) => format!("windows:{}", digest(&guid)),
        None => format!("app:{}", uuid::Uuid::new_v4()),
    }
}

/// A friendly name for this PC, used to name its device.
pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "PC".to_string())
}

fn digest(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"mapache-wingest:");
    h.update(value.trim().to_ascii_lowercase().as_bytes());
    hex::encode(&h.finalize()[..16])
}

#[cfg(windows)]
fn machine_guid() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Cryptography",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .and_then(|k| k.get_value::<String, _>("MachineGuid"))
        .ok()
        .filter(|g| !g.trim().is_empty())
}

#[cfg(target_os = "macos")]
fn machine_guid() -> Option<String> {
    let out = std::process::Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find(|l| l.contains("IOPlatformUUID"))
        .and_then(|l| l.split('"').nth(3))
        .map(str::to_string)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn machine_guid() -> Option<String> {
    std::fs::read_to_string("/etc/machine-id").ok()
}
