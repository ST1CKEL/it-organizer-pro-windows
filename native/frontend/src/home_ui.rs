use super::{App, RichText, Section, Value, design, egui, maintenance, navigation};

const QUICK_SERVERS: usize = 5;
const UPCOMING: usize = 3;

/// Positions refer to the current snapshot. Rebuild only when the snapshot changes.
pub(super) struct HomeIndex {
    active: usize,
    servers: Vec<usize>,
    reminders: Vec<(usize, usize)>,
}

impl HomeIndex {
    fn new(servers: &[Value]) -> Self {
        let mut quick = Vec::new();
        let mut reminders = Vec::new();
        for (i, server) in servers
            .iter()
            .enumerate()
            .filter(|(_, s)| s["archived"] != true)
        {
            quick.push(i);
            if let Some(items) = server["reminders"].as_array() {
                reminders.extend(
                    items
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r["done"] != true)
                        .map(|(j, _)| (i, j)),
                );
            }
        }
        let active = quick.len();
        quick.sort_by(|&a, &b| {
            let (a, b) = (&servers[a], &servers[b]);
            (b["favorite"] == true)
                .cmp(&(a["favorite"] == true))
                .then_with(|| navigation::natural_cmp(text(a, "name"), text(b, "name")))
                .then_with(|| text(a, "host").cmp(text(b, "host")))
        });
        reminders.sort_by(|&(a, i), &(b, j)| {
            let first = &servers[a]["reminders"][i];
            let second = &servers[b]["reminders"][j];
            text(first, "due")
                .is_empty()
                .cmp(&text(second, "due").is_empty())
                .then_with(|| maintenance::reminder_order(first, second))
                .then_with(|| text(&servers[a], "name").cmp(text(&servers[b], "name")))
        });
        quick.truncate(QUICK_SERVERS);
        reminders.truncate(UPCOMING);
        Self {
            active,
            servers: quick,
            reminders,
        }
    }
}

fn text<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field].as_str().unwrap_or_default()
}

enum Action {
    Search,
    Add,
    Server(usize, Section),
    Agenda,
}

impl App {
    pub(super) fn show_home(&mut self) {
        self.section = Section::Home;
        self.selected.clear();
    }

    pub(super) fn home(&mut self, ui: &mut egui::Ui) {
        let servers = self.snapshot["servers"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let editable = self.can_edit();
        let index = self
            .home_index
            .get_or_insert_with(|| HomeIndex::new(servers));
        let mut action = None;
        let p = design::Palette::new(ui.visuals().dark_mode);
        ui.set_max_width(ui.available_width().min(1120.0));
        ui.horizontal_wrapped(|ui| {
            let (_, tile) = ui.allocate_space(egui::vec2(44.0, 44.0));
            ui.painter().rect_filled(tile, 9.0, p.selected);
            design::home_glyph(
                ui.painter(),
                egui::Rect::from_center_size(tile.center(), egui::Vec2::splat(21.0)),
                p.accent,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.heading("Startseite");
                if index.active > 0 {
                    let label = if index.active == 1 {
                        "1 aktiver Server".into()
                    } else {
                        format!("{} aktive Server", index.active)
                    };
                    ui.label(RichText::new(label).small().color(p.secondary));
                }
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(10.0);
        if index.active == 0 {
            ui.set_max_width(ui.available_width().min(600.0));
            self.empty_server_view(ui);
            return;
        }
        if ui.available_width() >= 740.0 {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                ui.columns(2, |cols| {
                    cols[0].spacing_mut().item_spacing.x = 8.0;
                    cols[1].spacing_mut().item_spacing.x = 8.0;
                    quick_servers(&mut cols[0], index, servers, editable, &mut action);
                    agenda(
                        &mut cols[1],
                        index,
                        servers,
                        text(&self.status, "today"),
                        &mut action,
                    );
                });
            });
        } else {
            quick_servers(ui, index, servers, editable, &mut action);
            ui.add_space(16.0);
            agenda(ui, index, servers, text(&self.status, "today"), &mut action);
        }
        match action {
            Some(Action::Search) => {
                self.reset_server_filters();
                self.sidebar_open = true;
                self.search.focus_requested = true;
            }
            Some(Action::Add) => self.add_server(),
            Some(Action::Server(i, section)) => {
                let id = text(&servers[i], "id").to_owned();
                self.open_directory_server(id, false, section);
            }
            Some(Action::Agenda) => {
                self.maintenance_filter = Default::default();
                self.section = Section::AllMaintenance;
            }
            None => {}
        }
    }
}

fn quick_servers(
    ui: &mut egui::Ui,
    index: &HomeIndex,
    servers: &[Value],
    editable: bool,
    action: &mut Option<Action>,
) {
    design::section_title(ui, "Server im Schnellzugriff");
    design::surface(ui).inner_margin(4).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        for (n, &i) in index.servers.iter().enumerate() {
            let server = &servers[i];
            let name = text(server, "name");
            let host = text(server, "host");
            let favorite = server["favorite"] == true;
            if n > 0 {
                ui.separator();
            }
            let row = ui
                .push_id(text(server, "id"), |ui| {
                    navigation::server_row(
                        ui,
                        name,
                        host,
                        favorite,
                        48.0,
                        navigation::RowLayout::Shortcut,
                    )
                })
                .inner;
            if row.clicked() {
                *action = Some(Action::Server(i, Section::Overview));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if design::primary(ui, "Server suchen").clicked() {
            *action = Some(Action::Search);
        }
        if editable && ui.button("Server hinzufügen").clicked() {
            *action = Some(Action::Add);
        }
    });
}

fn agenda(
    ui: &mut egui::Ui,
    index: &HomeIndex,
    servers: &[Value],
    today: &str,
    action: &mut Option<Action>,
) {
    design::section_title(ui, "Nächste Termine");
    let p = design::Palette::new(ui.visuals().dark_mode);
    if index.reminders.is_empty() {
        ui.weak("Keine offenen Termine.");
    }
    for (n, &(i, j)) in index.reminders.iter().enumerate() {
        let server = &servers[i];
        let reminder = &server["reminders"][j];
        let due = text(reminder, "due");
        let date = maintenance::display_date(due);
        let group = maintenance::DueGroup::of(reminder, today);
        let caption = match group {
            maintenance::DueGroup::Overdue => format!("Überfällig seit {date}"),
            maintenance::DueGroup::Today => format!("Heute, {date}"),
            _ if date.is_empty() => "Ohne Datum".to_owned(),
            _ => date,
        };
        if n > 0 {
            ui.separator();
        }
        ui.push_id((text(server, "id"), text(reminder, "id")), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(caption).small().color(
                if group == maintenance::DueGroup::Overdue {
                    p.warning
                } else {
                    p.secondary
                },
            ));
            let title = text(reminder, "title");
            let target = text(server, "name");
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            let link = ui
                .link(title)
                .accessible_name(format!("{title}, Wartung für {target} öffnen"))
                .on_hover_text(format!("{title}\nWartung für {target} öffnen"));
            if link.clicked() {
                *action = Some(Action::Server(i, Section::Maintenance));
            }
            ui.add(egui::Label::new(RichText::new(target).small().color(p.secondary)).truncate())
                .on_hover_text(target);
        });
    }
    if ui.link("Alle Termine").clicked() {
        *action = Some(Action::Agenda);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shortcuts_prefer_active_favorites_and_agenda_excludes_archived_and_done() {
        let servers = [
            json!({"name":"A", "reminders":[{"title":"ohne Datum"}, {"due":"2000-01-01","done":true}]}),
            json!({"name":"DB 10", "favorite":true, "reminders":[{"due":"2026-10-10"}]}),
            json!({"name":"DB 2", "favorite":true, "reminders":[{"due":"2026-10-02"}]}),
            json!({"name":"Alt", "archived":true, "favorite":true, "reminders":[{"due":"2000-01-01"}]}),
            json!({"name":"B"}),
            json!({"name":"C"}),
            json!({"name":"D"}),
        ];
        let index = HomeIndex::new(&servers);
        assert_eq!(index.active, 6);
        assert_eq!(index.servers, [2, 1, 0, 4, 5]);
        assert_eq!(index.reminders, [(2, 0), (1, 0), (0, 0)]);
    }
}
