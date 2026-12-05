use super::*;
use super::server_list::TreeRow;
use std::collections::HashSet;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Section {
    #[default]
    Home,
    Overview,
    Collection,
    Connections,
    Ssh,
    Vnc,
    Credentials,
    Keys,
    Notes,
    Git,
    Ai,
    Maintenance,
    History,
    AllCredentials,
    AllKeys,
    AllMaintenance,
    AllAi,
    Templates,
    Settings,
    Workspaces,
}
impl Section {
    fn is_server_section(self) -> bool {
        !matches!(
            self,
            Self::Home
                | Self::Collection
                | Self::AllCredentials
                | Self::AllKeys
                | Self::AllMaintenance
                | Self::AllAi
                | Self::Templates
                | Self::Settings
                | Self::Workspaces
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Home => "Startseite",
            Self::Overview => "Übersicht",
            Self::Collection => "Sammlung",
            Self::Connections => "Verbindungen",
            Self::Ssh => "SSH-Konsole",
            Self::Vnc => "VNC Viewer",
            Self::Credentials => "Zugänge",
            Self::Keys => "Schlüssel",
            Self::Notes => "Dokumentation",
            Self::Git => "Git",
            Self::Ai => "KI-Freigaben",
            Self::Maintenance => "Wartung",
            Self::History => "Verlauf",
            Self::AllCredentials => "Alle Zugänge",
            Self::AllKeys => "Alle Schlüssel",
            Self::AllMaintenance => "Alle Termine",
            Self::AllAi => "Alle KI-Freigaben",
            Self::Templates => "Vorlagen",
            Self::Settings => "Einstellungen",
            Self::Workspaces => "Arbeitsbereiche",
        }
    }
}
impl From<&str> for Section {
    fn from(value: &str) -> Self {
        match value {
            "Startseite" => Self::Home,
            "Übersicht" => Self::Overview,
            "Sammlung" => Self::Collection,
            "Verbindungen" => Self::Connections,
            "SSH-Konsole" => Self::Ssh,
            "VNC Viewer" => Self::Vnc,
            "Zugänge" => Self::Credentials,
            "Schlüssel" => Self::Keys,
            "Dokumentation" => Self::Notes,
            "Git" => Self::Git,
            "KI-Freigaben" => Self::Ai,
            "Wartung" => Self::Maintenance,
            "Verlauf" => Self::History,
            "Alle Zugänge" => Self::AllCredentials,
            "Alle Schlüssel" => Self::AllKeys,
            "Alle Termine" => Self::AllMaintenance,
            "Alle KI-Freigaben" => Self::AllAi,
            "Vorlagen" => Self::Templates,
            "Einstellungen" => Self::Settings,
            "Arbeitsbereiche" => Self::Workspaces,
            _ => Self::Overview,
        }
    }
}
impl PartialEq<&str> for Section {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}
impl std::fmt::Display for Section {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
#[derive(Default)]
pub(super) struct SearchState {
    pub server_list: Option<super::server_list::ServerList>,
    pub servers: String,
    pub collection_view: collection_ui::CollectionView,
    pub credentials: String,
    pub keys: String,
    collapsed: HashSet<String>,
    filtered_collapsed: HashSet<String>,
    row_focus: Option<(egui::Id, String)>,
    pub last_selected: String,
    pub focus_requested: bool,
    pub list_height: f32,
    pub pending_reveal: bool,
    focus_selected_row: bool,
}

impl SearchState {
    fn navigate_results(
        &mut self,
        ui: &egui::Ui,
        search_focused: bool,
        list: &server_list::ServerList,
        selected: &mut String,
    ) -> bool {
        let focused_row = self
            .row_focus
            .as_ref()
            .filter(|(id, _)| ui.memory(|memory| memory.has_focus(*id)));
        if (!search_focused && focused_row.is_none()) || list.rows.is_empty() {
            return false;
        }
        let current = focused_row.map_or(selected.as_str(), |(_, id)| id.as_str());
        let index = list.selected_rows.get(current).copied();
        let key = ui.input_mut(|input| {
            [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Enter]
                .into_iter()
                .find(|key| {
                    (*key != egui::Key::Enter || search_focused)
                        && input.consume_key(egui::Modifiers::NONE, *key)
                })
        });
        let server_at = |index: usize| match list.rows[index] {
            TreeRow::Server(entry) => Some(entry),
            TreeRow::Collection { .. } => None,
        };
        let entry = match key {
            Some(egui::Key::ArrowDown) => (index.map_or(0, |i| i + 1)..list.rows.len())
                .find_map(server_at)
                .or_else(|| index.and_then(server_at)),
            Some(egui::Key::ArrowUp) => (0..index.unwrap_or(list.rows.len()))
                .rev()
                .find_map(server_at)
                .or_else(|| index.and_then(server_at)),
            Some(egui::Key::Enter) => index
                .and_then(server_at)
                .or_else(|| (0..list.rows.len()).find_map(server_at)),
            _ => None,
        };
        let Some(entry) = entry else { return false };
        // Navigation also works when the destination hasn't been painted yet.
        ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
        selected.clone_from(&list.entries[entry].id);
        self.focus_selected_row = !search_focused || key == Some(egui::Key::Enter);
        self.pending_reveal = true;
        true
    }
}

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("sidebar-tools")
            .resizable(false)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.sidebar_tools(ui));
        self.sidebar_body(ui);
    }
    pub(super) fn take_server_list(&mut self) -> server_list::ServerList {
        self.search.server_list.take().unwrap_or_else(|| {
            let servers = self.snapshot["servers"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            server_list::ServerList::new(servers)
        })
    }

    fn has_directory_filters(&self) -> bool {
        !self.search.servers.is_empty()
            || self.collection.is_some()
            || !self.environment.is_empty()
            || self.favorites
    }

    pub(super) fn refresh_directory(&mut self, list: &mut server_list::ServerList) -> bool {
        let changed = list.filter(
            &self.search.servers,
            self.collection.as_deref(),
            &self.environment,
            self.favorites,
            self.archived,
        );
        if changed {
            self.search.filtered_collapsed.clear();
            list.build_tree(if self.has_directory_filters() {
                &self.search.filtered_collapsed
            } else {
                &self.search.collapsed
            });
            self.search.pending_reveal = true;
        }
        changed
    }

    fn directory_heading(&mut self, ui: &mut egui::Ui, list: &server_list::ServerList) {
        let p = design::Palette::new(ui.visuals().dark_mode);
        let total = list.scope_size(self.archived);
        let count = if self.has_directory_filters() {
            format!(
                "{} von {total} {}",
                list.matches.len(),
                if total == 1 { "Server" } else { "Servern" }
            )
        } else {
            match (self.archived, total) {
                (true, 1) => "1 archivierter Server".into(),
                (false, 1) => "1 aktiver Server".into(),
                (true, _) => format!("{total} archivierte Server"),
                (false, _) => format!("{total} aktive Server"),
            }
        };
        let width = ui.available_width();
        let (row, _) = ui.allocate_exact_size(egui::vec2(width, 42.0), egui::Sense::hover());
        let mut left = row.left();
        if width >= 224.0 {
            let tile = egui::Rect::from_center_size(
                row.left_center() + egui::vec2(16.0, 0.0),
                egui::Vec2::splat(32.0),
            );
            ui.painter().rect_filled(tile, 7, p.selected);
            design::server_glyph(
                ui.painter(),
                egui::Rect::from_center_size(tile.center(), egui::vec2(18.0, 16.0)),
                p.accent,
            );
            left = tile.right() + 8.0;
        }
        let button_rect = egui::Rect::from_center_size(
            row.right_center() - egui::vec2(15.0, 0.0),
            egui::Vec2::splat(30.0),
        );
        let mut caption = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row.with_min_x(left).with_max_x(button_rect.left() - 6.0))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        caption.spacing_mut().item_spacing.y = 1.0;
        let title = RichText::new("Serververzeichnis").font(egui::FontId::new(
            17.0,
            egui::FontFamily::Name("Red Hat Medium".into()),
        ));
        caption
            .add(egui::Label::new(title).truncate())
            .on_hover_text("Serververzeichnis");
        caption
            .add(egui::Label::new(RichText::new(&count).small().color(p.secondary)).truncate())
            .on_hover_text(&count);
        let plus = egui::Atom::paint(egui::Vec2::splat(14.0), |ui, args| {
            let center = args.rect.center();
            let stroke = (1.7, args.fallback_text_color);
            ui.painter()
                .hline(center.x - 5.0..=center.x + 5.0, center.y, stroke);
            ui.painter()
                .vline(center.x, center.y - 5.0..=center.y + 5.0, stroke);
        });
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(button_rect));
        corner.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
        if corner
            .add_enabled(
                self.can_edit(),
                egui::Button::new(plus).min_size(button_rect.size()),
            )
            .accessible_name("Server hinzufügen")
            .on_hover_text("Server hinzufügen")
            .clicked()
        {
            self.add_server();
        }
    }

    fn sidebar_body(&mut self, ui: &mut egui::Ui) {
        let mut list = self.take_server_list();
        let directory_changed = self.refresh_directory(&mut list);
        let palette = design::Palette::new(ui.visuals().dark_mode);
        self.directory_heading(ui, &list);
        let has_query = !self.search.servers.is_empty();
        let search = ui
            .add(
                egui::TextEdit::singleline(&mut self.search.servers)
                    .id(egui::Id::unique("server-search"))
                    .margin(egui::Margin {
                        left: 30,
                        right: if has_query { 30 } else { 8 },
                        top: 5,
                        bottom: 5,
                    })
                    .hint_text("Server suchen …")
                    .return_key(None)
                    .desired_width(f32::INFINITY),
            )
            .accessible_name("Server, Adresse oder Dokumentation suchen")
            .on_hover_text("Mit den Pfeiltasten auswählen, mit Eingabe den Treffer öffnen.");
        draw_search(
            ui.painter(),
            search.rect.left_center() + egui::vec2(15.0, 0.0),
            palette.secondary,
        );
        if has_query {
            let rect = egui::Rect::from_center_size(
                search.rect.right_center() - egui::vec2(15.0, 0.0),
                egui::Vec2::splat(24.0),
            );
            let cross = egui::Atom::paint(egui::Vec2::splat(12.0), |ui, args| {
                let c = args.rect.center();
                for dy in [-3.5, 3.5] {
                    let diagonal = egui::vec2(3.5, dy);
                    ui.painter().line_segment(
                        [c - diagonal, c + diagonal],
                        (1.4, args.fallback_text_color),
                    );
                }
            });
            if ui
                .place(rect, egui::Button::new(cross).frame_when_inactive(false))
                .accessible_name("Suchtext löschen")
                .on_hover_text("Suchtext löschen")
                .clicked()
            {
                self.search.servers.clear();
                search.request_focus();
            }
        }
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("test-sidebar-search-visible"),
                ui.clip_rect().contains_rect(search.rect),
            )
        });
        if search.gained_focus() || self.search.focus_requested {
            search.request_focus();
            search.scroll_to_me(Some(egui::Align::Min));
            self.search.focus_requested = false;
        }
        let facet_count = usize::from(self.favorites)
            + usize::from(!self.environment.is_empty())
            + usize::from(self.collection.is_some());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = egui::vec2(6.0, 3.0);
            ui.spacing_mut().interact_size.y = 27.0;
            for (archive, label, name) in [
                (false, "Aktiv", "Aktive Server"),
                (true, "Archiv", "Archivierte Server"),
            ] {
                if design::tab(ui, self.archived == archive, label)
                    .accessible_name(name)
                    .clicked()
                {
                    self.archived = archive;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if facet_count > 0 {
                    format!("Filter ({facet_count})")
                } else {
                    "Filter".into()
                };
                quiet_menu(ui, label, |ui| self.directory_filter_menu(ui, &list));
            });
        });
        if facet_count > 0 {
            let mut active = Vec::new();
            if self.favorites {
                active.push("Favoriten".to_owned());
            }
            if let Some(group) = &self.collection {
                active.push(format!("Sammlung {}", collection_ui::group_label(group)));
            }
            if !self.environment.is_empty() {
                active.push(format!("Umgebung {}", self.environment));
            }
            let summary = active.join(" · ");
            ui.add(
                egui::Label::new(RichText::new(&summary).small().color(palette.accent)).truncate(),
            )
            .accessible_name(format!("Aktive Filter, {summary}"))
            .on_hover_text(&summary);
        }
        let filter_changed = self.refresh_directory(&mut list) || directory_changed;
        if filter_changed {
            ui.ctx().request_repaint();
        }
        let filtered = self.has_directory_filters();
        let collapsed = if filtered {
            &mut self.search.filtered_collapsed
        } else {
            &mut self.search.collapsed
        };
        let reveal_group = self.section.is_server_section()
            && self.search.last_selected != self.selected
            && list
                .find(&self.selected)
                .is_some_and(|entry| collapsed.remove(&entry.project));
        if reveal_group {
            list.build_tree(collapsed);
        }
        if self
            .search
            .navigate_results(ui, search.has_focus(), &list, &mut self.selected)
        {
            self.section = Section::Overview;
        }
        let selected_row = if self.section == Section::Collection {
            list.group_rows.get(&self.search.collection_view.group)
        } else {
            list.selected_rows.get(&self.selected)
        }
        .copied();
        if selected_row.is_none()
            && !self.selected.is_empty()
            && self.section.is_server_section()
            && let Some(entry) = list.find(&self.selected)
        {
            ui.weak("Die Auswahl liegt außerhalb der Filter.");
            if ui.small_button("Auswahl zeigen").clicked() {
                self.reset_server_filters();
                self.archived = entry.archived;
                self.search.last_selected.clear();
            }
        }
        let list_height = ui.available_height().max(0.0);
        let reveal_selection = self.search.last_selected != self.selected
            || (self.search.list_height - list_height).abs() > 1.0;
        self.search.list_height = list_height;
        self.search.pending_reveal |= reveal_selection || filter_changed;
        if ui.rect_contains_pointer(ui.available_rect_before_wrap())
            && ui.input(|i| {
                i.raw
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
                    || i.pointer.any_down()
            })
        {
            self.search.pending_reveal = false;
        }
        let mut toggle_group = None;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("server-list")
            .auto_shrink([false, false]);
        if filter_changed && selected_row.is_none() {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show_viewport(ui, |ui, viewport| {
            if list.rows.is_empty() {
                let message = if list.entries.is_empty() {
                    "Dieser Bestand enthält noch keine Server."
                } else if list.scope_size(self.archived) == 0 {
                    if self.archived {
                        "Das Archiv ist leer."
                    } else {
                        "Alle Server sind archiviert."
                    }
                } else {
                    "Keine Server passen zur aktuellen Auswahl."
                };
                ui.label(message);
                if list.other_scope_matches > 0 {
                    let target = if self.archived {
                        "im aktiven Bestand"
                    } else {
                        "im Archiv"
                    };
                    if ui
                        .small_button(format!(
                            "{} Treffer {target} zeigen",
                            list.other_scope_matches
                        ))
                        .clicked()
                    {
                        self.archived = !self.archived;
                    }
                }
                return;
            };
            let compact = self.preferences.density == preferences::Density::Compact;
            let height = if compact { 28.0 } else { 44.0 };
            ui.set_height(list.rows.len() as f32 * height + 1.0);
            let origin = ui.max_rect().top();
            let width = ui.max_rect().x_range();
            let rect_at = |i: usize| {
                let y = origin + i as f32 * height;
                egui::Rect::from_x_y_ranges(width, y..=(y + height))
            };
            if self.search.pending_reveal
                && let Some(i) = selected_row
            {
                let rect = rect_at(i);
                if ui.clip_rect().contains_rect(rect) {
                    self.search.pending_reveal = false;
                } else {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
            }
            for i in list.visible_rows(viewport.min.y, viewport.max.y, height) {
                let rect = rect_at(i);
                let selected = selected_row == Some(i) && self.section.is_server_section();
                let entry = match list.rows[i] {
                    TreeRow::Collection {
                        first,
                        count,
                        expanded,
                    } => {
                        let group = &list.entries[first].project;
                        let active = self.section == Section::Collection
                            && self.search.collection_view.group == *group;
                        let (toggle, open) = ui
                            .scope_builder(
                                egui::UiBuilder::new()
                                    .id_salt(("collection-row", group))
                                    .max_rect(rect),
                                |ui| {
                                    collection_row(
                                        ui,
                                        group,
                                        count,
                                        expanded,
                                        active || selected,
                                        height,
                                    )
                                },
                            )
                            .inner;
                        let arrow = (toggle.has_focus() || open.has_focus())
                            && ui.input_mut(|input| {
                                input.consume_key(
                                    egui::Modifiers::NONE,
                                    if expanded {
                                        egui::Key::ArrowLeft
                                    } else {
                                        egui::Key::ArrowRight
                                    },
                                )
                            });
                        if arrow {
                            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                        }
                        if open.clicked() {
                            self.search.collection_view.open(group);
                            self.section = Section::Collection;
                        }
                        if toggle.clicked() || arrow {
                            toggle_group = Some(group.clone());
                        }
                        continue;
                    }
                    TreeRow::Server(entry) => &list.entries[entry],
                };
                let response = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .id_salt(("server-row", &entry.id))
                            .max_rect(rect),
                        |ui| {
                            let last_child = !matches!(list.rows.get(i + 1), Some(TreeRow::Server(_)));
                            server_row(
                                ui, &entry.name, &entry.host, entry.favorite, height,
                                RowLayout::Tree { selected, compact, last_child },
                            )
                        },
                    )
                    .inner;
                if selected && self.search.focus_selected_row {
                    response.request_focus();
                    self.search.focus_selected_row = false;
                }
                if response.gained_focus() && !ui.clip_rect().contains_rect(rect) {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
                if response.has_focus() {
                    self.search.row_focus = Some((response.id, entry.id.clone()));
                }
                #[cfg(feature = "ui-test")]
                if selected {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::unique("test-sidebar-selection-visible"),
                            ui.clip_rect().contains_rect(rect),
                        )
                    });
                }
                if response.clicked() {
                    self.selected.clone_from(&entry.id);
                    self.section = Section::Overview;
                    self.search.row_focus = Some((response.id, entry.id.clone()));
                    response.request_focus();
                }
            }
        });
        if let Some(group) = toggle_group {
            let collapsed = if filtered {
                &mut self.search.filtered_collapsed
            } else {
                &mut self.search.collapsed
            };
            if !collapsed.remove(&group) {
                collapsed.insert(group);
            }
            list.build_tree(collapsed);
            ui.ctx().request_repaint();
        }
        self.search.server_list = Some(list);
        self.search.last_selected = self.selected.clone();
    }
    fn directory_filter_menu(&mut self, ui: &mut egui::Ui, list: &server_list::ServerList) {
        ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
        ui.checkbox(&mut self.favorites, "Nur Favoriten");
        let selected_group = self
            .collection
            .as_deref()
            .map(collection_ui::group_label)
            .unwrap_or("Alle Sammlungen")
            .to_owned();
        ui.menu_button(format!("Sammlung · {selected_group}"), |ui| {
            if ui
                .selectable_value(&mut self.collection, None, "Alle Sammlungen")
                .clicked()
            {
                ui.close();
            }
            egui::ScrollArea::vertical()
                .id_salt("collection-filter-options")
                .max_height(280.0)
                .show_rows(
                    ui,
                    ui.spacing().interact_size.y,
                    list.groups.len(),
                    |ui, rows| {
                        for index in rows {
                            let group = &list.groups[index];
                            if ui
                                .selectable_value(
                                    &mut self.collection,
                                    Some(group.clone()),
                                    collection_ui::group_label(group),
                                )
                                .clicked()
                            {
                                if self.section == Section::Collection {
                                    self.search.collection_view.open(group);
                                }
                                ui.close();
                            }
                        }
                    },
                );
        })
        .response
        .accessible_name(format!("Sammlungsfilter, {selected_group}"));
        let environment = if self.environment.is_empty() {
            "Alle Umgebungen"
        } else {
            &self.environment
        };
        ui.menu_button(format!("Umgebung · {environment}"), |ui| {
            if ui
                .selectable_value(&mut self.environment, String::new(), "Alle Umgebungen")
                .clicked()
            {
                ui.close();
            }
            egui::ScrollArea::vertical()
                .id_salt("environment-filter-options")
                .max_height(280.0)
                .show_rows(
                    ui,
                    ui.spacing().interact_size.y,
                    list.environments.len(),
                    |ui, rows| {
                        for index in rows {
                            let environment = &list.environments[index];
                            if ui
                                .selectable_value(
                                    &mut self.environment,
                                    environment.clone(),
                                    environment,
                                )
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    },
                );
        });
        if self.has_directory_filters() {
            ui.separator();
            if ui
                .button("Filter zurücksetzen")
                .on_hover_text("Suche, Sammlung, Umgebung und Favoritenfilter zurücksetzen.")
                .clicked()
            {
                self.clear_server_facets();
                ui.close();
            }
        }
    }
    pub(super) fn reset_server_filters(&mut self) {
        self.clear_server_facets();
        self.archived = false;
    }
    pub(super) fn open_directory_server(&mut self, id: String, archived: bool, section: Section) {
        self.reset_server_filters();
        self.archived = archived;
        self.search.last_selected.clear();
        self.search.pending_reveal = true;
        self.selected = id;
        self.section = section;
    }
    fn clear_server_facets(&mut self) {
        self.search.servers.clear();
        self.collection = None;
        self.environment.clear();
        self.favorites = false;
    }
    fn sidebar_tools(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (section, label, icon) in [
            (Section::Home, "Startseite", ToolIcon::Home),
            (
                Section::AllCredentials,
                "Passwortmanager",
                ToolIcon::Credential,
            ),
        ] {
            let selected = self.section == section;
            if design::nav(ui, selected, (icon.atom(selected), label), 28.0).clicked() {
                if section == Section::Home {
                    self.show_home();
                } else {
                    self.section = section;
                }
            }
        }
        let tools = ui.horizontal(|ui| {
            let sections = [
                (Section::AllKeys, "SSH-Schlüssel"),
                (Section::AllMaintenance, "Alle Termine"),
                (Section::Templates, "Vorlagen"),
                (Section::AllAi, "KI-Freigaben"),
                (Section::Workspaces, "Arbeitsbereiche"),
            ];
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = egui::vec2(6.0, 3.0);
            let active = sections.iter().any(|(section, _)| *section == self.section);
            let button = egui::Button::selectable(active, ("Werkzeuge", menu_chevron()))
                .frame_when_inactive(false);
            egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                for (section, label) in sections {
                    if ui
                        .selectable_label(self.section == section, label)
                        .clicked()
                    {
                        self.section = section;
                        ui.close();
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::selectable(
                            self.section == Section::Settings,
                            "Einstellungen",
                        )
                        .frame_when_inactive(false),
                    )
                    .clicked()
                {
                    self.section = Section::Settings;
                }
            });
        });
        #[cfg(feature = "ui-test")]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("test-sidebar-tools-visible"),
                ui.clip_rect().contains_rect(tools.response.rect),
            )
        });
        #[cfg(not(feature = "ui-test"))]
        let _ = tools;
    }
    pub(super) fn enter_remote(&mut self, section: Section) {
        if !matches!(self.section, Section::Ssh | Section::Vnc) {
            self.session_origin = Some((self.section, self.selected.clone()));
        }
        self.section = section;
    }

    pub(super) fn session_workspace(&self) -> bool {
        match self.section {
            Section::Ssh => self.selected == self.ssh_server
                && (self.ssh_connected || !self.ssh_session.is_empty()),
            Section::Vnc => self.selected == self.vnc_server && self.vnc_connected,
            _ => false,
        }
    }

    pub(super) fn return_from_session(&mut self) {
        self.section = Section::Overview;
        if let Some((section, id)) = self.session_origin.take() {
            if self.snapshot["servers"].as_array().is_some_and(|servers|
                servers.iter().any(|server| server["id"] == id))
            {
                self.selected = id;
                self.section = section;
            } else if !section.is_server_section() {
                self.section = section;
                if section == Section::Home {
                    self.selected.clear();
                }
            }
        }
    }

    pub(super) fn show_session(&mut self, section: Section) {
        let id = match section {
            Section::Ssh if self.ssh_connected || !self.ssh_session.is_empty() => &self.ssh_server,
            Section::Vnc if self.vnc_connected => &self.vnc_server,
            _ => return,
        };
        if self.snapshot["servers"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|server| server["id"] == *id)
        {
            let id = id.clone();
            self.enter_remote(section);
            self.selected = id;
        }
    }
    pub(super) fn session_tabs(&mut self, ui: &mut egui::Ui) {
        let session_active = self.session_workspace();
        ui.horizontal_wrapped(|ui| {
            let section = if session_active {
                self.session_origin.as_ref().map_or(Section::Overview, |origin| origin.0)
            } else {
                self.section
            };
            let details = if section == Section::Overview {
                "Eintragsdetails"
            } else {
                section.as_str()
            };
            if design::tab(ui, !session_active, details).clicked() && session_active {
                self.return_from_session();
            }
            ui.separator();
            let ssh_tab = self.ssh_connected || !self.ssh_session.is_empty();
            let count = usize::from(ssh_tab) + usize::from(self.vnc_connected);
            let width = ((ui.available_width() - ui.spacing().item_spacing.x) / count as f32)
                .clamp(72.0, 240.0);
            for (section, protocol, connected) in [
                (Section::Ssh, "SSH", ssh_tab),
                (Section::Vnc, "VNC", self.vnc_connected),
            ] {
                if !connected {
                    continue;
                }
                let id = if section == Section::Ssh {
                    &self.ssh_server
                } else {
                    &self.vnc_server
                };
                let name = self.snapshot["servers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|server| server["id"] == id.as_str())
                    .and_then(|server| server["name"].as_str());
                let mut title = name.map_or_else(|| protocol.to_owned(), |n| format!("{protocol} · {n}"));
                if section == Section::Ssh && !self.ssh_connected {
                    title.push_str(" (beendet)");
                }
                let selected = self.section == section && self.selected == *id;
                let response = ui
                    .add_enabled_ui(name.is_some(), |ui| {
                        design::tab_with_width(ui, selected, &title, Some(width))
                    })
                    .inner
                    .on_hover_text(&title);
                if response.clicked() {
                    self.show_session(section);
                }
            }
        });
    }
    pub(super) fn header(&mut self, ui: &mut egui::Ui) {
        ui.style_mut().visuals = design::visuals(true);
        let controls = &mut ui.visuals_mut().widgets.inactive;
        controls.bg_stroke = egui::Stroke::NONE;
        controls.weak_bg_fill = egui::Color32::from_rgb(44, 66, 87);
        controls.bg_fill = controls.weak_bg_fill;
        ui.spacing_mut().interact_size.y = 30.0;
        ui.horizontal(|ui| {
            let toggle = ui.add_sized(
                [30.0, 30.0],
                egui::Button::new("").frame_when_inactive(false),
            );
            let bounds = egui::Rect::from_center_size(toggle.rect.center(), egui::vec2(17.0, 14.0));
            let stroke = egui::Stroke::new(1.5, ui.visuals().text_color());
            ui.painter()
                .rect_stroke(bounds, 2.0, stroke, egui::StrokeKind::Inside);
            let divider = bounds.left() + 6.0;
            ui.painter().line_segment(
                [
                    egui::pos2(divider, bounds.top()),
                    egui::pos2(divider, bounds.bottom()),
                ],
                stroke,
            );
            if toggle
                .accessible_name("Serverliste ein- oder ausblenden")
                .on_hover_text("Serverliste ein- oder ausblenden")
                .clicked()
            {
                self.sidebar_open = !self.sidebar_open;
            }
            if self.branding.home_button(ui).clicked() {
                self.show_home();
            }
            ui.add_space(4.0);
            self.workspace_picker(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("Sperren").frame_when_inactive(false))
                    .accessible_name("App sperren")
                    .clicked()
                {
                    self.clear();
                    self.call("lock", json!({}));
                }
                ui.separator();
                quiet_menu(ui, "Importieren", |ui| {
                    if ui.button("Server- oder Schlüsselpaket").clicked() {
                        self.file_form(
                            "Paket importieren",
                            "preview-import",
                            false,
                            "itserver",
                            json!({}),
                        );
                        ui.close();
                    }
                    if ui
                        .add_enabled(self.can_edit(), egui::Button::new("SSH-Schlüssel"))
                        .clicked()
                    {
                        self.import_key(None);
                        ui.close();
                    }
                    if ui.button("SSH-Konfiguration").clicked() {
                        let mut f = Form::new("SSH-Konfiguration importieren", "import-ssh").field(
                            "text",
                            "Inhalt aus ~/.ssh/config",
                            "",
                            Kind::Long,
                        );
                        f.confirmation = None;
                        self.form = Some(f);
                        ui.close();
                    }
                    if ui.button("Komplettsicherung wiederherstellen").clicked() {
                        self.file_form(
                            "Sicherung öffnen",
                            "preview-backup",
                            false,
                            "itbackup",
                            json!({}),
                        );
                        ui.close();
                    }
                });
                if ui
                    .add(
                        egui::Button::new((
                            egui::Atom::paint(egui::Vec2::splat(14.0), |ui, args| {
                                draw_search(
                                    ui.painter(),
                                    args.rect.center(),
                                    args.fallback_text_color,
                                );
                            }),
                            "Befehle",
                        ))
                        .frame_when_inactive(false),
                    )
                    .on_hover_text("Server, Bereiche und Aktionen suchen (Strg/Cmd + Umschalt + P)")
                    .clicked()
                {
                    self.open_commands(ui.ctx());
                }
            });
        });
    }
}

pub(super) fn quiet_menu(
    ui: &mut egui::Ui,
    label: impl Into<String>,
    content: impl FnOnce(&mut egui::Ui),
) {
    let button = egui::Button::new((label.into(), menu_chevron())).frame_when_inactive(false);
    egui::containers::menu::MenuButton::from_button(button).ui(ui, content);
}

fn menu_chevron() -> egui::Atom<'static> {
    egui::Atom::paint(egui::vec2(8.0, 8.0), |ui, args| {
        let p = args.rect.center();
        ui.painter().add(egui::Shape::line(
            vec![
                p + egui::vec2(-3.0, -1.5),
                p + egui::vec2(0.0, 1.5),
                p + egui::vec2(3.0, -1.5),
            ],
            egui::Stroke::new(1.3, args.fallback_text_color),
        ));
    })
}

fn draw_search(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    painter.circle_stroke(center - egui::vec2(1.5, 1.5), 4.2, stroke);
    painter.line_segment(
        [center + egui::vec2(1.5, 1.5), center + egui::vec2(5.5, 5.5)],
        stroke,
    );
}

#[derive(Clone, Copy)]
enum ToolIcon {
    Home,
    Credential,
}

impl ToolIcon {
    fn atom(self, selected: bool) -> egui::Atom<'static> {
        egui::Atom::paint(egui::Vec2::splat(16.0), move |ui, args| {
            let p = args.rect.center();
            let palette = design::Palette::new(ui.visuals().dark_mode);
            let color = if selected {
                palette.accent
            } else {
                palette.secondary
            };
            let stroke = egui::Stroke::new(1.35, color);
            let pt = |x, y| p + egui::vec2(x, y);
            let painter = ui.painter();
            match self {
                Self::Home => design::home_glyph(painter, args.rect, color),
                Self::Credential => {
                    painter.rect_stroke(
                        egui::Rect::from_center_size(p, egui::vec2(15.0, 11.0)),
                        2,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                    painter.circle_stroke(pt(-3.0, 0.0), 1.7, stroke);
                    painter.line_segment([pt(1.0, -1.5), pt(4.0, -1.5)], stroke);
                    painter.line_segment([pt(1.0, 1.5), pt(3.0, 1.5)], stroke);
                }
            }
        })
    }
}

pub(super) fn tree_label(
    ui: &egui::Ui,
    text: &str,
    style: egui::TextStyle,
    color: egui::Color32,
    rect: egui::Rect,
) {
    let galley = egui::WidgetText::from(RichText::new(text).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width().max(1.0),
        style,
    );
    let top = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(rect.left(), top), galley, color);
}

fn collection_row(
    ui: &mut egui::Ui,
    group: &str,
    count: usize,
    expanded: bool,
    selected: bool,
    height: f32,
) -> (egui::Response, egui::Response) {
    let label = collection_ui::group_label(group);
    let p = design::Palette::new(ui.visuals().dark_mode);
    let (toggle, open) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding.x = 0.0;
            let toggle = ui.add_sized(
                [24.0, height],
                egui::Button::new("").frame(false),
            );
            let open = ui.add_sized(
                [ui.available_width(), height],
                egui::Button::selectable(selected, "").frame(false),
            );
            (toggle, open)
        })
        .inner;
    let rect = open.rect;
    let band = toggle.rect.union(rect).shrink2(egui::vec2(0.0, 3.0));
    let painter = ui.painter();
    let fill = if selected { p.selected } else { p.hover };
    painter.rect_filled(band, 4, fill);
    if selected {
        let marker = egui::Rect::from_center_size(
            band.left_center() + egui::vec2(1.5, 0.0),
            egui::vec2(3.0, (band.height() - 10.0).max(4.0)),
        );
        painter.rect_filled(marker, 1.5, p.accent);
    }
    for action in [&toggle, &open] {
        if action.clicked() {
            action.request_focus();
        }
        if action.has_focus() || action.hovered() {
            let stroke = if action.has_focus() {
                (1.5, p.accent)
            } else {
                (1.0, p.secondary)
            };
            painter.rect_stroke(
                action.rect.intersect(band).shrink(1.0), 3, stroke, egui::StrokeKind::Inside,
            );
        }
    }
    let center = toggle.rect.center() - egui::vec2(7.5, 0.0);
    let point = |x, y| center + egui::vec2(x, y);
    let stroke = egui::Stroke::new(1.5, p.secondary);
    let chevron = if expanded {
        [point(4.0, -2.0), point(7.5, 1.5), point(11.0, -2.0)]
    } else {
        [point(6.0, -3.5), point(9.5, 0.0), point(6.0, 3.5)]
    };
    ui.painter()
        .add(egui::Shape::line(chevron.to_vec(), stroke));
    let point = |x, y| rect.left_center() + egui::vec2(x, y);
    let folder = vec![
        point(3.0, -5.0),
        point(8.0, -5.0),
        point(10.0, -3.0),
        point(17.0, -3.0),
        point(17.0, 5.0),
        point(3.0, 5.0),
    ];
    ui.painter().add(egui::Shape::closed_line(
        folder,
        egui::Stroke::new(1.4, if selected { p.accent } else { p.secondary }),
    ));
    let count_text = ui.painter().text(
        rect.right_center() - egui::vec2(10.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        count.to_string(),
        egui::TextStyle::Small.resolve(ui.style()),
        p.secondary,
    );
    tree_label(
        ui,
        label,
        egui::TextStyle::Button,
        if selected { p.accent } else { p.text },
        egui::Rect::from_x_y_ranges(
            (rect.left() + 24.0)..=(count_text.left() - 6.0),
            rect.y_range(),
        ),
    );
    let name = format!("{label}, {count} Server");
    let action = if expanded { "zuklappen" } else { "aufklappen" };
    let toggle_label = format!("{label} {action}");
    toggle.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::DisclosureTriangle,
            ui.is_enabled(),
            &toggle_label,
        )
    });
    ui.ctx()
        .accesskit_node_builder(toggle.id, |node| node.set_expanded(expanded));
    (
        toggle.on_hover_text(toggle_label),
        open.accessible_name(format!("Sammlung öffnen: {name}"))
            .on_hover_text(name),
    )
}

pub(super) enum RowLayout {
    Tree { selected: bool, compact: bool, last_child: bool },
    Shortcut,
}

pub(super) fn server_row(
    ui: &mut egui::Ui,
    name: &str,
    host: &str,
    favorite: bool,
    height: f32,
    layout: RowLayout,
) -> egui::Response {
    let (selected, compact, indent, branch) = match layout {
        RowLayout::Tree { selected, compact, last_child } => {
            (selected, compact, 36.0, Some(last_child))
        }
        RowLayout::Shortcut => (false, false, 20.0, None),
    };
    let p = design::Palette::new(ui.visuals().dark_mode);
    let response = design::nav(ui, selected, "", height);
    let rect = response.rect;
    if let Some(last_child) = branch {
        // Continue the guide on every visible row, even when the folder is scrolled out.
        let x = rect.left() + 12.0;
        let y = rect.center().y;
        let bottom = if last_child { y } else { rect.bottom() };
        ui.painter().vline(x, rect.top()..=bottom, (1.0, p.border));
        ui.painter().hline(x..=x + 10.0, y, (1.0, p.border));
        if response.has_focus() {
            ui.painter().rect_stroke(rect.shrink(1.0), 4, (1.5, p.accent), egui::StrokeKind::Inside);
        }
    }
    let center = rect.left_center() + egui::vec2(indent, 0.0);
    design::server_glyph(
        ui.painter(),
        egui::Rect::from_center_size(center, egui::vec2(16.0, 14.0)),
        if selected { p.accent } else { p.secondary },
    );
    let right = if favorite {
        design::favorite_glyph(ui.painter(), rect.right_center() - egui::vec2(15.0, 0.0), p.accent);
        rect.right() - 29.0
    } else {
        rect.right() - 7.0
    };
    let body = rect.with_min_x(center.x + 17.0).with_max_x(right);
    let name_color = if selected { p.accent } else { p.text };
    if compact || host.is_empty() {
        tree_label(ui, name, egui::TextStyle::Button, name_color, body);
    } else {
        let middle = rect.center().y + 1.0;
        tree_label(ui, name, egui::TextStyle::Button, name_color, body.with_max_y(middle));
        tree_label(ui, host, egui::TextStyle::Small, p.secondary, body.with_min_y(middle));
    }
    let mut label = format!("{name}\n{host}");
    if favorite {
        label.push_str("\nFavorit");
    }
    response.accessible_name(format!("Server öffnen, {label}")).on_hover_text(label)
}

pub(super) fn result_row(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    description: &str,
    height: f32,
) -> egui::Response {
    let response = design::nav(ui, selected, "", height);
    let bounds = response.rect.shrink2(egui::vec2(12.0, 0.0));
    let (title, detail) = if height < 42.0 {
        let split = bounds.left() + bounds.width() * 0.54;
        (bounds.with_max_x(split - 10.0), bounds.with_min_x(split))
    } else {
        let middle = bounds.center().y + 1.0;
        (bounds.with_max_y(middle), bounds.with_min_y(middle))
    };
    tree_label(ui, label, egui::TextStyle::Button, ui.visuals().text_color(), title);
    tree_label(ui, description, egui::TextStyle::Small, ui.visuals().weak_text_color(), detail);
    let label = format!("{label}\n{description}");
    response.accessible_name(label.clone()).on_hover_text(label)
}

pub(super) fn search_shortcut(events: &[egui::Event], remote: bool) -> bool {
    events.iter().any(|event| {
        matches!(event,
        egui::Event::Key { key: egui::Key::K, pressed: true, modifiers, .. }
        if modifiers.command && (!remote || modifiers.shift))
    })
}

// Compare digit runs without parsing integers, including arbitrarily long server numbers.
pub(super) fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.to_lowercase();
    let b = b.to_lowercase();
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (start_a, start_b) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let aa = &a[start_a..i];
            let bb = &b[start_b..j];
            let aa = &aa[aa
                .iter()
                .position(|v| *v != b'0')
                .unwrap_or(aa.len().saturating_sub(1))..];
            let bb = &bb[bb
                .iter()
                .position(|v| *v != b'0')
                .unwrap_or(bb.len().saturating_sub(1))..];
            let order = aa.len().cmp(&bb.len()).then_with(|| aa.cmp(bb));
            if !order.is_eq() {
                return order;
            }
        } else {
            let order = a[i].cmp(&b[j]);
            if !order.is_eq() {
                return order;
            }
            i += 1;
            j += 1;
        }
    }
    a.len().cmp(&b.len())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collection_arrow_and_name_have_separate_click_and_keyboard_targets() {
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>, focus_name: bool| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut result = None;
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_width(220.0);
                let (arrow, name) = collection_row(ui, "Labor", 2, true, false, 32.0);
                if arrow.clicked() {
                    assert!(arrow.has_focus(), "A click must leave the disclosure ready for arrow keys");
                }
                if name.clicked() {
                    assert!(name.has_focus(), "A click must give the collection name keyboard focus");
                }
                if focus_name {
                    name.request_focus();
                }
                result = Some((arrow.rect, name.rect, arrow.clicked(), name.clicked()));
            });
            output.textures_delta.clear();
            result.unwrap()
        };
        let (arrow, name, _, _) = frame(vec![], false);
        assert!(arrow.right() <= name.left());
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for (target, toggle, open) in [(arrow.center(), true, false), (name.center(), false, true)]
        {
            frame(
                vec![egui::Event::PointerMoved(target), pointer(target, true)],
                false,
            );
            let (_, _, toggled, opened) = frame(vec![pointer(target, false)], false);
            assert_eq!((toggled, opened), (toggle, open));
        }
        frame(vec![], true);
        let (_, _, toggle, open) = frame(
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        assert!(open && !toggle);
    }

    #[test]
    fn keyboard_opens_a_filtered_hit_and_moves_from_the_focused_row() {
        let mut list = server_list::ServerList::new(&[
            json!({"id":"1","name":"Node 1","project":"A"}),
            json!({"id":"2","name":"Node 2","project":"A"}),
            json!({"id":"hidden","name":"Node 2b","project":"B"}),
            json!({"id":"3","name":"Node 3","project":"C"}),
        ]);
        list.filter("node", None, "", false, false);
        list.build_tree(&HashSet::from(["B".to_owned()]));
        let context = egui::Context::default();
        let mut state = SearchState::default();
        let mut selected = String::from("outside");
        let mut search_input = String::from("node");
        let mut drive = |key: egui::Key, from_search: bool| {
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            let mut frame = context.run_ui(input, |ui| {
                let search = ui.add(egui::TextEdit::singleline(&mut search_input).return_key(None));
                let second = ui.button("Node 2");
                if from_search {
                    search.request_focus();
                } else {
                    second.request_focus();
                    state.row_focus = Some((second.id, "2".into()));
                }
                assert!(state.navigate_results(ui, search.has_focus(), &list, &mut selected));
            });
            frame.textures_delta.clear();
            (selected.clone(), state.focus_selected_row)
        };
        assert_eq!(drive(egui::Key::Enter, true), ("1".into(), true));
        assert_eq!(drive(egui::Key::ArrowDown, true), ("2".into(), false));
        assert_eq!(drive(egui::Key::ArrowUp, true), ("1".into(), false));
        assert_eq!(drive(egui::Key::ArrowDown, false), ("3".into(), true));
    }

    #[test]
    fn search_shortcut_keeps_key_event_modifiers_after_release() {
        let mut key = egui::Event::Key {
            key: egui::Key::K,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        assert!(search_shortcut(&[key.clone()], false));
        assert!(!search_shortcut(&[key.clone()], true));
        if let egui::Event::Key { modifiers, .. } = &mut key {
            modifiers.shift = true;
        }
        let release = egui::Event::Key {
            key: egui::Key::K,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(search_shortcut(&[key, release.clone()], true));
        assert!(!search_shortcut(&[release], false));
    }
    #[test]
    fn natural_server_names() {
        assert!(natural_cmp("apps-2", "apps-10").is_lt());
        assert!(natural_cmp("Apps-9", "apps-12").is_lt());
        assert!(natural_cmp("a99999999999999999999", "a100000000000000000000").is_lt());
    }
}
