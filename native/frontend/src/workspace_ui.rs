use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SshStep {
    User,
    Key,
    Host,
    Connect,
}

impl SshStep {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::User => "SSH-Benutzer eintragen",
            Self::Key => "SSH-Schlüssel einrichten",
            Self::Host => "Hostschlüssel prüfen",
            Self::Connect => "SSH verbinden",
        }
    }
}

pub(super) fn endpoint(server: &Value) -> String {
    let user = server["user"].as_str().unwrap_or_default();
    let host = server["host"].as_str().unwrap_or_default();
    let mut address = String::new();
    if !user.is_empty() {
        address.push_str(user);
        address.push('@');
    }
    if host.contains(':') && !host.starts_with('[') {
        address.push_str(&format!("[{host}]"));
    } else {
        address.push_str(host);
    }
    if let Some(port) = server["port"].as_u64() {
        address.push_str(&format!(":{port}"));
    }
    address
}

pub(super) fn ssh_step(snapshot: &Value, server: &Value) -> SshStep {
    if server["user"].as_str().unwrap_or_default().trim().is_empty() {
        return SshStep::User;
    }
    let key = &server["keyId"];
    if !snapshot["privateKeyIds"].as_array().is_some_and(|ids| ids.contains(key))
        || !snapshot["keys"].as_array().is_some_and(|keys| {
            keys.iter().any(|k| k["id"] == *key && k["archived"] != true)
        }) {
        return SshStep::Key;
    }
    if !snapshot["hostPins"].as_array().is_some_and(|pins| pins.iter().any(|pin|
        pin["host"] == server["host"] && pin["port"] == server["port"]))
    {
        return SshStep::Host;
    }
    SshStep::Connect
}

impl App {
    pub(super) fn main_view(&mut self, ui: &mut egui::Ui) {
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("team-visible-section"),
                self.section.as_str().to_owned(),
            )
        });
        ui.add_space(4.0);
        if self.teams.switching {
            ui.spinner();
            ui.heading("Arbeitsbereich wird geöffnet …");
            return;
        }
        if self.section == Section::Home {
            self.home(ui);
            return;
        }
        if self.section == Section::Collection {
            self.collection_page(ui);
            return;
        }
        if self.section == Section::Workspaces {
            self.workspaces(ui);
            return;
        }
        if self.section == "Einstellungen" {
            self.settings(ui);
            return;
        }
        if self.section == "Alle Zugänge" {
            self.credentials(ui, "");
            return;
        }
        if self.section == "Alle Schlüssel" {
            self.keys(ui, Value::Null);
            return;
        }
        if self.section == "Alle Termine" {
            self.reminders(ui, Value::Null);
            return;
        }
        if self.section == "Alle KI-Freigaben" {
            self.ai(ui, Value::Null);
            return;
        }
        if self.section == "Vorlagen" {
            self.templates(ui);
            return;
        }
        let server = self.server();
        if server.is_null() {
            self.empty_server_view(ui);
            return;
        }
        if !self.session_workspace() {
            self.server_header(ui, &server);
            ui.separator();
        }
        match self.section.as_str() {
            "Übersicht" => self.overview(ui, &server),
            "Verbindungen" => self.connections(ui, &server),
            "SSH-Konsole" => self.ssh_console(ui, &server),
            "VNC Viewer" => self.vnc_view(ui, &server),
            "Schlüssel" => self.keys(ui, server),
            "Zugänge" => self.credentials(ui, &s(&server, "id")),
            "Dokumentation" => self.notes(ui, &server),
            "Git" => self.git(ui, &server),
            "KI-Freigaben" => self.ai(ui, server),
            "Wartung" => self.reminders(ui, server),
            "Verlauf" => {
                for h in list(&server, "history").iter().rev() {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(s(h, "date"));
                        ui.label(s(h, "text"));
                    });
                }
            }
            _ => {}
        }
    }
    pub(super) fn empty_server_view(&mut self, ui: &mut egui::Ui) {
        let Some(servers) = self.snapshot["servers"].as_array() else {
            ui.spinner();
            ui.label("Server werden geladen …");
            return;
        };
        let archived_only = !servers.is_empty() && servers.iter().all(|s| s["archived"] == true);
        ui.add_space(6.0);
        if !servers.is_empty() {
            design::section_title(ui, if archived_only {
                "Alle Server sind archiviert"
            } else {
                "Server auswählen"
            });
            let action = if archived_only {
                "Archiv öffnen"
            } else {
                "Serverliste öffnen"
            };
            ui.add_space(4.0);
            if design::primary(ui, action).clicked() {
                self.reset_server_filters();
                self.archived = archived_only;
                self.sidebar_open = true;
                self.search.focus_requested = true;
            }
            return;
        }
        if !self.can_edit() {
            design::section_title(ui, "Dieser Bestand enthält keine Server");
            ui.label("Mit Schreibrechten lassen sich hier Server hinzufügen oder importieren.");
            if ui.link("Arbeitsbereiche öffnen").clicked() {
                self.section = Section::Workspaces;
            }
            return;
        }
        design::section_title(ui, "Dein erster Server");
        ui.label(
            "Lege einen Server an oder übernimm die Daten aus einem verschlüsselten Serverpaket.",
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if design::primary(ui, "Server hinzufügen").clicked() {
                self.add_server();
            }
            if ui.button("Serverpaket importieren").clicked() {
                self.file_form(
                    "Serverpaket importieren",
                    "preview-import",
                    false,
                    "itserver",
                    json!({}),
                );
            }
            if self.snapshot["templates"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
                && ui.link("Vorlage verwenden").clicked()
            {
                self.section = Section::Templates;
            }
        });
    }

    fn server_header(&mut self, ui: &mut egui::Ui, server: &Value) {
        let width = ui.available_width();
        let compact = width < 670.0;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if width >= 920.0 {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width - 460.0, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(ui.available_width());
                            Self::server_identity(ui, server);
                        },
                    );
                    self.server_actions(ui, server, false);
                });
            } else {
                Self::server_identity(ui, server);
                self.server_actions(ui, server, compact);
            }
            if !compact {
                self.server_sections(ui, false);
            }
        });
    }

    fn server_identity(ui: &mut egui::Ui, server: &Value) {
        let palette = design::Palette::new(ui.visuals().dark_mode);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (tile, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
            ui.painter().rect_filled(tile, 9.0, palette.selected);
            let glyph = egui::Rect::from_center_size(tile.center(), egui::vec2(23.0, 20.0));
            design::server_glyph(ui.painter(), glyph, palette.accent);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().interact_size.y = ui.text_style_height(&egui::TextStyle::Small);
                let name = server["name"].as_str().unwrap_or_default();
                ui.add(egui::Label::new(RichText::new(name).heading()).truncate())
                    .on_hover_text(name);
                ui.horizontal_wrapped(|ui| {
                    if let Some(protocol) = server["protocol"].as_str().filter(|s| !s.is_empty()) {
                        ui.label(RichText::new(protocol).small().strong().color(palette.secondary));
                    }
                    let address = endpoint(server);
                    ui.add(egui::Label::new(RichText::new(&address).monospace().color(palette.secondary)).truncate())
                        .on_hover_text(&address);
                    if let Some(environment) = server["environment"].as_str().filter(|s| !s.is_empty()) {
                        ui.weak(environment).accessible_name(format!("Umgebung {environment}"));
                    }
                    if server["archived"] == true {
                        ui.strong("Archiviert");
                    }
                });
            });
        });
    }

    fn server_actions(&mut self, ui: &mut egui::Ui, server: &Value, compact: bool) {
        let archived = server["archived"] == true;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 9.0;
            ui.spacing_mut().item_spacing.x = 4.0;
            if server["protocol"] == "SSH" && !archived {
                let current = self.ssh_connected && server["id"] == self.ssh_server;
                let step = ssh_step(&self.snapshot, server);
                let label = if current {
                    "SSH-Sitzung öffnen"
                } else {
                    step.label()
                };
                if ui
                    .add_enabled_ui(current || !self.busy.contains("ssh-open"), |ui| {
                        design::primary(ui, label)
                    })
                    .inner
                    .clicked()
                {
                    self.start_ssh(server);
                }
            }
            if !archived {
                let open = if server["protocol"] == "SSH" {
                    ui.add(egui::Button::new("VNC öffnen").frame_when_inactive(false))
                } else {
                    design::primary(ui, "VNC öffnen")
                };
                if open.clicked() {
                    self.open_vnc(server);
                }
            }
            if self.vnc_connected && server["id"] == self.vnc_server {
                ui.small("VNC verbunden");
            }
            if !compact {
                self.server_edit_button(ui, server);
            }
            self.server_menu(ui, server, compact);
            if compact {
                self.server_sections(ui, true);
            }
        });
    }

    fn server_sections(&mut self, ui: &mut egui::Ui, compact: bool) {
        let main = [
            Section::Overview,
            Section::Connections,
            Section::Credentials,
            Section::Keys,
            Section::Notes,
        ];
        let more = [
            Section::Git,
            Section::Maintenance,
            Section::Ai,
            Section::History,
        ];
        let current = match self.section {
            Section::Ssh | Section::Vnc => Section::Connections,
            other => other,
        };
        if compact {
            egui::ComboBox::from_id_salt("server-section")
                .selected_text(self.section.as_str())
                .width(115.0)
                .show_ui(ui, |ui| {
                    for section in main.into_iter().chain(more) {
                        if ui
                            .selectable_label(current == section, section.as_str())
                            .clicked()
                        {
                            self.section = section;
                        }
                    }
                })
                .response
                .accessible_name(format!("Serverbereich, {}", self.section))
                .on_hover_text("Serverbereich wechseln");
        } else {
            ui.horizontal_wrapped(|ui| {
                for section in main {
                    if design::tab(ui, current == section, section.as_str()).clicked() {
                        self.section = section;
                    }
                }
                let label = if more.contains(&current) {
                    current.as_str()
                } else {
                    "Weitere Bereiche"
                };
                navigation::quiet_menu(ui, label, |ui| {
                    for section in more {
                        if ui
                            .selectable_label(current == section, section.as_str())
                            .clicked()
                        {
                            self.section = section;
                            ui.close();
                        }
                    }
                });
            });
        }
    }
    fn favorite_button(&mut self, ui: &mut egui::Ui, server: &Value) {
        let label = if server["favorite"] == true { "Aus Favoriten entfernen" } else { "Zu Favoriten hinzufügen" };
        if ui.add_enabled(self.can_edit(), egui::Button::new(label)).clicked() {
            self.call("favorite", json!({"id":server["id"]}));
            if egui::containers::menu::is_in_menu(ui) { ui.close(); }
        }
    }
    fn server_edit_button(&mut self, ui: &mut egui::Ui, server: &Value) {
        let edit = ui.add_enabled(self.can_edit(), egui::Button::new("Bearbeiten").frame_when_inactive(false));
        team_ui::track(ui, "server-edit", &edit);
        if edit.clicked() {
            self.form = Some(forms::server(server.clone(), &self.snapshot));
            if egui::containers::menu::is_in_menu(ui) { ui.close(); }
        }
    }
    fn server_menu(&mut self, ui: &mut egui::Ui, server: &Value, compact: bool) {
        navigation::quiet_menu(ui, "Mehr", |ui| {
            if compact {
                self.server_edit_button(ui, server);
            }
            self.favorite_button(ui, server);
            if ui.button("Adresse kopieren").clicked() {
                self.copy_text(endpoint(server), false);
                ui.close();
            }
            if ui.button("Server verschlüsselt exportieren").clicked() {
                self.export_server(server);
                ui.close();
            }
            let archive_label = if server["archived"] == true { "Wiederherstellen" } else { "Archivieren" };
            if ui.add_enabled(self.can_edit(), egui::Button::new(archive_label)).clicked() {
                self.form = Some(Form::new("Serverarchiv ändern", "archive-server")
                    .args(json!({"id":server["id"]}))
                    .confirm("Dokumentation und Zugänge bleiben erhalten. KI-Freigaben werden widerrufen."));
                ui.close();
            }
            if ui.add_enabled(self.can_edit(), egui::Button::new("Als Vorlage speichern")).clicked() {
                self.form = Some(Form::new("Vorlage speichern", "save-template").field("name","Name",s(server,"name"),Kind::Text)
                    .args(json!({"id": server["id"]})));
                ui.close();
            }
        });
    }
    pub(super) fn start_ssh(&mut self, server: &Value) {
        if server["archived"] == true || server["protocol"] != "SSH" { return; }
        if self.ssh_connected && server["id"] == self.ssh_server {
            self.enter_remote(Section::Ssh);
            return;
        }
        let step = ssh_step(&self.snapshot, server);
        if matches!(step, SshStep::User | SshStep::Key) && !self.can_edit() {
            self.error = "Für den SSH-Zugang muss jemand mit Schreibrechten Benutzer und privaten Schlüssel zuordnen.".into();
            return;
        }
        match step {
            SshStep::User => self.form = Some(forms::server(server.clone(), &self.snapshot)),
            SshStep::Key => {
                self.section = Section::Keys;
                if self.snapshot["keys"].as_array().is_some_and(|keys| keys.iter().any(|key| {
                    key["archived"] != true && self.snapshot["privateKeyIds"].as_array()
                        .is_some_and(|ids| ids.contains(&key["id"]))
                })) {
                    self.form = Some(forms::server(server.clone(), &self.snapshot));
                }
            }
            SshStep::Host => self.call("host-scan", json!({"id":server["id"]})),
            SshStep::Connect => {
                self.enter_remote(Section::Ssh);
                if self.ssh_connected {
                    let old = self.snapshot["servers"].as_array().and_then(|servers|
                        servers.iter().find(|s| s["id"] == self.ssh_server))
                        .and_then(|s| s["name"].as_str()).unwrap_or(&self.ssh_server);
                    self.form = Some(Form::new("SSH-Sitzung wechseln", "ssh-open")
                        .confirm(&format!("Die Sitzung auf {old} schließen, sobald die Verbindung zu {} steht.", s(server, "name")))
                        .args(json!({"id":server["id"]})));
                } else {
                    self.call("ssh-open", json!({"id":server["id"]}));
                }
            }
        }
    }
    pub(super) fn disconnect_remote(&mut self, section: Section) -> bool {
        let kind = match section {
            Section::Ssh => "ssh",
            Section::Vnc => "vnc",
            _ => return false,
        };
        if self.busy.contains("remote-close") {
            return false;
        }
        self.call("remote-close", json!({"kind":kind}));
        match section {
            Section::Ssh => {
                self.ssh_connected = false;
                self.ssh_session.clear();
                self.terminal = terminal::Terminal::default();
                self.ssh_pending.zeroize();
            }
            Section::Vnc => {
                self.vnc_connected = false;
                self.vnc_session.clear();
                self.vnc_texture = None;
                self.vnc_pending = None;
                self.vnc_input = Default::default();
            }
            _ => unreachable!(),
        }
        true
    }
    fn session_header(&mut self, ui: &mut egui::Ui, server: &Value, connected: bool) {
        let ssh = self.section == Section::Ssh;
        let target = if ssh {
            endpoint(server)
        } else if server["vnc"]["host"].is_string() {
            endpoint(&server["vnc"])
        } else {
            s(server, "host")
        };
        let opening = self.busy.contains(if ssh { "ssh-open" } else { "vnc-open" });
        let status = if connected { "Verbunden" } else if opening { "Verbindet …" } else { "Beendet" };
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if connected || opening {
                    let action = if connected { "Trennen" } else { "Abbrechen" };
                    if ui.add_enabled(!self.busy.contains("remote-close"), egui::Button::new(action)).clicked()
                        && self.disconnect_remote(self.section)
                    {
                        self.return_from_session();
                    }
                } else if ui.add_enabled(server["archived"] != true, egui::Button::new("Erneut verbinden")).clicked() {
                    self.start_ssh(server);
                }
                ui.small(status);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.strong(if ssh { "SSH-Terminal" } else { "VNC Viewer" });
                    ui.add(egui::Label::new(RichText::new(&target).monospace()).truncate())
                        .on_hover_text(&target);
                });
            });
        });
        ui.separator();
    }

    pub(super) fn ssh_console(&mut self, ui: &mut egui::Ui, server: &Value) {
        if self.session_workspace() {
            let connected = self.ssh_connected;
            self.session_header(ui, server, connected);
            if self.session_workspace() {
                self.ssh_terminal(ui, connected);
            }
            return;
        }
        let opening = self.busy.contains("ssh-open");
        ui.horizontal_wrapped(|ui| {
            ui.heading("SSH-Terminal");
            if opening {
                ui.spinner();
                ui.label("Verbindet …");
                if ui.add_enabled(!self.busy.contains("remote-close"), egui::Button::new("Abbrechen")).clicked() {
                    self.disconnect_remote(Section::Ssh);
                }
            } else if ui.add_enabled(server["archived"] != true, egui::Button::new("Verbinden")).clicked() {
                self.start_ssh(server);
            }
            if ui.button("Zugang einrichten").clicked() {
                self.section = Section::Connections;
            }
        });
        if self.ssh_connected {
            ui.label("Die aktive Sitzung gehört zu einem anderen Server. Verbinden ersetzt sie.");
        }
        #[cfg(feature = "ui-test")]
        if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("ssh") {
            ui.label("Darstellungsprüfung mit künstlicher Sitzung.");
            self.terminal.ui(ui, false);
        }
    }

    fn ssh_terminal(&mut self, ui: &mut egui::Ui, here: bool) {
        let actions = self.terminal.ui(ui, here);
        self.ssh_pending.extend(actions.input);
        if let Some((columns, rows)) = actions.resized && !self.ssh_session.is_empty() {
            self.call(
                "ssh-resize",
                json!({"sessionId":self.ssh_session,"columns":columns,"rows":rows}),
            );
        }
        if let Some(text) = actions.copy {
            self.copy_text(text, false);
        }
        if actions.paste {
            if let Some(clipboard) = &mut self.clipboard {
                if let Ok(mut text) = clipboard.get_text() {
                    self.ssh_pending.extend(self.terminal.paste(&text));
                    text.zeroize();
                }
            }
        }
    }
    pub(super) fn connections(&mut self, ui: &mut egui::Ui, server: &Value) {
        ui.heading("Verbindungen einrichten");
        self.connection(ui, server);
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            if server["protocol"] == "SSH" && server["archived"] != true && ui.button("SSH-Terminal öffnen").clicked() {
                self.start_ssh(server);
            }
            if server["archived"] != true && ui.button("VNC öffnen").clicked() {
                self.enter_remote(Section::Vnc);
            }
            if ui.add_enabled(self.can_edit(), egui::Button::new("VNC-Profil bearbeiten")).clicked() {
                self.vnc_form(server);
            }
        });
        let profile = &server["vnc"];
        if profile.is_object() {
            ui.label(format!(
                "VNC: {}:{} · {}",
                s(profile, "host"),
                profile["port"],
                if s(profile, "transport") == "ssh" {
                    "SSH-Tunnel"
                } else {
                    "Direkt"
                }
            ));
        } else {
            ui.label("Für VNC ein Ziel, einen direkten Zugang oder SSH-Gateway und optional ein gespeichertes Passwort wählen.");
        }
    }
    pub(super) fn vnc_form(&mut self, server: &Value) {
        let profile = if server["vnc"].is_object() {
            server["vnc"].clone()
        } else {
            json!({"transport":"ssh","host":"127.0.0.1","port":5900,"gatewayId":"","credentialId":""})
        };
        let mut gateways = vec![(String::new(), "Dieser Server".into())];
        gateways.extend(
            list(&self.snapshot, "servers")
                .iter()
                .filter(|v| v["archived"] != true && s(v, "protocol") == "SSH")
                .map(|v| (s(v, "id"), s(v, "name"))),
        );
        if !s(&profile, "gatewayId").is_empty()
            && !gateways
                .iter()
                .any(|(id, _)| *id == s(&profile, "gatewayId"))
        {
            gateways.push((
                s(&profile, "gatewayId"),
                "Gateway fehlt – erneut auswählen".into(),
            ));
        }
        let mut credentials = vec![(
            String::new(),
            "Bei Verbindung eingeben / ohne Passwort".into(),
        )];
        credentials.extend(
            list(&self.snapshot, "credentials")
                .iter()
                .filter(|c| c["serverId"] == server["id"] && s(c, "kind") == "password")
                .map(|v| (s(v, "id"), s(v, "name"))),
        );
        if !s(&profile, "credentialId").is_empty()
            && !credentials
                .iter()
                .any(|(id, _)| *id == s(&profile, "credentialId"))
        {
            credentials.push((
                s(&profile, "credentialId"),
                "Passworteintrag fehlt – erneut auswählen".into(),
            ));
        }
        let form = Form::from_entity(
            "VNC-Verbindung einrichten",
            "save-vnc-profile",
            "profile",
            profile,
        )
        .input(
            "transport",
            "Verbindungsweg",
            Kind::Choice(vec![
                ("ssh".into(), "SSH-Tunnel".into()),
                ("direct".into(), "Direkte Verbindung".into()),
            ]),
        )
        .input(
            "host",
            "VNC-Zieladresse",
            Kind::Text,
        )
        .hint("Im SSH-Tunnel die Adresse aus Sicht des Gateways verwenden. Für dessen eigenen Desktop gilt 127.0.0.1. Bei direkter Verbindung die erreichbare Zieladresse eintragen.")
        .input("port", "VNC-Port", Kind::Number)
        .input(
            "gatewayId",
            "Tunnel-Gateway",
            Kind::Choice(gateways),
        )
        .input(
            "credentialId",
            "VNC-Passwort",
            Kind::Choice(credentials),
        )
        .starts_section("Anmeldung")
        .hint("Klassisches VNC verwendet höchstens acht Latin-1-Zeichen.")
        .args(json!({"id":server["id"]}));
        self.form = Some(form);
    }
    pub(super) fn open_vnc(&mut self, server: &Value) {
        self.enter_remote(Section::Vnc);
        if !self.session_workspace() && !server["vnc"].is_object() && self.can_edit() {
            self.vnc_form(server);
        }
    }

    pub(super) fn vnc_view(&mut self, ui: &mut egui::Ui, server: &Value) {
        if self.session_workspace() {
            self.vnc_draft.clear();
            self.session_header(ui, server, true);
            if self.session_workspace() {
                self.vnc_desktop(ui);
            }
            return;
        }
        ui.heading("VNC Viewer");
        let profile = &server["vnc"];
        self.vnc_draft.bind(server);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.can_edit(), egui::Button::new("Verbindung einrichten")).clicked() {
                self.vnc_form(server);
            }
            if profile.is_object() {
                ui.label(format!(
                    "{}:{} · {}",
                    s(profile, "host"),
                    profile["port"],
                    if s(profile, "transport") == "ssh" {
                        "SSH-Tunnel"
                    } else {
                        "Direkt"
                    }
                ));
            }
        });
        if s(profile, "credentialId").is_empty() {
            ui.add(
                egui::TextEdit::singleline(&mut *self.vnc_draft.password)
                    .password(true)
                    .hint_text("VNC-Passwort (falls erforderlich)")
                    .desired_width(240.0),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    server["archived"] != true && (profile.is_object() || self.can_edit()) && !self.busy.contains("vnc-open"),
                    egui::Button::new("VNC verbinden"),
                )
                .clicked()
            {
                if profile.is_object() {
                    self.call(
                        "vnc-open",
                        json!({"id":server["id"],"password":self.vnc_draft.password.as_str()}),
                    );
                    self.vnc_draft.password.zeroize();
                } else {
                    self.vnc_form(server);
                }
            }
            if self.busy.contains("vnc-open") {
                ui.spinner();
                ui.label("Verbindet …");
                if ui.add_enabled(!self.busy.contains("remote-close"), egui::Button::new("Abbrechen")).clicked() {
                    self.disconnect_remote(Section::Vnc);
                }
            }
        });
        if self.vnc_connected {
            ui.label("Die aktive VNC-Sitzung gehört zu einem anderen Server. Verbinden ersetzt sie.");
        }
    }

    fn vnc_desktop(&mut self, ui: &mut egui::Ui) {
        if let Some(image) = self.vnc_pending.take() {
            self.vnc_texture = Some(ui.ctx().load_texture(
                "vnc-desktop",
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
        if let Some(texture) = &self.vnc_texture {
            let size = egui::vec2(self.vnc_size[0] as f32, self.vnc_size[1] as f32);
            let height = ui.available_height().max(1.0);
            let display = size
                * (ui.available_width() / size.x)
                    .min(height / size.y)
                    .min(1.0);
            let response = ui.add(
                egui::Image::new(texture)
                    .fit_to_exact_size(display)
                    .sense(egui::Sense::click_and_drag()),
            );
            #[cfg(feature = "ui-test")]
            if std::env::var_os("ITOP_UI_LIVE_CONFIG").is_some() {
                response.scroll_to_me(Some(egui::Align::Max));
            }
            if response.clicked() {
                response.request_focus();
            }
            if ui.ctx().current_pass_index() == 0 {
                let (events, hover_pos) = ui.input(|i| (i.events.clone(), i.pointer.hover_pos()));
                let canvas = vnc_pointer::Canvas {
                    rect: response.rect,
                    size: self.vnc_size,
                    keyboard_focus: response.has_focus(),
                    points_per_line: ui.ctx().options(|o| o.input_options.line_scroll_speed),
                };
                self.vnc_input.capture(&events, hover_pos, canvas, |pos| {
                    response.enabled() && response.interact_rect.contains(pos)
                        && ui.ctx().layer_id_at(pos) == Some(response.layer_id)
                });
            }
            if response.has_focus() {
                ui.memory_mut(|memory| {
                    memory.set_focus_lock_filter(
                        response.id,
                        egui::EventFilter {
                            tab: true,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                        },
                    )
                });
            }
        } else {
            ui.spinner();
            ui.label("Desktop wird geladen …");
        }
    }
    pub(super) fn overview(&mut self, ui: &mut egui::Ui, server: &Value) {
        ui.add_space(6.0);
        if ui.available_width() >= 740.0 {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                ui.columns(2, |columns| {
                    let layout = egui::Layout::top_down(egui::Align::Min);
                    columns[0].with_layout(layout, |ui| {
                        self.server_properties(ui, server);
                        self.overview_documentation(ui, server);
                    });
                    columns[1].with_layout(layout, |ui| self.overview_access(ui, server));
                });
            });
        } else {
            self.server_properties(ui, server);
            self.overview_access(ui, server);
            ui.add_space(16.0);
            self.overview_documentation(ui, server);
        }
    }

    fn server_properties(&self, ui: &mut egui::Ui, server: &Value) {
        let services = server["services"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let fields = [
            ("Sammlung", server["project"].as_str()),
            ("Verantwortlich", server["owner"].as_str()),
            ("Rolle", server["role"].as_str()),
            ("Betriebssystem", server["os"].as_str()),
            ("Netzwerk / VPN", server["network"].as_str()),
            ("Dienste", Some(services.as_str())),
        ];
        let purpose = server["purpose"].as_str().unwrap_or_default();
        if purpose.is_empty() && fields.iter().all(|(_, v)| v.unwrap_or_default().is_empty()) {
            return;
        }
        design::section_title(ui, "Serverdaten");
        if !purpose.is_empty() {
            ui.label(purpose);
        }
        let label_width = (ui.available_width() * 0.30).clamp(103.0, 135.0);
        let value_width = (ui.available_width() - label_width - 12.0).max(1.0);
        egui::Grid::new(("facts", &self.selected))
            .num_columns(2)
            .min_col_width(label_width.min(value_width))
            .max_col_width(value_width)
            .min_row_height(ui.text_style_height(&egui::TextStyle::Body) + 2.0)
            .striped(false)
            .spacing(egui::vec2(12.0, 4.0))
            .show(ui, |ui| {
                for (label, value) in fields {
                    if let Some(value) = value.filter(|v| !v.is_empty()) {
                        ui.weak(label);
                        ui.add(egui::Label::new(value).wrap());
                        ui.end_row();
                    }
                }
            });
        ui.add_space(16.0);
    }
    fn overview_access(&mut self, ui: &mut egui::Ui, server: &Value) {
        let palette = design::Palette::new(ui.visuals().dark_mode);
        egui::Frame::new()
            .fill(palette.navigation)
            .inner_margin(14)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 5.0);
                design::section_title(ui, "Zugänge");
                self.access_summary(ui, server);
            });
    }

    fn access_summary(&mut self, ui: &mut egui::Ui, server: &Value) {
        if server["protocol"] == "SSH" {
            self.ssh_details(ui, server, false);
            ui.separator();
        } else if let Some(protocol) = server["protocol"].as_str().filter(|s| !s.is_empty()) {
            ui.label(format!("Dokumentierter Zugang über {protocol}"));
        } else {
            ui.weak("Kein Zugangsprotokoll eingetragen.");
        }
        let credentials: Vec<_> = self.snapshot["credentials"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| entry["serverId"] == server["id"])
            .collect();
        let label = match credentials.len() {
            0 => "Keine gespeicherten Zugänge".to_owned(),
            1 => "1 gespeicherter Zugang".to_owned(),
            count => format!("{count} gespeicherte Zugänge"),
        };
        if ui.link(label).clicked() {
            self.section = Section::Credentials;
        }
        egui::Grid::new(("credential-preview", &self.selected))
            .num_columns(2)
            .max_col_width((ui.available_width() - 12.0) * 0.5)
            .min_row_height(ui.text_style_height(&egui::TextStyle::Body))
            .spacing(egui::vec2(12.0, 4.0))
            .show(ui, |ui| {
                for credential in credentials.iter().take(3) {
                    ui.label(s(credential, "name"));
                    if let Some(account) = credential["username"].as_str().filter(|s| !s.is_empty()) {
                        ui.weak(account);
                    }
                    ui.end_row();
                }
            });
    }
    fn overview_documentation(&mut self, ui: &mut egui::Ui, server: &Value) {
        design::section_title(ui, "Dokumentation");
        if let Some(note) = documentation_ui::latest_note(server) {
            if ui.link(s(note, "title")).on_hover_text("Notiz in der Dokumentation öffnen").clicked() {
                self.documents.open_from_overview(server, Some(note));
                self.section = Section::Notes;
            }
            let date = note["date"].as_str().unwrap_or_default();
            if !date.is_empty() {
                ui.small(maintenance::display_date(date));
            }
            let text = note["text"].as_str().unwrap_or_default();
            let preview = documentation_ui::excerpt(text);
            if !preview.is_empty() {
                if preview.len() == text.len() {
                    ui.label(preview);
                } else {
                    ui.label(format!("{preview}…"));
                }
            }
        } else {
            let archived = server["notes"].as_array().is_some_and(|notes| !notes.is_empty());
            if archived {
                ui.weak("Alle Notizen dieses Servers sind archiviert.");
            } else if !self.can_edit() {
                ui.weak("Noch keine Dokumentation zu diesem Server.");
            }
            if archived && ui.link("Notizarchiv öffnen").clicked() {
                self.documents.open_from_overview(server, None);
                self.section = Section::Notes;
            }
            if self.can_edit() && ui.link(if archived { "Notiz hinzufügen" } else { "Erste Notiz hinzufügen" }).clicked() {
                self.note_form(Value::Null);
            }
        }
        let mut pending: Vec<_> = server["reminders"].as_array().into_iter().flatten()
            .filter(|r| r["done"] != true)
            .collect();
        pending.sort_by(|a, b| maintenance::reminder_order(a, b));
        if !pending.is_empty() {
            ui.add_space(20.0);
            ui.strong("Offene Termine");
            let today = self.status["today"].as_str().unwrap_or_default();
            for r in pending.into_iter().take(3) {
                ui.horizontal_wrapped(|ui| {
                    use maintenance::DueGroup;
                    let group = DueGroup::of(r, today);
                    if group == DueGroup::Overdue {
                        ui.colored_label(ui.visuals().warn_fg_color, group.label());
                    } else if group == DueGroup::Today {
                        ui.strong(group.label());
                    }
                    ui.label(maintenance::display_date(r["due"].as_str().unwrap_or_default()));
                    ui.label(s(r, "title"));
                    if let Some(owner) = r["owner"].as_str().filter(|s| !s.is_empty()) {
                        ui.weak(format!("Verantwortlich: {owner}"));
                    }
                });
            }
            if ui.link("Wartung öffnen").clicked() {
                self.section = "Wartung".into();
            }
        }
    }
    fn connection(&mut self, ui: &mut egui::Ui, server: &Value) {
        design::surface(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(format!("{}-Zugang", s(server, "protocol")));
            ui.monospace(endpoint(server));
            if let Some(network) = server["network"].as_str().filter(|s| !s.is_empty()) {
                ui.label(network);
            }
            if server["protocol"] == "SSH" {
                self.ssh_details(ui, server, true);
            }
        });
    }

    fn ssh_details(&mut self, ui: &mut egui::Ui, server: &Value, detailed: bool) {
        let key = self.snapshot["keys"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|key| key["id"] == server["keyId"]);
        let active = server["archived"] != true;
        if let Some(key) = key {
            ui.horizontal_wrapped(|ui| {
                if ui.link(s(key, "name")).clicked() {
                    self.section = Section::Keys;
                }
                let private = self.snapshot["privateKeyIds"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&key["id"]));
                ui.weak(if key["archived"] == true {
                    "Schlüssel archiviert"
                } else if private {
                    "Privater SSH-Schlüssel"
                } else {
                    "Nur öffentlicher Schlüssel"
                });
            });
            if detailed {
                ui.monospace(s(key, "fingerprint"));
            }
        } else {
            ui.label("Noch kein SSH-Schlüssel zugeordnet.");
        }
        let pin = self.snapshot["hostPins"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|pin| pin["host"] == server["host"] && pin["port"] == server["port"]);
        if let Some(pin) = pin {
            ui.label("Hostschlüssel bestätigt");
            if detailed {
                ui.monospace(s(pin, "fingerprint"));
            }
        } else {
            ui.weak("Hostschlüssel noch nicht bestätigt.");
        }
        if detailed {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(active && !self.busy.contains("host-scan"), egui::Button::new("Hostschlüssel prüfen")).clicked() {
                    self.call("host-scan", json!({"id":server["id"]}));
                }
                let ready = active && ssh_step(&self.snapshot, server) == SshStep::Connect;
                if ui.add_enabled(ready && !self.busy.contains("ssh-test"), egui::Button::new("SSH-Anmeldung testen"))
                    .on_disabled_hover_text("Für den Test werden ein SSH-Benutzer, ein privater Schlüssel und ein bestätigter Hostschlüssel benötigt.")
                    .clicked() {
                    self.call("ssh-test", json!({"id":server["id"]}));
                }
                if ui.add_enabled(self.can_edit(), egui::Button::new("Schlüssel zuordnen")).clicked() {
                    self.form = Some(forms::server(server.clone(), &self.snapshot));
                }
            });
        }
    }

}

#[cfg(test)]
mod workflow_tests {
    use super::*;

    #[test]
    fn addresses_keep_ipv6_and_port_unambiguous() {
        for host in ["2001:db8::8", "[2001:db8::8]"] {
            assert_eq!(endpoint(&json!({"host":host,"user":"ops","port":2200})), "ops@[2001:db8::8]:2200");
        }
        assert_eq!(endpoint(&json!({"host":"server.local","port":22})), "server.local:22");
    }

    #[test]
    fn vnc_password_only_survives_on_original_target_and_profile() {
        let mut draft = VncDraft::default();
        let mut server = json!({"id":"a","vnc":{"host":"first","port":5900}});
        draft.bind(&server);
        draft.password.push_str("test");
        draft.bind(&server);
        assert_eq!(draft.password.as_str(), "test");
        server["id"] = json!("b");
        draft.bind(&server);
        assert!(draft.password.is_empty());
        draft.password.push_str("other");
        server["vnc"]["port"] = json!(5901);
        draft.bind(&server);
        assert!(draft.password.is_empty());
    }

    #[test]
    fn first_connection_walks_the_actual_prerequisites() {
        let mut server = json!({"id":"x","host":"example.test","port":22,"keyId":"key"});
        let mut snapshot = json!({});
        assert_eq!(ssh_step(&snapshot, &server), SshStep::User);
        server["user"] = json!("deploy");
        assert_eq!(ssh_step(&snapshot, &server), SshStep::Key);
        snapshot["privateKeyIds"] = json!(["key"]);
        snapshot["keys"] = json!([{"id":"key"}]);
        assert_eq!(ssh_step(&snapshot, &server), SshStep::Host);
        snapshot["hostPins"] = json!([{"host":"example.test","port":22}]);
        assert_eq!(ssh_step(&snapshot, &server), SshStep::Connect);
    }

    #[test]
    fn earliest_open_reminder_precedes_later_and_completed_ones() {
        let mut reminders = [json!({"due":"2027-02-01"}), json!({"done":true,"due":"2021-01-01"}),
            json!({"due":"2026-12-01"}), json!({"due":"2027-04-01"}), json!({"due":"2026-01-01"})];
        reminders.sort_by(maintenance::reminder_order);
        assert_eq!(reminders[0]["due"], "2026-01-01");
        assert_eq!(reminders.last().unwrap()["done"], true);
    }
}
