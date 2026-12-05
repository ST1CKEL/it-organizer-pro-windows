//! Real native text entry and Enter submission against a temporary backend vault.
use super::*;
static STAGE: std::sync::Mutex<u8> = std::sync::Mutex::new(0);
const PASSWORD: &str = "itop-ui-keyboard-passphrase";
fn focus(ctx: &egui::Context, name: &str) -> bool {
    if let Some(id) = ctx.data(|data| data.get_temp::<egui::Id>(egui::Id::unique(name))) {
        ctx.memory_mut(|memory| memory.request_focus(id));
        true
    } else {
        false
    }
}
fn paste(ctx: &egui::Context) {
    ctx.input_mut(|input| input.events.push(egui::Event::Paste(PASSWORD.into())));
}
fn enter(ctx: &egui::Context) {
    ctx.input_mut(|input| {
        input.events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        })
    });
}
pub(super) fn drive(app: &mut App, ctx: &egui::Context) {
    if std::env::var("ITOP_UI_VIEW").unwrap_or_default() != "lock-keyboard" {
        return;
    }
    assert!(
        app.error.is_empty(),
        "keyboard authentication failed: {}",
        app.error
    );
    let mut stage = STAGE.lock().unwrap();
    match *stage {
        0 if app.status.get("workspace").is_some() && focus(ctx, "test-lock-password-id") => {
            *stage = 1
        }
        1 => {
            paste(ctx);
            *stage = 2;
        }
        2 => {
            assert_eq!(app.password, PASSWORD);
            enter(ctx);
            *stage = 3;
        }
        3 => {
            let confirmation = ctx.data(|data| {
                data.get_temp::<egui::Id>(egui::Id::unique("test-lock-confirmation-id"))
            });
            assert!(
                confirmation.is_some() && ctx.memory(|memory| memory.focused()) == confirmation
            );
            paste(ctx);
            *stage = 4;
        }
        4 => {
            assert_eq!(app.confirm, PASSWORD);
            enter(ctx);
            *stage = 5;
        }
        5 if app.unlocked => {
            app.clear();
            app.call("lock", json!({}));
            app.call("status", json!({}));
            *stage = 6;
        }
        6 if !app.unlocked
            && !app.busy.contains("lock")
            && app.status["workspace"]["exists"] == true
            && focus(ctx, "test-lock-password-id") =>
        {
            *stage = 7
        }
        7 => {
            paste(ctx);
            *stage = 8;
        }
        8 => {
            assert_eq!(app.password, PASSWORD);
            enter(ctx);
            *stage = 9;
        }
        9 if app.unlocked => {
            assert!(app.password.is_empty() && app.confirm.is_empty());
            app.clear();
            app.call("lock", json!({}));
            std::fs::write(std::env::var("ITOP_UI_REPORT").unwrap(),json!({"nativePasswordEntry":true,"nativeConfirmationEntry":true,"enterCreatesWorkspace":true,"enterUnlocksWorkspace":true,"passphraseClearedAfterSubmit":true}).to_string()).unwrap();
            println!(
                "PASS native lock screen: text entry, confirmation, Enter creation, Enter unlock and cleared form values"
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            *stage = 10;
        }
        _ => {}
    }
    std::fs::write(format!("{}.progress",std::env::var("ITOP_UI_REPORT").unwrap()),json!({"stage":*stage,"unlocked":app.unlocked,"exists":app.status["workspace"]["exists"],"busy":app.busy.iter().collect::<Vec<_>>()}).to_string()).unwrap();
}
