use super::{App, Form, Kind, Section, egui, json, search::Query};
use serde_json::Value;

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
enum Status {
    #[default]
    All,
    Open,
    Due,
    Done,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::All => "Alle Termine",
            Self::Open => "Offene Termine",
            Self::Due => "Bis heute fällig",
            Self::Done => "Erledigte Termine",
        }
    }
}

#[derive(Default)]
pub(super) struct AgendaFilter {
    query: String,
    status: Status,
}

impl AgendaFilter {
    fn active(&self) -> bool {
        !self.query.is_empty() || self.status != Status::All
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Aufgabe, Server oder Verantwortliche suchen …")
                .desired_width(f32::INFINITY),
        )
        .accessible_name("Termine durchsuchen");
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("maintenance-status")
                .selected_text(self.status.label())
                .show_ui(ui, |ui| {
                    for status in [Status::All, Status::Open, Status::Due, Status::Done] {
                        ui.selectable_value(&mut self.status, status, status.label());
                    }
                })
                .response
                .accessible_name(format!("Terminstatus, {}", self.status.label()));
            if self.active() && ui.button("Filter zurücksetzen").clicked() {
                *self = Self::default();
            }
        });
    }
}

pub(super) fn reminder_order(a: &Value, b: &Value) -> std::cmp::Ordering {
    (a["done"] == true, a["due"].as_str(), a["title"].as_str()).cmp(&(
        b["done"] == true,
        b["due"].as_str(),
        b["title"].as_str(),
    ))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn kind(reminder: &Value) -> &'static str {
    match reminder["kind"].as_str() {
        Some("access") => "Zugänge prüfen",
        Some("rotation") => "Schlüsselrotation",
        _ => "Wartung",
    }
}

pub(super) fn display_date(date: &str) -> String {
    if let Some((year, rest)) = date.split_once('-')
        && let Some((month, day)) = rest.split_once('-')
    {
        format!("{day}.{month}.{year}")
    } else {
        date.to_owned()
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum DueGroup {
    Open,
    Overdue,
    Today,
    Upcoming,
    Done,
}

impl DueGroup {
    pub(super) fn of(reminder: &Value, today: &str) -> Self {
        let due = text(reminder, "due");
        if reminder["done"] == true {
            return Self::Done;
        }
        if today.is_empty() || due.is_empty() {
            return Self::Open;
        }
        match due.cmp(today) {
            std::cmp::Ordering::Less => Self::Overdue,
            std::cmp::Ordering::Equal => Self::Today,
            std::cmp::Ordering::Greater => Self::Upcoming,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Open => "Offen",
            Self::Overdue => "Überfällig",
            Self::Today => "Heute",
            Self::Upcoming => "Demnächst",
            Self::Done => "Erledigt",
        }
    }

    fn matches(self, status: Status) -> bool {
        match status {
            Status::All => true,
            Status::Open => self != Self::Done,
            Status::Due => matches!(self, Self::Overdue | Self::Today),
            Status::Done => self == Self::Done,
        }
    }
}

struct Entry<'a> {
    server: &'a Value,
    reminder: &'a Value,
    group: DueGroup,
}

fn collect_entries<'a>(
    servers: &'a [Value],
    global: bool,
    filter: &AgendaFilter,
    today: &str,
) -> Vec<Entry<'a>> {
    let mut entries = Vec::new();
    let query = Query::new(&filter.query);
    for server in servers.iter().filter(|s| !global || s["archived"] != true) {
        for reminder in server["reminders"].as_array().into_iter().flatten() {
            let group = DueGroup::of(reminder, today);
            if !group.matches(filter.status) {
                continue;
            }
            if !filter.query.is_empty() {
                let due = text(reminder, "due");
                let haystack = [
                    text(server, "name"),
                    text(reminder, "title"),
                    text(reminder, "owner"),
                    kind(reminder),
                    due,
                    &display_date(due),
                ]
                .join(" ");
                if !query.matches(&haystack) {
                    continue;
                }
            }
            entries.push(Entry {
                server,
                reminder,
                group,
            });
        }
    }
    entries.sort_by(|a, b| {
        reminder_order(a.reminder, b.reminder)
            .then_with(|| text(a.server, "name").cmp(text(b.server, "name")))
    });
    entries
}

enum Action {
    OpenServer(String),
    Complete(Value),
    Edit(Value, String),
    Delete(Value, String),
}

impl Entry<'_> {
    fn show(&self, ui: &mut egui::Ui, global: bool, editable: bool) -> Option<Action> {
        let r = self.reminder;
        let server_id = text(self.server, "id");
        let mut action = None;
        ui.push_id((server_id, text(r, "id")), |ui| {
            ui.separator();
            ui.strong(text(r, "title"));
            ui.horizontal_wrapped(|ui| {
                ui.label(display_date(text(r, "due")));
                ui.label(kind(r));
                if global && ui.link(text(self.server, "name")).clicked() {
                    action = Some(Action::OpenServer(server_id.to_owned()));
                }
                let owner = text(r, "owner");
                if !owner.is_empty() {
                    ui.weak(format!("Verantwortlich: {owner}"));
                }
                match r["repeatDays"].as_u64().unwrap_or_default() {
                    0 => {}
                    1 => {
                        ui.weak("Täglich");
                    }
                    days => {
                        ui.weak(format!("Alle {days} Tage"));
                    }
                }
            });
            ui.add_enabled_ui(editable, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let args = || json!({"serverId":server_id,"id":r["id"]});
                    if self.group != DueGroup::Done && ui.small_button("Erledigen").clicked() {
                        action = Some(Action::Complete(args()));
                    }
                    ui.menu_button("Weitere Aktionen", |ui| {
                        if ui.button("Bearbeiten").clicked() {
                            action = Some(Action::Edit(r.clone(), server_id.to_owned()));
                            ui.close();
                        }
                        if ui.button("Löschen").clicked() {
                            action = Some(Action::Delete(args(), text(r, "title").to_owned()));
                            ui.close();
                        }
                    });
                })
            });
        });
        action
    }
}

impl App {
    fn reminder_form(&mut self, r: Value, id: String) {
        let f = Form::from_entity("Termin speichern", "save-reminder", "reminder", r)
            .input("title", "Aufgabe", Kind::Text)
            .input(
                "kind",
                "Art",
                Kind::Choice(
                    [
                        ("maintenance", "Wartung"),
                        ("access", "Zugänge prüfen"),
                        ("rotation", "Schlüsselrotation"),
                    ]
                    .map(|(a, b)| (a.into(), b.into()))
                    .into(),
                ),
            )
            .input("due", "Fällig am (JJJJ-MM-TT)", Kind::Text)
            .input("owner", "Verantwortlich", Kind::Text)
            .input(
                "repeatDays",
                "Wiederholung in Tagen, 0 = einmalig",
                Kind::Number,
            );
        self.form = Some(f.args(json!({"serverId":id})));
    }

    pub(super) fn reminders(&mut self, ui: &mut egui::Ui, server: Value) {
        let global = server.is_null();
        let editable = self.can_edit();
        ui.horizontal_wrapped(|ui| {
            ui.heading(if global {
                "Alle Termine"
            } else {
                "Wartung und Prüfungen"
            });
            if !global {
                if ui
                    .add_enabled(editable, egui::Button::new("Termin hinzufügen"))
                    .clicked()
                {
                    self.reminder_form(
                        json!({"kind":"maintenance","repeatDays":0}),
                        text(&server, "id").to_owned(),
                    );
                }
                if ui.link("Alle Termine").clicked() {
                    self.section = Section::AllMaintenance;
                }
            }
        });
        let local_filter = AgendaFilter::default();
        let (servers, filter) = if global {
            self.maintenance_filter.controls(ui);
            (
                self.snapshot["servers"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                &self.maintenance_filter,
            )
        } else {
            (std::slice::from_ref(&server), &local_filter)
        };
        let entries = collect_entries(servers, global, filter, text(&self.status, "today"));
        if entries.is_empty() {
            ui.label(if filter.active() {
                "Keine Termine für diese Auswahl."
            } else if global {
                "Für die aktiven Server sind keine Termine eingetragen."
            } else {
                "Für diesen Server sind keine Termine eingetragen."
            });
            return;
        }
        let mut previous = None;
        let mut action = None;
        for entry in entries {
            if previous != Some(entry.group) {
                ui.add_space(10.0);
                ui.strong(entry.group.label());
                previous = Some(entry.group);
            }
            if let Some(selected) = entry.show(ui, global, editable) {
                action = Some(selected);
            }
        }
        match action {
            Some(Action::OpenServer(id)) => {
                self.selected = id;
                self.section = Section::Maintenance;
            }
            Some(Action::Complete(args)) => self.call("complete-reminder", args),
            Some(Action::Edit(r, id)) => self.reminder_form(r, id),
            Some(Action::Delete(args, title)) => {
                self.form = Some(
                    Form::new("Termin löschen", "delete-reminder")
                        .confirm(&format!("Termin „{title}“ löschen."))
                        .args(args),
                );
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_filter_changes_at_local_midnight_and_never_includes_completed_or_archived_work() {
        let servers = [
            json!({"name":"Aktiv","reminders":[
                {"title":"Später","due":"2027-01-01"},
                {"title":"Heute","due":"2026-12-31"},
                {"title":"Vergessen","due":"2026-12-30"},
                {"title":"Fertig","due":"2026-12-28","done":true}
            ]}),
            json!({"archived":true,"reminders":[{"title":"Archiv","due":"2026-12-01"}]}),
        ];
        let filter = AgendaFilter {
            status: Status::Due,
            ..Default::default()
        };
        let titles = |day| {
            collect_entries(&servers, true, &filter, day)
                .into_iter()
                .map(|e| text(e.reminder, "title"))
                .collect::<Vec<_>>()
        };
        assert_eq!(titles("2026-12-31"), ["Vergessen", "Heute"]);
        assert_eq!(titles("2027-01-01"), ["Vergessen", "Heute", "Später"]);
        assert!(titles("").is_empty());
        assert_eq!(
            collect_entries(&servers[1..], false, &filter, "2026-12-31").len(),
            1
        );
    }

    #[test]
    fn agenda_search_combines_server_owner_kind_and_displayed_date_with_status() {
        let servers = [json!({"name":"Datenbank","reminders":[
            {"title":"Rollentausch","owner":"Jörg","kind":"rotation","due":"2026-12-01","done":true},
            {"title":"Konten","owner":"Jörg","kind":"access","due":"2026-12-01"}
        ]})];
        let mut filter = AgendaFilter {
            status: Status::Done,
            query: "bank joerg SCHLUESSEL 01.12.2026".into(),
        };
        let matches = collect_entries(&servers, true, &filter, "2026-12-01");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].reminder["title"], "Rollentausch");
        filter.status = Status::Open;
        assert!(collect_entries(&servers, true, &filter, "2026-12-01").is_empty());
    }
}
