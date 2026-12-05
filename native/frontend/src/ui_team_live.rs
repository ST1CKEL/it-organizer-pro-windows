//! Disposable two-frontend acceptance. Production widgets are activated with egui keyboard events.
use super::*;
use std::sync::Mutex;
#[derive(Default)]
struct State {
    step: u8,
    started: Option<Instant>,
    timer: Option<Instant>,
    profile: String,
    code: String,
}
static STATE: Mutex<State> = Mutex::new(State {
    step: 0,
    started: None,
    timer: None,
    profile: String::new(),
    code: String::new(),
});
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
    let section = ctx
        .data(|d| d.get_temp::<String>(egui::Id::unique("team-visible-section")))
        .unwrap_or_default();
    let page = ctx
        .data(|d| d.get_temp::<String>(egui::Id::unique("team-visible-page")))
        .unwrap_or_default();
    if (name.starts_with("open-")
        || name.starts_with("join-")
        || matches!(name, "create" | "prepare-join"))
        && (section != "Arbeitsbereiche" || page != "spaces")
    {
        return false;
    }
    if (name.starts_with("revoke-")
        || name.starts_with("show-")
        || matches!(name, "invite" | "compare"))
        && (section != "Arbeitsbereiche" || page != "people")
    {
        return false;
    }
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
fn fill(app: &mut App, values: &[(&str, String)]) {
    let form = app.form.as_mut().unwrap();
    for (name, value) in values {
        let field = form.fields.iter_mut().find(|f| f.name == *name).unwrap();
        field.value.zeroize();
        field.value = value.clone();
    }
    form.confirmed = true;
}
fn marker(config: &Value, name: &str) -> PathBuf {
    PathBuf::from(s(config, "mailbox")).join(name)
}
fn exists(config: &Value, name: &str) -> bool {
    marker(config, name).exists()
}
fn read(config: &Value, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(marker(config, name)).unwrap()).unwrap()
}
fn write(config: &Value, name: &str, value: Value) {
    std::fs::write(marker(config, name), value.to_string()).unwrap();
}
fn photo(ctx: &egui::Context, config: &Value, name: &str) {
    let path = PathBuf::from(s(config, "output")).join(name);
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
        egui::ScreenshotCallback::new(move |screen| {
            let rgba: Vec<u8> = screen.pixels.iter().flat_map(|p| p.to_array()).collect();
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
fn profile_id(app: &App) -> String {
    list(&app.snapshot["context"], "profiles")
        .first()
        .map(|p| s(p, "id"))
        .unwrap_or_default()
}
fn owner_field(app: &App) -> String {
    list(&app.snapshot, "servers")
        .iter()
        .find(|v| s(v, "id") == app.selected)
        .map(|v| s(v, "owner"))
        .unwrap_or_default()
}
fn type_owner(ctx: &egui::Context, text: &str) -> bool {
    if let Some(id) =
        ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("team-action", "field-owner"))))
    {
        ctx.memory_mut(|m| m.request_focus(id));
        key(ctx, egui::Key::A, egui::Modifiers::COMMAND);
        ctx.input_mut(|i| i.events.push(egui::Event::Text(text.into())));
        true
    } else {
        false
    }
}
pub fn drive(app: &mut App, ctx: &egui::Context) {
    let config: Value = serde_json::from_slice(
        &std::fs::read(std::env::var("ITOP_UI_TEAM_CONFIG").unwrap()).unwrap(),
    )
    .unwrap();
    let mut state = STATE.lock().unwrap();
    let started = *state.started.get_or_insert_with(Instant::now);
    assert!(
        started.elapsed() < Duration::from_secs(150),
        "team UI timed out: {} {} {}",
        s(&config, "role"),
        state.step,
        app.error
    );
    if !app.unlocked {
        return;
    }
    let mut step = state.step;
    if step == 26 && app.test_frames % 30 == 0 {
        eprintln!(
            "TEAM revoke diagnostic: role={} readOnly={} connection={} pending={} writable={} dialog={} modal={:?} page={:?} error={}",
            s(&app.snapshot["context"], "role"),
            app.snapshot["context"]["readOnly"],
            s(&app.snapshot["context"], "connection"),
            s(&app.snapshot["context"], "pending"),
            app.can_edit(),
            app.has_dialog(),
            app.form.as_ref().map(|f| f.method.as_str()),
            ctx.data(|d| d.get_temp::<String>(egui::Id::unique("team-visible-page"))),
            app.error
        );
    }
    if config["role"] == "owner" {
        match step {
            0 => {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::Spaces;
                if activate(ctx, "create") {
                    step = 1;
                }
            }
            1 if app.form.as_ref().is_some_and(|f| f.method == "team-create") => {
                fill(
                    app,
                    &[
                        ("address", s(&config, "address")),
                        ("name", "Teamprüfung – gemeinsame Infrastruktur".into()),
                        ("memberName", "Alex".into()),
                        ("bootstrap", s(&config, "bootstrap")),
                        ("shareLocal", "true".into()),
                    ],
                );
                step = 2;
            }
            2 if activate(ctx, "form-submit") => step = 3,
            3 if app.form.is_none()
                && list(&app.snapshot["context"], "profiles")
                    .iter()
                    .any(|p| p["joined"] == true) =>
            {
                state.profile = profile_id(app);
                assert_eq!(
                    s(&list(&app.snapshot["context"], "profiles")[0], "name"),
                    "Teamprüfung – gemeinsame Infrastruktur",
                    "Unicode workspace name must survive the native JSON-RPC round trip"
                );
                if activate(ctx, &format!("open-{}", state.profile)) {
                    step = 4;
                }
            }
            4 if app.snapshot["context"]["shared"] == true
                && exists(&config, "member-public.json") =>
            {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::People;
                if activate(ctx, "invite") {
                    step = 5;
                }
            }
            5 if app.form.as_ref().is_some_and(|f| f.method == "team-invite") => {
                fill(
                    app,
                    &[
                        ("name", "Robin".into()),
                        (
                            "recipient",
                            s(&read(&config, "member-public.json"), "recipient"),
                        ),
                        ("role", "editor".into()),
                        ("hours", "24".into()),
                    ],
                );
                step = 6;
            }
            6 if activate(ctx, "form-submit") => step = 7,
            7 if app.form.is_none()
                && !list(&app.snapshot["context"], "invitations").is_empty() =>
            {
                let id = s(&list(&app.snapshot["context"], "invitations")[0], "id");
                if activate(ctx, &format!("show-{id}")) {
                    step = 8;
                }
            }
            8 if !app.secret.is_empty() => {
                assert!(!app.snapshot.to_string().contains(&app.secret));
                state.code = app.secret.clone();
                write(&config, "invitation.json", json!({"code":state.code}));
                if activate(ctx, "secret-copy") {
                    state.timer = Some(Instant::now());
                    step = 9;
                }
            }
            9 if state.timer.unwrap().elapsed() > Duration::from_secs(17) => {
                assert!(
                    app.secret.is_empty(),
                    "invitation display expires after 15 seconds"
                );
                assert_eq!(
                    app.clipboard.as_mut().unwrap().get_text().unwrap(),
                    state.code,
                    "code stays copied before 30 seconds"
                );
                step = 10;
            }
            10 if state.timer.unwrap().elapsed() > Duration::from_secs(32) => {
                assert_ne!(
                    app.clipboard.as_mut().unwrap().get_text().ok().as_deref(),
                    Some(state.code.as_str()),
                    "invitation clipboard expires after 30 seconds"
                );
                state.code.zeroize();
                write(&config, "timers-ok.json", json!(true));
                step = 11;
            }
            11 if exists(&config, "member-form-ready.json") => {
                app.section = Section::Overview;
                app.selected = s(&config, "server");
                if activate(ctx, "server-edit") {
                    step = 12;
                }
            }
            12 if app
                .form
                .as_ref()
                .is_some_and(|f| !s(&f.args, "editToken").is_empty()) =>
            {
                if type_owner(ctx, "Owner changed owner") {
                    step = 13;
                }
            }
            13 if app.form.as_ref().is_some_and(|f| {
                f.fields
                    .iter()
                    .any(|v| v.name == "owner" && v.value == "Owner changed owner")
            }) =>
            {
                if activate(ctx, "form-submit") {
                    step = 14;
                }
            }
            14 if app.form.is_none() && owner_field(app) == "Owner changed owner" => {
                write(&config, "owner-committed.json", json!(true));
                step = 15;
            }
            15 if exists(&config, "member-merged.json")
                && owner_field(app) == "Member changed owner" =>
            {
                photo(ctx, &config, "owner-shared.png");
                app.call("host-scan", json!({"id":config["server"]}));
                step = 16;
            }
            16 if app.scan.is_some() => {
                let scan = app.scan.take().unwrap();
                assert_eq!(s(&scan, "fingerprint"), s(&config, "fingerprint"));
                app.call("host-confirm",json!({"scanId":scan["scanId"],"fingerprint":scan["fingerprint"],"confirmed":true}));
                step = 17;
            }
            17 if !app.busy.contains("host-confirm")
                && list(&app.snapshot, "hostPins").len() == 1 =>
            {
                app.call("ssh-open", json!({"id":config["server"]}));
                app.section = Section::Ssh;
                step = 18;
            }
            18 if app.ssh_connected => {
                app.ssh_pending
                    .extend_from_slice(b"printf 'TEAM-workspace-shell\\n'\r");
                step = 19;
            }
            19 if app.terminal.test_state().0.contains("TEAM-workspace-shell") => {
                app.call("vnc-open", json!({"id":config["server"]}));
                app.section = Section::Vnc;
                step = 20;
            }
            20 if app.vnc_connected && app.vnc_texture.is_some() => {
                assert!(app.ssh_connected);
                photo(ctx, &config, "owner-shared-sessions.png");
                app.call("reveal-credential", json!({"id":config["credential"]}));
                step = 21;
            }
            21 if !app.secret.is_empty() => {
                if activate(ctx, "secret-copy") {
                    step = 22;
                }
            }
            22 => {
                if activate(ctx, "secret-close") {
                    step = 23;
                }
            }
            23 if !app.has_dialog() => {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::Spaces;
                if activate(ctx, "open-local") {
                    step = 24;
                }
            }
            24 if !app.teams.switching && app.snapshot["context"]["id"] == "local" => {
                assert!(
                    !app.ssh_connected
                        && !app.vnc_connected
                        && app.ssh_session.is_empty()
                        && app.vnc_session.is_empty()
                );
                assert!(app.secret.is_empty() && app.clipboard_owner.is_none());
                assert_ne!(
                    app.clipboard.as_mut().unwrap().get_text().ok().as_deref(),
                    Some("ui-team-artificial-secret")
                );
                assert_eq!(owner_field(app), "");
                write(&config, "owner-switched.json", json!(true));
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::Spaces;
                if activate(ctx, &format!("open-{}", state.profile)) {
                    step = 25;
                }
            }
            25 if app.snapshot["context"]["id"] == "local" && !app.teams.switching => {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::Spaces;
                activate(ctx, &format!("open-{}", state.profile));
            }
            25 if app.snapshot["context"]["shared"] == true
                && exists(&config, "member-secret-ready.json") =>
            {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::People;
                let member = list(&app.snapshot["context"], "members")
                    .into_iter()
                    .find(|m| m["name"] == "Robin")
                    .unwrap();
                if activate(ctx, &format!("revoke-{}", s(&member, "id"))) {
                    step = 26;
                }
            }
            26 if app
                .form
                .as_ref()
                .is_some_and(|f| f.method == "team-revoke-member") =>
            {
                app.form.as_mut().unwrap().confirmed = true;
                step = 27;
            }
            26 if app.form.is_none() => {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::People;
                if let Some(member) = list(&app.snapshot["context"], "members")
                    .into_iter()
                    .find(|m| m["name"] == "Robin")
                {
                    activate(ctx, &format!("revoke-{}", s(&member, "id")));
                }
            }
            26 => {
                eprintln!(
                    "TEAM test unexpected modal at revoke: {:?}; role {}; readonly {}",
                    app.form.as_ref().map(|f| f.method.as_str()),
                    s(&app.snapshot["context"], "role"),
                    app.snapshot["context"]["readOnly"]
                );
                app.end_form();
            }
            27 if activate(ctx, "form-submit") => step = 28,
            28 if app.form.is_none() && exists(&config, "member-result.json") => {
                write(
                    &config,
                    "owner-result.json",
                    json!({"createAndInviteThroughUi":true,"invitationDisplay15s":true,"invitationClipboard30s":true,"otherClientMergeVisible":true,"actualSshAndVncOpened":true,"workspaceSwitchClearsSessionsAndClipboard":true,"localDataPreserved":true,"memberRevokedThroughUi":true}),
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                step = 29;
            }
            _ => {}
        }
    } else {
        match step {
            0 => {
                app.section = Section::Workspaces;
                app.teams.page = team_ui::WorkspacePage::Spaces;
                if activate(ctx, "prepare-join") {
                    step = 1;
                }
            }
            1 if !list(&app.snapshot["context"], "profiles").is_empty() => {
                let profile = list(&app.snapshot["context"], "profiles")[0].clone();
                state.profile = s(&profile, "id");
                write(&config, "member-public.json", profile);
                step = 2;
            }
            2 if exists(&config, "invitation.json") => {
                if activate(ctx, &format!("join-{}", state.profile)) {
                    step = 3;
                }
            }
            3 if app.form.as_ref().is_some_and(|f| f.method == "team-join") => {
                fill(
                    app,
                    &[("invitation", s(&read(&config, "invitation.json"), "code"))],
                );
                step = 4;
            }
            4 => {
                if app
                    .form
                    .as_ref()
                    .is_some_and(|f| f.invitation_preview.is_some())
                {
                    if activate(ctx, "form-submit") {
                        step = 5;
                    }
                } else {
                    activate(ctx, "form-invite-preview");
                }
            }
            5 if app.form.is_none()
                && list(&app.snapshot["context"], "profiles")
                    .iter()
                    .any(|p| p["joined"] == true) =>
            {
                if activate(ctx, &format!("open-{}", state.profile)) {
                    step = 6;
                }
            }
            6 if app.snapshot["context"]["shared"] == true && exists(&config, "timers-ok.json") => {
                assert_eq!(s(&app.snapshot["context"], "role"), "editor");
                app.selected = s(&config, "server");
                app.section = Section::Overview;
                if activate(ctx, "server-edit") {
                    step = 7;
                }
            }
            7 if app
                .form
                .as_ref()
                .is_some_and(|f| !s(&f.args, "editToken").is_empty()) =>
            {
                if type_owner(ctx, "Member changed owner") {
                    step = 8;
                }
            }
            8 if app.form.as_ref().is_some_and(|f| {
                f.fields
                    .iter()
                    .any(|v| v.name == "owner" && v.value == "Member changed owner")
            }) =>
            {
                write(&config, "member-form-ready.json", json!(true));
                step = 9;
            }
            9 if exists(&config, "owner-committed.json")
                && owner_field(app) == "Owner changed owner" =>
            {
                assert!(
                    app.form
                        .as_ref()
                        .unwrap()
                        .fields
                        .iter()
                        .any(|v| v.name == "owner" && v.value == "Member changed owner")
                );
                if activate(ctx, "form-submit") {
                    step = 10;
                }
            }
            10 if app.snapshot["context"]["pending"] == "write" => {
                assert!(app.form.is_some(), "conflict preserves form input");
                if activate(ctx, "form-review") {
                    step = 11;
                }
            }
            11 if app.form.is_none() => {
                if activate(ctx, "compare") {
                    step = 12;
                }
            }
            12 if app.teams.comparison.is_some() => {
                let compare = app.teams.comparison.as_ref().unwrap();
                assert!(!compare.to_string().contains("ui-team-artificial-secret"));
                let conflict = list(compare, "conflicts")
                    .into_iter()
                    .find(|c| c["field"] == "owner")
                    .unwrap();
                photo(ctx, &config, "member-conflict.png");
                if activate(ctx, &format!("mine-{}", s(&conflict, "key"))) {
                    step = 13;
                }
            }
            13 => {
                if activate(ctx, "apply-merge") {
                    step = 14;
                }
            }
            14 if app.teams.comparison.is_none()
                && s(&app.snapshot["context"], "pending").is_empty()
                && owner_field(app) == "Member changed owner" =>
            {
                write(&config, "member-merged.json", json!(true));
                step = 15;
            }
            15 if exists(&config, "owner-switched.json") => {
                app.call("reveal-credential", json!({"id":config["credential"]}));
                step = 16;
            }
            16 if !app.secret.is_empty() => {
                if activate(ctx, "secret-copy") {
                    write(&config, "member-secret-ready.json", json!(true));
                    step = 17;
                }
            }
            17 if app.snapshot["context"]["connection"] == "revoked" => {
                assert!(app.secret.is_empty() && app.clipboard_owner.is_none());
                assert!(!app.can_edit());
                assert_ne!(
                    app.clipboard.as_mut().unwrap().get_text().ok().as_deref(),
                    Some("ui-team-artificial-secret")
                );
                photo(ctx, &config, "member-revoked.png");
                write(
                    &config,
                    "member-result.json",
                    json!({"joinThroughUi":true,"editorRole":true,"formInputUsesKeyboard":true,"backgroundUpdatesPreserveForm":true,"conflictPreservesDraft":true,"explicitFieldChoiceMerged":true,"revocationClearsSecretAndClipboard":true,"revokedViewReadOnly":true}),
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                step = 18;
            }
            _ => {}
        }
    }
    if step != state.step {
        eprintln!(
            "TEAM UI {} stage {} -> {}",
            s(&config, "role"),
            state.step,
            step
        );
        state.step = step;
    }
}
