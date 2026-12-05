//! Short review and result dialogs share a title, a bounded reading area and an action row.
use super::*;

fn reading_area(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(6)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

fn read_only_text(ui: &mut egui::Ui, label: &str, mut text: &str) {
    ui.add(
        egui::TextEdit::multiline(&mut text)
            .font(egui::TextStyle::Monospace)
            .frame(egui::Frame::NONE)
            .desired_rows(1)
            .desired_width(f32::INFINITY),
    )
    .accessible_name(label);
}

fn escape(ui: &egui::Ui) -> bool {
    ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

impl App {
    pub(super) fn host_key_dialog(&mut self, ctx: &egui::Context, scan: &Value) {
        let close = design::modal(ctx, "hostscan").show(ctx, |ui| {
            ui.set_width(design::dialog_width(ctx, 590.0));
            design::dialog_header(ui, "Hostschlüssel unabhängig prüfen");
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 210.0).clamp(48.0, 360.0))
                .show(ui, |ui| {
                    ui.label(s(scan, "notice"));
                    reading_area(ui, |ui| {
                        ui.label(RichText::new("Server").small().weak());
                        ui.monospace(format!("{}:{}", s(scan, "host"), scan["port"]));
                        ui.add_space(4.0);
                        ui.label(RichText::new("Fingerprint").small().weak());
                        ui.add(
                            egui::Label::new(RichText::new(s(scan, "fingerprint")).monospace())
                                .wrap()
                                .selectable(true),
                        );
                    });
                });
            let done = design::dialog_footer(ui, |ui| {
                let confirm = ui.button("Fingerprint stimmt mit unabhängigem Zugang überein");
                let cancel = ui.add(egui::Button::new("Abbrechen").frame_when_inactive(false));
                if confirm.clicked() {
                    self.call("host-confirm", json!({
                        "scanId":scan["scanId"], "fingerprint":scan["fingerprint"], "confirmed":true
                    }));
                }
                confirm.clicked() || cancel.clicked()
            });
            done || escape(ui)
        });
        if close.inner {
            self.scan = None;
        }
    }

    pub(super) fn secret_dialog(&mut self, ctx: &egui::Context) {
        let close = design::modal(ctx, "secret").show(ctx, |ui| {
            ui.set_width(design::dialog_width(ctx, 480.0));
            design::dialog_header(ui, "Geheimer Wert");
            ui.label("Wird nach 15 Sekunden oder beim Schließen ausgeblendet.");
            reading_area(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 260.0).clamp(40.0, 220.0))
                    .show(ui, |ui| read_only_text(ui, "Geheimer Wert", &self.secret));
            });
            ui.label(
                RichText::new("Ein Verlauf deiner System-Zwischenablage kann Kopien behalten.")
                    .small()
                    .weak(),
            );
            let done = design::dialog_footer(ui, |ui| {
                let copy = ui.button("Für 30 Sekunden kopieren");
                team_ui::track(ui, "secret-copy", &copy);
                if copy.clicked() {
                    self.copy_text(self.secret.clone(), true);
                }
                let close = ui.add(egui::Button::new("Schließen").frame_when_inactive(false));
                team_ui::track(ui, "secret-close", &close);
                close.clicked()
            });
            done || escape(ui)
        });
        if close.inner {
            self.secret.zeroize();
        }
    }

    pub(super) fn approval_dialog(&mut self, ctx: &egui::Context, request: &Value) {
        let catalog = request["kind"] == "catalog";
        design::modal(ctx, "approval").show(ctx, |ui| {
            ui.set_width(design::dialog_width(ctx, 640.0));
            design::dialog_header(ui, if catalog {
                "KI möchte den Bestand aktualisieren"
            } else {
                "KI möchte einen Befehl ausführen"
            });
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 210.0).clamp(48.0, 390.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(s(request, "label"));
                        ui.separator();
                        ui.label(self.grant_target(request));
                        ui.separator();
                        ui.weak(format!("Noch {}", remaining_time(request)));
                    });
                    ui.label(if catalog {
                        "Prüfe alle Ergänzungen und Änderungen (vorher / nachher). Es werden nur die angezeigten Katalogdaten lokal gespeichert. Die Bestätigung gilt genau einmal."
                    } else {
                        "Prüfe den vollständigen Befehl und mögliche Auswirkungen. Die Freigabe gilt genau einmal."
                    });
                    reading_area(ui, |ui| {
                        let label = if catalog { "Vorgesehene Änderungen" } else { "Angeforderter Befehl" };
                        ui.label(RichText::new(label).small().weak());
                        read_only_text(ui, label, request["command"].as_str().unwrap_or_default());
                    });
                });
            design::dialog_footer(ui, |ui| {
                if ui.button("Ablehnen").clicked() {
                    self.call("approve", json!({"id":request["id"], "allow":false}));
                }
                let approve = if catalog { "Diese Änderungen einmal übernehmen" } else { "Diesen Befehl einmal erlauben" };
                if ui.button(approve).clicked() {
                    self.call("approve", json!({"id":request["id"], "allow":true}));
                }
            });
        });
    }
}

pub(super) fn output(ctx: &egui::Context, title: &str, text: &str) -> bool {
    design::modal(ctx, "output")
        .show(ctx, |ui| {
            ui.set_width(design::dialog_width(ctx, 620.0));
            design::dialog_header(ui, title);
            reading_area(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("result-text", title))
                    .max_height((ctx.content_rect().height() - 190.0).clamp(48.0, 430.0))
                    .show(ui, |ui| read_only_text(ui, title, text));
            });
            design::dialog_footer(ui, |ui| ui.button("Schließen").clicked()) || escape(ui)
        })
        .inner
}
