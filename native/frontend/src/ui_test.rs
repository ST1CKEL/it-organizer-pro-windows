//! Opt-in visual harness; excluded from distributed builds.
use super::*;
pub fn drive(app: &mut App, ctx: &egui::Context) {
    if std::env::var_os("ITOP_UI_SHOT").is_none() {
        return;
    }
    let data = PathBuf::from(std::env::var("ITOP_DATA_DIR").unwrap());
    assert!(
        data.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("itop-ui-")
            && data.parent().unwrap().canonicalize().unwrap()
                == std::env::temp_dir().canonicalize().unwrap(),
        "UI tests require an isolated temporary directory"
    );
    app.test_frames += 1;
    if !app.test_started && app.status.get("workspace").is_some() {
        app.test_started = true;
        app.dark = std::env::var("ITOP_UI_THEME").unwrap_or_default() != "light";
        app.preferences.theme = if std::env::var("ITOP_UI_THEME").unwrap_or_default() == "system" {
            preferences::Theme::System
        } else if app.dark {
            preferences::Theme::Dark
        } else {
            preferences::Theme::Light
        };
        app.preferences.density =
            if std::env::var("ITOP_UI_DENSITY").unwrap_or_default() == "compact" {
                preferences::Density::Compact
            } else {
                preferences::Density::Comfortable
            };
        app.style(ctx);
        if !matches!(
            std::env::var("ITOP_UI_VIEW").unwrap_or_default().as_str(),
            "locked" | "lock-keyboard"
        ) {
            app.call("unlock", json!({"password":"ui-test-passphrase-only", "create":app.status["workspace"]["exists"] != true}));
        }
    }
    if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("form-replies") {
        form_replies(app, ctx);
        return;
    }
    if std::env::var_os("ITOP_UI_SYSTEM_THEME_CONFIG").is_some() {
        super::ui_theme_test::drive(app, ctx);
        return;
    }
    if std::env::var_os("ITOP_UI_LARGE_RPC_REPORT").is_some() {
        super::ui_large_rpc_test::drive(app, ctx);
        return;
    }
    if std::env::var_os("ITOP_UI_COMPARISON_CONFIG").is_some() {
        super::ui_comparison_test::drive(app, ctx);
        return;
    }
    if std::env::var_os("ITOP_UI_TEAM_CONFIG").is_some() {
        super::ui_team_live::drive(app, ctx);
        return;
    }
    if std::env::var_os("ITOP_UI_LIVE_CONFIG").is_some() {
        super::ui_live_test::drive(app, ctx);
        return;
    }
    if app.unlocked {
        match std::env::var("ITOP_UI_VIEW").unwrap_or_default().as_str() {
            view @ ("home" | "home-archive" | "directory-filtered" | "directory-archive")
                if app.snapshot["servers"].as_array().is_some_and(Vec::is_empty) => {
                let mut snapshot = app.snapshot.clone();
                snapshot["servers"] = json!([
                    {"id":"home-backup","name":"Dateisicherung","host":"backup-01.intern","project":"Infrastruktur",
                     "reminders":[{"id":"home-restore","title":"Rücksicherung prüfen","due":"2026-12-05"}]},
                    {"id":"home-db","name":"Datenbank Berlin","host":"db-01.intern","project":"Produktion","favorite":true,
                     "reminders":[{"id":"home-access","title":"Dienstkonto prüfen","due":"2026-12-03"}]},
                    {"id":"home-web","name":"Kundenportal","host":"web-01.intern","project":"Produktion","favorite":true}
                ]);
                if view == "home-archive" {
                    for server in snapshot["servers"].as_array_mut().unwrap() {
                        server["archived"] = json!(true);
                    }
                }
                if view.starts_with("directory-") {
                    snapshot["servers"].as_array_mut().unwrap().push(json!({
                        "id":"home-old","name":"Früheres Kundenportal","host":"alt-portal.intern",
                        "project":"Produktion","archived":true,"favorite":true
                    }));
                    app.favorites = true;
                    app.search.servers = "intern".into();
                    app.archived = view == "directory-archive";
                }
                app.apply_snapshot(snapshot);
            }
            "home-readonly" if app.snapshot["context"]["shared"] != true => {
                app.snapshot["context"] = json!({
                    "id":"home-team","name":"Betrieb","shared":true,"readOnly":true,"role":"reader","connection":"online",
                    "profiles":[{"id":"home-team","name":"Betrieb","joined":true}]
                });
            }
            "dialog-host-key" => {
                app.scan = Some(json!({
                    "host":"db-01.intern", "port":22,
                    "notice":"Vergleiche den Fingerprint mit dem auf dem Server hinterlegten öffentlichen Hostschlüssel.",
                    "fingerprint":"SHA256:beispielAusDemLokalenAnzeigetest0123456789A"
                }));
            }
            "dialog-secret" => {
                app.secret = "Beispielwert aus dem Testbestand".into();
                app.secret_until = Instant::now() + Duration::from_secs(15);
            }
            "dialog-output" => {
                let text = (1..=35).map(|i| format!("Schritt {i:02}   Verbindungstest abgeschlossen"))
                    .collect::<Vec<_>>().join("\n");
                app.output = Some(("Verbindungstest".into(), text));
            }
            "dialog-approval" => {
                let expires = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 60;
                app.status["broker"]["pending"] = json!([{
                    "id":"review-only", "label":"Bestandsabgleich", "kind":"catalog", "expires":expires,
                    "command":"Server: Datenbank Berlin\nUmgebung: Test → Produktion\nVerantwortlich: Infrastruktur → Betrieb"
                }]);
            }
            "notes" | "git" | "server" | "collection" | "ssh" | "vnc" | "credentials" | "keys" | "vault-key-detail" | "vault-credential-detail" | "credential-form" | "vnc-form"
            | "settings" | "app-info" | "commands" | "maintenance" => {
                if list(&app.snapshot, "servers").is_empty() {
                    app.snapshot["servers"] = json!([
                        {"id":"visual-1", "name":"Produktionsserver Berlin", "host":"192.0.2.10", "port":22, "user":"deploy", "protocol":"SSH", "project":"Produktion", "purpose":"Webanwendungen und zentrale Dienste", "notes":[], "repositories":[], "reminders":[]},
                        {"id":"visual-2", "name":"Backup und Archiv", "host":"192.0.2.20", "project":"Infrastruktur"},
                        {"id":"visual-3", "name":"Entwicklung – sehr langer Servername zum Prüfen", "host":"192.0.2.30", "project":"Entwicklung"}
                    ]);
                    app.snapshot["servers"][0]["keyId"] = json!("visual-key");
                    app.snapshot["servers"][0]["repositories"] =
                        json!([{"id":"visual-repo","name":"Webportal","keyId":"visual-key"}]);
                    app.snapshot["keys"] = json!([{"id":"visual-key","name":"Administration Produktion","fingerprint":"SHA256:BeispielNurFuerDarstellungspruefung","publicKey":"visual-only","archived":false}]);
                    app.snapshot["privateKeyIds"] = json!(["visual-key"]);
                    app.snapshot["credentials"] = json!([
                        {"id":"visual-credential","name":"VNC-Konsole","kind":"password","serverId":"visual-1","repositoryId":"","username":"administrator","url":""},
                        {"id":"visual-token","name":"Deployment API","kind":"token","serverId":"visual-1","repositoryId":"visual-repo","username":"deploy-bot","url":"https://example.invalid/api"}
                    ]);
                    app.snapshot["servers"][0]["notes"] = json!([{"id":"visual-note","title":"Betrieb und Wartung","text":"Webportal und zentrale Dienste. Wartungsfenster am Samstag abstimmen.","date":"2026-10-31"}]);
                    match std::env::var("ITOP_UI_VIEW").as_deref() {
                        Ok("collection") => {
                            app.snapshot["servers"] = json!([
                                {"id":"visual-1","name":"Datenbank Berlin","host":"db-01.intern","role":"PostgreSQL","project":"Produktion","environment":"Produktion"},
                                {"id":"visual-2","name":"Dateisicherung","host":"backup-01.intern","role":"Sicherung","project":"Produktion","environment":"Produktion"},
                                {"id":"visual-3","name":"Webportal","host":"web-01.intern","role":"Webserver","project":"Produktion","environment":"Staging"},
                                {"id":"visual-4","name":"Buildserver","host":"build-01.intern","project":"Entwicklung"}
                            ]);
                            app.search.collection_view.open("Produktion");
                        }
                        Ok("vault-key-detail") => {
                            app.snapshot["keys"][0]["name"] = json!("Produktionsschlüssel für die Bereitschaft und die automatisierte Konfiguration des Webportals");
                            app.vault_selection.key = "visual-key".into();
                        }
                        Ok("vault-credential-detail") => {
                            app.snapshot["credentials"][1]["name"] = json!("Deployment-Konto für die automatisierten Aktualisierungen des produktiven Kundenportals");
                            app.vault_selection.credential = "visual-token".into();
                            app.snapshot["context"]["readOnly"] = json!(true);
                        }
                        Ok("notes") => {
                            app.snapshot["servers"][0]["notes"] = json!([
                                {"id":"betrieb","title":"Betriebshandbuch","date":"2026-11-20",
                                 "text":"Die Anlage dokumentiert die Dienste und ihren Wiederanlauf.",
                                 "attachments":[{"id":"handbuch","name":"Betriebshandbuch.pdf","size":20480}]},
                                {"id":"uebergabe","title":"Übergabe an den Bereitschaftsdienst","date":"2026-11-25",
                                 "text":"Stand der Übergabe\nWartungsfenster mit dem Betrieb abgestimmt.\nAnsprechpartner im Betriebshandbuch aktualisiert.\nOffene Punkte am Montag prüfen."}
                            ]);
                        }
                        Ok("git") => {
                            app.snapshot["servers"][0]["repositories"][0] = json!({
                                "id":"visual-repo","name":"Webportal","remote":"ssh://git.example.org/web/portal.git",
                                "branch":"main","account":"deploy","path":"/srv/web/portal","keyId":"visual-key",
                                "notes":"Der Bereitschaftsdienst betreut den produktiven Checkout."
                            });
                        }
                        _ => {}
                    }
                    if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("maintenance") {
                        app.snapshot["servers"][0]["reminders"] = json!([
                            {"id":"past","title":"Dienstkonto prüfen","owner":"Support","kind":"access","due":"2026-11-25","repeatDays":90},
                            {"id":"done","title":"Updates nachbereiten","kind":"maintenance","due":"2026-11-18","done":true}
                        ]);
                        app.snapshot["servers"][1]["reminders"] = json!([
                            {"id":"today","title":"Sicherung wiederherstellen und prüfen","owner":"Lea","kind":"maintenance","due":"2026-11-29"},
                            {"id":"next","title":"SSH-Schlüssel wechseln","owner":"Jörg","kind":"rotation","due":"2026-12-08"}
                        ]);
                    }
                    if let Ok(path) = std::env::var("ITOP_UI_TERMINAL_INPUT") {
                        if let Ok(bytes) = std::fs::read(path) {
                            app.terminal.feed(&bytes);
                        }
                    } else {
                        app.terminal.feed(b"\x1b[32mTerminal-Darstellungspruefung\x1b[0m\r\nCursor, Farben und Unicode werden nativ dargestellt.\r\n");
                    }
                }
                if app.selected.is_empty() {
                    app.selected = "visual-1".into();
                }
                app.section = match std::env::var("ITOP_UI_VIEW").unwrap_or_default().as_str() {
                    "notes" => "Dokumentation",
                    "git" => "Git",
                    "collection" => "Sammlung",
                    "ssh" => "SSH-Konsole",
                    "vnc" => "VNC Viewer",
                    "credentials" | "vault-credential-detail" => "Alle Zugänge",
                    "keys" | "vault-key-detail" => "Alle Schlüssel",
                    "settings" | "app-info" => "Einstellungen",
                    "maintenance" => {
                        app.status["today"] = json!("2026-11-29");
                        "Alle Termine"
                    }

                    _ => "Übersicht",
                }
                .into();
                if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("app-info") {
                    app.settings_page = settings_ui::Page::About;
                }
                if app.form.is_none() {
                    match std::env::var("ITOP_UI_VIEW").unwrap_or_default().as_str() {
                        "credential-form" => {
                            app.credential_form(json!({"serverId":"visual-1","kind":"password"}))
                        }
                        "vnc-form" => {
                            let server = app.server();
                            app.vnc_form(&server);
                        }
                        _ => {}
                    }
                }
            }
            "form" if app.form.is_none() => app.add_server(),
            kind @ ("preview-import" | "preview-previous" | "preview-backup") => {
                app.section = Section::Settings;
                app.settings_page = settings_ui::Page::Backups;
                if app.pending_preview.is_none() {
                    let mut contents = json!({
                        "id":"visual-preview",
                        "servers":[{"name":"Datenbank Berlin"},{"name":"Webportal"},{"name":"Dateisicherung"}],
                        "keys":2,"privateKeys":1,"credentials":4,"notes":6,"attachments":3,
                        "replaceImpact":[{"name":"Webportal"}],
                        "restoreImpact":{"targetKnown":true, "removedServers":2, "removedCredentials":1,
                            "removedProfiles":["Entwicklung"], "replacedDrafts":[],"profiles":[]}
                    });
                    if kind == "preview-import" {
                        contents["restoreImpact"] = Value::Null;
                    } else if kind == "preview-previous" {
                        contents["restoreImpact"]["profiles"] = json!([{"name":"Betrieb","pending":"write","cacheMissing":false}]);
                    }
                    app.pending_preview = Some(json!({"kind":kind,"value":contents}));
                }
            }
            "backups" | "security-settings" => {
                app.section = Section::Settings;
                app.settings_page = if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("backups") {
                    settings_ui::Page::Backups
                } else {
                    settings_ui::Page::Security
                };
            }
            "catalog-grant" if app.form.is_none() => app.grant_catalog(),
            "catalog-approval" => {
                app.status["broker"]["pending"] = json!([{
                    "id":"visual-only", "serverId":"", "label":"Codex", "kind":"catalog",
                    "command":serde_json::to_string_pretty(&json!({
                        "keys":[], "servers":[{"action":"add", "before":null,
                        "after":{"name":"Beispielserver", "host":"192.0.2.10", "port":22,
                        "user":"root", "os":"Debian 13", "services":["Docker", "Nginx"],
                        "notes":[{"title":"Grundinventar", "text":"Per SSH geprüft; keine Geheimnisse erfasst."}]}}]
                    })).unwrap()
                }]);
            }
            _ => {}
        }
    }
    if app.unlocked && std::env::var_os("ITOP_UI_SHOW_SIDEBAR").is_some() {
        app.sidebar_open = true;
        app.sidebar_initialized = true;
    }
    if app.unlocked && std::env::var_os("ITOP_UI_ACTIVE_SESSIONS").is_some() {
        app.ssh_connected = true;
        app.ssh_server = "visual-1".into();
        app.vnc_connected = true;
        app.vnc_server = "visual-3".into();
        // These are static rendering fixtures, never backend sessions.
        app.remote_poll = Instant::now();
    }
    if app.unlocked
        && std::env::var("ITOP_UI_VIEW").unwrap_or_default() == "commands"
        && !app.commands.open
    {
        app.open_commands(ctx);
        app.commands.query = std::env::var("ITOP_UI_COMMAND_QUERY").unwrap_or_default();
    }
    super::ui_command_test::drive(app, ctx);
    super::ui_team_test::fixture(app, ctx);
    super::ui_lock_test::drive(app, ctx);
    clipboard_test(app);
}
static CLIPBOARD_TEST: std::sync::Mutex<(u8, Option<Instant>)> = std::sync::Mutex::new((0, None));
fn clipboard_test(app: &mut App) {
    if std::env::var_os("ITOP_UI_CLIPBOARD_TEST").is_none() {
        return;
    }
    let mut state = CLIPBOARD_TEST.lock().unwrap();
    const SECRET: &str = "itop-vm-artificial-secret";
    if state.0 == 0 && app.unlocked {
        app.secret = SECRET.into();
        app.secret_until = Instant::now() + Duration::from_secs(15);
        app.copy_text(SECRET.into(), true);
        assert_eq!(app.clipboard.as_mut().unwrap().get_text().unwrap(), SECRET);
        eprintln!("VM clipboard stage 1: copied");
        state.0 = 1;
        state.1 = Some(Instant::now());
    }
    if state.0 == 1 && state.1.unwrap().elapsed() >= Duration::from_secs(17) {
        assert!(app.secret.is_empty(), "15-second secret display timeout");
        assert_eq!(
            app.clipboard.as_mut().unwrap().get_text().unwrap(),
            SECRET,
            "clipboard remains before 30 seconds"
        );
        eprintln!("VM clipboard stage 2: display timeout");
        state.0 = 2;
    }
    if state.0 == 2 && state.1.unwrap().elapsed() >= Duration::from_secs(32) {
        assert_ne!(
            app.clipboard.as_mut().unwrap().get_text().ok().as_deref(),
            Some(SECRET),
            "30-second clipboard cleanup"
        );
        eprintln!("VM clipboard stage 3: clipboard timeout");
        app.copy_text(SECRET.into(), true);
        app.clipboard
            .as_mut()
            .unwrap()
            .set_text("separately-copied-test-text".to_owned())
            .unwrap();
        app.clear_clipboard();
        assert_eq!(
            app.clipboard.as_mut().unwrap().get_text().unwrap(),
            "separately-copied-test-text",
            "unrelated clipboard content survives"
        );
        eprintln!("VM clipboard stage 4: preserved unrelated text");
        app.vault_selection.key = "shared-id".into();
        app.vault_selection.credential = "shared-id".into();
        app.search.credentials = "team filter".into();
        app.secret = SECRET.into();
        app.copy_text(SECRET.into(), true);
        app.apply_snapshot(json!({"context":{"id":"other-test-workspace"}}));
        assert!(app.vault_selection.key.is_empty() && app.vault_selection.credential.is_empty());
        assert!(app.search.credentials.is_empty() && app.secret.is_empty() && app.clipboard_owner.is_none());
        assert_ne!(app.clipboard.as_mut().unwrap().get_text().ok().as_deref(), Some(SECRET));
        app.copy_text(SECRET.into(), true);
        app.clear();
        assert_ne!(
            app.clipboard.as_mut().unwrap().get_text().ok().as_deref(),
            Some(SECRET),
            "locking frontend clears owned clipboard"
        );
        app.call("lock", json!({}));
        std::fs::write(std::env::var("ITOP_UI_REPORT").unwrap(),r#"{"secretTimeout15s":true,"clipboardTimeout30s":true,"unrelatedClipboardPreserved":true,"lockClearsClipboard":true,"workspaceChangeClearsSelectionAndSecret":true}"#).unwrap();
        println!("PASS native VM clipboard, real 15/30-second timers, ownership and lock cleanup");
        state.0 = 3;
    }
}
pub fn capture(app: &mut App, ctx: &egui::Context) {
    if std::env::var_os("ITOP_UI_LIVE_CONFIG").is_some()
        || std::env::var_os("ITOP_UI_TEAM_CONFIG").is_some()
        || std::env::var_os("ITOP_UI_COMPARISON_CONFIG").is_some()
        || std::env::var_os("ITOP_UI_LARGE_RPC_REPORT").is_some()
        || std::env::var_os("ITOP_UI_SYSTEM_THEME_CONFIG").is_some()
        || std::env::var_os("ITOP_UI_COMMAND_TEST").is_some()
        || matches!(std::env::var("ITOP_UI_VIEW").as_deref(), Ok("lock-keyboard" | "form-replies"))
    {
        return;
    }
    let clipboard_mode = std::env::var_os("ITOP_UI_CLIPBOARD_TEST").is_some();
    if !clipboard_mode
        && std::env::var("ITOP_UI_VIEW").unwrap_or_default() != "locked"
        && !app.unlocked
    {
        return;
    }
    if std::env::var_os("ITOP_UI_CLIPBOARD_TEST").is_some() && CLIPBOARD_TEST.lock().unwrap().0 < 3
    {
        return;
    }
    if let Ok(path) = std::env::var("ITOP_UI_SHOT") {
        if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("app-info")
            && ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("test-app-info-visible"))) == Some(true)
        {
            let ready = PathBuf::from(&path).with_extension("ready");
            if !ready.exists() {
                std::fs::write(ready, "App-Info is fully visible").unwrap();
            }
        }
        if app.test_frames > 20
            && app.last_activity.elapsed() > Duration::from_secs(3)
            && !app.test_captured
            && app.busy.is_empty()
        {
            app.test_captured = true;
            if !clipboard_mode {
                if let Ok(path) = std::env::var("ITOP_UI_REPORT") {
                    let visible_servers = app.search.server_list.as_ref().map(|list| list.matches.len());
                    let search_width = ctx.read_response(egui::Id::unique("server-search")).map(|r| r.rect.width());
                    std::fs::write(path,json!({"directorySearchWidth":search_width,"visibleServers":visible_servers,"currentDialog":ctx.data(|d| d.get_temp::<&'static str>(egui::Id::unique("test-current-dialog"))),"dialogFooterVisible":ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("test-dialog-footer-visible"))),"previewVisible":ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("test-preview-visible"))),"lockFormVisible":ctx.data(|data|data.get_temp::<bool>(egui::Id::unique("test-lock-form-visible"))),"unlocked":app.unlocked,"workspacePickerVisible":ctx.data(|data|data.get_temp::<bool>(egui::Id::unique("test-workspace-picker-visible"))),"section":app.section.as_str(),"hasSelectedServer":!app.selected.is_empty(),"servers":list(&app.snapshot,"servers").len(),"sidebarToolsVisible":ctx.data(|data|data.get_temp::<bool>(egui::Id::unique("test-sidebar-tools-visible"))),"sidebarSearchVisible":ctx.data(|data|data.get_temp::<bool>(egui::Id::unique("test-sidebar-search-visible"))),"sidebarSelectionVisible":ctx.data(|data|data.get_temp::<bool>(egui::Id::unique("test-sidebar-selection-visible"))),"appInfoVisible":ctx.data(|d|d.get_temp::<bool>(egui::Id::unique("test-app-info-visible"))),"publisherLinkKeyboardFocus":ctx.data(|d|d.get_temp::<bool>(egui::Id::unique("test-publisher-link-focus")))}).to_string()).unwrap();
                }
            }
            let ctx = ctx.clone();
            ctx.clone()
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |shot| {
                        let rgba: Vec<u8> = shot.pixels.iter().flat_map(|p| p.to_array()).collect();
                        image::save_buffer(
                            &path,
                            &rgba,
                            shot.size[0] as u32,
                            shot.size[1] as u32,
                            image::ColorType::Rgba8,
                        )
                        .unwrap();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }),
                ));
        }
    }
}

/// Deliberately deliver a real save response after another form has opened.
fn form_replies(app: &mut App, ctx: &egui::Context) {
    static STAGE: std::sync::Mutex<u8> = std::sync::Mutex::new(0);
    if !app.unlocked { return; }
    let mut stage = STAGE.lock().unwrap();
    match *stage {
        0 => {
            app.call("save-server", json!({"server":{"name":"Testserver","host":"192.0.2.42"}}));
            *stage = 1;
        }
        1 if app.server().is_object() => {
            app.note_form(Value::Null);
            let mut first = app.form.take().unwrap();
            first.fields[0].value = "Erste Notiz".into();
            let args = first.payload().unwrap();
            app.dispatch(&first.method, args, Some(first.id));
            app.note_form(Value::Null);
            app.form.as_mut().unwrap().fields[0].value = "Zweiter Entwurf".into();
            *stage = 2;
        }
        2 if app.server()["notes"].as_array().is_some_and(|notes| !notes.is_empty()) => {
            let mut draft = app.form.take().expect("Antwort darf den zweiten Entwurf nicht schließen");
            assert_eq!(draft.fields[0].value, "Zweiter Entwurf");
            let args = draft.payload().unwrap();
            app.dispatch(&draft.method, args, Some(draft.id));
            app.form = Some(draft);
            *stage = 3;
        }
        3 if app.server()["notes"].as_array().is_some_and(|notes| notes.len() == 2) => {
            assert!(app.form.is_none(), "Eigene erfolgreiche Speicherung schließt das Formular");
            std::fs::write(std::env::var("ITOP_UI_REPORT").unwrap(),
                r#"{"newDraftPreserved":true,"originalAndNewNoteSaved":true}"#).unwrap();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            *stage = 4;
        }
        _ => {}
    }
}
