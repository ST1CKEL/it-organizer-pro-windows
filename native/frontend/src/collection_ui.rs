//! Collection contents share the directory index and its active filters.
use super::{App, RichText, Section, design, egui, navigation, search, server_list};

pub(super) fn group_label(group: &str) -> &str {
    if group.is_empty() {
        "Ohne Sammlung"
    } else {
        group
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Column {
    #[default]
    Name,
    Host,
    Environment,
    Session,
}

impl Column {
    const ALL: [Self; 4] = [Self::Name, Self::Host, Self::Environment, Self::Session];

    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Host => "Host",
            Self::Environment => "Umgebung",
            Self::Session => "Sitzung",
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Name => 0.30,
            Self::Host => 0.31,
            Self::Environment => 0.21,
            Self::Session => 0.18,
        }
    }

    fn value<'a>(self, entry: &'a server_list::Entry, sessions: Sessions<'_>) -> &'a str {
        match self {
            Self::Name => &entry.name,
            Self::Host => &entry.host,
            Self::Environment => &entry.environment,
            Self::Session => sessions.label(&entry.id),
        }
    }
}

#[derive(Default, Clone, PartialEq, Eq)]
pub(super) struct CollectionView {
    pub group: String,
    query: String,
    open_only: bool,
    sort: Column,
    descending: bool,
}

impl CollectionView {
    pub fn open(&mut self, group: &str) {
        if self.group != group {
            self.group = group.to_owned();
            self.query.clear();
        }
    }

    fn sort_by(&mut self, column: Column) {
        self.descending = self.sort == column && !self.descending;
        self.sort = column;
    }

    fn sort_controls(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if narrow {
            let direction = if self.descending {
                "absteigend"
            } else {
                "aufsteigend"
            };
            egui::ComboBox::from_id_salt("collection-sort")
                .selected_text(format!("{} {direction}", self.sort.label()))
                .show_ui(ui, |ui| {
                    for column in Column::ALL {
                        for descending in [false, true] {
                            let direction = if descending {
                                "absteigend"
                            } else {
                                "aufsteigend"
                            };
                            if ui
                                .selectable_label(
                                    self.sort == column && self.descending == descending,
                                    format!("{} {direction}", column.label()),
                                )
                                .clicked()
                            {
                                self.sort = column;
                                self.descending = descending;
                            }
                        }
                    }
                })
                .response
                .accessible_name(format!("Sortierung, {} {direction}", self.sort.label()));
            return;
        }
        let palette = design::Palette::new(ui.visuals().dark_mode);
        egui::Frame::new()
            .fill(palette.navigation)
            .corner_radius(4)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let width = ui.available_width();
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.spacing_mut().button_padding.x = 8.0;
                    for column in Column::ALL {
                        let active = self.sort == column;
                        let marker = if !active {
                            ""
                        } else if self.descending {
                            " ↓"
                        } else {
                            " ↑"
                        };
                        let direction = if active && !self.descending {
                            "absteigend"
                        } else {
                            "aufsteigend"
                        };
                        let response = ui
                            .add_sized(
                                [width * column.width(), 28.0],
                                egui::Button::new(
                                    RichText::new(format!("{}{marker}", column.label()))
                                        .small()
                                        .color(if active {
                                            palette.text
                                        } else {
                                            palette.secondary
                                        }),
                                )
                                .frame_when_inactive(false)
                                .right_text("")
                                .truncate(),
                            )
                            .accessible_name(format!(
                                "Nach {} {direction} sortieren",
                                column.label()
                            ));
                        if response.clicked() {
                            self.sort_by(column);
                        }
                    }
                })
            });
    }
}

#[derive(Clone, Copy)]
struct Sessions<'a> {
    ssh: Option<&'a str>,
    vnc: Option<&'a str>,
}

impl Sessions<'_> {
    fn label(self, id: &str) -> &'static str {
        match (self.ssh == Some(id), self.vnc == Some(id)) {
            (true, true) => "SSH + VNC",
            (true, false) => "SSH",
            (false, true) => "VNC",
            (false, false) => "",
        }
    }
}

#[derive(Default)]
pub(super) struct TableCache {
    view: Option<CollectionView>,
    ssh: Option<String>,
    vnc: Option<String>,
    rows: Vec<usize>,
    total: usize,
    cursor: Option<usize>,
    focused_row: Option<egui::Id>,
    focus_cursor: bool,
}

impl TableCache {
    pub fn invalidate(&mut self) {
        self.view = None;
    }

    fn update(
        &mut self,
        view: &CollectionView,
        list: &server_list::ServerList,
        archived: bool,
        sessions: Sessions<'_>,
    ) -> bool {
        if self.view.as_ref() == Some(view)
            && self.ssh.as_deref() == sessions.ssh
            && self.vnc.as_deref() == sessions.vnc
        {
            return false;
        }
        self.view = Some(view.clone());
        self.ssh = sessions.ssh.map(str::to_owned);
        self.vnc = sessions.vnc.map(str::to_owned);
        self.cursor = None;
        self.focused_row = None;
        self.focus_cursor = false;
        self.total = list
            .entries
            .iter()
            .filter(|e| e.project == view.group && e.archived == archived)
            .count();
        let query = search::Query::new(&view.query);
        self.rows.clear();
        self.rows.extend(list.matches.iter().copied().filter(|&i| {
            let e = &list.entries[i];
            e.project == view.group
                && (!view.open_only || !sessions.label(&e.id).is_empty())
                && query.matches_normalized(&e.document)
        }));
        self.rows.sort_by(|&a, &b| {
            let (a, b) = (&list.entries[a], &list.entries[b]);
            let order =
                navigation::natural_cmp(view.sort.value(a, sessions), view.sort.value(b, sessions));
            (if view.descending {
                order.reverse()
            } else {
                order
            })
            .then_with(|| navigation::natural_cmp(&a.name, &b.name))
            .then_with(|| a.id.cmp(&b.id))
        });
        true
    }
}

impl App {
    pub(super) fn collection_page(&mut self, ui: &mut egui::Ui) {
        let mut list = self.take_server_list();
        self.refresh_directory(&mut list);
        let mut table = std::mem::take(&mut list.collection_table);
        let view = &mut self.search.collection_view;
        let sessions = Sessions {
            ssh: self.ssh_connected.then_some(self.ssh_server.as_str()),
            vnc: self.vnc_connected.then_some(self.vnc_server.as_str()),
        };
        let narrow = ui.available_width() < 565.0;
        let palette = design::Palette::new(ui.visuals().dark_mode);
        let initial_change = table.update(view, &list, self.archived, sessions);
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(RichText::new(group_label(&view.group)).heading()).truncate())
                .on_hover_text(group_label(&view.group));
            let count = if table.rows.len() == table.total {
                format!("{} Server", table.total)
            } else {
                format!("{} von {} Servern", table.rows.len(), table.total)
            };
            ui.label(
                RichText::new(if self.archived {
                    format!("{count} im Archiv")
                } else {
                    count
                })
                .color(palette.secondary)
                .small(),
            );
        });
        ui.add_space(4.0);
        let mut search_has_focus = false;
        ui.horizontal_wrapped(|ui| {
            let width = if narrow {
                ui.available_width()
            } else {
                (ui.available_width() - 208.0).clamp(170.0, 340.0)
            };
            let field = ui
                .add(
                    egui::TextEdit::singleline(&mut view.query)
                        .id_salt("collection-search")
                        .hint_text("Name, Adresse oder Rolle")
                        .desired_width(width)
                        .return_key(None),
                )
                .accessible_name("Sammlung nach Name, Adresse oder Rolle durchsuchen")
                .on_hover_text("Mit den Pfeiltasten auswählen und mit Eingabe öffnen.");
            search_has_focus = field.has_focus();
            if !narrow {
                ui.checkbox(&mut view.open_only, "Nur offene Sitzungen");
            }
        });
        if narrow {
            ui.horizontal_wrapped(|ui| {
                view.sort_controls(ui, true);
                ui.checkbox(&mut view.open_only, "Nur offene Sitzungen");
            });
        } else {
            ui.add_space(6.0);
            view.sort_controls(ui, false);
        }
        let changed = table.update(view, &list, self.archived, sessions);
        if changed {
            ui.ctx().request_repaint();
        }
        let mut open_server = None;
        if table.rows.is_empty() {
            ui.weak("Keine passenden Server in dieser Sammlung.");
        } else {
            let row_has_focus = table
                .focused_row
                .is_some_and(|id| ui.memory(|m| m.has_focus(id)));
            let key = if search_has_focus || row_has_focus {
                ui.input_mut(|i| {
                    [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Enter]
                        .into_iter()
                        .find(|k| {
                            (*k != egui::Key::Enter || search_has_focus)
                                && i.consume_key(egui::Modifiers::NONE, *k)
                        })
                })
            } else {
                None
            };
            if let Some(key) = key {
                let last = table.rows.len() - 1;
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                let cursor = match key {
                    egui::Key::ArrowDown => table.cursor.map_or(0, |row| (row + 1).min(last)),
                    egui::Key::ArrowUp => table.cursor.map_or(last, |row| row.saturating_sub(1)),
                    _ => table.cursor.unwrap_or(0),
                };
                table.cursor = Some(cursor);
                if key == egui::Key::Enter {
                    open_server = Some(list.entries[table.rows[cursor]].id.clone());
                }
            }
            let height =
                if narrow || self.preferences.density != super::preferences::Density::Compact {
                    48.0
                } else {
                    34.0
                };
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("collection-rows", &view.group))
                .auto_shrink([false, false]);
            if changed || initial_change {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            scroll.show_rows(ui, height, table.rows.len(), |ui, range| {
                if key.is_some()
                    && let Some(cursor) = table.cursor
                {
                    let y = ui.max_rect().top() + (cursor as f32 - range.start as f32) * height;
                    let rect =
                        egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), y..=(y + height));
                    ui.scroll_to_rect(rect, None);
                    table.focus_cursor = row_has_focus;
                }
                for row in range {
                    let entry = &list.entries[table.rows[row]];
                    let response = table_row(
                        ui,
                        entry,
                        sessions.label(&entry.id),
                        table.cursor == Some(row),
                        narrow,
                        height,
                    );
                    if table.focus_cursor && table.cursor == Some(row) {
                        response.request_focus();
                        table.focus_cursor = false;
                    }
                    if response.has_focus() && !table.focus_cursor {
                        table.cursor = Some(row);
                        table.focused_row = Some(response.id);
                    }
                    if response.clicked() {
                        open_server = Some(entry.id.clone());
                    }
                }
            });
        }
        list.collection_table = table;
        self.search.server_list = Some(list);
        if let Some(id) = open_server {
            self.selected = id;
            self.search.last_selected.clear();
            self.section = Section::Overview;
        }
    }
}

fn table_row(
    ui: &mut egui::Ui,
    entry: &server_list::Entry,
    session: &str,
    selected: bool,
    narrow: bool,
    height: f32,
) -> egui::Response {
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), height));
    let id = egui::Id::unique(("collection-server", &entry.id));
    let response = ui.interact(rect, id, egui::Sense::click());
    let p = design::Palette::new(ui.visuals().dark_mode);
    if selected || response.has_focus() || response.hovered() {
        ui.painter().rect_filled(
            rect,
            2.0,
            if selected || response.has_focus() {
                p.selected
            } else {
                p.hover
            },
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            2.0,
            egui::Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        (1.0, p.canvas.lerp_to_gamma(p.border, 0.55)),
    );
    let show = |text: &str, bounds: egui::Rect, style: egui::TextStyle, color| {
        navigation::tree_label(
            ui,
            if text.is_empty() { "–" } else { text },
            style,
            color,
            bounds.shrink2(egui::vec2(8.0, 0.0)),
        );
    };
    let cell = |left, right, top, bottom| egui::Rect::from_x_y_ranges(left..=right, top..=bottom);
    let draw_session = |bounds: egui::Rect| {
        if session.is_empty() {
            if !narrow {
                show("–", bounds, egui::TextStyle::Small, p.secondary);
            }
        } else {
            let center = egui::pos2(bounds.left() + 11.0, bounds.center().y);
            ui.painter().circle_filled(center, 3.0, p.accent);
            let label = bounds.with_min_x(bounds.left() + 13.0);
            show(session, label, egui::TextStyle::Button, p.accent);
        }
    };
    if narrow {
        let split = rect.left() + rect.width() * 0.62;
        let middle = rect.center().y;
        show(
            &entry.name,
            cell(rect.left(), split, rect.top(), middle),
            egui::TextStyle::Button,
            p.text,
        );
        show(
            &entry.host,
            cell(rect.left(), split, middle, rect.bottom()),
            egui::TextStyle::Monospace,
            p.secondary,
        );
        show(
            &entry.environment,
            cell(split, rect.right(), rect.top(), middle),
            egui::TextStyle::Body,
            p.secondary,
        );
        draw_session(cell(split, rect.right(), middle, rect.bottom()));
    } else {
        let mut x = rect.left();
        for (column, text) in [
            (Column::Name, entry.name.as_str()),
            (Column::Host, &entry.host),
            (Column::Environment, &entry.environment),
            (Column::Session, session),
        ] {
            let next = x + rect.width() * column.width();
            let bounds = cell(x, next, rect.top(), rect.bottom());
            if column == Column::Session {
                draw_session(bounds);
            } else if column == Column::Name && !entry.role.is_empty() && height > 40.0 {
                show(
                    text,
                    cell(x, next, rect.top(), rect.center().y),
                    egui::TextStyle::Button,
                    p.text,
                );
                show(
                    &entry.role,
                    cell(x, next, rect.center().y, rect.bottom()),
                    egui::TextStyle::Small,
                    p.secondary,
                );
            } else {
                let (style, color) = match column {
                    Column::Name => (egui::TextStyle::Button, p.text),
                    Column::Host => (egui::TextStyle::Monospace, p.text),
                    _ => (egui::TextStyle::Body, p.secondary),
                };
                show(text, bounds, style, color);
            }
            x = next;
        }
    }
    let label = format!(
        "{}, Host {}, Umgebung {}, Sitzung {}",
        entry.name,
        entry.host,
        entry.environment,
        if session.is_empty() {
            "keine offen"
        } else {
            session
        }
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    response.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn collection_table_filters_scope_search_sessions_and_ungrouped_rows() {
        let mut list = server_list::ServerList::new(&[
            json!({"id":"a","name":"Server 10","project":"Labor","environment":"Test","host":"db10","role":"München","favorite":true}),
            json!({"id":"b","name":"Server 2","project":"Labor","environment":"Test","host":"db2","role":"München"}),
            json!({"id":"c","name":"Alt","project":"Labor","environment":"Prod","archived":true}),
            json!({"id":"d","name":"Einzeln","project":""}),
        ]);
        let mut view = CollectionView::default();
        view.open("Labor");
        let mut cache = std::mem::take(&mut list.collection_table);
        let sessions = Sessions {
            ssh: Some("a"),
            vnc: Some("a"),
        };
        list.filter("", None, "", false, false);
        assert!(cache.update(&view, &list, false, sessions));
        let ids = |cache: &TableCache, list: &server_list::ServerList| {
            cache
                .rows
                .iter()
                .map(|&i| list.entries[i].id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&cache, &list), ["b", "a"]);
        assert_eq!(cache.total, 2);
        assert!(!cache.update(&view, &list, false, sessions));
        view.sort_by(Column::Host);
        cache.update(&view, &list, false, sessions);
        assert_eq!(ids(&cache, &list), ["b", "a"]);
        view.sort_by(Column::Host);
        cache.update(&view, &list, false, sessions);
        assert_eq!(ids(&cache, &list), ["a", "b"]);
        view.query = "muenchen db".into();
        view.open_only = true;
        cache.update(&view, &list, false, sessions);
        assert_eq!(ids(&cache, &list), ["a"]);
        assert_eq!(sessions.label("a"), "SSH + VNC");
        cache.update(
            &view,
            &list,
            false,
            Sessions {
                ssh: None,
                vnc: Some("b"),
            },
        );
        assert_eq!(ids(&cache, &list), ["b"]);
        view.query.clear();
        view.open_only = false;
        list.collection_table = cache;
        assert!(list.filter("", Some("Labor"), "Test", true, false));
        let mut cache = std::mem::take(&mut list.collection_table);
        cache.update(&view, &list, false, sessions);
        assert_eq!(ids(&cache, &list), ["a"]);
        assert_eq!(cache.total, 2);
        list.collection_table = cache;
        list.filter("", None, "", false, true);
        let mut cache = std::mem::take(&mut list.collection_table);
        cache.update(&view, &list, true, sessions);
        assert_eq!(ids(&cache, &list), ["c"]);
        view.open("");
        list.filter("", Some(""), "", false, false);
        cache.update(&view, &list, false, sessions);
        assert_eq!(group_label(&view.group), "Ohne Sammlung");
        assert_eq!(ids(&cache, &list), ["d"]);
        view.open("Gelöscht");
        cache.update(&view, &list, false, sessions);
        assert!(cache.rows.is_empty());
        assert_eq!(cache.total, 0);
    }
}
