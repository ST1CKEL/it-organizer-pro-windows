//! Real paginated comparison, full-value reading and more than one selection batch.
use super::*;
use std::sync::Mutex;
#[derive(Default)]
struct State {
    step: u8,
    started: Option<Instant>,
    long_key: String,
    visited: usize,
}
static STATE: Mutex<State> = Mutex::new(State {
    step: 0,
    started: None,
    long_key: String::new(),
    visited: 0,
});
fn activate(ctx: &egui::Context, name: &str) -> bool {
    let id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique(("team-action", name))));
    let enabled = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(("team-enabled", name))))
        .unwrap_or(false);
    if let Some(id) = id.filter(|_| enabled) {
        ctx.memory_mut(|m| m.request_focus(id));
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        });
        true
    } else {
        false
    }
}
pub fn drive(app: &mut App, ctx: &egui::Context) {
    let config: Value = serde_json::from_slice(
        &std::fs::read(std::env::var("ITOP_UI_COMPARISON_CONFIG").unwrap()).unwrap(),
    )
    .unwrap();
    let mut state = STATE.lock().unwrap();
    let start = *state.started.get_or_insert_with(Instant::now);
    assert!(
        start.elapsed() < Duration::from_secs(140),
        "large comparison timed out at {}: {}",
        state.step,
        app.error
    );
    assert!(
        app.error.is_empty(),
        "large comparison failed: {}",
        app.error
    );
    if !app.unlocked {
        return;
    }
    let old = state.step;
    match state.step {
        0 => {
            app.select_workspace(&s(&config, "profile"), false);
            state.step = 1;
        }
        1 if app.snapshot["context"]["shared"] == true && !app.teams.switching => {
            app.section = Section::Workspaces;
            app.teams.page = team_ui::WorkspacePage::People;
            state.step = 2;
        }
        2 if activate(ctx, "compare") => state.step = 3,
        3 if app.teams.comparison.is_some() => {
            let view = app.teams.comparison.as_ref().unwrap();
            assert!(view["conflictsTotal"].as_u64().unwrap() > 100);
            let row = list(view, "conflicts")
                .into_iter()
                .find(|v| s(v, "key").contains(&s(&config, "longNote")))
                .unwrap();
            assert!(s(&row, "title").contains("Notiz 0"));
            state.long_key = s(&row, "key");
            if activate(ctx, &format!("read-conflict-{}-mine", state.long_key)) {
                state.step = 4;
            }
        }
        4 if app
            .teams
            .detail
            .as_ref()
            .is_some_and(|d| d.requested.is_none()) =>
        {
            assert!(
                s(&app.teams.detail.as_ref().unwrap().data, "text").starts_with("Entwurf Grüße")
            );
            if activate(ctx, "comparison-value-next") {
                state.step = 5;
            }
        }
        5 if app.teams.detail.as_ref().is_some_and(|d| {
            d.requested.is_none() && d.data["offset"].as_u64().unwrap_or(0) > 0
        }) =>
        {
            assert!(!s(&app.teams.detail.as_ref().unwrap().data, "text").contains('\u{fffd}'));
            if activate(ctx, "comparison-value-back") {
                state.step = 6;
            }
        }
        6 if app.teams.detail.is_none() => {
            let view = app.teams.comparison.as_ref().unwrap().clone();
            let rows = list(&view, "conflicts");
            if let Some(row) = rows
                .iter()
                .find(|r| app.teams.choices.get(&s(r, "key")).map(String::as_str) != Some("mine"))
            {
                activate(ctx, &format!("mine-{}", s(row, "key")));
            } else if view["conflictOffset"].as_u64().unwrap_or(0) == 0 && state.visited == 0 {
                if activate(ctx, "conflicts-next") {
                    state.step = 7;
                }
            } else {
                state.visited += 1;
                let offset = view["conflictOffset"].as_u64().unwrap_or(0);
                if offset + (rows.len() as u64) < view["conflictsTotal"].as_u64().unwrap() {
                    activate(ctx, "conflicts-next");
                } else if app.teams.choices.len()
                    == view["conflictsTotal"].as_u64().unwrap() as usize
                    && activate(ctx, "apply-merge")
                {
                    state.step = 10;
                }
            }
        }
        7 if app
            .teams
            .comparison
            .as_ref()
            .is_some_and(|v| v["conflictOffset"].as_u64().unwrap_or(0) > 0) =>
        {
            if activate(ctx, "conflicts-previous") {
                state.step = 8;
            }
        }
        8 if app
            .teams
            .comparison
            .as_ref()
            .is_some_and(|v| v["conflictOffset"] == 0) =>
        {
            let view = app.teams.comparison.as_ref().unwrap();
            assert!(
                list(view, "conflicts").iter().all(|r| app
                    .teams
                    .choices
                    .get(&s(r, "key"))
                    .map(String::as_str)
                    == Some("mine"))
            );
            state.visited = 1;
            if activate(ctx, "conflicts-next") {
                state.step = 9;
            }
        }
        9 if app
            .teams
            .comparison
            .as_ref()
            .is_some_and(|v| v["conflictOffset"].as_u64().unwrap_or(0) > 0) =>
        {
            state.step = 6
        }
        10 if app.teams.comparison.is_none()
            && s(&app.snapshot["context"], "pending").is_empty() =>
        {
            let server = &app.snapshot["servers"][0];
            let notes = server["notes"].as_array().expect("merged server notes");
            assert_eq!(notes.len(), 110);
            assert!(
                notes.iter().all(|n| s(n, "text").starts_with("Entwurf"))
            );
            std::fs::write(PathBuf::from(s(&config,"output")).join("result.json"),json!({"actualComparisonPages":true,"fullValueNextSection":true,"selectionSurvivesBackwardPaging":true,"moreThanOneChoiceBatch":true,"all110NotesPreserved":true}).to_string()).unwrap();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            state.step = 11;
        }
        _ => {}
    }
    if old != state.step {
        eprintln!("COMPARISON stage {old} -> {}", state.step);
    }
}
