use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Page {
    #[default]
    Appearance,
    Backups,
    Security,
    About,
}

impl Page {
    pub const ALL: [Self; 4] = [Self::Appearance, Self::Backups, Self::Security, Self::About];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Darstellung",
            Self::Backups => "Sicherungen",
            Self::Security => "Sicherheit",
            Self::About => "App-Info",
        }
    }
}

fn settings_symbol(ui: &mut egui::Ui) {
    let palette = design::Palette::new(ui.visuals().dark_mode);
    let (_, rect) = ui.allocate_space(egui::vec2(40.0, 40.0));
    let painter = ui.painter();
    painter.rect_filled(rect, 7, palette.selected);
    for (dy, slider) in [(-6.0, 3.0), (0.0, -4.0), (6.0, 1.0)] {
        let y = rect.center().y + dy;
        painter.hline(
            rect.center().x - 9.0..=rect.center().x + 9.0,
            y,
            (1.5, palette.accent),
        );
        let center = egui::pos2(rect.center().x + slider, y);
        painter.circle_filled(center, 2.5, palette.selected);
        painter.circle_stroke(center, 2.5, (1.5, palette.accent));
    }
}

fn secondary_action(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text).frame_when_inactive(false).wrap())
}

impl App {
    pub(super) fn settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            settings_symbol(ui);
            ui.heading("Einstellungen");
        });
        ui.add_space(4.0);
        if ui.available_width() < 450.0 {
            egui::ComboBox::from_id_salt("settings-section")
                .selected_text(self.settings_page.label())
                .show_ui(ui, |ui| {
                    for page in Page::ALL {
                        ui.selectable_value(&mut self.settings_page, page, page.label());
                    }
                })
                .response
                .accessible_name(format!(
                    "Einstellungsbereich, {}",
                    self.settings_page.label()
                ));
        } else {
            ui.horizontal(|ui| {
                for page in Page::ALL {
                    if design::tab(ui, self.settings_page == page, page.label()).clicked() {
                        self.settings_page = page;
                    }
                }
            });
        }
        ui.separator();
        ui.add_space(8.0);
        ui.set_max_width(ui.available_width().min(1040.0));

        let page = self.settings_page;
        let main = |app: &mut Self, ui: &mut egui::Ui| match page {
            Page::Appearance => app.appearance(ui),
            Page::Backups => app.backup_settings(ui),
            Page::Security => app.security_settings(ui),
            Page::About => app.about_settings(ui),
        };
        let details = |app: &mut Self, ui: &mut egui::Ui| {
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .corner_radius(6)
                .inner_margin(16)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match page {
                        Page::Appearance => Self::keyboard_shortcuts(ui),
                        Page::Backups => app.backup_schedule(ui),
                        Page::Security => app.catalog_access(ui),
                        Page::About => app.publisher_info(ui),
                    }
                });
        };

        let content = ui.scope(|ui| {
            if ui.available_width() >= 740.0 {
                let control_spacing = ui.spacing().item_spacing.x;
                ui.spacing_mut().item_spacing.x = 24.0;
                ui.columns(2, |cols| {
                    let layout = egui::Layout::top_down(egui::Align::Min);
                    cols[0].spacing_mut().item_spacing.x = control_spacing;
                    cols[1].spacing_mut().item_spacing.x = control_spacing;
                    cols[0].with_layout(layout, |ui| main(self, ui));
                    cols[1].with_layout(layout, |ui| details(self, ui));
                });
            } else {
                main(self, ui);
                ui.add_space(12.0);
                details(self, ui);
            }
        });
        #[cfg(feature = "ui-test")]
        if page == Page::About {
            let visible = ui.clip_rect().contains_rect(content.response.rect);
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::unique("test-app-info-visible"), visible));
            if std::env::var("ITOP_UI_VIEW").as_deref() == Ok("app-info") {
                content.response.scroll_to_me(Some(egui::Align::Center));
            }
        }
        #[cfg(not(feature = "ui-test"))]
        let _ = content;
    }

    fn appearance(&mut self, ui: &mut egui::Ui) {
        design::section_title(ui, "Anzeige und Bedienung");
        ui.weak("Die Auswahl gilt für dieses Gerät.");
        ui.add_space(8.0);
        ui.strong("Farbschema");
        self.theme(ui);
        let before = self.preferences.clone();
        ui.add_space(6.0);
        ui.strong("Abstände");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.preferences.density,
                preferences::Density::Comfortable,
                "Komfortabel",
            );
            ui.selectable_value(
                &mut self.preferences.density,
                preferences::Density::Compact,
                "Kompakt",
            );
        });
        ui.add_space(6.0);
        ui.checkbox(&mut self.preferences.reduce_motion, "Bewegung reduzieren");
        if self.preferences != before {
            self.save_preferences(ui.ctx());
        }
    }

    fn keyboard_shortcuts(ui: &mut egui::Ui) {
        design::section_title(ui, "Tastatur");
        let command = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Strg"
        };
        let shortcuts = [
            ("Befehlsübersicht", format!("{command} + Umschalt + P")),
            ("Serversuche", format!("{command} + K")),
            ("Suche in SSH und VNC", format!("{command} + Umschalt + K")),
        ];
        let pair_in_row = ui.available_width() >= 338.0;
        egui::Grid::new("settings-shortcuts")
            .num_columns(if pair_in_row { 2 } else { 1 })
            .min_col_width(0.0)
            .spacing(egui::vec2(12.0, 7.0))
            .show(ui, |ui| {
                for (label, keys) in shortcuts {
                    ui.label(label);
                    if !pair_in_row {
                        ui.end_row();
                    }
                    ui.label(
                        RichText::new(keys)
                            .monospace()
                            .color(design::Palette::new(ui.visuals().dark_mode).secondary),
                    );
                    ui.end_row();
                }
            });
        ui.add_space(6.0);
        ui.weak("In der Befehlsübersicht mit den Pfeiltasten auswählen, mit Eingabe öffnen und mit Escape schließen.");
    }

    fn backup_settings(&mut self, ui: &mut egui::Ui) {
        let workspace_name = s(&self.snapshot["context"], "name");
        let workspace_id = s(&self.snapshot["context"], "id");
        design::section_title(ui, "Bestand sichern");
        ui.weak(&workspace_name);
        ui.label("Die Sicherung enthält Server, Schlüssel, Zugänge, Dokumentation, Anhänge und Protokolle. KI-Freigaben werden nicht übertragen.");
        if design::primary(ui, "Sicherung erstellen").clicked() {
            self.file_form(
                &format!("Komplettsicherung für {workspace_name}"),
                "backup",
                true,
                "itbackup",
                json!({"backupContext":workspace_id}),
            );
        }
        let settings = &self.snapshot["settings"];
        let path = s(settings, "lastBackupPath");
        if path.is_empty() {
            ui.weak("Noch keine erfolgreiche Sicherung für diesen Bestand.");
        } else {
            ui.strong("Letzte erfolgreiche Sicherung");
            ui.label(s(settings, "lastBackupAt"));
            ui.label(egui::RichText::new(path).monospace());
        }
        ui.add_space(16.0);
        design::section_title(ui, "Wiederherstellung");
        if ui.button("Sicherung prüfen / wiederherstellen").clicked() {
            self.file_form(
                "Sicherung öffnen",
                "preview-backup",
                false,
                "itbackup",
                json!({}),
            );
        }
        if secondary_action(ui, "Vorherigen verschlüsselten Stand prüfen").clicked() {
            self.previous_backup_form();
        }
        if secondary_action(ui, "Wiederherstellungsinventar exportieren").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("IT-Organizer-Inventar.json")
                .save_file()
            {
                self.form = Some(Form::new("Inventar exportieren", "export-inventory").args(json!({
                    "path":path.to_string_lossy()
                })).confirm("Serveradressen, Benutzernamen und Fingerprints unverschlüsselt exportieren. Das Inventar enthält keine Passwörter oder privaten Schlüssel."));
            }
        }
    }

    fn backup_schedule(&mut self, ui: &mut egui::Ui) {
        design::section_title(ui, "Automatische Sicherungen");
        let settings = self.snapshot["settings"].clone();
        let workspace_id = s(&self.snapshot["context"], "id");
        let directory = s(&settings, "backupDirectory");
        if directory.is_empty() {
            ui.label("Für diesen Bestand ausgeschaltet.");
        } else {
            let next = s(&settings, "nextBackupAt");
            ui.weak("Sicherungsordner");
            ui.monospace(&directory);
            ui.weak("Nächster Termin");
            ui.label(if next.is_empty() {
                "Jetzt fällig"
            } else {
                &next
            });
        }
        let failure = s(&self.status, "backupError");
        if !failure.is_empty() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Automatische Sicherung fehlgeschlagen: {failure}"),
            );
            if ui.button("Erneut versuchen").clicked() {
                self.call("retry-backup", json!({}));
            }
        }
        if ui.button("Sicherungsplan bearbeiten").clicked() {
            let f = Form::from_entity(
                "Automatische Sicherungen",
                "save-settings",
                "settings",
                json!({
                    "backupDirectory": settings["backupDirectory"],
                    "backupHours": settings["backupHours"],
                    "backupRetention": settings["backupRetention"],
                }),
            )
            .input(
                "backupDirectory",
                "Sicherungsverzeichnis (leer = deaktiviert)",
                Kind::Text,
            )
            .field(
                "backupPassphrase",
                "Sicherungs-Passphrase (leer = beibehalten)",
                "",
                Kind::Password,
            )
            .input(
                "backupHours",
                "Sicherungsintervall in Stunden",
                Kind::Number,
            )
            .input(
                "backupRetention",
                "Anzahl automatischer Sicherungen",
                Kind::Number,
            );
            self.form = Some(f.args(json!({"backupContext":workspace_id})));
        }
        ui.weak("Der Plan läuft, solange der Tresor entsperrt ist.");
    }

    pub(super) fn previous_backup_form(&mut self) {
        self.form = Some(
            Form::new("Vorherigen Stand öffnen", "preview-previous").field(
                "password",
                "Master-Passphrase dieses Stands",
                "",
                Kind::Password,
            ),
        );
    }

    fn security_settings(&mut self, ui: &mut egui::Ui) {
        design::section_title(ui, "Arbeitsbereich sperren");
        let settings = &self.snapshot["settings"];
        if let Some(minutes) = settings["idleMinutes"].as_u64() {
            ui.label(format!(
                "Die App sperrt nach {minutes} Minuten ohne Eingabe."
            ));
        }
        ui.horizontal_wrapped(|ui| {
            if design::primary(ui, "Sperrzeit ändern").clicked() {
                self.form = Some(
                    Form::from_entity(
                        "Sperrzeit ändern",
                        "save-settings",
                        "settings",
                        json!({"idleMinutes": settings["idleMinutes"]}),
                    )
                    .input(
                        "idleMinutes",
                        "Automatische Sperre nach Minuten (1–60)",
                        Kind::Number,
                    )
                    .args(json!({"backupContext": self.snapshot["context"]["id"]})),
                );
            }
            if secondary_action(ui, "Master-Passphrase ändern").clicked() {
                self.form = Some(
                    Form::new("Master-Passphrase ändern", "change-password")
                        .field("current", "Bisherige Passphrase", "", Kind::Password)
                        .field(
                            "password",
                            "Neue Passphrase (mindestens 12 Zeichen)",
                            "",
                            Kind::Password,
                        ),
                );
            }
        });
        let monitor = &self.status["systemLock"];
        if monitor["supported"] == true
            && (monitor["sessionConnected"] != true || monitor["systemConnected"] != true)
        {
            ui.colored_label(ui.visuals().warn_fg_color, "Betriebssystem-Sperrüberwachung ist nicht vollständig verbunden. Die automatische Inaktivitätssperre bleibt aktiv.");
        } else if monitor["supported"] != true {
            ui.label("Auf diesem System ist die Desktop-Sperrüberwachung noch nicht verfügbar. Die App sperrt nach Inaktivität.");
        }
    }

    fn catalog_access(&mut self, ui: &mut egui::Ui) {
        design::section_title(ui, "Bestandsverwaltung per MCP");
        ui.label("Ein freigegebener KI-Client kann Server, öffentliche Schlüsselzuordnungen und Notizen für diesen Bestand vorschlagen. Jeden Import bestätigst du in einer Vorschau.");
        if ui.button("Bestandsverwaltung per MCP freigeben").clicked() {
            self.grant_catalog();
        }
        if ui.link("Alle KI-Freigaben ansehen").clicked() {
            self.section = Section::AllAi;
        }
    }

    fn about_settings(&mut self, ui: &mut egui::Ui) {
        self.branding.product(ui);
        ui.label(format!(
            "Native Desktop-Ausgabe · Version {}",
            env!("CARGO_PKG_VERSION")
        ));
        ui.add_space(8.0);
        self.update_controls(ui);
    }

    fn publisher_info(&self, ui: &mut egui::Ui) {
        self.branding.publisher(ui);
        ui.add_space(12.0);
        ui.weak("Datenverzeichnis");
        ui.monospace(s(&self.status["workspace"], "directory"));
    }

    fn update_controls(&mut self, ui: &mut egui::Ui) {
        design::section_title(ui, "Updates");
        ui.weak("Stabiler Kanal auf kico-dev.de");
        let checking = self.busy.contains("check-update");
        let downloading = self.busy.contains("download-update");
        if ui
            .add_enabled(
                !checking && !downloading,
                egui::Button::new("Nach Updates suchen"),
            )
            .clicked()
        {
            self.update = None;
            self.update_error = None;
            self.call("check-update", json!({}));
        }
        if checking || downloading {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(if checking {
                    "Update wird gesucht …"
                } else {
                    "Paket wird geladen und geprüft …"
                });
            });
        }
        if let Some(error) = &self.update_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(update) = &self.update {
            if update["available"] == true {
                ui.strong(format!("Version {} verfügbar", s(update, "version")));
                if let Some(notes) = update["notes"].as_str().filter(|s| !s.is_empty()) {
                    ui.label(notes);
                }
                if cfg!(windows) {
                    ui.small("Die App prüft das Paket, installiert das Update und startet neu. Offene Sitzungen werden geschlossen.");
                    let install = ui
                        .add_enabled_ui(!self.foreground_operation_running(), |ui| {
                            design::primary(ui, "Update installieren und neu starten")
                        })
                        .inner;
                    if install
                        .on_disabled_hover_text("Ein anderer Vorgang läuft noch.")
                        .clicked()
                    {
                        self.update_error = None;
                        self.call("install-update", json!({"frontendPid": std::process::id()}));
                    }
                } else {
                    ui.small("Der Download wird vor dem Speichern geprüft. Schließe die App vor der Installation.");
                    if ui
                        .add_enabled(
                            !downloading,
                            egui::Button::new("Update-Paket herunterladen"),
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name(s(update, "fileName"))
                            .save_file()
                    {
                        self.update_error = None;
                        self.call("download-update", json!({"path":path.to_string_lossy()}));
                    }
                }
            } else {
                ui.label(s(update, "message"));
            }
        }
    }
}
