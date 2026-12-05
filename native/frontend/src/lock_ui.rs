use super::*;

impl App {
    pub(super) fn lock_screen(&mut self, ui: &mut egui::Ui) {
        let palette = design::Palette::new(self.dark);
        let top = ((ui.available_height() - 480.0) * 0.38).clamp(0.0, 160.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            let width = (ui.available_width() - 16.0).clamp(1.0, 496.0);
            ui.vertical_centered(|ui| {
                ui.add_space(top);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        self.branding.product(ui);
                        ui.add_space(6.0);
                        let padding = if width < 360.0 { 14 } else { 24 };
                        design::surface(ui)
                            .inner_margin(egui::Margin::symmetric(padding, 20))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if self.bridge.is_none() {
                                    ui.heading("Arbeitsbereich nicht erreichbar");
                                    ui.colored_label(palette.danger, &self.error);
                                    if design::primary(ui, "Erneut verbinden").clicked() {
                                        match Bridge::start(ui.ctx().clone()) {
                                            Ok(bridge) => {
                                                self.bridge = Some(bridge);
                                                self.status = Value::Null;
                                                self.error.clear();
                                                self.call("status", json!({}));
                                            }
                                            Err(error) => self.error = error,
                                        }
                                    }
                                } else if let Some(exists) =
                                    self.status["workspace"]["exists"].as_bool()
                                {
                                    self.passphrase_form(ui, exists);
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label("Arbeitsbereich wird geladen …");
                                    });
                                    if !self.error.is_empty() {
                                        ui.colored_label(ui.visuals().error_fg_color, &self.error);
                                    }
                                }
                            });
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Farbschema").small().color(palette.secondary));
                            self.theme(ui);
                        });
                    },
                );
            });
        });
    }

    fn passphrase_form(&mut self, ui: &mut egui::Ui, exists: bool) {
        let busy = self.busy.contains("unlock");
        let ready = !busy && !self.has_dialog();
        ui.heading(if exists {
            "Arbeitsbereich entsperren"
        } else {
            "Arbeitsbereich einrichten"
        });
        if !exists {
            ui.weak("Mit dieser Passphrase entsperrst du deinen Bestand.");
        }
        ui.add_space(10.0);
        let password = password_input(
            ui,
            "Master-Passphrase",
            (!exists).then_some("12 bis 1.024 Zeichen"),
            &mut self.password,
        );
        let pressed_enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
        let password_enter = password.lost_focus() && pressed_enter;
        if ready && !password_enter && ui.memory(|memory| memory.focused().is_none()) {
            password.request_focus();
        }
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|data| {
            data.insert_temp(egui::Id::unique("test-lock-password-id"), password.id)
        });

        let mut enter = password_enter;
        if !exists {
            ui.add_space(2.0);
            let repeat = password_input(ui, "Passphrase wiederholen", None, &mut self.confirm);
            #[cfg(feature = "ui-test")]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::unique("test-lock-confirmation-id"), repeat.id)
            });
            if password_enter && self.confirm.is_empty() {
                repeat.request_focus();
                enter = false;
            } else {
                enter |= repeat.lost_focus() && pressed_enter;
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.add_space(6.0);
        let unlock = ui
            .add_enabled_ui(ready, |ui| {
                design::primary_sized(
                    ui,
                    if exists {
                        "Entsperren"
                    } else {
                        "Arbeitsbereich anlegen"
                    },
                    egui::vec2(0.0, 36.0),
                )
            })
            .inner;
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("test-lock-form-visible"),
                ui.clip_rect().contains_rect(password.rect)
                    && ui.clip_rect().contains_rect(unlock.rect),
            )
        });
        if ready && (unlock.clicked() || enter) {
            let issue = if exists && self.password.is_empty() {
                Some("Gib deine Master-Passphrase ein.")
            } else if !exists && !(12..=1024).contains(&self.password.chars().count()) {
                Some("Die Master-Passphrase muss 12 bis 1.024 Zeichen enthalten.")
            } else if !exists && self.password != self.confirm {
                Some("Die Passphrasen stimmen nicht überein.")
            } else {
                None
            };
            if let Some(issue) = issue {
                self.error = issue.into();
            } else {
                self.error.clear();
                self.call(
                    "unlock",
                    json!({"password": self.password, "create": !exists}),
                );
                self.password.zeroize();
                self.confirm.zeroize();
            }
        }
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if exists {
                    "Bestand wird entschlüsselt …"
                } else {
                    "Bestand wird angelegt …"
                });
            });
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_enabled_ui(ready, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .link("Sicherung wiederherstellen")
                    .on_hover_text("Einen gesicherten Bestand auf diesem Gerät öffnen.")
                    .clicked()
                {
                    self.file_form(
                        "Sicherung öffnen",
                        "preview-backup",
                        false,
                        "itbackup",
                        json!({}),
                    );
                }
                if exists && ui.link("Vorherigen Stand prüfen").clicked() {
                    self.previous_backup_form();
                }
            });
        });
    }
}

fn password_input(
    ui: &mut egui::Ui,
    label: &str,
    hint: Option<&str>,
    value: &mut String,
) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let caption = ui
            .horizontal_wrapped(|ui| {
                let caption = ui.label(label);
                if let Some(hint) = hint {
                    ui.label(RichText::new(hint).small().weak());
                }
                caption
            })
            .inner;
        let response = ui
            .add(
                egui::TextEdit::singleline(value)
                    .id(egui::Id::unique(("workspace-passphrase", label)))
                    .password(true)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(caption.id);
        if let Some(hint) = hint {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_description(hint));
        }
        response
    })
    .inner
}
