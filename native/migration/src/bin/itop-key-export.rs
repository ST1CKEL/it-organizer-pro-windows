//! Re-encrypt standard OpenSSH keys in memory; secrets travel only over anonymous pipes.
use std::io::{Read, Write};
use zeroize::Zeroizing;
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    pem: String,
    old_password: String,
    password: String,
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = Zeroizing::new(String::new());
    std::io::stdin().take(100_000).read_to_string(&mut input)?;
    let request: Request = serde_json::from_str(&input)?;
    let old = Zeroizing::new(request.old_password);
    let password = Zeroizing::new(request.password);
    let pem = Zeroizing::new(request.pem);
    if !(12..=1024).contains(&password.chars().count()) {
        return Err("Export-Passphrase muss 12 bis 1.024 Zeichen enthalten".into());
    }
    let key = ssh_key::PrivateKey::from_openssh(pem.as_str()).map_err(|_| "Für diesen Schlüssel das verschlüsselte Schlüsselpaket verwenden; der Standardexport benötigt OpenSSH-Format.")?;
    let key = if key.is_encrypted() {
        key.decrypt(old.as_bytes())
            .map_err(|_| "Schlüssel-Passphrase ist ungültig")?
    } else {
        key
    };
    let encrypted = key.encrypt(&mut ssh_key::rand_core::OsRng, password.as_bytes())?;
    let output = encrypted.to_openssh(ssh_key::LineEnding::LF)?;
    std::io::stdout().write_all(output.as_bytes())?;
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
