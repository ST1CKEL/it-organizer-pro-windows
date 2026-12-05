use super::*;

impl App {
    pub(super) fn import_actions(&mut self, ui: &mut egui::Ui, value: &Value) -> bool {
        let conflicts = list(value, "replaceImpact");
        if design::primary(ui, "Als neue Einträge importieren").clicked() {
            self.call("apply-import", json!({"id":value["id"], "mode":"copy"}));
            return true;
        }
        if ui.button("Vorhandene überspringen").clicked() {
            self.call("apply-import", json!({"id":value["id"], "mode":"skip"}));
            return true;
        }
        if !conflicts.is_empty() && ui.button("Ersetzen vorbereiten").clicked() {
            self.form = Some(replace_form(value, &conflicts));
            return true;
        }
        false
    }
}

fn replace_form(value: &Value, conflicts: &[Value]) -> Form {
    let local: u64 = conflicts.iter().filter_map(|c| c["localCredentials"].as_u64()).sum();
    let mut form = Form::new("Vorhandene Server ersetzen", "apply-import");
    if local > 0 {
        form = form.field("credentialMode", "Zugänge der betroffenen Server", "keep", Kind::Choice(vec![
            ("keep".into(), "Lokale Zugänge behalten und neue aus dem Paket ergänzen".into()),
            ("replace".into(), format!("Alle {local} lokalen Zugänge entfernen und nur Paket-Zugänge übernehmen")),
        ]));
    }
    let details = conflicts.iter().map(|c| format!(
        "{}\nNotizen {} → {} · Git-Repositories {} → {}\nLokale Zugänge: {} · Im Paket: {} · Davon zusätzlich: {} · Beim Behalten entfallende Git-Zuordnungen: {}",
        s(c, "name"), c["localNotes"], c["packageNotes"], c["localRepositories"], c["packageRepositories"],
        c["localCredentials"], c["packageCredentials"], c["additionalCredentials"], c["detachedCredentials"],
    )).collect::<Vec<_>>().join("\n\n");
    form.notice = Some(format!("Die Serverdaten werden durch die Paketversion ersetzt. Angaben je Server zeigen den bisherigen Stand und den Paketinhalt.\n\n{details}"));
    form.confirm("Die aufgeführten Server mit der gewählten Zugangsoption ersetzen.")
        .args(json!({"id":value["id"], "mode":"replace"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_defaults_to_keeping_credentials_and_requires_explicit_deletion() {
        let impact = json!({"name":"Inventar", "localCredentials":2, "packageCredentials":0,
            "additionalCredentials":0, "detachedCredentials":1, "localNotes":0, "packageNotes":1,
            "localRepositories":1, "packageRepositories":0});
        let mut form = replace_form(&json!({"id":"preview123"}), &[impact]);
        assert!(form.notice.as_ref().unwrap().contains("Lokale Zugänge: 2 · Im Paket: 0"));
        assert!(!form.confirmed);
        assert_eq!(form.payload().unwrap()["credentialMode"], "keep");
        form.fields[0].value = "replace".into();
        form.confirmed = true;
        let payload = form.payload().unwrap();
        assert_eq!(payload["credentialMode"], "replace");
        assert_eq!(payload["confirmed"], true);
    }
}
