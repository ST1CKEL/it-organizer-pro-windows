//! Format compatibility only. Application logic and the new vault live in C#.
use std::io::{Read, Write};
use zeroize::{Zeroize, Zeroizing};
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    path: String,
    password: String,
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = Zeroizing::new(String::new());
    std::io::stdin().take(100000).read_to_string(&mut input)?;
    let mut request: Request = serde_json::from_str(&input)?;
    let metadata = std::fs::symlink_metadata(&request.path)?;
    if !metadata.is_file()
        || metadata.len() > 25_000_000
        || request.password.is_empty()
        || request.password.len() > 4096
    {
        return Err("Ungültige Datei oder Passphrase".into());
    }
    let bytes = std::fs::read(&request.path)?;
    let mut identity = age::scrypt::Identity::new(age::secrecy::SecretString::from(
        std::mem::take(&mut request.password),
    ));
    identity.set_max_work_factor(20);
    let plain = Zeroizing::new(age::decrypt(&identity, &bytes).map_err(
        |_| "Passphrase falsch, Sicherung beschädigt oder age-Arbeitsfaktor nicht unterstützt",
    )?);
    if plain.len() > 25_000_000 {
        return Err("Sicherung ist zu groß".into());
    }
    std::io::stdout().write_all(&plain)?;
    request.password.zeroize();
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
