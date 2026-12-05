//! Opt-in synthetic visual fixtures. Live team acceptance is separate.
use super::*;
pub fn fixture(app: &mut App, _ctx: &egui::Context) {
    let view = std::env::var("ITOP_UI_VIEW").unwrap_or_default();
    if !view.starts_with("team-") || !app.unlocked {
        return;
    }
    if app.snapshot["context"]["shared"] != true {
        app.snapshot["context"] = json!({"id":"visual-team","name":"Infrastruktur und Betrieb – gemeinsamer Arbeitsbereich",
            "shared":true,"role":"admin","connection":"online","revision":12,"readOnly":false,"pending":"","memberId":"visual-self",
            "profiles":[{"id":"visual-team","teamId":"visual-team-id","name":"Infrastruktur und Betrieb – gemeinsamer Arbeitsbereich","memberName":"Alex","address":"https://team.example.invalid/","joined":true,"cached":true},
                {"id":"visual-prepared","name":"Vorbereiteter Zugang","memberName":"","joined":false,"recipient":"age1q0e4r6y8t9u2i3o5p7a0s2d4f6g8h0j2k4l6z8x0c2v4b6n8m0q2w4e6r8","pending":""}],
            "members":[{"id":"visual-self","name":"Alex · Infrastruktur","role":"admin","recipient":"public-only"},
                {"id":"visual-member","name":"Robin · sehr langer Name für die gemeinsame Administration","role":"editor","recipient":"public-only-two"}],
            "invitations":[{"id":"visual-invitation","name":"Sam · Dokumentation","role":"reader","recipient":"public-only-three","expiresAt":1999999999}]});
        if matches!(
            view.as_str(),
            "team-conflicts" | "team-paged" | "team-value"
        ) {
            app.snapshot["context"]["pending"] = json!("write");
            app.snapshot["context"]["readOnly"] = json!(true);
            app.teams.comparison = Some(
                json!({"pendingId":"visual-pending","baseRevision":10,"currentRevision":12,
                "entries":[{"key":"/servers/visual-server","collection":"servers","title":"Produktionsserver Berlin","localChanged":true,"remoteChanged":true,
                "before":{"name":"Produktionsserver Berlin","host":"192.0.2.10","owner":"IT"},"mine":{"name":"Produktionsserver Berlin","host":"192.0.2.10","owner":"Betrieb"},"theirs":{"name":"Produktionsserver Berlin","host":"192.0.2.10","owner":"Plattformteam"}}],
                "conflicts":[{"key":"/servers/visual-server/owner","collection":"servers","title":"Produktionsserver Berlin","field":"owner","before":"IT","mine":"Betrieb","theirs":"Plattformteam","hidden":false},
                    {"key":"/credentials/visual-login/secret","collection":"credentials","title":"Dienstzugang","field":"secret","before":"Gespeicherter Inhalt (verborgen)","mine":"Gespeicherter Inhalt (verborgen)","theirs":"Gespeicherter Inhalt (verborgen)","hidden":true}]}),
            );
            if view == "team-paged" {
                let comparison = app.teams.comparison.as_mut().unwrap();
                comparison["comparisonId"] = json!("visual-comparison");
                comparison["entriesTotal"] = json!(200);
                comparison["conflictsTotal"] = json!(80);
                comparison["entryOffset"] = json!(0);
                comparison["conflictOffset"] = json!(0);
                comparison["conflicts"][0]["valueInfo"] = json!({"mine":{"truncated":true}});
                comparison["conflicts"][0]["mine"]=json!("Betriebsdokumentation für mehrere Server. Wartungsfenster und Zuständigkeiten gemeinsam prüfen.\n".repeat(12));
            }
            if view == "team-value" {
                app.comparison_value_fixture();
            }
        }
        if view == "team-readonly" {
            app.snapshot["context"]["role"] = json!("reader");
            app.snapshot["context"]["readOnly"] = json!(true);
        }
        if view == "team-long" {
            app.snapshot["context"]["name"] = json!(
                "Infrastruktur und Betrieb in mehreren Regionen mit gemeinsam verwalteten Servern und besonders langem Arbeitsbereichsnamen 2026"
            );
        }
        if view == "team-join" {
            let profile = list(&app.snapshot["context"], "profiles")[1].clone();
            let mut form=Form::new("Gemeinsamem Arbeitsbereich beitreten","team-join").args(json!({"profileId":profile["id"]}))
                .field("_recipient","Dein öffentlicher Empfangsschlüssel",s(&profile,"recipient"),Kind::ReadOnly)
                .field("invitation","Einladungscode","",Kind::Password).confirm("Der Einladung dieses Teamdienstes vertrauen und dem gemeinsamen Arbeitsbereich beitreten.");
            form.notice = Some(
                "Die Einladung muss für diesen Empfangsschlüssel erstellt worden sein.".into(),
            );
            app.form = Some(form);
        }
    }
    app.section = Section::Workspaces;
    if view == "team-members" || view == "team-readonly" || view == "team-long" {
        app.teams.page = team_ui::WorkspacePage::People;
    }
}
