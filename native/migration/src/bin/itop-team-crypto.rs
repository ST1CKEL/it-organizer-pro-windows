//! age encryption for explicitly selected shared workspaces. Secrets use anonymous pipes only.
use age::secrecy::ExposeSecret;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::{Read, Write};
use zeroize::{Zeroize, Zeroizing};

const MAX_PLAIN: usize = 40_000_000;
const MAX_CIPHER: usize = 41_000_000;
const MAX_INPUT: usize = 56_000_000;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(serde::Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
    Identity {},
    Encrypt {
        recipients: Vec<String>,
        plaintext: String,
    },
    Decrypt {
        identity: String,
        ciphertext: String,
    },
}
impl Drop for Request {
    fn drop(&mut self) {
        match self {
            Self::Encrypt { plaintext, .. } => plaintext.zeroize(),
            Self::Decrypt { identity, .. } => identity.zeroize(),
            Self::Identity {} => (),
        }
    }
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Response {
    Identity { recipient: String, identity: String },
    Encrypted { ciphertext: String },
    Decrypted { plaintext: String },
}
impl Drop for Response {
    fn drop(&mut self) {
        match self {
            Self::Identity { identity, .. } => identity.zeroize(),
            Self::Decrypted { plaintext } => plaintext.zeroize(),
            Self::Encrypted { .. } => (),
        }
    }
}

fn decode(value: &str, limit: usize) -> Result<Zeroizing<Vec<u8>>> {
    if value.len() > limit.div_ceil(3) * 4 {
        return Err("Daten überschreiten das Größenlimit.");
    }
    let bytes = Zeroizing::new(
        STANDARD
            .decode(value)
            .map_err(|_| "Ungültige Base64-Daten.")?,
    );
    if bytes.len() > limit {
        return Err("Daten überschreiten das Größenlimit.");
    }
    Ok(bytes)
}

fn encrypt(recipients: &[String], plaintext: &[u8]) -> Result<Vec<u8>> {
    if recipients.is_empty() || recipients.len() > 64 || plaintext.len() > MAX_PLAIN {
        return Err("Ein bis 64 Empfänger und ein begrenzter Datenbestand sind erforderlich.");
    }
    let mut unique = std::collections::HashSet::new();
    let recipients = recipients
        .iter()
        .map(|value| {
            if !unique.insert(value) {
                return Err("Empfänger darf nur einmal vorkommen.");
            }
            value
                .parse::<age::x25519::Recipient>()
                .map_err(|_| "Ungültiger öffentlicher age-Empfänger.")
        })
        .collect::<Result<Vec<_>>>()?;
    let encryptor =
        age::Encryptor::with_recipients(recipients.iter().map(|r| r as &dyn age::Recipient))
            .map_err(|_| "Empfänger konnten nicht verwendet werden.")?;
    let mut output = Vec::new();
    let mut writer = encryptor
        .wrap_output(&mut output)
        .map_err(|_| "Verschlüsselung fehlgeschlagen.")?;
    writer
        .write_all(plaintext)
        .map_err(|_| "Verschlüsselung fehlgeschlagen.")?;
    writer
        .finish()
        .map_err(|_| "Verschlüsselung fehlgeschlagen.")?;
    if output.len() > MAX_CIPHER {
        return Err("Verschlüsselter Datenbestand ist zu groß.");
    }
    Ok(output)
}

fn decrypt(identity: &str, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if ciphertext.len() > MAX_CIPHER {
        return Err("Verschlüsselter Datenbestand ist zu groß.");
    }
    let identity = identity
        .parse::<age::x25519::Identity>()
        .map_err(|_| "Ungültige age-Identität.")?;
    let decryptor = age::Decryptor::new(ciphertext)
        .map_err(|_| "Verschlüsselter Datenbestand ist ungültig.")?;
    let reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|_| "Keine Freigabe für diese Identität oder Datenbestand beschädigt.")?;
    let mut plain = Zeroizing::new(Vec::new());
    reader
        .take((MAX_PLAIN + 1) as u64)
        .read_to_end(&mut plain)
        .map_err(|_| "Keine Freigabe für diese Identität oder Datenbestand beschädigt.")?;
    if plain.len() > MAX_PLAIN {
        return Err("Entschlüsselter Datenbestand ist zu groß.");
    }
    Ok(plain)
}

fn process(request: &Request) -> Result<Zeroizing<Vec<u8>>> {
    let response = match request {
        Request::Identity {} => {
            let identity = age::x25519::Identity::generate();
            Response::Identity {
                recipient: identity.to_public().to_string(),
                identity: identity.to_string().expose_secret().to_string(),
            }
        }
        Request::Encrypt {
            recipients,
            plaintext,
        } => {
            let plain = decode(plaintext, MAX_PLAIN)?;
            Response::Encrypted {
                ciphertext: STANDARD.encode(encrypt(recipients, &plain)?),
            }
        }
        Request::Decrypt {
            identity,
            ciphertext,
        } => {
            let cipher = decode(ciphertext, MAX_CIPHER)?;
            Response::Decrypted {
                plaintext: STANDARD.encode(decrypt(identity, &cipher)?),
            }
        }
    };
    let mut output = Zeroizing::new(Vec::new());
    serde_json::to_writer(&mut *output, &response)
        .map_err(|_| "Antwort konnte nicht geschrieben werden.")?;
    Ok(output)
}

fn run() -> Result<()> {
    let mut input = Zeroizing::new(Vec::new());
    std::io::stdin()
        .take((MAX_INPUT + 1) as u64)
        .read_to_end(&mut input)
        .map_err(|_| "Anfrage konnte nicht gelesen werden.")?;
    if input.len() > MAX_INPUT {
        return Err("Anfrage überschreitet das Größenlimit.");
    }
    let request =
        serde_json::from_slice::<Request>(&input).map_err(|_| "Ungültiges Anfrageformat.")?;
    let output = process(&request)?;
    std::io::stdout()
        .write_all(&output)
        .map_err(|_| "Antwort konnte nicht geschrieben werden.")
}
fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_recipients_and_revocation() {
        let owner = age::x25519::Identity::generate();
        let member = age::x25519::Identity::generate();
        let other = age::x25519::Identity::generate();
        let secret = b"Gemeinsamer Tresor: \xf0\x9f\x94\x91 secret-value";
        let encrypted = encrypt(
            &[
                owner.to_public().to_string(),
                member.to_public().to_string(),
            ],
            secret,
        )
        .unwrap();
        assert!(!encrypted.windows(secret.len()).any(|s| s == secret));
        assert_eq!(
            &*decrypt(owner.to_string().expose_secret(), &encrypted).unwrap(),
            secret
        );
        assert_eq!(
            &*decrypt(member.to_string().expose_secret(), &encrypted).unwrap(),
            secret
        );
        assert!(decrypt(other.to_string().expose_secret(), &encrypted).is_err());
        let next = encrypt(
            &[owner.to_public().to_string()],
            b"new secret after revocation",
        )
        .unwrap();
        assert!(decrypt(member.to_string().expose_secret(), &next).is_err());
        assert_eq!(
            &*decrypt(owner.to_string().expose_secret(), &next).unwrap(),
            b"new secret after revocation"
        );
    }

    #[test]
    fn tampering_and_truncation_are_rejected() {
        let key = age::x25519::Identity::generate();
        let mut bytes = encrypt(&[key.to_public().to_string()], &[42; 140000]).unwrap();
        let original = bytes.clone();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert!(decrypt(key.to_string().expose_secret(), &bytes).is_err());
        for size in [0, 20, original.len() - 1, original.len() - 65536] {
            assert!(decrypt(key.to_string().expose_secret(), &original[..size]).is_err());
        }
    }

    #[test]
    fn validate_options_and_sizes() {
        let key = age::x25519::Identity::generate();
        let recipient = key.to_public().to_string();
        assert!(encrypt(&[], b"x").is_err());
        assert!(encrypt(&vec![recipient.clone(); 65], b"x").is_err());
        assert!(encrypt(&[recipient.clone(), recipient], b"x").is_err());
        assert!(encrypt(&["invalid-recipient".into()], b"x").is_err());
        assert!(decrypt("invalid-secret-identity", b"x").is_err());
        assert!(decode("YWJj", 2).is_err());
        assert!(decode("!!", 10).is_err());
        assert!(
            serde_json::from_str::<Request>(r#"{"operation":"identity","extra":"secret"}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<Request>(r#"{"operation":"unknown"}"#).is_err());
        let oversized = vec![0; MAX_PLAIN + 1];
        assert!(encrypt(&[key.to_public().to_string()], &oversized).is_err());
    }

    #[test]
    fn empty_and_stream_boundary_roundtrips() {
        let key = age::x25519::Identity::generate();
        for size in [0, 1, 65535, 65536, 65537, 131072] {
            let plain = vec![0x7e; size];
            let encrypted = encrypt(&[key.to_public().to_string()], &plain).unwrap();
            assert_eq!(
                &*decrypt(key.to_string().expose_secret(), &encrypted).unwrap(),
                &plain
            );
        }
    }
}
