use super::*;
use std::collections::{BTreeMap, BTreeSet};

const FIELDS: [(&str, &str); 8] = [
    ("project", "Sammlung"), ("environment", "Umgebung"), ("os", "Betriebssystem"),
    ("role", "Rolle"), ("purpose", "Zweck"), ("owner", "Verantwortlich"),
    ("network", "Netzwerk"), ("services", "Dienste"),
];

#[derive(Default)]
pub struct InventoryDraft {
    servers: BTreeSet<String>,
    fields: BTreeSet<String>,
    notes: BTreeMap<String, BTreeSet<String>>,
    pub preview: Option<Value>,
    pub requested: bool,
}

fn select(ui: &mut egui::Ui, selected: &mut BTreeSet<String>, id: &str, label: &str) -> bool {
    let mut on = selected.contains(id);
    if !ui.checkbox(&mut on, label).changed() {
        return false;
    }
    if on { selected.insert(id.into()); } else { selected.remove(id); }
    true
}

impl InventoryDraft {
    pub fn selection(&self) -> Value {
        json!({"servers":self.servers, "fields":self.fields, "notes":self.notes})
    }

    pub fn receive(&mut self, result: Value) {
        if result["selection"] == self.selection() {
            self.preview = Some(result);
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, snapshot: &Value) -> bool {
        ui.separator();
        ui.strong("Server und Notizen für das Supportteam");
        ui.label("Jeder ausgewählte Server enthält Name, Adresse, Port und Protokoll. Notiztexte werden vollständig übernommen. Prüfe sie vor der Freigabe auf vertrauliche Angaben.");
        let mut changed = false;
        if let Some(servers) = snapshot["servers"].as_array() {
            for server in servers {
                let id = s(server, "id");
                ui.push_id(&id, |ui| {
                    if select(ui, &mut self.servers, &id, &format!("{} · {}", s(server, "name"), s(server, "host"))) {
                        if !self.servers.contains(&id) { self.notes.remove(&id); }
                        changed = true;
                    }
                    if self.servers.contains(&id) && let Some(notes) = server["notes"].as_array().filter(|n| !n.is_empty()) {
                        ui.collapsing("Notizen auswählen", |ui| {
                            for note in notes {
                                let note_id = s(note, "id");
                                let label = format!("{}{}", s(note, "title"), if note["archived"] == true { " (Archiv)" } else { "" });
                                ui.push_id(&note_id, |ui| {
                                    changed |= select(ui, self.notes.entry(id.clone()).or_default(), &note_id, &label);
                                });
                            }
                            if self.notes.get(&id).is_some_and(BTreeSet::is_empty) { self.notes.remove(&id); }
                        });
                    }
                });
            }
        }
        ui.strong("Zusätzliche Serverfelder");
        ui.horizontal_wrapped(|ui| {
            for (key, label) in FIELDS { changed |= select(ui, &mut self.fields, key, label); }
        });
        if changed { self.preview = None; }
        if ui.add_enabled(!self.servers.is_empty(), egui::Button::new("Inventarvorschau prüfen")).clicked() {
            self.requested = true;
        }
        if let Some(preview) = &self.preview {
            ui.strong("Diese Daten werden freigegeben");
            for server in preview["servers"].as_array().into_iter().flatten() {
                ui.separator();
                ui.strong(s(server, "name"));
                ui.label(format!("{} · {} · Port {}", s(server, "host"), s(server, "protocol"), server["port"]));
                for (key, label) in FIELDS {
                    if self.fields.contains(key) {
                        let value = if let Some(values) = server[key].as_array() {
                            values.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
                        } else { s(server, key) };
                        ui.label(format!("{label}: {value}"));
                    }
                }
                for note in server["notes"].as_array().into_iter().flatten() {
                    ui.strong(s(note, "title"));
                    ui.label(format!("{}{}", s(note, "date"), if note["archived"] == true { " · Archiv" } else { "" }));
                    ui.label(s(note, "text"));
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_form_requires_a_preview_matching_the_selection() {
        let mut form = Form::new("Inventar", "team-create").confirm("Freigeben");
        let mut draft = InventoryDraft::default();
        assert_eq!(draft.selection(), json!({"servers":[], "fields":[], "notes":{}}));
        draft.servers.insert("server".into());
        draft.fields.insert("os".into());
        let old = draft.selection();
        draft.notes.entry("server".into()).or_default().insert("note".into());
        draft.receive(json!({"selection":old, "digest":"stale"}));
        assert!(draft.preview.is_none());
        form.inventory = Some(draft);
        assert!(form.payload().is_err());
        let selection = form.inventory.as_ref().unwrap().selection();
        form.inventory.as_mut().unwrap().receive(json!({"selection":selection, "digest":"reviewed"}));
        let payload = form.payload().unwrap();
        assert_eq!(payload["inventory"], selection);
        assert_eq!(payload["inventoryDigest"], "reviewed");
        assert_eq!(payload["confirmed"], false);
        assert!(payload.get("shareLocal").is_none());
    }
}
