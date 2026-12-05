//! Local command navigation. Entries contain only visible metadata, never secrets.
use super::*;
#[derive(Default)]
pub(super) struct Commands {
    pub open: bool,
    pub query: String,
    cursor: usize,
    focus: bool,
    previous_focus: Option<egui::Id>,
    search_context: Option<egui::Context>,
    index: Option<CommandIndex>,
}
impl Commands {
    pub fn invalidate_index(&mut self) {
        self.index = None;
    }

    fn close(&mut self) {
        self.open = false;
        self.query.zeroize();
        if let Some(ctx) = self.search_context.take() {
            // TextEdit also retains previous queries for Undo under its widget id.
            ctx.data_mut(|data| {
                data.remove::<egui::text_edit::TextEditState>(egui::Id::unique("command-search"));
            });
        }
        if let Some(index) = &mut self.index {
            index.filtered_query = None;
            index.hits.clear();
        }
        self.cursor = 0;
        self.focus = false;
        self.previous_focus = None;
    }

    pub fn clear(&mut self) {
        self.close();
        self.invalidate_index();
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Action {
    Navigate(Section),
    Settings(settings_ui::Page),
    Server(String),
    Session(Section),
    NewServer,
    NewCredential,
    NewNote,
    EditServer,
    CopyAddress,
    ConnectSsh,
    OpenVnc,
    Lock,
}
struct Entry {
    label: String,
    detail: String,
    document: String,
    action: Action,
}
impl Entry {
    fn new(label: String, detail: String, action: Action) -> Self {
        let document = search::normalize(&format!("{label} {detail}"));
        Self {
            label,
            detail,
            document,
            action,
        }
    }
}

fn context_commands(snapshot: &Value, selected: &str, ssh: bool, vnc: bool) -> Vec<Entry> {
    let mut result = Vec::new();
    let mut push = |label: &str, detail: &str, action| {
        result.push(Entry::new(label.into(), detail.into(), action))
    };
    if ssh {
        push(
            "Laufendes SSH-Terminal",
            "Zur bestehenden Sitzung wechseln",
            Action::Session(Section::Ssh),
        );
    }
    if vnc {
        push(
            "Laufender VNC-Desktop",
            "Zur bestehenden Sitzung wechseln",
            Action::Session(Section::Vnc),
        );
    }
    for (section, label) in [
        (Section::AllCredentials, "Passwortmanager"),
        (Section::AllKeys, "SSH-Schlüssel"),
        (Section::AllMaintenance, "Alle Termine"),
        (Section::AllAi, "KI-Freigaben"),
        (Section::Templates, "Vorlagen"),
        (Section::Workspaces, "Arbeitsbereiche"),
        (Section::Home, "Startseite"),
    ] {
        push(label, "Arbeitsbereich öffnen", Action::Navigate(section));
    }
    for page in settings_ui::Page::ALL {
        let detail = match page {
            settings_ui::Page::Appearance => "Farbschema, Abstände und Tastatur",
            settings_ui::Page::Backups => "Sicherungsplan und Wiederherstellung",
            settings_ui::Page::Security => "Master-Passphrase, Sperrzeit und Bestandsverwaltung",
            settings_ui::Page::About => "Version, Updates und Herausgeber",
        };
        push(
            page.label(),
            &format!("Einstellungen / {detail}"),
            Action::Settings(page),
        );
    }
    let editable = snapshot["context"]["readOnly"] != true;
    if editable {
        push(
            "Server hinzufügen",
            "Neuen Server anlegen",
            Action::NewServer,
        );
        push(
            "Zugang hinzufügen",
            "Neuen Zugang im Passwortmanager anlegen",
            Action::NewCredential,
        );
    }
    let servers = snapshot["servers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if let Some(server) = servers.iter().find(|s| s["id"] == selected) {
        let name = s(server, "name");
        for (label, action) in [
            ("Server bearbeiten", Action::EditServer),
            ("Adresse kopieren", Action::CopyAddress),
            ("Notiz hinzufügen", Action::NewNote),
        ] {
            if !editable && matches!(action, Action::EditServer | Action::NewNote) {
                continue;
            }
            push(label, &name, action);
        }
        if server["archived"] != true {
            if s(server, "protocol") == "SSH" {
                push(
                    workspace_ui::ssh_step(snapshot, server).label(),
                    &name,
                    Action::ConnectSsh,
                );
            }
            push("VNC öffnen", &name, Action::OpenVnc);
        }
        for section in [
            Section::Overview,
            Section::Connections,
            Section::Credentials,
            Section::Keys,
            Section::Notes,
            Section::Git,
            Section::Maintenance,
            Section::History,
        ] {
            push(section.as_str(), &name, Action::Navigate(section));
        }
    }
    push(
        "App sperren",
        "Arbeitsbereich und laufende Verbindungen schließen",
        Action::Lock,
    );
    result
}

/// Server names and addresses change with the snapshot. The much smaller set of
/// contextual commands also follows the selected server and connected sessions.
struct CommandIndex {
    servers: Vec<Entry>,
    commands: Vec<Entry>,
    context: Option<(String, bool, bool)>,
    filtered_query: Option<zeroize::Zeroizing<String>>,
    hits: Vec<usize>,
}

impl CommandIndex {
    fn new(snapshot: &Value) -> Self {
        let mut servers: Vec<_> = snapshot["servers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|server| {
                let mut detail = s(server, "host");
                if let Some(project) = server["project"].as_str().filter(|p| !p.is_empty()) {
                    detail.push_str(" / ");
                    detail.push_str(project);
                }
                if server["archived"] == true {
                    detail.push_str(" / Archiv");
                }
                Entry::new(s(server, "name"), detail, Action::Server(s(server, "id")))
            })
            .collect();
        servers.sort_by(|a, b| navigation::natural_cmp(&a.label, &b.label));
        Self {
            servers,
            commands: Vec::new(),
            context: None,
            filtered_query: None,
            hits: Vec::new(),
        }
    }

    fn refresh(
        &mut self,
        snapshot: &Value,
        selected: &str,
        ssh: bool,
        vnc: bool,
        query: &str,
    ) -> bool {
        if !self.context.as_ref().is_some_and(|(id, old_ssh, old_vnc)| {
            id == selected && *old_ssh == ssh && *old_vnc == vnc
        }) {
            self.commands = context_commands(snapshot, selected, ssh, vnc);
            self.context = Some((selected.into(), ssh, vnc));
            self.filtered_query = None;
        }
        if self
            .filtered_query
            .as_ref()
            .is_some_and(|previous| previous.as_str() == query)
        {
            return false;
        }
        self.filtered_query = Some(zeroize::Zeroizing::new(query.to_owned()));
        let query = search::Query::new(query);
        self.hits.clear();
        self.hits.extend(
            self.commands
                .iter()
                .chain(&self.servers)
                .enumerate()
                .filter_map(|(i, entry)| query.matches_normalized(&entry.document).then_some(i)),
        );
        true
    }

    fn result(&self, position: usize) -> Option<&Entry> {
        let &i = self.hits.get(position)?;
        if i < self.commands.len() {
            self.commands.get(i)
        } else {
            self.servers.get(i - self.commands.len())
        }
    }
}
pub(super) fn shortcut(events: &[egui::Event]) -> bool {
    events.iter().any(|event| matches!(event,egui::Event::Key { key:egui::Key::P, pressed:true, repeat:false, modifiers,.. } if modifiers.command && modifiers.shift && !modifiers.alt))
}
impl App {
    pub(super) fn has_dialog(&self) -> bool {
        self.form.is_some()
            || self.pending_preview.is_some()
            || self.scan.is_some()
            || !self.secret.is_empty()
            || self.output.is_some()
            || self.status["broker"]["pending"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
    }
    pub(super) fn open_commands(&mut self, ctx: &egui::Context) {
        if !self.unlocked || self.has_dialog() {
            return;
        }
        if !self.commands.open {
            self.commands.previous_focus = ctx.memory(|m| m.focused());
            self.commands.search_context = Some(ctx.clone());
            self.commands.query.zeroize();
            self.commands.cursor = 0;
        }
        self.commands.open = true;
        self.commands.focus = true;
        // Move focus before drawing the workspace: the opening key cannot reach a PTY/VNC session.
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("command-search")));
    }
    fn close_commands(&mut self, ctx: &egui::Context) {
        let previous = self.commands.previous_focus;
        self.commands.close();
        if let Some(id) = previous {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
    pub(super) fn command_palette(&mut self, ctx: &egui::Context) {
        if !self.commands.open {
            return;
        }
        if !self.unlocked || self.has_dialog() {
            self.close_commands(ctx);
            return;
        }
        let (escape, up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            )
        });
        if escape {
            self.close_commands(ctx);
            return;
        }
        let mut chosen = None;
        let response = design::modal(ctx, "commands").show(ctx, |ui| {
                ui.set_width(design::dialog_width(ctx, 600.0));
                ui.horizontal(|ui| {
                    design::dialog_header(ui, "Befehle");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(if cfg!(target_os = "macos") {
                            "⌘ + Umschalt + P"
                        } else {
                            "Strg + Umschalt + P"
                        }).small().weak());
                    });
                });
                let input = ui.add(egui::TextEdit::singleline(&mut self.commands.query)
                    .id(egui::Id::unique("command-search"))
                    .hint_text("Server, Bereich oder Aktion suchen …")
                    .desired_width(f32::INFINITY))
                    .accessible_name("Server, Bereich oder Aktion suchen");
                if self.commands.focus {
                    input.request_focus();
                    self.commands.focus = false;
                }
                let index = self.commands.index.get_or_insert_with(|| CommandIndex::new(&self.snapshot));
                let changed = index.refresh(&self.snapshot, &self.selected, self.ssh_connected, self.vnc_connected, &self.commands.query);
                let count = index.hits.len();
                if changed {
                    self.commands.cursor = 0;
                }
                if down {
                    self.commands.cursor = (self.commands.cursor + 1).min(count.saturating_sub(1));
                }
                if up {
                    self.commands.cursor = self.commands.cursor.saturating_sub(1);
                }
                let row_height = if ui.available_width() >= 460.0 { 34.0 } else { 48.0 };
                let row_step = row_height + ui.spacing().item_spacing.y;
                let height = (ctx.content_rect().height() - 210.0).clamp(48.0, 360.0)
                    .min((count.max(1) as f32 * row_step).max(48.0));
                let mut scroll = egui::ScrollArea::vertical().id_salt("command-results")
                    .max_height(height).auto_shrink([false, true]);
                if changed || up || down {
                    // The keyboard selection may be outside the virtualized range.
                    let top = self.commands.cursor as f32 * row_step;
                    scroll = scroll.vertical_scroll_offset((top - (height - row_height) * 0.5).max(0.0));
                }
                if count == 0 {
                    scroll.show(ui, |ui| { ui.label("Keine passenden Server oder Befehle. Versuche einen anderen Suchbegriff."); });
                } else {
                    scroll.show_rows(ui, row_height, count, |ui, visible| {
                        for position in visible {
                            let entry = index.result(position).expect("visible row is a result");
                            if navigation::result_row(ui, position == self.commands.cursor, &entry.label, &entry.detail, row_height).clicked() {
                                chosen = Some(entry.action.clone());
                            }
                        }
                    });
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.small(format!("{count} Treffer"));
                    ui.label(RichText::new("↑ ↓ auswählen   Eingabe öffnen   Esc schließen").small().weak());
                });
                if enter {
                    chosen = index.result(self.commands.cursor).map(|entry| entry.action.clone());
                }
            });
        if let Some(action) = chosen {
            self.close_commands(ctx);
            self.run_command(action);
        } else if response.should_close() {
            self.close_commands(ctx);
        }
    }
    fn run_command(&mut self, action: Action) {
        if !self.unlocked {
            return;
        }
        let server = self.server();
        match action {
            Action::Navigate(Section::Home) => self.show_home(),
            Action::Navigate(section) => self.section = section,
            Action::Settings(page) => {
                self.settings_page = page;
                self.section = Section::Settings;
            }
            Action::Server(id) => {
                if let Some(server) = self.snapshot["servers"]
                    .as_array()
                    .and_then(|servers| servers.iter().find(|server| server["id"] == id))
                {
                    let archived = server["archived"] == true;
                    self.open_directory_server(id, archived, Section::Overview);
                }
            }
            Action::Session(section) => self.show_session(section),
            Action::NewServer => self.add_server(),
            Action::NewCredential => self.credential_form(json!({"kind":"password"})),
            Action::Lock => {
                self.clear();
                self.call("lock", json!({}));
            }
            Action::EditServer if !server.is_null() => {
                self.form = Some(forms::server(server, &self.snapshot))
            }
            Action::NewNote if !server.is_null() => self.note_form(Value::Null),
            Action::CopyAddress if !server.is_null() => {
                self.copy_text(workspace_ui::endpoint(&server), false)
            }
            Action::ConnectSsh if !server.is_null() && server["archived"] != true => {
                self.start_ssh(&server)
            }
            Action::OpenVnc if !server.is_null() && server["archived"] != true => {
                self.open_vnc(&server);
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_results_search_visible_fields_and_keep_context_safe() {
        let snapshot = json!({"servers":[{"id":"opaque-id","name":"München 2","host":"192.0.2.5","project":"Produktion","protocol":"SSH","password":"secret-not-searchable"},{"id":"old","name":"Archiv","archived":true,"host":"old.example","protocol":"SSH"}],"credentials":[{"name":"hidden-credential","value":"hidden-value"}]});
        let mut index = CommandIndex::new(&snapshot);
        assert!(index.refresh(&snapshot, "opaque-id", true, true, "muenchen produktion"));
        assert_eq!(index.hits.len(), 1);
        assert_eq!(
            index.result(0).unwrap().action,
            Action::Server("opaque-id".into())
        );
        for value in [
            "secret-not-searchable",
            "opaque-id",
            "hidden-credential",
            "hidden-value",
        ] {
            index.refresh(&snapshot, "opaque-id", true, true, value);
            assert!(index.hits.is_empty());
        }
        let has = |index: &CommandIndex, action| {
            (0..index.hits.len()).any(|i| index.result(i).unwrap().action == action)
        };
        index.refresh(&snapshot, "opaque-id", true, true, "");
        assert!(has(&index, Action::ConnectSsh) && has(&index, Action::Session(Section::Ssh)));
        assert!(!index.refresh(&snapshot, "opaque-id", true, true, ""));
        assert!(index.refresh(&snapshot, "old", false, false, ""));
        assert!(!has(&index, Action::ConnectSsh) && !has(&index, Action::OpenVnc));
        assert!(
            !has(&index, Action::Session(Section::Ssh))
                && !has(&index, Action::Session(Section::Vnc))
        );
    }

    #[test]
    fn invalidation_rebuilds_large_catalog_and_lock_drops_search_data() {
        let mut servers = (0..3000)
            .rev()
            .map(|i| {
                json!({
                    "id":i.to_string(), "name":format!("Knoten {i}"), "host":"old.example"
                })
            })
            .collect::<Vec<_>>();
        let snapshot = json!({"servers":servers});
        let mut palette = Commands::default();
        let index = palette.index.insert(CommandIndex::new(&snapshot));
        index.refresh(&snapshot, "", false, false, "old.example");
        assert_eq!(index.hits.len(), 3000);
        assert_eq!(index.result(2999).unwrap().label, "Knoten 2999");
        assert!(!index.refresh(&snapshot, "", false, false, "old.example"));
        palette.query = "old.example".into();
        palette.close();
        assert!(
            palette.query.is_empty() && palette.index.as_ref().unwrap().filtered_query.is_none()
        );
        servers.truncate(1);
        servers[0]["host"] = json!("new.example");
        let new_snapshot = json!({"servers":servers});
        palette.invalidate_index();
        let index = palette
            .index
            .get_or_insert_with(|| CommandIndex::new(&new_snapshot));
        index.refresh(&new_snapshot, "", false, false, "old.example");
        assert!(index.hits.is_empty());
        index.refresh(&new_snapshot, "", false, false, "new.example");
        assert_eq!(index.result(0).unwrap().label, "Knoten 2999");
        let ctx = egui::Context::default();
        let widget_id = egui::Id::unique("command-search");
        egui::text_edit::TextEditState::default().store(&ctx, widget_id);
        palette.search_context = Some(ctx.clone());
        palette.clear();
        assert!(palette.index.is_none() && palette.query.is_empty());
        assert!(egui::text_edit::TextEditState::load(&ctx, widget_id).is_none());
    }

    #[test]
    fn readonly_workspace_keeps_navigation_and_copy_without_edit_commands() {
        let snapshot = json!({"context":{"readOnly":true},"servers":[{"id":"server","name":"Production","host":"192.0.2.8","protocol":"SSH"}]});
        let mut index = CommandIndex::new(&snapshot);
        index.refresh(&snapshot, "server", false, false, "");
        let actions = (0..index.hits.len())
            .map(|i| &index.result(i).unwrap().action)
            .collect::<Vec<_>>();
        assert!(actions.contains(&&Action::CopyAddress));
        assert!(actions.contains(&&Action::Server("server".into())));
        assert!(actions.contains(&&Action::Navigate(Section::Workspaces)));
        for page in settings_ui::Page::ALL {
            assert!(actions.contains(&&Action::Settings(page)));
        }
        assert!(!actions.iter().any(|a| matches!(
            a,
            Action::NewServer | Action::NewCredential | Action::EditServer | Action::NewNote
        )));
    }

    #[test]
    fn shortcut_requires_explicit_command_shift_and_does_not_repeat() {
        let key = |modifiers, repeat| egui::Event::Key {
            key: egui::Key::P,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        };
        assert!(!shortcut(&[key(egui::Modifiers::COMMAND, false)]));
        assert!(shortcut(&[key(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            false
        )]));
        assert!(!shortcut(&[key(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            true
        )]));
        assert!(!shortcut(&[key(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT | egui::Modifiers::ALT,
            false
        )]));
    }
}
