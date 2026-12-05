use std::{
    io::Write,
    process::{Command, Stdio},
};
fn invoke(path: &std::path::Path, password: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_itop-legacy-import"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        child.stdin.take().unwrap(),
        "{}",
        serde_json::json!({"path":path,"password":password})
    )
    .unwrap();
    child.wait_with_output().unwrap()
}
#[test]
fn reads_existing_age_files_without_plaintext_files_or_password_arguments() {
    let path = std::env::temp_dir().join(format!("itop-legacy-fixture-{}.age", std::process::id()));
    let plain = serde_json::to_vec(&serde_json::json!({
        "format": "it-organizer-complete-backup", "version": 1,
        "catalog": {"version": 1, "keys": [], "servers": [{
            "name": "Git-Migration", "host": "192.0.2.45",
            "repositories": [
                {"name": "SSH ohne Benutzer", "remote": "ssh://git.example/ops/app.git"},
                {"name": "SCP ohne Benutzer", "remote": "git.example:ops/app.git"},
                {"name": "SSH mit Benutzer", "remote": "ssh://git@git.example/ops/app.git"}
            ]
        }]}, "audit": []
    })).unwrap();
    let mut recipient = age::scrypt::Recipient::new(age::secrecy::SecretString::from(
        "fixture-backup-passphrase".to_owned(),
    ));
    recipient.set_work_factor(10); // Fast fixture; production imports preserve the legacy file's factor.
    let mut bytes = age::encrypt(&recipient, &plain).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    if let Ok(output) = std::env::var("ITOP_LEGACY_TEST_FIXTURE") {
        std::fs::write(output, &bytes).unwrap();
    }
    let result = invoke(&path, "fixture-backup-passphrase");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, plain);
    assert!(!invoke(&path, "wrong-passphrase").status.success());
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&path, &bytes).unwrap();
    assert!(!invoke(&path, "fixture-backup-passphrase").status.success());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn excessive_scrypt_cost_is_rejected_before_allocation() {
    let path = std::env::temp_dir().join(format!("itop-legacy-cost-{}.age", std::process::id()));
    std::fs::write(&path,b"age-encryption.org/v1\n-> scrypt rF0/NwblUHHTpgQgRpe5CQ 30\nqW9eVsT0NVb/Vswtw8kPIxUnaYmm9Px1dYmq2+4+qZA\n--- 38TpQMxQRRNMfmYYpBX6DDrPx4/QY5UmJnhPyVoX/cw\n00000000000000000000000000000000").unwrap();
    assert!(!invoke(&path, "fixture-password").status.success());
    std::fs::remove_file(path).unwrap();
}
