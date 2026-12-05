//! Opt-in desktop acceptance of real command UI routing and keyboard events.
use super::*;
static STAGE: std::sync::Mutex<u8> = std::sync::Mutex::new(0);
fn key(ctx: &egui::Context, key: egui::Key) {
    ctx.input_mut(|input| {
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        })
    });
}
pub(super) fn drive(app: &mut App, ctx: &egui::Context) {
    if std::env::var_os("ITOP_UI_COMMAND_TEST").is_none() || !app.unlocked {
        return;
    }
    let mut stage = STAGE.lock().unwrap();
    match *stage {
        0 => {
            app.open_commands(ctx);
            app.commands.query = "192.0.2.".into();
        }
        1 => {
            assert!(app.commands.open);
            key(ctx, egui::Key::ArrowDown);
        }
        2 => key(ctx, egui::Key::Enter),
        3 => {
            assert!(!app.commands.open, "Enter closes the command dialog");
            assert_eq!(
                app.selected, "visual-3",
                "ArrowDown and Enter select the second filtered server"
            );
            app.open_commands(ctx);
            app.commands.query = "no-command-or-server-matches-this".into();
        }
        4 => key(ctx, egui::Key::Enter),
        5 => {
            assert!(
                app.commands.open,
                "Enter with no results performs no action"
            );
            key(ctx, egui::Key::Escape);
        }
        6 => {
            assert!(!app.commands.open, "Escape closes the dialog");
            check_session_navigation(app);
            app.open_commands(ctx);
            app.commands.query = "artificial workspace search".into();
            app.search.credentials = "artificial account search".into();
            app.clear();
            app.call("lock", json!({}));
            assert!(!app.commands.open && app.commands.query.is_empty());
            assert!(
                app.search.credentials.is_empty()
                    && app.selected.is_empty()
                    && app.snapshot == json!({})
            );
            assert!(app.session_origin.is_none() && !app.session_workspace());
            std::fs::write(std::env::var("ITOP_UI_REPORT").unwrap(),json!({"filteredKeyboardNavigation":true,"enterWithoutResults":true,"escapeCloses":true,"sessionReturnNavigation":true,"lockClearsSearchAndCommands":true}).to_string()).unwrap();
            println!(
                "PASS native command dialog: filtered keyboard navigation, empty Enter, Escape and lock cleanup"
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        _ => {}
    }
    *stage += 1;
}

fn check_session_navigation(app: &mut App) {
    app.ssh_server = "visual-1".into();
    app.ssh_session = "test-ssh".into();
    app.ssh_connected = true;
    app.vnc_server = "visual-3".into();
    app.vnc_connected = true;
    app.show_home();
    app.show_session(Section::Ssh);
    app.return_from_session();
    assert_eq!(app.section, Section::Home);
    assert!(app.selected.is_empty());
    app.search.collection_view.open("Infrastruktur");
    for section in [Section::Notes, Section::AllKeys, Section::Collection] {
        app.selected = "visual-2".into();
        app.section = section;
        app.show_session(Section::Ssh);
        assert!(app.session_workspace() && app.selected == "visual-1");
        app.show_session(Section::Vnc);
        assert!(app.session_workspace() && app.selected == "visual-3");
        app.return_from_session();
        assert_eq!((app.section, app.selected.as_str()), (section, "visual-2"));
    }
    assert_eq!(app.search.collection_view.group, "Infrastruktur");
    app.show_session(Section::Vnc);
    // Selecting another row in the vault tree opens its overview.
    app.selected = "visual-1".into();
    app.section = Section::Overview;
    app.show_session(Section::Vnc);
    app.return_from_session();
    assert_eq!((app.section, app.selected.as_str()), (Section::Overview, "visual-1"));

    app.ssh_connected = false;
    app.show_session(Section::Ssh);
    assert!(app.session_workspace(), "finished shell history remains visible");
    assert!(!app.busy.contains("ssh-open") && !app.busy.contains("vnc-open"));
}
