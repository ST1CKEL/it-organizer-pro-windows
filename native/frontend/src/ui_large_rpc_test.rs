//! Actual large snapshot, keyboard edit, save and encrypted reopen.
use super::*;
use std::sync::Mutex;
struct State {
    step: u8,
    started: Option<Instant>,
    digest: [u8; 32],
}
static STATE: Mutex<State> = Mutex::new(State {
    step: 0,
    started: None,
    digest: [0; 32],
});
const NAME: &str = "Große Dokumentation – über die Oberfläche bearbeitet";
fn key(ctx: &egui::Context, key: egui::Key, modifiers: egui::Modifiers) {
    ctx.input_mut(|i| {
        i.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        })
    });
}
fn activate(ctx: &egui::Context, name: &str) -> bool {
    let id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("team-action", name))));
    let enabled = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(("team-enabled", name))))
        .unwrap_or(false);
    if let Some(id) = id.filter(|_| enabled) {
        ctx.memory_mut(|m| m.request_focus(id));
        key(ctx, egui::Key::Enter, egui::Modifiers::NONE);
        true
    } else {
        false
    }
}
fn digest(server: &Value) -> [u8; 32] {
    let mut hash = Sha256::new();
    for note in server["notes"].as_array().unwrap() {
        hash.update(note["id"].as_str().unwrap().as_bytes());
        hash.update(note["text"].as_str().unwrap().as_bytes());
    }
    hash.finalize().into()
}
pub fn drive(app: &mut App, ctx: &egui::Context) {
    let mut state = STATE.lock().unwrap();
    let start = *state.started.get_or_insert_with(Instant::now);
    assert!(
        start.elapsed() < Duration::from_secs(140),
        "large RPC UI timed out at {}: {}",
        state.step,
        app.error
    );
    if std::env::var_os("ITOP_TEST_PROTOCOL_FAILURE").is_some() {
        if state.step == 0 && app.unlocked {
            app.secret = "artificial-fault-test-secret".into();
            app.copy_text(app.secret.clone(), true);
            app.call("fault-response", json!({}));
            state.step = 1;
        } else if state.step == 1 && app.bridge.is_none() {
            assert!(!app.unlocked && app.snapshot == json!({}) && app.secret.is_empty());
            assert!(
                app.clipboard
                    .as_mut()
                    .unwrap()
                    .get_text()
                    .unwrap_or_default()
                    != "artificial-fault-test-secret"
            );
            assert!(!app.error.is_empty());
            let eof =
                PathBuf::from(std::env::var("ITOP_DATA_DIR").unwrap()).join("backend-eof.json");
            assert!(
                eof.exists(),
                "Fatal bridge failure must close backend stdin"
            );
            std::fs::write(std::env::var("ITOP_UI_LARGE_RPC_REPORT").unwrap(),json!({"malformedReplyDetected":true,"frontendLockedAndCleared":true,"clipboardCleared":true,"backendStdinClosed":true}).to_string()).unwrap();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            state.step = 2;
        }
        return;
    }
    assert!(app.error.is_empty(), "large RPC UI error: {}", app.error);
    let old = state.step;
    match state.step {
        0 if app.unlocked => {
            assert!(serde_json::to_vec(&app.snapshot).unwrap().len() > 40_000_000);
            app.selected = s(&app.snapshot["servers"][0], "id");
            app.section = Section::Overview;
            let server = app.server();
            assert_eq!(server["notes"].as_array().unwrap().len(), 80);
            state.digest = digest(&server);
            app.form = Some(forms::server(server, &app.snapshot));
            state.step = 1;
        }
        1 if app.form.is_some() => {
            if let Some(id) = ctx
                .data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("team-action", "field-name"))))
            {
                ctx.memory_mut(|m| m.request_focus(id));
                key(ctx, egui::Key::A, egui::Modifiers::COMMAND);
                ctx.input_mut(|i| i.events.push(egui::Event::Text(NAME.into())));
                state.step = 2;
            }
        }
        2 if app
            .form
            .as_ref()
            .is_some_and(|f| f.fields.iter().any(|v| v.name == "name" && v.value == NAME)) =>
        {
            if activate(ctx, "form-submit") {
                state.step = 3;
            }
        }
        3 if app.form.is_none() && !app.busy.contains("snapshot") && app.unlocked => {
            let server = app.server();
            assert_eq!(s(&server, "name"), NAME);
            assert_eq!(digest(&server), state.digest);
            app.call("lock", json!({}));
            state.step = 4;
        }
        4 if !app.unlocked => {
            assert!(app.snapshot == json!({}));
            app.call("unlock", json!({"password":"ui-test-passphrase-only"}));
            state.step = 5;
        }
        5 if app.unlocked => {
            let server = &app.snapshot["servers"][0];
            assert_eq!(s(server, "name"), NAME);
            assert_eq!(digest(server), state.digest);
            assert!(app.snapshot["credentials"][0].get("secret").is_none());
            std::fs::write(std::env::var("ITOP_UI_LARGE_RPC_REPORT").unwrap(),json!({"actualSnapshotOver40MB":true,"keyboardServerEdit":true,"largeSaveThroughBridge":true,"allNoteBytesPreserved":true,"encryptedReopen":true,"secretExcluded":true}).to_string()).unwrap();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            state.step = 6;
        }
        _ => {}
    }
    if old != state.step {
        eprintln!("LARGE RPC stage {old} -> {}", state.step);
    }
}
