//! Bounded comparison pages retain decisions; full values remain readable in chunks.
use super::*;
use std::collections::VecDeque;
use team_ui::{button, collection_label, field_label};

pub(super) struct Detail {
    kind: String,
    key: String,
    side: String,
    title: String,
    pub data: Value,
    previous: Vec<u64>,
    pub requested: Option<u64>,
}
impl App {
    #[cfg(feature = "ui-test")]
    pub(super) fn comparison_value_fixture(&mut self) {
        self.teams.detail = Some(Detail {
            kind: "conflict".into(),
            key: "/servers/visual/notes/n/text".into(),
            side: "mine".into(),
            title: "Betriebsdokumentation · Produktionsserver Berlin".into(),
            data: json!({"offset":0,"nextOffset":8192,"totalLength":16000,"text":"Betriebsdokumentation mit Unicode: Grüße € 漢字 🔑.\nWartungsfenster abstimmen und Änderungen im gemeinsamen Bestand prüfen.\n\n".repeat(40)}),
            previous: Vec::new(),
            requested: None,
        });
    }
    pub(super) fn comparison_navigation(
        &mut self,
        ui: &mut egui::Ui,
        value: &Value,
        conflicts: bool,
    ) {
        let (offset_key, total_key, list_key, page_size, label) = if conflicts {
            (
                "conflictOffset",
                "conflictsTotal",
                "conflicts",
                16,
                "Widersprüche",
            )
        } else {
            (
                "entryOffset",
                "entriesTotal",
                "entries",
                24,
                "Geänderte Einträge",
            )
        };
        let shown = value[list_key]
            .as_array()
            .map_or(0, |rows| rows.len() as u64);
        let total = value[total_key].as_u64().unwrap_or(shown);
        if total <= page_size {
            return;
        }
        let offset = value[offset_key].as_u64().unwrap_or(0);
        let mut target = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{label}: {}–{} von {total}",
                offset + 1,
                offset + shown
            ));
            ui.add_enabled_ui(!self.busy.contains("team-comparison-page"), |ui| {
                if ui
                    .add_enabled_ui(offset > 0, |ui| {
                        button(ui, &format!("{list_key}-previous"), "Vorige Seite")
                    })
                    .inner
                    .clicked()
                {
                    target = Some(offset.saturating_sub(page_size));
                }
                if ui
                    .add_enabled_ui(offset + shown < total, |ui| {
                        button(ui, &format!("{list_key}-next"), "Weitere Seite")
                    })
                    .inner
                    .clicked()
                {
                    target = Some(offset + shown);
                }
            });
        });
        if let Some(target) = target {
            let mut args = json!({"comparisonId":value["comparisonId"],"entryOffset":value["entryOffset"].as_u64().unwrap_or(0),"conflictOffset":value["conflictOffset"].as_u64().unwrap_or(0)});
            args[offset_key] = json!(target);
            self.call("team-comparison-page", args);
        }
    }
    pub(super) fn open_comparison_value(&mut self, kind: &str, row: &Value, side: &str) {
        self.teams.detail = Some(Detail {
            kind: kind.into(),
            key: s(row, "key"),
            side: side.into(),
            title: format!(
                "{} · {}{}",
                collection_label(&s(row, "collection")),
                s(row, "title"),
                if s(row, "field").is_empty() {
                    String::new()
                } else {
                    format!(" · {}", field_label(&s(row, "field")))
                }
            ),
            data: Value::Null,
            previous: Vec::new(),
            requested: None,
        });
        self.load_comparison_value(0);
    }
    fn load_comparison_value(&mut self, offset: u64) {
        let Some(detail) = self.teams.detail.as_mut() else {
            return;
        };
        detail.requested = Some(offset);
        let id = self
            .teams
            .comparison
            .as_ref()
            .map(|v| v["comparisonId"].clone())
            .unwrap_or_default();
        let args = json!({"comparisonId":id,"kind":detail.kind,"key":detail.key,"side":detail.side,"offset":offset});
        self.call("team-comparison-value", args);
    }
    pub(super) fn receive_comparison_value(&mut self, value: Value) {
        if !self
            .teams
            .comparison
            .as_ref()
            .is_some_and(|v| v["comparisonId"] == value["comparisonId"])
        {
            return;
        }
        if let Some(detail) = &mut self.teams.detail {
            let data = &value["value"];
            if data["kind"] == detail.kind
                && data["key"] == detail.key
                && data["side"] == detail.side
                && data["offset"].as_u64() == detail.requested
            {
                detail.data = data.clone();
                detail.requested = None;
            }
        }
    }
    pub(super) fn comparison_busy_or_detail(&mut self, ui: &mut egui::Ui) -> bool {
        if self.teams.submission.is_some() || self.busy.contains("team-resolve") {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Geprüfte Auswahl wird übernommen …");
            });
            if self.teams.submission.is_some() && ui.button("Abbrechen").clicked() {
                self.teams.submission = None;
            }
            return true;
        }
        let Some(detail) = &self.teams.detail else {
            return false;
        };
        let busy = detail.requested.is_some();
        let title = detail.title.clone();
        let side = detail.side.clone();
        let data = detail.data.clone();
        let has_previous = !detail.previous.is_empty();
        let page = detail.previous.len() + 1;
        let mut back = false;
        let mut previous = false;
        let mut next = false;
        let mut copy = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Vollständiger Vergleichswert");
            let link = ui.add_enabled(!busy, egui::Link::new("Zurück zum Vergleich"));
            team_ui::track(ui, "comparison-value-back", &link);
            back = link.clicked();
        });
        ui.label(title);
        ui.horizontal_wrapped(|ui| {
            ui.strong(match side.as_str() {
                "before" => "Vorher",
                "mine" => "Mein Entwurf",
                _ => "Gemeinsamer Stand",
            });
            ui.weak(format!("Abschnitt {page}"));
        });
        if busy {
            ui.spinner();
        } else {
            let mut text = data["text"].as_str().unwrap_or_default();
            let height =
                (ui.clip_rect().bottom() - ui.next_widget_position().y - 66.0).clamp(72.0, 520.0);
            egui::ScrollArea::vertical()
                .id_salt(("comparison-value-text", &detail.key, &side, page))
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .desired_rows(4),
                    );
                });
        }
        design::dialog_footer(ui, |ui| {
            next = ui
                .add_enabled_ui(
                    !busy && data["nextOffset"].as_u64() < data["totalLength"].as_u64(),
                    |ui| button(ui, "comparison-value-next", "Nächster Abschnitt"),
                )
                .inner
                .clicked();
            previous = ui
                .add_enabled(
                    !busy && has_previous,
                    egui::Button::new("Voriger Abschnitt"),
                )
                .clicked();
            copy = ui
                .add_enabled(
                    !busy && !data.is_null(),
                    egui::Button::new("Abschnitt kopieren").frame_when_inactive(false),
                )
                .clicked();
        });
        if back {
            self.teams.detail = None;
        } else if previous {
            let offset = self.teams.detail.as_mut().unwrap().previous.pop().unwrap();
            self.load_comparison_value(offset);
        } else if next {
            self.teams
                .detail
                .as_mut()
                .unwrap()
                .previous
                .push(data["offset"].as_u64().unwrap_or(0));
            self.load_comparison_value(data["nextOffset"].as_u64().unwrap());
        } else if copy {
            self.copy_text(s(&data, "text"), false);
        }
        true
    }
    pub(super) fn submit_comparison(&mut self, value: &Value) {
        // A cancelled upload may still have one reply in flight. Wait for it before
        // starting another queue so it cannot advance the new submission.
        if self.busy.contains("team-comparison-choices") {
            return;
        }
        if value["comparisonId"].is_null() {
            self.call("team-resolve",json!({"pendingId":value["pendingId"],"remoteRevision":value["currentRevision"],"choices":self.teams.choices,"confirmed":true}));
            return;
        }
        let pairs = self.teams.choices.iter().collect::<Vec<_>>();
        let batches: VecDeque<Value> = pairs
            .chunks(100)
            .map(|chunk| {
                let choices = chunk
                    .iter()
                    .map(|(k, v)| ((*k).clone(), (*v).clone()))
                    .collect::<std::collections::BTreeMap<_, _>>();
                json!({"comparisonId":value["comparisonId"],"choices":choices})
            })
            .collect();
        self.teams.submission = Some(batches);
        self.advance_comparison_submit();
    }
    pub(super) fn advance_comparison_submit(&mut self) {
        let Some(queue) = &mut self.teams.submission else {
            return;
        };
        if let Some(args) = queue.pop_front() {
            self.call("team-comparison-choices", args);
        } else {
            self.teams.submission = None;
            if let Some(value) = &self.teams.comparison {
                self.call(
                    "team-resolve",
                    json!({"comparisonId":value["comparisonId"],"confirmed":true}),
                );
            }
        }
    }
}
