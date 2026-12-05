use super::*;
use std::collections::HashMap;
use std::path::Path;

#[derive(Default)]
pub(super) struct Selection {
    pub(super) key: String,
    pub(super) credential: String,
}

fn entries<'a>(parent: &'a Value, field: &str) -> &'a [Value] {
    parent[field]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn key_name<'a>(snapshot: &'a Value, id: &'a str) -> &'a str {
    entries(snapshot, "keys")
        .iter()
        .find(|key| key["id"] == id)
        .and_then(|key| key["name"].as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(if id.is_empty() { "Keiner" } else { id })
}

fn key_target(snapshot: &Value, server: &Value, repository: Option<&Value>) -> (String, String) {
    let old_id = s(repository.unwrap_or(server), "keyId");
    let previous = key_name(snapshot, &old_id);
    let mut target = format!("Server: {}", s(server, "name"));
    if let Some(repo) = repository {
        target.push_str(&format!("\nGit-Repository: {}", s(repo, "name")));
    }
    target.push_str(&format!("\nBisheriger SSH-Schlüssel: {previous}"));
    (old_id, target)
}

fn key_destination(mut form: Form, server: Option<&Value>, snapshot: &Value) -> Form {
    form.args["serverId"] = json!(server.and_then(|s| s["id"].as_str()).unwrap_or_default());
    if let Some(server) = server {
        let (old_id, notice) = key_target(snapshot, server, None);
        form.args["expectedKeyId"] = json!(old_id);
        form.notice = Some(notice);
        form = form.confirm("Diesen Schlüssel für den SSH-Zugang des Servers verwenden. Bestehende KI-Freigaben für den Server werden widerrufen.");
    } else {
        form.notice = Some("Ziel: Schlüsseltresor des aktuellen Arbeitsbereichs".into());
    }
    form
}

fn assignment_form(key: &Value, scope: Option<&Value>, snapshot: &Value) -> Form {
    let mut servers = vec![(String::new(), "Bitte wählen".into())];
    servers.extend(
        entries(snapshot, "servers")
            .iter()
            .filter(|server| server["archived"] != true)
            .map(|server| (s(server, "id"), s(server, "name"))),
    );
    let selected = scope
        .filter(|server| server["archived"] != true)
        .map(|server| s(server, "id"))
        .unwrap_or_default();
    Form::new("SSH-Schlüssel zuordnen", "assign-key")
        .field("serverId", "Server", selected, Kind::Choice(servers))
        .field("repositoryId", "Zugang", "", Kind::Choice(Vec::new()))
        .confirm(
            "Diese Zuordnung übernehmen. Bestehende KI-Freigaben für den Server werden widerrufen.",
        )
        .args(json!({"keyId":key["id"]}))
}

/// Bind approval to the selected destination, including when a refresh changes its old key.
pub(super) fn review_assignment(form: &mut Form, snapshot: &Value) {
    let field = |name| {
        form.fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.value.as_str())
            .unwrap_or_default()
    };
    let server_id = field("serverId").to_owned();
    let repository_id = field("repositoryId").to_owned();
    let target = entries(snapshot, "servers")
        .iter()
        .find(|server| server["id"] == server_id && server["archived"] != true)
        .and_then(|server| {
            let repository = if repository_id.is_empty() {
                None
            } else {
                Some(
                    entries(server, "repositories")
                        .iter()
                        .find(|repo| repo["id"] == repository_id)?,
                )
            };
            Some(key_target(snapshot, server, repository))
        });
    let (expected, notice) = match target {
        Some((previous, target)) => {
            let name = key_name(snapshot, form.args["keyId"].as_str().unwrap_or_default());
            (
                json!(previous),
                format!("{target}\nAusgewählter SSH-Schlüssel: {name}"),
            )
        }
        None => (
            Value::Null,
            "Wähle einen aktiven Server und gegebenenfalls ein Git-Repository.".into(),
        ),
    };
    if form.args["serverId"] != server_id
        || form.args["repositoryId"] != repository_id
        || form.args["expectedKeyId"] != expected
        || form.notice.as_ref() != Some(&notice)
    {
        form.confirmed = false;
    }
    form.args["serverId"] = json!(server_id);
    form.args["repositoryId"] = json!(repository_id);
    form.args["expectedKeyId"] = expected;
    form.notice = Some(notice);
}

pub(super) fn import_form(path: &Path, server: Option<&Value>, snapshot: &Value) -> Form {
    let form = Form::new("SSH-Schlüssel importieren", "import-key")
        .field(
            "name",
            "Name",
            path.file_name().unwrap_or_default().to_string_lossy(),
            Kind::Text,
        )
        .field(
            "password",
            "Schlüssel-Passphrase, falls verschlüsselt",
            "",
            Kind::Password,
        )
        .args(json!({"path":path.to_string_lossy()}));
    key_destination(form, server, snapshot)
}

struct KeyUse {
    server_id: String,
    server_name: String,
    repository_id: String,
    label: String,
}

fn key_uses<'a>(snapshot: &'a Value) -> HashMap<&'a str, Vec<KeyUse>> {
    let mut uses = HashMap::<_, Vec<_>>::new();
    for server in entries(snapshot, "servers") {
        let mut add = |key_id: Option<&'a str>, repository_id, label| {
            if let Some(id) = key_id.filter(|id| !id.is_empty()) {
                uses.entry(id).or_default().push(KeyUse {
                    server_id: s(server, "id"),
                    server_name: s(server, "name"),
                    repository_id,
                    label,
                });
            }
        };
        add(
            server["keyId"].as_str(),
            String::new(),
            "SSH-Zugang".to_owned(),
        );
        for repo in entries(server, "repositories") {
            add(
                repo["keyId"].as_str(),
                s(repo, "id"),
                format!("Git: {}", s(repo, "name")),
            );
        }
    }
    uses
}

struct KeyRow {
    key: Value,
    private: bool,
    uses: Vec<KeyUse>,
}

impl KeyRow {
    fn status(&self) -> String {
        let material = if self.private {
            "Privat"
        } else if self.key["publicKey"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        {
            "Öffentlich"
        } else {
            "Metadaten"
        };
        if self.key["archived"] == true {
            format!("{material} · Archiv")
        } else {
            material.into()
        }
    }
}

fn key_rows(snapshot: &Value, scope: Option<&Value>, query: &str) -> Vec<KeyRow> {
    let mut uses = key_uses(snapshot);
    let query = search::Query::new(query);
    let private: HashSet<_> = entries(snapshot, "privateKeyIds")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut rows = Vec::new();
    for key in entries(snapshot, "keys") {
        let Some(id) = key["id"].as_str() else {
            continue;
        };
        if !query.fields(
            key,
            &["name", "fingerprint", "purpose", "type", "publicKey"],
        ) {
            continue;
        }
        let uses = uses.remove(id).unwrap_or_default();
        if scope.is_some_and(|server| !uses.iter().any(|usage| server["id"] == usage.server_id)) {
            continue;
        }
        rows.push(KeyRow {
            key: key.clone(),
            private: private.contains(id),
            uses,
        });
    }
    rows.sort_by(|a, b| navigation::natural_cmp(&s(&a.key, "name"), &s(&b.key, "name")));
    rows
}

struct CredentialRow {
    credential: Value,
    server: Option<String>,
    repository: Option<String>,
}

fn credential_rows(
    snapshot: &Value,
    scope: &str,
    query: &str,
    kind: &str,
    filter_server: &str,
) -> Vec<CredentialRow> {
    let servers: HashMap<_, _> = entries(snapshot, "servers")
        .iter()
        .filter_map(|server| Some((server["id"].as_str()?, server)))
        .collect();
    let query = search::Query::new(query);
    let mut rows = Vec::new();
    for credential in entries(snapshot, "credentials") {
        let server_id = credential["serverId"].as_str().unwrap_or_default();
        let server = servers.get(server_id).copied();
        if (!scope.is_empty() && scope != server_id)
            || (!kind.is_empty() && credential["kind"] != kind)
            || (scope.is_empty()
                && !filter_server.is_empty()
                && match filter_server {
                    "unassigned" => server.is_some(),
                    other => other != server_id,
                })
        {
            continue;
        }
        let repository = server.and_then(|server| {
            entries(server, "repositories")
                .iter()
                .find(|repo| repo["id"] == credential["repositoryId"])
        });
        let server = server.map(|server| s(server, "name"));
        let repository = repository.map(|r| s(r, "name"));
        let searchable = format!(
            "{} {} {} {} {}",
            s(credential, "name"),
            s(credential, "username"),
            s(credential, "url"),
            server.as_deref().unwrap_or_default(),
            repository.as_deref().unwrap_or_default()
        );
        if query.matches(&searchable) {
            rows.push(CredentialRow {
                credential: credential.clone(),
                server,
                repository,
            });
        }
    }
    rows.sort_by(|a, b| {
        navigation::natural_cmp(&s(&a.credential, "name"), &s(&b.credential, "name"))
    });
    rows
}

fn name_button(
    ui: &mut egui::Ui,
    width: f32,
    name: &str,
    description: &str,
    id: &str,
    selection: &mut String,
) {
    let selected = selection == id;
    let chevron = egui::Atom::paint(egui::vec2(10.0, 10.0), move |ui, icon| {
        let center = icon.rect.center();
        let corners = if selected {
            [(-3.5, -1.5), (0.0, 2.0), (3.5, -1.5)]
        } else {
            [(-1.5, -3.5), (2.0, 0.0), (-1.5, 3.5)]
        };
        let points = corners.map(|(x, y)| center + egui::vec2(x, y));
        ui.painter().add(egui::Shape::line(
            points.to_vec(),
            (1.5, icon.fallback_text_color),
        ));
    });
    let button =
        egui::Button::selectable(selected, (chevron, RichText::new(name).strong())).right_text("");
    let response = ui
        .add_sized(
            [width, ui.spacing().interact_size.y],
            if selected {
                button.wrap()
            } else {
                button.truncate()
            },
        )
        .accessible_name(format!("{name}, {description}"));
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if response.clicked() {
        if selected {
            selection.clear();
        } else {
            id.clone_into(selection);
        }
    }
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(selection == id));
}

fn vault_header(ui: &mut egui::Ui, title: &str, action: &str, enabled: bool) -> egui::Response {
    let wide = ui.available_width() >= 410.0;
    ui.horizontal_wrapped(|ui| {
        ui.heading(title);
        let add = |ui: &mut egui::Ui| {
            ui.add_enabled_ui(enabled, |ui| design::primary(ui, action))
                .inner
        };
        if wide {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add)
                .inner
        } else {
            add(ui)
        }
    })
    .inner
}

fn detail_surface(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(16, 10))
}

fn column_title(label: &str) -> RichText {
    RichText::new(label).small().weak().strong()
}

fn column(ui: &mut egui::Ui, width: f32, text: impl Into<egui::WidgetText>) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.text_style_height(&egui::TextStyle::Body)),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

impl App {
    pub(super) fn keys(&mut self, ui: &mut egui::Ui, server: Value) {
        let scope = (!server.is_null()).then_some(&server);
        let editable = self.can_edit();
        let can_add = editable && server["archived"] != true;
        let add = vault_header(ui, "SSH-Schlüssel", "Schlüssel hinzufügen", can_add);
        let popup = egui::Popup::menu(&add);
        ui.ctx().accesskit_node_builder(add.id, |node| {
            node.set_has_popup(egui::accesskit::HasPopup::Menu);
            node.set_expanded(popup.is_open());
        });
        if can_add {
            popup.show(|ui| {
                let import_label = if scope.is_some() {
                    "Importieren und zuordnen"
                } else {
                    "Importieren"
                };
                if ui.button(import_label).clicked() {
                    ui.close();
                    self.import_key(scope);
                }
                if ui.button("Ed25519 erzeugen").clicked() {
                    ui.close();
                    let form = Form::new("SSH-Schlüssel erzeugen", "generate-key").field(
                        "name",
                        "Name",
                        "",
                        Kind::Text,
                    );
                    self.form = Some(key_destination(form, scope, &self.snapshot));
                }
            });
        }
        ui.add_space(4.0);
        let search_hint = "Schlüsselname oder Fingerprint suchen";
        ui.add(
            egui::TextEdit::singleline(&mut self.search.keys)
                .hint_text(search_hint)
                .desired_width(ui.available_width().min(440.0)),
        )
        .accessible_name(search_hint);
        let rows = key_rows(&self.snapshot, scope, &self.search.keys);
        if !rows
            .iter()
            .any(|row| row.key["id"] == self.vault_selection.key)
        {
            self.vault_selection.key.clear();
        }
        if rows.is_empty() {
            if !self.search.keys.trim().is_empty() {
                ui.label("Kein SSH-Schlüssel entspricht der Suche.");
                if ui.button("Suche zurücksetzen").clicked() {
                    self.search.keys.clear();
                }
            } else if scope.is_some() {
                ui.label("Diesem Server ist noch kein SSH-Schlüssel zugeordnet.");
                if ui.link("Alle Schlüssel öffnen").clicked() {
                    self.section = Section::AllKeys;
                }
            } else {
                ui.label("Der Schlüsseltresor ist leer.");
            }
            return;
        }

        let width = ui.available_width();
        let wide = width >= 570.0;
        let status_width = (width * 0.24).clamp(135.0, 230.0);
        let name_width = if wide {
            (width * 0.55).min(width - status_width - 130.0)
        } else {
            width
        };
        if wide {
            ui.horizontal(|ui| {
                column(ui, name_width, column_title("Name"));
                column(ui, status_width, column_title("Status"));
                ui.label(column_title("Verwendungen"));
            });
        }
        for row in rows {
            let id = s(&row.key, "id");
            let name = s(&row.key, "name");
            let status = row.status();
            let count = row.uses.len();
            let uses = if count == 1 {
                "1 Verwendung".to_owned()
            } else {
                format!("{count} Verwendungen")
            };
            ui.push_id(("vault-key", &id), |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    name_button(
                        ui,
                        name_width,
                        &name,
                        &format!("{status}, {uses}"),
                        &id,
                        &mut self.vault_selection.key,
                    );
                    if wide {
                        column(ui, status_width, &status);
                        ui.label(count.to_string());
                    }
                });
                if !wide {
                    ui.label(RichText::new(format!("{status} · {uses}")).small().weak());
                }
                if self.vault_selection.key == id {
                    detail_surface(ui).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.key_details(ui, &row, scope);
                    });
                }
            });
        }
    }

    fn key_details(&mut self, ui: &mut egui::Ui, row: &KeyRow, scope: Option<&Value>) {
        let key = &row.key;
        let editable = self.can_edit();
        ui.label(column_title("Fingerprint"));
        let fingerprint = key["fingerprint"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("Nicht hinterlegt");
        ui.add(
            egui::Label::new(RichText::new(fingerprint).monospace())
                .selectable(true)
                .wrap(),
        );
        if let Some(purpose) = key["purpose"].as_str().filter(|s| !s.is_empty()) {
            ui.label(format!("Zweck: {purpose}"));
        }
        ui.label(column_title("Verwendungen"));
        if row.uses.is_empty() {
            ui.weak("Keinem Server oder Repository zugeordnet.");
        }
        for usage in &row.uses {
            ui.push_id((&usage.server_id, &usage.repository_id), |ui| {
                ui.horizontal_wrapped(|ui| {
                    let target = format!("{} / {}", usage.server_name, usage.label);
                    if ui.link(&target).clicked() {
                        self.selected = usage.server_id.clone();
                        self.section = Section::Keys;
                    }
                    if ui.add_enabled(editable, egui::Button::new("Zuordnung lösen").small().frame_when_inactive(false))
                        .accessible_name(format!("Zuordnung zu {target} lösen")).clicked() {
                        self.form = Some(Form::new("Schlüsselzuordnung lösen", "assign-key")
                            .confirm(&format!("Zuordnung zu {target} lösen. Der Schlüssel bleibt im Tresor."))
                            .args(json!({"keyId": key["id"], "serverId": usage.server_id, "repositoryId": usage.repository_id, "remove":true})));
                    }
                });
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(editable && key["archived"] != true, egui::Button::new("Server / Git zuordnen")).clicked() {
                self.form = Some(assignment_form(key, scope, &self.snapshot));
            }
            navigation::quiet_menu(ui, "Exportieren", |ui| {
                if ui.add_enabled(key["publicKey"].as_str().is_some_and(|s| !s.is_empty()), egui::Button::new("Öffentlich exportieren")).clicked() {
                    ui.close();
                    if let Some(path) = rfd::FileDialog::new().set_file_name(format!("{}.pub", s(key, "name"))).save_file() {
                        self.call("export-public", json!({"id": key["id"], "path":path.to_string_lossy()}));
                    }
                }
                if ui.button("Schlüsselpaket exportieren").clicked() {
                    ui.close();
                    self.file_form("Schlüsselpaket exportieren", "export-key", true, "itkey", json!({"id":key["id"],"private":true}));
                }
                if ui.add_enabled(row.private, egui::Button::new("Privaten Schlüssel exportieren")).clicked() {
                    ui.close();
                    self.file_form("Privaten Schlüssel exportieren", "export-private-key", true, "key", json!({"id":key["id"]}));
                    if let Some(form) = &mut self.form {
                        form.notice = Some("Passphrasengeschützte OpenSSH-Datei für SSH-Clients. Für ältere PEM-Formate stattdessen Schlüsselpaket exportieren wählen.".into());
                    }
                }
            });
            ui.add_enabled_ui(editable, |ui| navigation::quiet_menu(ui, "Mehr", |ui| {
                if ui.button("Bearbeiten").clicked() {
                    self.form = Some(Form::new("Schlüssel bearbeiten", "save-key")
                        .field("name", "Name", s(key, "name"), Kind::Text)
                        .field("purpose", "Zweck", s(key, "purpose"), Kind::Text)
                        .args(json!({"id": key["id"]})));
                    ui.close();
                }
                if ui.button(if key["archived"] == true { "Aus Archiv holen" } else { "Archivieren" }).clicked() {
                    self.call("archive-key", json!({"id":key["id"]}));
                    ui.close();
                }
                if ui.button("Rotieren").clicked() {
                    self.form = Some(Form::new("Schlüssel rotieren","rotate-key")
                        .field("name","Neuer Schlüsselname",format!("{}-neu", s(key,"name")),Kind::Text)
                        .confirm("Alle lokalen Zuordnungen auf den neuen Schlüssel ändern. Den öffentlichen Schlüssel muss ich selbst auf den Zielsystemen hinterlegen.")
                        .args(json!({"id":key["id"]})));
                    ui.close();
                }
                if ui.button("Lokal entfernen").clicked() {
                    self.form = Some(Form::new("Schlüssel entfernen","delete-key")
                        .confirm("Schlüsselmaterial und lokale Zuordnungen entfernen. Das widerruft keinen Zugang auf dem Zielserver.")
                        .args(json!({"id":key["id"]})));
                    ui.close();
                }
            }));
        });
    }
    pub(super) fn copy_text(&mut self, mut text: String, secret: bool) {
        if let Some(clipboard) = &mut self.clipboard {
            match clipboard.set_text(text.clone()) {
                Ok(()) => {
                    if secret {
                        self.clipboard_owner = Some((
                            Sha256::digest(text.as_bytes()).into(),
                            Instant::now() + Duration::from_secs(30),
                        ));
                    }
                    self.message = if secret {
                        "Geheimnis für 30 Sekunden kopiert."
                    } else {
                        "Kopiert."
                    }
                    .into();
                }
                Err(error) => self.error = format!("Zwischenablage: {error}"),
            }
        } else {
            self.error = "Zwischenablage ist nicht verfügbar.".into();
        }
        text.zeroize();
    }
    pub(super) fn credentials(&mut self, ui: &mut egui::Ui, server_id: &str) {
        if vault_header(ui, "Passwortmanager", "Zugang hinzufügen", self.can_edit()).clicked() {
            self.credential_form(json!({"serverId":server_id,"kind":"password"}));
        }
        ui.add_space(4.0);
        let search_hint = "Bezeichnung, Konto, Server oder Repository suchen";
        let global = server_id.is_empty();
        let facets = usize::from(!self.credential_kind.is_empty())
            + usize::from(global && !self.credential_server.is_empty());
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() - 112.0).clamp(120.0, 440.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.search.credentials)
                    .hint_text("Zugänge suchen …")
                    .desired_width(width),
            )
            .accessible_name(search_hint)
            .on_hover_text(search_hint);
            let label = if facets == 0 {
                "Filter".to_owned()
            } else {
                format!("Filter ({facets})")
            };
            navigation::quiet_menu(ui, label, |ui| {
                let selected_kind = match self.credential_kind.as_str() {
                    "password" => "Passwörter",
                    "token" => "Tokens",
                    "api-key" => "API-Schlüssel",
                    _ => "Alle Arten",
                };
                ui.menu_button(format!("Zugangsart · {selected_kind}"), |ui| {
                    for (value, label) in [
                        ("", "Alle Arten"),
                        ("password", "Passwörter"),
                        ("token", "Tokens"),
                        ("api-key", "API-Schlüssel"),
                    ] {
                        if ui
                            .selectable_value(&mut self.credential_kind, value.into(), label)
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
                if global {
                    let servers = entries(&self.snapshot, "servers");
                    let selected_server = match self.credential_server.as_str() {
                        "" => "Alle Server",
                        "unassigned" => "Ohne Serverzuordnung",
                        selected => servers
                            .iter()
                            .find(|s| s["id"] == selected)
                            .and_then(|s| s["name"].as_str())
                            .unwrap_or("Fehlender Server"),
                    };
                    ui.menu_button(format!("Server · {selected_server}"), |ui| {
                        for (value, label) in
                            [("", "Alle Server"), ("unassigned", "Ohne Serverzuordnung")]
                        {
                            if ui
                                .selectable_value(&mut self.credential_server, value.into(), label)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                        egui::ScrollArea::vertical().max_height(280.0).show_rows(
                            ui,
                            ui.spacing().interact_size.y,
                            servers.len(),
                            |ui, range| {
                                for server in &servers[range] {
                                    if ui
                                        .selectable_value(
                                            &mut self.credential_server,
                                            s(server, "id"),
                                            s(server, "name"),
                                        )
                                        .clicked()
                                    {
                                        ui.close();
                                    }
                                }
                            },
                        );
                    });
                }
                if facets != 0 || !self.search.credentials.is_empty() {
                    ui.separator();
                    if ui.button("Filter zurücksetzen").clicked() {
                        self.search.credentials.clear();
                        self.credential_kind.clear();
                        if global {
                            self.credential_server.clear();
                        }
                        ui.close();
                    }
                }
            });
        });
        let rows = credential_rows(
            &self.snapshot,
            server_id,
            &self.search.credentials,
            &self.credential_kind,
            &self.credential_server,
        );
        if !rows
            .iter()
            .any(|row| row.credential["id"] == self.vault_selection.credential)
        {
            self.vault_selection.credential.clear();
        }
        if rows.is_empty() {
            ui.label(
                if !self.search.credentials.trim().is_empty()
                    || !self.credential_kind.is_empty()
                    || (server_id.is_empty() && !self.credential_server.is_empty())
                {
                    "Kein Zugang entspricht der Suche und den gewählten Filtern."
                } else if server_id.is_empty() {
                    "Der Passwortmanager ist leer."
                } else {
                    "Für diesen Server sind noch keine Zugänge hinterlegt."
                },
            );
            return;
        }

        let width = ui.available_width();
        let copy_width: f32 = ["Konto", "Geheimnis"]
            .iter()
            .map(|&label| {
                egui::WidgetText::from(label)
                    .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button)
                    .size()
                    .x
                    .ceil()
                    + 2.0 * ui.spacing().button_padding.x
                    + 16.0
                    + ui.spacing().item_spacing.x
            })
            .sum();
        let wide = width >= copy_width + 390.0;
        let account_width = (width * 0.19).min(230.0);
        let name_width = if wide {
            width - account_width - copy_width - 3.0 * ui.spacing().item_spacing.x
        } else {
            width
        };
        if wide {
            ui.horizontal(|ui| {
                column(ui, name_width, column_title("Bezeichnung"));
                column(ui, account_width, column_title("Konto"));
                ui.label(column_title("Kopieren"));
            });
        }
        for row in rows {
            let c = &row.credential;
            let name = s(c, "name");
            let id = s(c, "id");
            let account = s(c, "username");
            let kind = match c["kind"].as_str() {
                Some("token") => "Token",
                Some("api-key") => "API-Schlüssel",
                _ => "Passwort",
            };
            ui.push_id(("vault-credential", &id), |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    name_button(
                        ui,
                        name_width,
                        &name,
                        &format!("{kind}, {account}"),
                        &id,
                        &mut self.vault_selection.credential,
                    );
                    if wide {
                        column(
                            ui,
                            account_width,
                            if account.is_empty() { "–" } else { &account },
                        );
                        self.copy_credential_buttons(ui, c);
                    }
                });
                if !wide {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(column_title("Kopieren"));
                        self.copy_credential_buttons(ui, c);
                    });
                }
                if self.vault_selection.credential == id {
                    detail_surface(ui).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(kind);
                            if !account.is_empty() {
                                ui.add(
                                    egui::Label::new(RichText::new(&account).monospace()).wrap(),
                                );
                            }
                            if let Some(server) = &row.server {
                                if ui.link(server).clicked() {
                                    self.selected = s(c, "serverId");
                                    self.section = Section::Credentials;
                                }
                            } else {
                                ui.weak("Ohne Serverzuordnung");
                            }
                            if let Some(repo) = &row.repository {
                                ui.label(format!("Git: {repo}"));
                            }
                        });
                        if let Some(url) = c["url"].as_str().filter(|url| !url.is_empty()) {
                            ui.add(egui::Label::new(url).selectable(true).wrap());
                        }
                        ui.horizontal_wrapped(|ui| {
                            let ready = !self.busy.contains("reveal-credential");
                            if ui
                                .add_enabled(ready, egui::Button::new("Geheimnis anzeigen"))
                                .clicked()
                            {
                                self.copy_requested = false;
                                self.call("reveal-credential", json!({"id":c["id"]}));
                            }
                            if ui
                                .add_enabled(
                                    self.can_edit(),
                                    egui::Button::new("Bearbeiten").frame_when_inactive(false),
                                )
                                .clicked()
                            {
                                self.credential_form(c.clone());
                            }
                            if ui
                                .add_enabled(
                                    self.can_edit(),
                                    egui::Button::new("Löschen").frame_when_inactive(false),
                                )
                                .clicked()
                            {
                                self.form = Some(
                                    Form::new("Zugang löschen", "delete-credential")
                                        .confirm(&format!(
                                            "Zugang „{name}“ aus dem Tresor löschen."
                                        ))
                                        .args(json!({"id":c["id"]})),
                                );
                            }
                        });
                    });
                }
            });
        }
    }

    fn copy_credential_buttons(&mut self, ui: &mut egui::Ui, credential: &Value) {
        let name = s(credential, "name");
        let account = s(credential, "username");
        let copy = |ui: &mut egui::Ui, label: &str, enabled| {
            let icon = egui::Atom::paint(egui::Vec2::splat(14.0), |ui, icon| {
                let top = icon.rect.left_top();
                let stroke = egui::Stroke::new(1.25, icon.fallback_text_color);
                let back = [
                    egui::vec2(2.0, 9.0),
                    egui::vec2(2.0, 2.0),
                    egui::vec2(9.0, 2.0),
                ];
                ui.painter().add(egui::Shape::line(
                    back.map(|point| top + point).to_vec(),
                    stroke,
                ));
                let front =
                    egui::Rect::from_min_size(top + egui::vec2(5.0, 5.0), egui::vec2(7.5, 8.0));
                ui.painter()
                    .rect_stroke(front, 1, stroke, egui::StrokeKind::Inside);
            });
            let description = format!("{label} von {name} kopieren");
            ui.add_enabled(
                enabled,
                egui::Button::new((icon, label)).frame_when_inactive(false),
            )
            .accessible_name(&description)
            .on_hover_text(description)
            .clicked()
        };
        if copy(ui, "Konto", !account.is_empty()) {
            self.copy_text(account, false);
        }
        if copy(ui, "Geheimnis", !self.busy.contains("reveal-credential")) {
            self.copy_requested = true;
            self.call("reveal-credential", json!({"id":credential["id"]}));
        }
    }
    pub(super) fn credential_form(&mut self, c: Value) {
        let editing = !s(&c, "id").is_empty();
        let f = Form::from_entity("Zugang speichern", "save-credential", "credential", c)
            .input("name", "Bezeichnung", Kind::Text)
            .input(
                "kind",
                "Art",
                Kind::Choice(
                    [
                        ("password", "Passwort"),
                        ("token", "Token"),
                        ("api-key", "API-Schlüssel"),
                    ]
                    .map(|(a, b)| (a.into(), b.into()))
                    .into(),
                ),
            )
            .input(
                "serverId",
                "Server",
                forms::options(&self.snapshot, "servers"),
            )
            .starts_section("Anmeldung")
            .input(
                "repositoryId",
                "Git-Repository (optional)",
                Kind::Choice(Vec::new()),
            )
            .input("username", "Konto", Kind::Text)
            .input("url", "Dienst-URL ohne Token", Kind::Text)
            .field(
                "secret",
                "Passwort / Token",
                "",
                Kind::Password,
            );
        let mut f = if editing {
            f.hint("Leer lassen, um das gespeicherte Geheimnis beizubehalten.")
        } else {
            f
        };
        f.fields.sort_by_key(|field| match field.name.as_str() {
            "name" => 0,
            "kind" => 1,
            "serverId" => 2,
            "username" => 3,
            "secret" => 4,
            "repositoryId" => 5,
            _ => 6,
        });
        for field in &mut f.fields {
            if matches!(field.name.as_str(), "repositoryId" | "url") {
                field.advanced = true;
                if !field.value.is_empty() {
                    f.advanced = true;
                }
            }
        }
        f.generator = Some(forms::Generator::default());
        self.form = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Value {
        json!({
            "servers":[
                {"id":"db","name":"Datenbank","keyId":"old","repositories":[{"id":"repo","name":"Konfiguration","keyId":"new"}]},
                {"id":"web","name":"Webportal","keyId":"new"}
            ],
            "keys":[
                {"id":"new","name":"Zugang 12","fingerprint":"SHA256:public","publicKey":"ssh-ed25519 …"},
                {"id":"old","name":"Zugang 2","fingerprint":"SHA256:private","archived":true},
                {"id":"metadata","name":"Legacy"}
            ],
            "privateKeyIds":["old"],
            "credentials":[
                {"id":"a","name":"Build","kind":"token","serverId":"db","repositoryId":"repo","username":"automation"},
                {"id":"b","name":"Portal","kind":"password","serverId":"web"},
                {"id":"c","name":"Extern","kind":"api-key","username":"api"}
            ]
        })
    }

    #[test]
    fn import_only_assigns_an_explicit_server_and_names_its_previous_key() {
        let snapshot = snapshot();
        let path = Path::new("deployment.pub");
        let mut global = import_form(path, None, &snapshot);
        assert!(global.confirmation.is_none());
        let payload = global.payload().unwrap();
        assert_eq!(payload["name"], "deployment.pub");
        assert_eq!(payload["serverId"], "");
        assert!(payload.get("expectedKeyId").is_none());

        for (server, previous) in [
            (snapshot["servers"][0].clone(), "Zugang 2"),
            (json!({"id":"db","name":"Datenbank","keyId":""}), "Keiner"),
            (
                json!({"id":"db","name":"Datenbank","keyId":"legacy-id"}),
                "legacy-id",
            ),
        ] {
            let mut local = import_form(path, Some(&server), &snapshot);
            assert!(
                local
                    .notice
                    .as_deref()
                    .is_some_and(|text| text.contains("Datenbank") && text.contains(previous))
            );
            assert!(local.confirmation.is_some());
            assert!(!local.confirmed);
            local.confirmed = true;
            let payload = local.payload().unwrap();
            assert_eq!(payload["confirmed"], true);
            assert_eq!(payload["serverId"], "db");
            assert_eq!(payload["expectedKeyId"], server["keyId"]);
        }
    }

    #[test]
    fn assigning_between_server_and_git_rebinds_approval_to_the_displayed_key() {
        let mut snapshot = snapshot();
        let mut form = assignment_form(&snapshot["keys"][2], None, &snapshot);
        assert!(form.confirmation.is_some());
        form.sync_repository_choices(&snapshot);
        review_assignment(&mut form, &snapshot);
        assert!(form.args["expectedKeyId"].is_null());
        for (server, repo, expected, target_label) in [
            ("db", "", "old", "Datenbank"),
            ("db", "repo", "new", "Konfiguration"),
            ("web", "", "new", "Webportal"),
        ] {
            form.confirmed = true;
            form.fields[0].value = server.into();
            form.sync_repository_choices(&snapshot);
            form.fields[1].value = repo.into();
            review_assignment(&mut form, &snapshot);
            let payload = form.payload().unwrap();
            assert_eq!(payload["expectedKeyId"], expected);
            assert!(form.notice.as_ref().unwrap().contains(target_label));
            assert!(
                form.notice
                    .as_ref()
                    .unwrap()
                    .contains(key_name(&snapshot, expected))
            );
            assert!(!form.confirmed);
            form.confirmed = true;
            review_assignment(&mut form, &snapshot);
            assert!(form.confirmed);
        }
        snapshot["servers"][1]["keyId"] = json!("");
        review_assignment(&mut form, &snapshot);
        assert!(!form.confirmed);
        assert_eq!(form.args["expectedKeyId"], "");
        assert!(form.notice.as_ref().unwrap().contains("Keiner"));
    }

    #[test]
    fn key_list_preserves_material_archive_status_and_all_usages_in_server_scope() {
        let snapshot = snapshot();
        let rows = key_rows(&snapshot, None, "");
        assert_eq!(
            rows.iter().map(|r| r.status()).collect::<Vec<_>>(),
            ["Metadaten", "Privat · Archiv", "Öffentlich"]
        );
        let db = &snapshot["servers"][0];
        let rows = key_rows(&snapshot, Some(db), "sha256:public");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key["id"], "new");
        assert_eq!(
            rows[0]
                .uses
                .iter()
                .map(|u| (u.server_id.as_str(), u.repository_id.as_str()))
                .collect::<Vec<_>>(),
            [("db", "repo"), ("web", "")]
        );
        assert!(key_rows(&snapshot, Some(db), "legacy").is_empty());
    }

    #[test]
    fn credentials_combine_kind_and_search_with_the_visible_server_filter() {
        let snapshot = snapshot();
        let rows = credential_rows(&snapshot, "", "automation konfiguration", "token", "db");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].credential["id"], "a");
        assert_eq!(rows[0].repository.as_deref(), Some("Konfiguration"));
        assert!(credential_rows(&snapshot, "", "automation", "password", "db").is_empty());
        assert_eq!(
            credential_rows(&snapshot, "", "", "", "unassigned")[0].credential["id"],
            "c"
        );
        let local = credential_rows(&snapshot, "db", "", "", "web");
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].credential["id"], "a");
    }

    #[test]
    fn row_details_respond_to_assistive_activation_and_keyboard() {
        use egui::accesskit::{Action, ActionRequest, TreeId};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut selected = String::new();
        let mut frame = |events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                name_button(
                    ui,
                    200.0,
                    "Deployment",
                    "Privat, 1 Verwendung",
                    "key",
                    &mut selected,
                )
            });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            tree.nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some("Deployment, Privat, 1 Verwendung"))
                .unwrap()
        };
        let (target_node, node) = frame(vec![]);
        assert_eq!(node.is_expanded(), Some(false));
        let action = |action| {
            egui::Event::AccessKitActionRequest(ActionRequest {
                action,
                target_node,
                target_tree: TreeId::ROOT,
                data: None,
            })
        };
        let (_, opened) = frame(vec![action(Action::Click)]);
        assert_eq!(opened.is_expanded(), Some(true));
        frame(vec![action(Action::Focus)]);
        let (_, closed) = frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        assert_eq!(closed.is_expanded(), Some(false));
    }
}
