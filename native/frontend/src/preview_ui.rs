use super::*;

fn counted(count: u64, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

pub(super) fn show(
    ctx: &egui::Context,
    kind: &str,
    value: &Value,
    actions: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    let restore = kind != "preview-import";
    let response = design::modal(ctx, "preview").show(ctx, |ui| {
        ui.set_width(design::dialog_width(ctx, if restore { 640.0 } else { 744.0 }));
        design::dialog_header(ui, match kind {
            "preview-previous" => "Vorherigen Gerätestand prüfen",
            "preview-backup" => "Sicherung prüfen",
            _ => "Serverpaket prüfen",
        });

        let servers = value["servers"].as_array().map(Vec::as_slice).unwrap_or_default();
        let body = egui::ScrollArea::vertical()
            .id_salt(("preview-contents", value["id"].as_str()))
            .max_height((ctx.content_rect().height() - 230.0).clamp(48.0, 480.0))
            .auto_shrink([false, true]);
        body.show(ui, |ui| {
            let count = |key: &str| value[key].as_u64().unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} Schlüssel ({} privat)", count("keys"), count("privateKeys")));
                ui.weak("·");
                ui.label(counted(count("credentials"), "Zugang", "Zugänge"));
                ui.weak("·");
                ui.label(counted(count("notes"), "Notiz", "Notizen"));
                ui.weak("·");
                ui.label(counted(count("attachments"), "Anhang", "Anhänge"));
            });
            let impact = &value["restoreImpact"];
            let matches = value["replaceImpact"].as_array().map_or(0, Vec::len);
            if restore || matches > 0 {
                egui::Frame::new()
                    .fill(ui.visuals().faint_bg_color).corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if restore {
                            ui.strong("Auswirkungen auf dieses Gerät");
                            if kind == "preview-previous" {
                                let profiles = impact["profiles"].as_array().map_or(0, Vec::len);
                                ui.label(format!("Die gesicherten Einstellungen und Teamprofile ({profiles}) werden wiederhergestellt."));
                            } else {
                                ui.label("Die Sicherung ersetzt den lokalen Bestand, entfernt die Teamprofile auf diesem Gerät und schaltet die automatische Sicherung aus.");
                            }
                            if impact["targetKnown"] == true {
                                let access = counted(impact["removedCredentials"].as_u64().unwrap_or_default(), "Zugang", "Zugänge");
                                ui.label(format!("{} Server und {access} entfallen.", impact["removedServers"]));
                            } else {
                                ui.label("Der Zielbestand ist gesperrt. Zum Vergleichen den Tresor entsperren und die Vorschau erneut öffnen.");
                            }
                        } else {
                            ui.strong(format!("{matches} Server bereits im Bestand"));
                            for item in value["replaceImpact"].as_array().into_iter().flatten() {
                                ui.label(s(item, "name"));
                            }
                        }
                    });
            }

            if let Some(profiles) = impact["profiles"].as_array().filter(|v| !v.is_empty()) {
                ui.strong("Teamprofile im gesicherten Stand");
                for profile in profiles {
                    ui.label(s(profile, "name"));
                    if !s(profile, "pending").is_empty() {
                        ui.weak("Offener Teamvorgang wird wiederhergestellt.");
                    }
                    if profile["cacheMissing"] == true {
                        ui.label("Offline-Kopie fehlt. Nach dem Wiederherstellen mit dem Teamdienst verbinden.");
                    }
                }
            }
            for (key, reason) in [("removedProfiles", "Entfallende Teamprofile"), ("replacedDrafts", "Entfallende offene Teamvorgänge")] {
                if let Some(names) = impact[key].as_array().filter(|v| !v.is_empty()) {
                    ui.strong(reason);
                    for name in names.iter().filter_map(Value::as_str) { ui.label(name); }
                }
            }
            ui.add_space(2.0);
            ui.strong(format!("Enthaltene Server ({})", servers.len()));
            for server in servers { ui.label(s(server, "name")); }
        });

        let mut close_preview = false;
        design::dialog_footer(ui, |ui| {
            close_preview = actions(ui);
            let close = ui.button("Schließen");
            #[cfg(feature = "ui-test")]
            {
                let visible = ctx.content_rect().contains_rect(close.rect);
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique("test-preview-visible"), visible));
            }
            #[cfg(test)]
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("test-preview-close"), close.rect));
            close_preview |= close.clicked();
        });
        close_preview
    });
    response.inner || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_and_import_actions_fit_small_window_with_forty_five_servers() {
        let ctx = egui::Context::default();
        let servers = (1..=45)
            .map(|i| json!({"name":format!("REVIEW-{i:02}")}))
            .collect::<Vec<_>>();
        let contents = json!({"servers":servers, "keys":0, "privateKeys":0, "notes":0, "credentials":0, "attachments":0});
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 620.0));
        for kind in ["preview-previous", "preview-backup", "preview-import"] {
            let mut visible = false;
            for _ in 0..3 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        let mut actions = vec![];
                        show(ui.ctx(), kind, &contents, |ui| {
                            if kind == "preview-import" {
                                for label in [
                                    "Als neue Einträge importieren",
                                    "Vorhandene überspringen",
                                    "Ersetzen vorbereiten",
                                ] {
                                    actions.push(ui.button(label).rect);
                                }
                            } else {
                                actions.push(ui.button("Wiederherstellung vorbereiten").rect);
                            }
                            false
                        });
                        actions.push(ctx.data(|d| {
                            d.get_temp::<egui::Rect>(egui::Id::unique("test-preview-close"))
                                .unwrap()
                        }));
                        visible = actions.iter().all(|rect| screen.contains_rect(*rect));
                    },
                );
                output.textures_delta.clear();
            }
            assert!(visible, "Nicht erreichbare Aktionen für {kind}");
        }
    }
}
