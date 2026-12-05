//! External desktop changes are made by the host, never injected as egui theme input.
use super::*;
use std::sync::Mutex;
struct State {
    initialized: bool,
    step: u64,
    since: Option<Instant>,
    draft: u8,
    requested_connections: bool,
    ssh: String,
    vnc: String,
}
static STATE: Mutex<State> = Mutex::new(State {
    initialized: false,
    step: u64::MAX,
    since: None,
    draft: 0,
    requested_connections: false,
    ssh: String::new(),
    vnc: String::new(),
});
const DRAFT: &str = "Ungespeicherte Eingabe bleibt beim Farbschemawechsel erhalten";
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
pub fn drive(app: &mut App, ctx: &egui::Context) {
    let path = PathBuf::from(std::env::var("ITOP_UI_SYSTEM_THEME_CONFIG").unwrap());
    let config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let output = PathBuf::from(s(&config, "output"));
    let step = config["step"].as_u64().unwrap();
    let mut state = STATE.lock().unwrap();
    assert!(app.error.is_empty(), "theme test error: {}", app.error);
    if !app.unlocked {
        return;
    }
    if !state.initialized {
        app.selected = s(&config, "server");
        app.preferences.density = preferences::Density::Compact;
        app.preferences.reduce_motion = true;
        app.save_preferences(ctx);
        app.section = Section::Settings;
        state.initialized = true;
    }
    if config["openConnections"] == true {
        if !state.requested_connections {
            app.call(
                "ssh-open",
                json!({"id":config["server"],"columns":80,"rows":24}),
            );
            app.call("vnc-open", json!({"id":config["server"]}));
            state.requested_connections = true;
            return;
        }
        if state.ssh.is_empty() {
            if !app.ssh_connected || !app.vnc_connected {
                return;
            }
            state.ssh = app.ssh_session.clone();
            state.vnc = app.vnc_session.clone();
            app.section = Section::Settings;
        }
        assert!(app.ssh_connected && app.vnc_connected);
        assert_eq!(app.ssh_session, state.ssh);
        assert_eq!(app.vnc_session, state.vnc);
    }
    if s(&config, "mode") == "desktop" && step >= 2 && app.form.is_some() {
        app.end_form();
        return;
    }
    if state.step != step {
        state.step = step;
        state.since = None;
    }
    let preference = match s(&config, "preference").as_str() {
        "light" => preferences::Theme::Light,
        "dark" => preferences::Theme::Dark,
        _ => preferences::Theme::System,
    };
    if app.preferences.theme != preference {
        activate(ctx, &format!("theme-{}", preference.label()));
        return;
    }
    std::fs::write(
        output.join(format!("preference-{step}.json")),
        json!({"preference":s(&config,"preference")}).to_string(),
    )
    .unwrap();
    if !output.join(format!("go-{step}")).exists() {
        return;
    }
    let since = *state.since.get_or_insert_with(Instant::now);
    let expected = config["dark"].as_bool().unwrap();
    let portal = config["portal"].as_u64();
    let system = app.system_theme(ctx);
    let system_matches = match portal {
        Some(1) => system == Some(egui::Theme::Dark),
        Some(2) => system == Some(egui::Theme::Light),
        _ => system.is_none(),
    };
    assert!(
        since.elapsed() < Duration::from_secs(15),
        "desktop theme not followed: step {step}, expected dark {expected}, actual {}, system {system:?}",
        app.dark
    );
    if app.dark != expected || !system_matches {
        return;
    }
    let theme = if expected {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    assert_eq!(ctx.theme(), theme);
    let style = ctx.style_of(theme);
    assert_eq!(style.visuals.dark_mode, expected);
    assert_eq!(app.selected, s(&config, "server"));
    assert_eq!(app.preferences.density, preferences::Density::Compact);
    assert!(app.preferences.reduce_motion);
    assert_eq!(style.animation_time, 0.0);
    assert_eq!(
        preferences::Preferences::load(&app.preferences_dir).theme,
        preference
    );
    if s(&config, "mode") == "desktop" && step == 0 {
        if state.draft == 0 {
            app.form = Some(forms::server(app.server(), &app.snapshot));
            state.draft = 1;
            return;
        }
        if state.draft == 1 {
            if let Some(id) = ctx
                .data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("team-action", "field-name"))))
            {
                ctx.memory_mut(|m| m.request_focus(id));
                key(ctx, egui::Key::A, egui::Modifiers::COMMAND);
                ctx.input_mut(|i| i.events.push(egui::Event::Text(DRAFT.into())));
                state.draft = 2;
            }
            return;
        }
        if !app
            .form
            .as_ref()
            .unwrap()
            .fields
            .iter()
            .any(|f| f.name == "name" && f.value == DRAFT)
        {
            return;
        }
    }
    let observed = output.join(format!("observed-{step}.json"));
    if observed.exists() {
        return;
    }
    if s(&config, "mode") == "desktop" && step == 1 {
        assert!(
            app.form
                .as_ref()
                .unwrap()
                .fields
                .iter()
                .any(|f| f.name == "name" && f.value == DRAFT)
        );
        assert_eq!(s(&app.server(), "name"), "Farbschema-Prüfung");
    }
    if step <= 1 {
        let image = output.join(format!("theme-{step}.png"));
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |screen| {
                let bytes: Vec<u8> = screen.pixels.iter().flat_map(|p| p.to_array()).collect();
                image::save_buffer(
                    image,
                    &bytes,
                    screen.size[0] as u32,
                    screen.size[1] as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }),
        ));
    }
    let mut report = json!({"themeMatched":true,"preferencePersisted":true,"selectionPreserved":true,"densityAndMotionPreserved":true});
    if s(&config, "mode") == "desktop" && step == 1 {
        report["openDraftPreserved"] = json!(true);
    }
    if config["openConnections"] == true {
        report["actualSshAndVncPreserved"] = json!(true);
    }
    std::fs::write(observed, report.to_string()).unwrap();
    eprintln!("SYSTEM THEME observed step {step} dark={expected} system={system:?}");
    if config["last"] == true {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
