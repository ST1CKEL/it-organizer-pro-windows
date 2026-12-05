//! Opt-in end-to-end desktop checks against disposable loopback servers.
use super::*;
static STATE: std::sync::Mutex<(u8, Option<Instant>, Option<Instant>)> =
    std::sync::Mutex::new((0, None, None));
fn shot(ctx: &egui::Context, config: &Value, name: &str) {
    let path = PathBuf::from(s(config, "output")).join(name);
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
        egui::ScreenshotCallback::new(move |screen| {
            let rgba: Vec<u8> = screen
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_array())
                .collect();
            image::save_buffer(
                path,
                &rgba,
                screen.size[0] as u32,
                screen.size[1] as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }),
    ));
}
pub fn drive(app: &mut App, ctx: &egui::Context) {
    let config: Value = serde_json::from_slice(
        &std::fs::read(std::env::var("ITOP_UI_LIVE_CONFIG").unwrap()).unwrap(),
    )
    .unwrap();
    let mut state = STATE.lock().unwrap();
    let started = *state.1.get_or_insert_with(Instant::now);
    assert!(
        started.elapsed() < Duration::from_secs(100),
        "live desktop test timed out at stage {}: {}",
        state.0,
        app.error
    );
    assert!(
        app.error.is_empty(),
        "live desktop backend error: {}",
        app.error
    );
    if state.0 == 0 && app.unlocked && !list(&app.snapshot, "servers").is_empty() {
        app.selected = s(&config, "ssh");
        app.section = Section::Ssh;
        app.call("ssh-open", json!({"id":config["ssh"]}));
        state.0 = 1;
    }
    let (contents, alternate) = app.terminal.test_state();
    match state.0 {
        1 if app.ssh_connected => {
            app.ssh_pending
                .extend_from_slice(b"printf 'ITOP-shell-ready\\n'\r");
            state.0 = 2;
        }
        2 if contents.contains("ITOP-shell-ready") => {
            app.ssh_pending
                .extend(format!("vim -u NONE -i NONE {}\r", s(&config, "document")).as_bytes());
            state.0 = 3;
        }
        3 if alternate => {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1000.0, 720.0)));
            app.ssh_pending
                .extend_from_slice(b"iITOP native VM vim\x1b:wq\r");
            state.0 = 4;
        }
        4 if !alternate => {
            app.ssh_pending.extend(
                format!(
                    "cat {}; rm -f -- {}; printf '\\nITOP-vim-verified\\n'\r",
                    s(&config, "document"),
                    s(&config, "document")
                )
                .as_bytes(),
            );
            state.0 = 5;
        }
        5 if contents.contains("ITOP-vim-verified") && contents.contains("ITOP native VM vim") => {
            app.ssh_pending.extend_from_slice(b"htop\r");
            state.0 = 6;
        }
        6 if alternate && contents.contains("Load average") => {
            shot(ctx, &config, "live-ssh-htop.png");
            state.2 = Some(Instant::now());
            state.0 = 7;
        }
        7 if state.2.unwrap().elapsed() > Duration::from_millis(700) => {
            app.ssh_pending.extend_from_slice(b"q");
            state.0 = 8;
        }
        8 if !alternate => {
            app.selected = s(&config, "ssh");
            app.section = Section::Vnc;
            app.call("vnc-open", json!({"id":config["ssh"]}));
            state.0 = 9;
        }
        9 | 12 | 15
            if app.vnc_connected
                && !app.busy.contains("vnc-open")
                && app.vnc_size == [640, 360]
                && app.vnc_texture.is_some() =>
        {
            assert!(app.ssh_connected, "VNC preserves independent SSH");
            app.vnc_input.buttons_at([73, 91], 1);
            app.vnc_input.key(0xff09, true);
            app.vnc_input.key(0xff09, false);
            state.2 = Some(Instant::now());
            state.0 += 1;
        }
        10 | 13 | 16 if state.2.unwrap().elapsed() > Duration::from_millis(700) => {
            let name = match state.0 {
                10 => "live-vnc-same-server.png",
                13 => "live-vnc-gateway.png",
                _ => "live-vnc-direct.png",
            };
            shot(ctx, &config, name);
            app.vnc_input.buttons_at([73, 91], 0);
            state.2 = Some(Instant::now());
            state.0 += 1;
        }
        11 | 14 if state.2.unwrap().elapsed() > Duration::from_millis(500) => {
            app.selected = s(&config, "gateway");
            assert!(
                app.ssh_connected && app.vnc_connected,
                "selection preserves sessions"
            );
            let ssh_session = app.ssh_session.clone();
            let vnc_session = app.vnc_session.clone();
            let vnc_server = app.vnc_server.clone();
            app.show_session(Section::Ssh);
            assert_eq!(app.selected, s(&config, "ssh"));
            assert_eq!(app.section, Section::Ssh);
            app.show_session(Section::Vnc);
            assert_eq!(app.selected, vnc_server);
            assert_eq!(app.section, Section::Vnc);
            assert_eq!(app.ssh_session, ssh_session);
            assert_eq!(app.vnc_session, vnc_session);
            assert!(
                !app.busy.contains("ssh-open") && !app.busy.contains("vnc-open"),
                "returning to a session must not reconnect"
            );
            let id = if state.0 == 11 {
                s(&config, "target")
            } else {
                s(&config, "direct")
            };
            app.selected = id.clone();
            app.call("vnc-open", json!({"id":id}));
            app.vnc_texture = None;
            app.vnc_pending = None;
            if state.0 == 11 {
                app.sidebar_open = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(820.0, 620.0)));
            }
            state.0 += 1;
        }
        17 if state.2.unwrap().elapsed() > Duration::from_millis(500) => {
            assert!(app.busy.insert("remote-close".into()));
            assert!(!app.disconnect_remote(Section::Vnc));
            assert!(
                app.vnc_connected && app.ssh_connected,
                "busy disconnect must not hide a live backend session"
            );
            app.busy.remove("remote-close");
            assert!(app.disconnect_remote(Section::Vnc));
            assert!(app.ssh_connected);
            app.selected = s(&config, "ssh");
            app.section = Section::Ssh;
            app.ssh_pending.extend_from_slice(b"exit\r");
            state.0 = 18;
        }
        18 if !app.ssh_connected => {
            assert!(
                !app.terminal.test_state().0.is_empty(),
                "normal exit retains terminal contents"
            );
            app.call("ssh-open", json!({"id":config["ssh"]}));
            app.call("vnc-open", json!({"id":config["target"]}));
            state.0 = 19;
        }
        19 if app.ssh_connected && app.vnc_connected && !app.busy.contains("vnc-open") => {
            app.call("lock", json!({}));
            state.0 = 20;
        }
        20 if !app.unlocked => {
            assert!(!app.ssh_connected && !app.vnc_connected);
            assert!(app.terminal.test_state().0.is_empty());
            std::fs::write(PathBuf::from(s(&config,"output")).join("live-result.json"), json!({"realSsh":true,"bash":true,"vimInsertSaveResize":true,"htop":true,"vncSameServer":true,"vncGateway":true,"vncDirect":true,"selectionPreservesSessions":true,"independentDisconnect":true,"normalExit":true,"lockClearsUi":true,"sessionNavigationWithoutReconnect":true,"disconnectBusyGuard":true}).to_string()).unwrap();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            state.0 = 21;
        }
        _ => {}
    }
    if state.0 < 21 {
        std::fs::write(
            PathBuf::from(s(&config, "output")).join("live-progress.json"),
            json!({"stage":state.0,"contents":contents,"alternate":alternate}).to_string(),
        )
        .unwrap();
    }
    ctx.request_repaint_after(Duration::from_millis(30));
}
