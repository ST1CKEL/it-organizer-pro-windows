#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod bridge;
mod branding;
mod collection_ui;
mod commands;
mod comparison_ui;
mod design;
mod dialog_ui;
mod documentation_ui;
mod fonts;
mod forms;
mod home_ui;
mod import_ui;
mod inventory_ui;
mod lock_ui;
mod maintenance;
mod navigation;
mod preferences;
mod preview_ui;
mod search;
mod server_list;
mod settings_ui;
mod system_appearance;
mod team_ui;
mod terminal;
mod vault_ui;
mod vnc_pointer;
mod wire;
mod workspace_ui;
use base64::Engine;
use navigation::{SearchState, Section};
#[cfg(feature = "ui-test")]
mod ui_command_test;
#[cfg(feature = "ui-test")]
mod ui_comparison_test;
#[cfg(feature = "ui-test")]
mod ui_large_rpc_test;
#[cfg(feature = "ui-test")]
mod ui_live_test;
#[cfg(feature = "ui-test")]
mod ui_lock_test;
#[cfg(feature = "ui-test")]
mod ui_team_live;
#[cfg(feature = "ui-test")]
mod ui_team_test;
#[cfg(feature = "ui-test")]
mod ui_test;
#[cfg(feature = "ui-test")]
mod ui_theme_test;
use bridge::Bridge;
use eframe::egui::{self, RichText};
use forms::{Form, Kind, list, s};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};
use zeroize::Zeroize;
#[derive(Default)]
struct VncDraft {
    target: String,
    profile: Value,
    password: zeroize::Zeroizing<String>,
}
impl VncDraft {
    fn bind(&mut self, server: &Value) {
        if server["id"] != self.target || self.profile != server["vnc"] {
            self.password.zeroize();
            self.target = s(server, "id");
            self.profile = server["vnc"].clone();
        }
    }
    fn clear(&mut self) {
        self.password.zeroize();
        self.target.clear();
        self.profile = Value::Null;
    }
}
struct App {
    branding: branding::Branding,
    ssh_connected: bool,
    ssh_server: String,
    ssh_pending: Vec<u8>,
    remote_poll: Instant,
    vnc_connected: bool,
    vnc_server: String,
    vnc_draft: VncDraft,
    vnc_texture: Option<egui::TextureHandle>,
    vnc_size: [usize; 2],
    vnc_pending: Option<egui::ColorImage>,
    vnc_input: vnc_pointer::VncInput,
    clipboard: Option<arboard::Clipboard>,
    clipboard_owner: Option<([u8; 32], Instant)>,
    #[cfg(feature = "ui-test")]
    test_frames: usize,
    #[cfg(feature = "ui-test")]
    test_started: bool,
    #[cfg(feature = "ui-test")]
    test_captured: bool,
    update: Option<Value>,
    update_error: Option<String>,
    bridge: Option<Bridge>,
    snapshot: Value,
    status: Value,
    selected: String,
    section: Section,
    session_origin: Option<(Section, String)>,
    settings_page: settings_ui::Page,
    search: SearchState,
    sidebar_open: bool,
    sidebar_initialized: bool,
    environment: String,
    maintenance_filter: maintenance::AgendaFilter,
    credential_kind: String,
    credential_server: String,
    vault_selection: vault_ui::Selection,
    copy_requested: bool,
    review_approval: Option<String>,
    ssh_session: String,
    vnc_session: String,
    terminal: terminal::Terminal,
    collection: Option<String>,
    favorites: bool,
    archived: bool,
    password: String,
    confirm: String,
    error: String,
    message: String,
    form: Option<Form>,
    busy: HashSet<String>,
    last_poll: Instant,
    last_activity: Instant,
    epoch: u64,
    unlocked: bool,
    dark: bool,
    system_appearance: system_appearance::SystemAppearance,
    preferences: preferences::Preferences,
    preferences_dir: PathBuf,
    commands: commands::Commands,
    teams: team_ui::Teams,
    secret: String,
    secret_until: Instant,
    output: Option<(String, String)>,
    pending_preview: Option<Value>,
    scan: Option<Value>,
    documents: documentation_ui::Documents,
    home_index: Option<home_ui::HomeIndex>,
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let dir = directories::ProjectDirs::from("de", "StickelbroeckLabs", "ITOrganizerProNative")
            .map(|d| d.config_dir().to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let preferences = preferences::Preferences::load(&dir);
        let dark = preferences.theme.dark(cc.egui_ctx.system_theme());
        cc.egui_ctx.set_fonts(fonts::definitions());
        let mut app = Self {
            branding: branding::Branding::new(&cc.egui_ctx),
            ssh_connected: false,
            ssh_server: String::new(),
            ssh_pending: Vec::new(),
            remote_poll: Instant::now(),
            vnc_connected: false,
            vnc_server: String::new(),
            vnc_draft: VncDraft::default(),
            vnc_texture: None,
            vnc_size: [0, 0],
            vnc_pending: None,
            vnc_input: Default::default(),
            clipboard: arboard::Clipboard::new().ok(),
            clipboard_owner: None,
            #[cfg(feature = "ui-test")]
            test_frames: 0,
            #[cfg(feature = "ui-test")]
            test_started: false,
            #[cfg(feature = "ui-test")]
            test_captured: false,
            update: None,
            update_error: None,
            bridge: None,
            snapshot: json!({}),
            status: json!({}),
            selected: String::new(),
            section: Section::Home,
            session_origin: None,
            settings_page: settings_ui::Page::default(),
            search: SearchState::default(),
            sidebar_open: true,
            sidebar_initialized: false,
            environment: String::new(),
            maintenance_filter: Default::default(),
            credential_kind: String::new(),
            credential_server: String::new(),
            vault_selection: Default::default(),
            copy_requested: false,
            review_approval: None,
            ssh_session: String::new(),
            vnc_session: String::new(),
            terminal: terminal::Terminal::default(),
            collection: None,
            favorites: false,
            archived: false,
            password: String::new(),
            confirm: String::new(),
            error: String::new(),
            message: String::new(),
            form: None,
            busy: HashSet::new(),
            last_poll: Instant::now() - Duration::from_secs(10),
            last_activity: Instant::now(),
            epoch: 0,
            unlocked: false,
            dark,
            system_appearance: system_appearance::SystemAppearance::start(cc.egui_ctx.clone()),
            preferences,
            preferences_dir: dir,
            commands: commands::Commands::default(),
            teams: team_ui::Teams::default(),
            secret: String::new(),
            secret_until: Instant::now(),
            output: None,
            pending_preview: None,
            scan: None,
            documents: Default::default(),
            home_index: None,
        };
        app.style(&cc.egui_ctx);
        match Bridge::start(cc.egui_ctx.clone()) {
            Ok(b) => app.bridge = Some(b),
            Err(e) => app.error = e,
        }
        app.call("status", json!({}));
        app
    }
    fn style(&self, ctx: &egui::Context) {
        design::apply(
            ctx,
            self.dark,
            self.preferences.density,
            self.preferences.reduce_motion,
        );
    }
    fn save_preferences(&mut self, ctx: &egui::Context) {
        self.dark = self.preferences.theme.dark(self.system_theme(ctx));
        self.style(ctx);
        if let Err(error) = self.preferences.save(&self.preferences_dir) {
            self.error = format!("Anzeigeeinstellungen konnten nicht gespeichert werden: {error}");
        }
    }
    fn system_theme(&self, ctx: &egui::Context) -> Option<egui::Theme> {
        self.system_appearance
            .current()
            .or_else(|| ctx.system_theme())
    }
    fn call(&mut self, method: &str, args: Value) {
        let origin = args.get("requestId").and_then(Value::as_u64);
        self.dispatch(method, args, origin);
    }
    fn foreground_operation_running(&self) -> bool {
        self.busy.iter().any(|method| {
            !matches!(method.as_str(), "status" | "activity" | "ssh-io" | "vnc-io" | "ssh-resize")
        })
    }
    fn dispatch(&mut self, method: &str, mut args: Value, form_id: Option<u64>) {
        if team_ui::data_mutation(method) {
            if !self.can_edit() {
                self.error = "Dieser Arbeitsbereich ist schreibgeschützt. Rolle, Verbindung und unbestätigte Vorgänge unter Arbeitsbereiche prüfen.".into();
                return;
            }
            if args.get("contextId").is_none() {
                let context = &self.snapshot["context"];
                args["contextId"] = json!(if s(context, "id").is_empty() {
                    "local".into()
                } else {
                    s(context, "id")
                });
                args["baseRevision"] = json!(context["revision"].as_u64().unwrap_or(0));
            }
        }
        if let Some(b) = &self.bridge {
            if self.busy.insert(method.into()) {
                b.call(method, args, self.epoch, form_id);
            }
        }
    }
    fn clear_clipboard(&mut self) {
        if let (Some((expected, _)), Some(clipboard)) =
            (self.clipboard_owner.take(), self.clipboard.as_mut())
        {
            if let Ok(mut text) = clipboard.get_text() {
                let actual: [u8; 32] = Sha256::digest(text.as_bytes()).into();
                if actual == expected {
                    // Publishing an empty text value also works with clipboard
                    // managers that restore the previous value when ownership is lost.
                    let _ = clipboard.set_text(String::new());
                }
                text.zeroize();
            }
        }
    }
    fn apply_snapshot(&mut self, value: Value) {
        if self.snapshot["context"]["id"].is_string()
            && self.snapshot["context"]["id"] != value["context"]["id"]
        {
            self.clear_context(false);
        }
        self.unlocked = true;
        self.search.server_list = None;
        self.home_index = None;
        self.commands.invalidate_index();
        self.snapshot = value;
        self.teams.context_invalid = false;
        let servers = self.snapshot["servers"].as_array().map(Vec::as_slice).unwrap_or_default();
        if !servers.iter().any(|server| server["id"] == self.selected) {
            self.selected.clear();
            if self.section != Section::Home
                && let Some(server) = servers.iter().find(|server| server["archived"] != true)
            {
                self.selected = s(server, "id");
            }
        }
    }
    fn end_form(&mut self) {
        if let Some(form) = self.form.take() {
            let token = s(&form.args, "editToken");
            if !token.is_empty() {
                self.call("team-edit-end", json!({"editToken":token}));
            }
        }
    }
    fn clear_context(&mut self, keep_form: bool) {
        self.message.clear();
        self.error.clear();
        self.clear_clipboard();
        self.ssh_connected = false;
        self.vnc_connected = false;
        self.ssh_session.clear();
        self.vnc_session.clear();
        self.session_origin = None;
        if matches!(self.section, Section::Ssh | Section::Vnc) {
            self.section = Section::Overview;
        }
        self.terminal = terminal::Terminal::default();
        self.copy_requested = false;
        self.review_approval = None;
        self.ssh_pending.zeroize();
        self.vnc_draft.clear();
        self.vnc_texture = None;
        self.vnc_pending = None;
        self.vnc_input = Default::default();
        self.ssh_server.clear();
        self.vnc_server.clear();
        self.epoch += 1;
        // The installer waits for the application process, independently of the workspace.
        self.busy.retain(|method| method == "install-update");
        self.snapshot = json!({});
        self.home_index = None;
        self.commands.clear();
        self.update = None;
        self.update_error = None;
        self.search = SearchState::default();
        if self.section == Section::Collection {
            self.section = Section::Overview;
        }
        self.documents = Default::default();
        self.reset_server_filters();
        self.credential_server.clear();
        self.credential_kind.clear();
        self.vault_selection = Default::default();
        self.maintenance_filter = Default::default();
        self.selected.clear();
        if !keep_form {
            self.form = None;
        }
        self.secret.zeroize();
        self.output = None;
        self.scan = None;
        self.pending_preview = None;
        self.teams = team_ui::Teams::default();
        self.teams.context_invalid = true;
    }
    fn clear(&mut self) {
        self.clear_context(false);
        self.section = Section::Home;
        self.unlocked = false;
        self.password.zeroize();
        self.confirm.zeroize();
    }
    fn receive(&mut self, ctx: &egui::Context) {
        let replies = self
            .bridge
            .as_ref()
            .map(|b| b.rx.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for reply in replies {
            if reply.epoch != self.epoch
                && !matches!(
                    reply.method.as_str(),
                    "fatal" | "locked" | "workspace-changed" | "install-update"
                )
            {
                continue;
            }
            self.busy.remove(&reply.method);
            if !reply.session.is_empty()
                && ((reply.method.starts_with("ssh-") && reply.session != self.ssh_session)
                    || (reply.method.starts_with("vnc-") && reply.session != self.vnc_session))
            {
                continue;
            }
            if reply.method == "ssh-resize" && !self.ssh_connected {
                continue;
            }
            let owns_form = self.form.as_ref().is_some_and(|form| reply.form_id == Some(form.id));
            match reply.value {
                Err(e) => {
                    if matches!(reply.method.as_str(), "check-update" | "download-update" | "install-update")
                        && !e.contains("APP_LOCKED")
                    {
                        self.update_error = Some(e);
                        continue;
                    }
                    if reply.method.starts_with("team-comparison-") {
                        self.teams.submission = None;
                        if let Some(detail) = &mut self.teams.detail {
                            detail.requested = None;
                        }
                    }
                    if reply.method == "team-edit-end" {
                        continue;
                    }
                    if reply.method == "team-edit-begin" {
                        if owns_form {
                            self.form = None;
                            self.error = "Der Ausgangsstand hat sich geändert. Formular erneut öffnen; Eingaben waren noch nicht freigegeben.".into();
                            self.call("snapshot", json!({}));
                        }
                        continue;
                    }
                    if reply.method == "team-select" {
                        self.teams.switching = false;
                        self.call("snapshot", json!({}));
                    }
                    if team_ui::data_mutation(&reply.method) || reply.method.starts_with("team-") {
                        self.call("snapshot", json!({}));
                        self.call("status", json!({}));
                    }
                    if reply.method == "reveal-credential" {
                        self.copy_requested = false;
                    }
                    if e.contains("APP_LOCKED") || reply.method == "fatal" {
                        self.clear();
                        if reply.method == "fatal" {
                            // Closing stdin revokes backend grants and sessions as well.
                            self.busy.remove("install-update");
                            self.bridge = None;
                        }
                    }
                    if reply.method == "ssh-io" {
                        self.ssh_connected = false;
                    }
                    if reply.method == "vnc-io" {
                        self.vnc_connected = false;
                    }
                    self.error = e.clone();
                    if let Some(f) = self.form.as_mut().filter(|_| owns_form) {
                        f.report_error(e);
                    }
                }
                Ok(v) => match reply.method.as_str() {
                    "workspace-changed" => {
                        if self.teams.switching {
                            self.clear_clipboard();
                            self.secret.zeroize();
                        } else {
                            self.clear_context(true);
                            if let Some(form) = &mut self.form {
                                form.report_error("Teamzugang wurde geändert. Deine Eingaben bleiben geöffnet; Rolle und Mitgliedschaft unter Arbeitsbereiche prüfen.".into());
                            }
                            self.call("snapshot", json!({}));
                            self.call("status", json!({}));
                        }
                    }
                    "team-edit-begin" => {
                        if let Some(form) = &mut self.form {
                            if v["requestId"].as_u64() == Some(form.id) {
                                form.args["editToken"] = v["editToken"].clone();
                            } else {
                                self.call("team-edit-end", json!({"editToken":v["editToken"]}));
                            }
                        } else {
                            self.call("team-edit-end", json!({"editToken":v["editToken"]}));
                        }
                    }
                    "team-edit-end" => {}
                    "team-preview-invitation" => {
                        if let Some(form) = &mut self.form {
                            if form.id == v["requestId"].as_u64().unwrap_or(0) {
                                form.invitation_preview =
                                    Some((s(&v, "fingerprint"), s(&v, "address")));
                            }
                        }
                    }
                    "team-preview-inventory" => {
                        if owns_form && let Some(inventory) = self.form.as_mut().and_then(|f| f.inventory.as_mut()) {
                            inventory.receive(v);
                        }
                    }
                    "team-prepare" => {
                        self.teams.page = team_ui::WorkspacePage::Spaces;
                        if std::mem::take(&mut self.teams.prepare_create) && self.form.is_none() {
                            self.team_create_form(&v);
                        }
                        self.section = Section::Workspaces;
                        self.call("snapshot", json!({}));
                        self.call("status", json!({}));
                    }
                    "team-create" | "team-join" => {
                        self.teams.page = team_ui::WorkspacePage::Spaces;
                        if owns_form { self.end_form(); }
                        self.error.clear();
                        self.section = Section::Workspaces;
                        self.message = if reply.method == "team-create" {
                            "Gemeinsamer Arbeitsbereich erstellt. Zum Öffnen auswählen."
                        } else {
                            "Beitritt bestätigt. Zum Öffnen auswählen."
                        }
                        .into();
                        self.call("snapshot", json!({}));
                        self.call("status", json!({}));
                    }
                    "team-invitation-code" => {
                        self.secret.zeroize();
                        self.secret = v.as_str().unwrap_or_default().into();
                        self.secret_until = Instant::now() + Duration::from_secs(15);
                    }
                    "team-compare" => {
                        self.teams.comparison = Some(v);
                        self.teams.choices.clear();
                        self.teams.comparison_entries = false;
                        self.teams.detail = None;
                        self.teams.submission = None;
                        self.section = Section::Workspaces;
                        self.error.clear();
                        self.message.clear();
                        self.call("snapshot", json!({}));
                    }
                    "team-comparison-page" => {
                        if self
                            .teams
                            .comparison
                            .as_ref()
                            .is_some_and(|old| old["comparisonId"] == v["comparisonId"])
                        {
                            self.teams.comparison = Some(v);
                        }
                    }
                    "team-comparison-value" => self.receive_comparison_value(v),
                    "team-comparison-choices" => {
                        if self
                            .teams
                            .comparison
                            .as_ref()
                            .is_some_and(|old| old["comparisonId"] == v["comparisonId"])
                        {
                            self.advance_comparison_submit();
                        }
                    }
                    "team-select"
                    | "team-refresh"
                    | "team-invite"
                    | "team-revoke-member"
                    | "team-cancel-invitation"
                    | "team-resolve"
                    | "team-retry"
                    | "team-discard"
                    | "team-remove" => {
                        self.teams.switching = false;
                        if owns_form && reply.method != "team-refresh" {
                            self.end_form();
                        }
                        if matches!(reply.method.as_str(), "team-resolve" | "team-discard") {
                            self.teams.comparison = None;
                            self.teams.choices.clear();
                            self.teams.detail = None;
                            self.teams.submission = None;
                        }
                        if reply.method == "team-select" {
                            self.show_home();
                        }
                        self.apply_snapshot(v);
                        self.error.clear();
                        self.message = "Arbeitsbereich aktualisiert.".into();
                        self.call("status", json!({}));
                    }
                    "locked" => {
                        self.clear();
                        self.call("status", json!({}));
                    }
                    "status" => {
                        let open = v["workspace"]["unlocked"] == true;
                        if !open && self.unlocked {
                            self.clear();
                        }
                        let changed = open
                            && self.status["workspace"]["catalogRevision"]
                                != v["workspace"]["catalogRevision"];
                        self.status = v;
                        if changed && !self.teams.switching {
                            self.call("snapshot", json!({}));
                        }
                    }
                    "unlock" | "snapshot" => {
                        self.apply_snapshot(v);
                        self.password.zeroize();
                        self.confirm.zeroize();
                        if reply.method == "unlock" {
                            self.error.clear();
                        }
                    }
                    "lock" | "restore-backup" => {
                        self.clear();
                        self.call("status", json!({}));
                    }
                    "ssh-open" => {
                        if owns_form { self.end_form(); }
                        self.error.clear();
                        self.ssh_connected = true;
                        self.ssh_server = s(&v, "serverId");
                        self.ssh_session = s(&v, "sessionId");
                        self.terminal = terminal::Terminal::default();
                        self.ssh_pending.zeroize();
                    }
                    "ssh-resize" => {}
                    "ssh-io" => {
                        if self.ssh_session == s(&v, "sessionId") {
                            self.ssh_connected = v["connected"] == true;
                            if let Ok(bytes) = base64::engine::general_purpose::STANDARD
                                .decode(s(&v, "outputBase64"))
                            {
                                self.ssh_pending.extend(self.terminal.feed(&bytes));
                            }
                        }
                    }
                    "vnc-open" => {
                        self.error.clear();
                        self.vnc_connected = true;
                        self.vnc_server = s(&v, "serverId");
                        self.vnc_session = s(&v, "sessionId");
                        self.vnc_texture = None;
                        self.vnc_pending = None;
                        self.vnc_input = Default::default();
                    }
                    "vnc-io" => {
                        if self.vnc_session != s(&v, "sessionId") {
                            continue;
                        }
                        self.vnc_connected = v["connected"] == true;
                        if !s(&v, "error").is_empty() {
                            self.error = s(&v, "error");
                        }
                        if let Some(frame) = v["frame"].as_str() {
                            let width = v["width"].as_u64().unwrap_or(0) as usize;
                            let height = v["height"].as_u64().unwrap_or(0) as usize;
                            if width > 0
                                && height > 0
                                && width.saturating_mul(height) <= 4_000_000
                                && frame.len() == width * height * 8
                            {
                                let bytes: Option<Vec<u8>> = frame
                                    .as_bytes()
                                    .chunks_exact(2)
                                    .map(|b| Some((hex_digit(b[0])? << 4) | hex_digit(b[1])?))
                                    .collect();
                                if let Some(bytes) = bytes {
                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                        [width, height],
                                        &bytes,
                                    );
                                    if let Some(texture) = &mut self.vnc_texture {
                                        texture.set(image.clone(), egui::TextureOptions::LINEAR);
                                    }
                                    self.vnc_size = [width, height];
                                    if self.vnc_texture.is_none() {
                                        self.vnc_pending = Some(image);
                                    }
                                }
                            }
                        }
                    }
                    "approve" => {
                        self.review_approval = None;
                        self.call("status", json!({}));
                    }
                    "remote-close" | "activity" => {}
                    "save-server" => {
                        if owns_form || (reply.form_id.is_none() && self.form.is_none()) {
                            self.selected = v.as_str().unwrap_or_default().into();
                            self.section = Section::Overview;
                        }
                        if owns_form { self.end_form(); }
                        self.error.clear();
                        self.message = "Server gespeichert.".into();
                        self.call("snapshot", json!({}));
                        self.call("status", json!({}));
                    }
                    "preview-import" | "preview-backup" | "preview-previous" => {
                        if reply.form_id.is_some() && !owns_form { continue; }
                        if owns_form { self.end_form(); }
                        self.pending_preview = Some(
                            json!({"kind":&reply.method,"value":v}),
                        );
                    }
                    "host-scan" => {
                        self.scan = Some(v);
                    }
                    "generate-password" => {
                        if let Some(form) = &mut self.form {
                            if v["requestId"].as_u64() == Some(form.id) {
                                if let Some(field) =
                                    form.fields.iter_mut().find(|field| field.name == "secret")
                                {
                                    field.value.zeroize();
                                    field.value = s(&v, "password");
                                }
                            }
                        }
                    }
                    "reveal-credential" => {
                        let value = v.as_str().unwrap_or("").to_owned();
                        if std::mem::take(&mut self.copy_requested) {
                            self.copy_text(value, true);
                        } else {
                            self.secret = value;
                            self.secret_until = Instant::now() + Duration::from_secs(15);
                        }
                    }
                    "retry-backup" => {
                        self.call("status", json!({}));
                        self.call("snapshot", json!({}));
                    }
                    "check-update" => {
                        self.update = Some(v);
                    }
                    "download-update" => {
                        self.message = s(&v, "message");
                    }
                    "install-update" => {
                        if v["installing"] == true {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            return;
                        }
                        self.update_error = Some("Der Installer konnte den Neustart nicht vorbereiten.".into());
                    }
                    "mcp-test" => {
                        self.output = Some((
                            "MCP-Verbindungstest".into(),
                            serde_json::to_string_pretty(&v).unwrap_or_default(),
                        ));
                    }
                    "ssh-test" => {
                        self.output = Some((
                            "Ergebnis der SSH-Prüfung".into(),
                            serde_json::to_string_pretty(&v).unwrap_or_default(),
                        ))
                    }
                    "grant" | "grant-catalog" => {
                        if owns_form { self.end_form(); }
                        self.output = Some((
                            "KI-Client verbinden".into(),
                            format!(
                                "Diesen MCP-Eintrag im gewählten Client konfigurieren. Die App muss geöffnet und entsperrt bleiben.\n\n{}",
                                serde_json::to_string_pretty(&v["configuration"])
                                    .unwrap_or_default()
                            ),
                        ));
                        self.call("status", json!({}));
                    }
                    "import-ssh" if v.get("servers").is_some() => {
                        if !owns_form { continue; }
                        if let Some(mut old) = self.form.take() {
                            if let Ok(args) = old.payload() {
                                let mut form = Form::new("SSH-Import prüfen", "import-ssh").args(json!({"text":args["text"]})).confirm("Diese Einträge importieren. Vorhandene Ziele überspringen.");
                                for key in ["contextId", "baseRevision", "editToken"] {
                                    if let Some(value) = args.get(key) {
                                        form.args[key] = value.clone();
                                    }
                                }
                                form.edit_requested = !s(&form.args, "editToken").is_empty();
                                form.notice = Some(format!(
                                    "{}\n\n{}",
                                    list(&v, "servers")
                                        .iter()
                                        .map(|server| format!(
                                            "{} — {}:{}",
                                            s(server, "name"),
                                            s(server, "host"),
                                            server["port"]
                                        ))
                                        .collect::<Vec<_>>()
                                        .join("\n"),
                                    s(&v, "warnings")
                                ));
                                self.form = Some(form);
                            }
                        }
                    }
                    _ => {
                        if owns_form { self.end_form(); }
                        self.error.clear();
                        self.message = if reply.method == "apply-import" {
                            let imported = v["added"].as_u64().unwrap_or_default();
                            let replaced = v["replaced"].as_u64().unwrap_or_default();
                            let skipped = v["skipped"].as_u64().unwrap_or_default();
                            if imported + skipped == 0 {
                                "Paketimport abgeschlossen.".into()
                            } else {
                                format!("Serverimport abgeschlossen. {} hinzugefügt, {replaced} ersetzt, {skipped} übersprungen.", imported.saturating_sub(replaced))
                            }
                        } else if reply.method.starts_with("export-") || reply.method == "backup" {
                            "Datei erfolgreich geschrieben und abgeschlossen.".into()
                        } else {
                            "Änderung erfolgreich gespeichert.".into()
                        };
                        self.call("snapshot", json!({}));
                        self.call("status", json!({}));
                    }
                },
            }
        }
        if self
            .clipboard_owner
            .is_some_and(|(_, until)| Instant::now() >= until)
        {
            self.clear_clipboard();
        }
        if Instant::now() > self.secret_until {
            self.secret.zeroize();
        }
    }
    fn theme(&mut self, ui: &mut egui::Ui) {
        let before = self.preferences.clone();
        ui.horizontal_wrapped(|ui| {
            for theme in [
                preferences::Theme::System,
                preferences::Theme::Light,
                preferences::Theme::Dark,
            ] {
                let response =
                    ui.selectable_value(&mut self.preferences.theme, theme, theme.label());
                team_ui::track(ui, &format!("theme-{}", theme.label()), &response);
            }
        });
        if self.preferences != before {
            self.save_preferences(ui.ctx());
        }
    }
    fn server(&self) -> Value {
        self.selected_server().cloned().unwrap_or(Value::Null)
    }
    fn selected_server(&self) -> Option<&Value> {
        self.snapshot["servers"].as_array()?.iter().find(|server| server["id"] == self.selected)
    }
    fn add_server(&mut self) {
        self.form = Some(forms::server(Value::Null, &self.snapshot));
    }
    fn file_form(&mut self, title: &str, method: &str, save: bool, ext: &str, args: Value) {
        let dialog = rfd::FileDialog::new().set_title(title).add_filter(
            ext,
            if ext == "itserver" {
                &["itserver", "itkey"][..]
            } else {
                std::slice::from_ref(&ext)
            },
        );
        let path = if save {
            dialog.save_file()
        } else {
            dialog.pick_file()
        };
        if let Some(path) = path {
            let mut form = Form::new(title, method).field(
                "password",
                "Passphrase für diese Datei",
                "",
                Kind::Password,
            );
            if save {
                form = form.field(
                    "passwordRepeat",
                    "Passphrase wiederholen",
                    "",
                    Kind::Password,
                );
            }
            if args.get("private").is_some() {
                form = form.field(
                    "private",
                    "Private Schlüssel und zugehörige Zugänge",
                    "false",
                    Kind::Bool,
                );
            }
            form.args = args;
            form.args["path"] = json!(path.to_string_lossy());
            self.form = Some(form);
        }
    }
    fn import_key(&mut self, server: Option<&Value>) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("SSH-Schlüssel wählen")
            .pick_file()
        {
            self.form = Some(vault_ui::import_form(&path, server, &self.snapshot));
        }
    }
    fn note_form(&mut self, n: Value) {
        let f = Form::from_entity(
            "Notiz speichern",
            "save-note",
            "note",
            if n.is_null() { json!({}) } else { n },
        )
        .input("title", "Titel", Kind::Text)
        .input("text", "Dokumentation", Kind::Long);
        self.form = Some(f.args(json!({"serverId":self.selected})));
    }
    fn repo_form(&mut self, r: Value) {
        let f = Form::from_entity("Repository speichern", "save-repository", "repository", r)
            .input("name", "Name", Kind::Text)
            .input("remote", "Git-Remote ohne Passwort oder Token", Kind::Text)
            .input("path", "Checkout-Pfad auf dem Server", Kind::Text)
            .input("branch", "Branch", Kind::Text)
            .input("account", "Git-Konto", Kind::Text)
            .input(
                "keyId",
                "SSH-Schlüssel",
                forms::options(&self.snapshot, "keys"),
            )
            .input("notes", "Notizen", Kind::Long);
        self.form = Some(f.args(json!({"serverId":self.selected})));
    }
    fn templates(&mut self, ui: &mut egui::Ui) {
        ui.heading("Servervorlagen");
        for template in list(&self.snapshot, "templates") {
            ui.horizontal(|ui| {
                ui.strong(s(&template, "name"));
                if ui.button("Verwenden").clicked() {
                    let mut server = template.clone();
                    server.as_object_mut().unwrap().remove("id");
                    server["host"] = json!("");
                    server["name"] = json!("");
                    self.form = Some(forms::server(server, &self.snapshot));
                }
                if ui.button("Entfernen").clicked() {
                    self.call("delete-template", json!({"id":template["id"]}));
                }
            });
        }
        ui.weak("Vorlagen enthalten nur Grundeinstellungen. Adressen, Schlüssel, Zugänge und Dokumentation werden nicht kopiert.");
    }
    fn grant_catalog(&mut self) {
        self.form = Some(
            Form::new("Bestandsverwaltung per MCP freigeben", "grant-catalog")
                .field("label", "KI-Client", "Codex", Kind::Text)
                .field("minutes", "Gültigkeit in Minuten (1–60)", 15, Kind::Number),
        );
    }
    fn ai(&mut self, ui: &mut egui::Ui, server: Value) {
        ui.heading("KI-Freigaben");
        ui.label("Codex und Claude Code greifen über den lokalen MCP-Broker zu. Private Schlüssel werden nicht an den KI-Client übergeben. Jede Änderung erfordert eine Einzelbestätigung.");
        if server.is_null() {
            ui.label("Bestandsverwaltung erlaubt Lesen und Importieren aller Servermetadaten und Notizen. Jeder Import benötigt eine Vorschau und deine Bestätigung. Private Schlüssel und Zugangstresor bleiben ausgeschlossen.");
            if ui.button("Bestandsverwaltung per MCP freigeben").clicked() {
                self.grant_catalog();
            }
        }
        if !server.is_null() && ui.button("Für KI freigeben").clicked() {
            let mut f = Form::new("KI-Zugriff freigeben", "grant")
                .field(
                    "label",
                    "KI-Client",
                    "Codex",
                    Kind::Choice(vec![
                        ("Codex".into(), "Codex".into()),
                        ("Claude Code".into(), "Claude Code".into()),
                    ]),
                )
                .field("minutes", "Gültigkeit in Minuten", 15, Kind::Number)
                .field(
                    "scope",
                    "Umfang",
                    "diagnostics",
                    Kind::Choice(vec![
                        ("diagnostics".into(), "Lesende Diagnose".into()),
                        ("git".into(), "Diagnose und Git lesen".into()),
                        (
                            "write".into(),
                            "Zusätzlich Änderungen mit Einzelbestätigung".into(),
                        ),
                    ]),
                );
            f.args = json!({"serverId":self.selected});
            self.form = Some(f);
        }
        for g in list(&self.status["broker"], "grants") {
            if !server.is_null() && g["serverId"] != server["id"] {
                continue;
            }
            ui.separator();
            ui.strong(s(&g, "label"));
            ui.label(format!("{} · noch {}", self.grant_target(&g), remaining_time(&g)));
            let scopes = g["scopes"].as_array().into_iter().flatten().filter_map(|scope|
                match scope.as_str()? {
                    "catalog" => Some("Bestandsverwaltung"),
                    "diagnostics" => Some("Diagnose"),
                    "git" => Some("Git lesen"),
                    "write" => Some("Änderungen mit Bestätigung"),
                    _ => None,
                }).collect::<Vec<_>>().join(", ");
            ui.label(scopes);
            if ui.button("MCP-Verbindung testen").clicked() {
                self.call("mcp-test", json!({"id":g["id"]}));
            }
            if ui.button("Widerrufen").clicked() {
                self.call("revoke", json!({"id":g["id"]}));
            }
        }
        ui.add_space(15.0);
        ui.heading("Zugriffsprotokoll");
        for entry in list(&self.snapshot, "audit")
            .into_iter()
            .filter(|v| server.is_null() || v["serverId"] == server["id"])
            .take(50)
        {
            ui.horizontal_wrapped(|ui| {
                ui.weak(s(&entry, "at"));
                ui.label(format!(
                    "{}  {}  {}",
                    format!("{} · {}", s(&entry, "client"), self.grant_target(&entry)),
                    s(&entry, "action"),
                    s(&entry, "result")
                ));
            });
        }
        if ui.button("Protokoll exportieren").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("zugriffsprotokoll.json")
                .save_file()
            {
                self.call("export-audit",json!({"path":path.to_string_lossy(),"id":if server.is_null(){String::new()}else{s(&server,"id")}}));
            }
        }
    }
    fn export_server(&mut self, server: &Value) {
        self.file_form(
            "Server verschlüsselt exportieren",
            "export-server",
            true,
            "itserver",
            json!({"id":server["id"],"private":true}),
        );
    }
    fn grant_target(&self, value: &Value) -> String {
        let id = &value["serverId"];
        if id.as_str().unwrap_or_default().is_empty() {
            return "Bestandsverwaltung".into();
        }
        self.snapshot["servers"].as_array().and_then(|servers|
            servers.iter().find(|server| &server["id"] == id))
            .map(|server| s(server, "name")).unwrap_or_else(|| s(value, "serverId"))
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        let requests = self.status["broker"]["pending"].as_array();
        let request_count = requests.map_or(0, Vec::len);
        let pending = requests.and_then(|requests| requests.iter()
            .min_by_key(|p| (p["expires"].as_i64(), p["id"].as_str()))).cloned();
        if let Some(id) = &self.review_approval {
            if let Some(request) = requests.and_then(|r| r.iter().find(|p| p["id"] == *id)).cloned() {
                self.approval_dialog(ctx, &request);
                return;
            }
            self.review_approval = None;
        }
        if let Some(mut form) = self.form.take() {
            let mutation = team_ui::data_mutation(&form.method);
            if mutation && form.args.get("contextId").is_none() {
                let context = &self.snapshot["context"];
                form.args["contextId"] = json!(if s(context, "id").is_empty() {
                    "local".into()
                } else {
                    s(context, "id")
                });
                form.args["baseRevision"] = json!(context["revision"].as_u64().unwrap_or(0));
            }
            let needs_lease =
                team_ui::lease_required(&form.method) && s(&form.args, "contextId") != "local";
            if needs_lease
                && !form.edit_requested
                && !self.busy.contains("team-edit-begin")
                && self.can_edit()
            {
                form.edit_requested = true;
                self.call("team-edit-begin",json!({"requestId":form.id,"contextId":form.args["contextId"],"baseRevision":form.args["baseRevision"]}));
            }
            let awaiting = needs_lease && s(&form.args, "editToken").is_empty();
            let writable = !mutation || self.can_edit();
            let invitation_ready = form.method != "team-join"
                || form
                    .fields
                    .iter()
                    .find(|f| f.name == "invitation")
                    .is_some_and(|f| {
                        form.invitation_preview.as_ref().is_some_and(|(hash, _)| {
                            *hash == format!("{:x}", Sha256::digest(f.value.as_bytes()))
                        })
                    });
            if matches!(form.method.as_str(), "change-password" | "restore-backup")
                && !form.fields.iter().any(|f| f.name == "passwordRepeat")
            {
                form = form.field(
                    "passwordRepeat",
                    "Neue Passphrase wiederholen",
                    "",
                    Kind::Password,
                );
            }
            let mut cancel = false;
            let mut submit = false;
            design::modal(ctx, "form")
                .show(ctx, |ui| {
                    let width = if form.fields.len() <= 2 && form.inventory.is_none() { 464.0 } else { 580.0 };
                    ui.set_width(design::dialog_width(ctx, width));
                    let busy = self.busy.contains(&form.method);
                    if let Some(request) = &pending {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{request_count} offene KI-Anfrage(n) · {} · noch {}",
                                self.grant_target(request), remaining_time(request)));
                            if ui.button("Anfrage prüfen").clicked() {
                                self.review_approval = Some(s(request, "id"));
                            }
                        });
                    }
                    ui.add_enabled_ui(!busy && !awaiting && writable, |ui| {
                        form.sync_repository_choices(&self.snapshot);
                        form.ui(ui, &self.snapshot);
                        form.sync_repository_choices(&self.snapshot);
                    });
                    if awaiting && writable {ui.horizontal(|ui|{ui.spinner();ui.label("Ausgangsstand wird gesichert …");});}
                    if !writable {ui.label("Dieser Arbeitsbereich ist schreibgeschützt. Deine Eingaben bleiben erhalten.");}
                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Vorgang läuft …");
                        });
                    }
                    design::dialog_footer(ui, |ui| {
                        let save = ui
                            .add_enabled_ui(
                                !busy && !awaiting && writable && invitation_ready &&
                                form.inventory.as_ref().is_none_or(|i| i.preview.is_some()) && (form.confirmation.is_none() || form.confirmed),
                                |ui| design::primary(ui, form.submit_label()),
                            )
                            .inner;
                        team_ui::track(ui,"form-submit",&save);
                        submit=save.clicked();
                        let cancel_button=ui.add(egui::Button::new(if busy {
                                "Dialog schließen"
                            } else {
                                "Abbrechen"
                            }).frame_when_inactive(false));
                        team_ui::track(ui,"form-cancel",&cancel_button);
                        if cancel_button.clicked() {
                            cancel = true;
                        }
                        if mutation && !s(&self.snapshot["context"],"pending").is_empty() {
                            let review=ui.button("Gespeicherten Entwurf prüfen");team_ui::track(ui,"form-review",&review);
                            if review.clicked(){cancel=true; self.section=Section::Workspaces;self.teams.page=team_ui::WorkspacePage::People;}
                        }
                    });
                    if ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    }) {
                        cancel = true;
                    }
                });
            if cancel {
                let token = s(&form.args, "editToken");
                if !token.is_empty() {
                    self.call("team-edit-end", json!({"editToken":token}));
                }
            } else {
                if let Some(request) = form.generate_request.take() {
                    self.call("generate-password", request);
                }
                if let Some(request) = form.invitation_request.take() {
                    self.call("team-preview-invitation", request);
                }
                if let Some(inventory) = &mut form.inventory && std::mem::take(&mut inventory.requested) {
                    self.dispatch("team-preview-inventory", json!({"profileId":form.args["profileId"],
                        "inventory":inventory.selection()}), Some(form.id));
                }
                if submit && !self.busy.contains(&form.method) {
                    match form.payload() {
                        Ok(mut args) => {
                            if form.method == "grant" {
                                let scope = s(&args, "scope");
                                args.as_object_mut().unwrap().remove("scope");
                                args["scopes"] = json!(match scope.as_str() {
                                    "write" => vec!["diagnostics", "git", "write"],
                                    "git" => vec!["diagnostics", "git"],
                                    _ => vec!["diagnostics"],
                                });
                            }
                            self.dispatch(&form.method, args, Some(form.id));
                        }
                        Err(e) => form.report_error(e),
                    }
                }
                self.form = Some(form);
            }
            return;
        }
        if let Some(preview) = self.pending_preview.take() {
            let value = &preview["value"];
            let kind = s(&preview, "kind");
            let dismissed = preview_ui::show(ctx, &kind, value, |ui| {
                if kind == "preview-import" {
                    self.import_actions(ui, value)
                } else if design::primary(ui, "Wiederherstellung vorbereiten").clicked() {
                    self.form = Some(Form::new("Arbeitsbereich wiederherstellen", "restore-backup")
                        .field("password", "Neue Master-Passphrase", "", Kind::Password)
                        .confirm("Den lokalen Gerätebestand durch den geprüften Stand ersetzen.")
                        .args(json!({"id": value["id"]})));
                    true
                } else {
                    false
                }
            });
            if !dismissed {
                self.pending_preview = Some(preview);
            }
            return;
        }
        if let Some(scan) = self.scan.clone() {
            self.host_key_dialog(ctx, &scan);
        } else if !self.secret.is_empty() {
            self.secret_dialog(ctx);
        } else if let Some((title, text)) = &self.output {
            if dialog_ui::output(ctx, title, text) {
                self.output = None;
            }
        } else if let Some(request) = pending {
            self.approval_dialog(ctx, &request);
        }
    }
}
fn remaining_time(value: &Value) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let left = value["expires"].as_u64().unwrap_or_default().saturating_sub(now);
    format!("{}:{:02} min", left / 60, left % 60)
}
impl Drop for App {
    fn drop(&mut self) {
        self.clear_clipboard();
        self.password.zeroize();
        self.secret.zeroize();
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive(ui.ctx());
        if self.busy.contains("install-update") {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add_space((ui.available_height() * 0.5 - 55.0).max(0.0));
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.heading("Update wird vorbereitet");
                    ui.label("Das Paket wird geladen und geprüft. Anschließend startet die App neu.");
                });
            });
            return;
        }
        #[cfg(feature = "ui-test")]
        ui_test::drive(self, ui.ctx());
        let ctx = ui.ctx().clone();
        {
            let dark = self.preferences.theme.dark(self.system_theme(&ctx));
            if dark != self.dark {
                self.dark = dark;
                self.style(&ctx);
            }
        }
        if self.unlocked && !self.has_dialog() && ctx.input(|i| commands::shortcut(&i.events)) {
            ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::P,
                );
            });
            self.open_commands(&ctx);
        }
        if self.unlocked
            && !self.commands.open
            && !self.has_dialog()
            && ctx.input(|i| {
                navigation::search_shortcut(
                    &i.events,
                    matches!(self.section, Section::Ssh | Section::Vnc),
                )
            })
        {
            self.sidebar_open = true;
            self.sidebar_initialized = true;
            self.search.focus_requested = true;
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("server-search")));
        }
        if self.last_poll.elapsed() > Duration::from_secs(2) {
            self.call("status", json!({}));
            self.last_poll = Instant::now();
        }
        if self.unlocked
            && self.last_activity.elapsed() > Duration::from_secs(5)
            && ctx.input(|i| !i.events.is_empty())
        {
            self.call("activity", json!({}));
            self.last_activity = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.unlocked {
            if !self.sidebar_initialized {
                self.sidebar_open = ctx.content_rect().width() >= 1000.0;
                self.sidebar_initialized = true;
            }
            egui::Panel::bottom("statusbar")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(design::Palette::new(self.dark).navigation)
                        .inner_margin(egui::Margin::symmetric(12, 4)),
                )
                .show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.horizontal_wrapped(|ui| {
                        let context = &self.snapshot["context"];
                        if context["shared"] == true {
                            ui.small("Gemeinsamer verschlüsselter Bestand");
                            ui.small(team_ui::connection_label(&s(context, "connection")));
                            if context["connection"] != "revoked" {
                                ui.small(team_ui::role_label(&s(context, "role")));
                            }
                        } else {
                            ui.small("Lokaler verschlüsselter Bestand");
                        }
                        if !s(&self.status, "backupError").is_empty()
                            && ui.small_button("Sicherungsfehler prüfen").clicked()
                        {
                            self.section = Section::Settings;
                            self.settings_page = settings_ui::Page::Backups;
                        }
                        if self.foreground_operation_running() {
                            ui.spinner();
                            ui.small("Vorgang läuft …");
                        }
                        let totals = format!(
                            "{} Server · {} Schlüssel",
                            self.snapshot["servers"].as_array().map_or(0, Vec::len),
                            self.snapshot["keys"].as_array().map_or(0, Vec::len)
                        );
                        let totals = RichText::new(totals).small().color(design::Palette::new(self.dark).secondary);
                        if ui.available_width() >= 180.0 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(totals));
                        } else {
                            ui.label(totals);
                        }
                    });
                });
            egui::Panel::top("toolbar")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(design::COMMAND_BAR)
                        .inner_margin(egui::Margin::symmetric(10, 5)),
                )
                .show(ui, |ui| self.header(ui));
            // Locking from the toolbar clears the workspace immediately.
            if !self.unlocked {
                return;
            }
            if self.sidebar_open {
                egui::Panel::left("sidebar")
                    .resizable(true)
                    .default_size(280.0)
                    .size_range(220.0..=420.0)
                    .frame(
                        egui::Frame::new()
                            .fill(design::Palette::new(self.dark).navigation)
                            .inner_margin(8),
                    )
                    .show(ui, |ui| {
                        self.sidebar(ui);
                    });
            }
            if self.snapshot["context"]["shared"] == true
                && (!s(&self.snapshot["context"], "pending").is_empty()
                    || self.snapshot["context"]["connection"] != "online")
            {
                egui::Panel::top("workspace-state")
                    .resizable(false)
                    .show(ui, |ui| self.workspace_notice(ui));
            }
            if !self.error.is_empty() || !self.message.is_empty() {
                egui::Panel::top("notice")
                    .resizable(false)
                    .frame(
                        egui::Frame::new()
                            .fill(design::Palette::new(self.dark).surface)
                            .inner_margin(egui::Margin::symmetric(20, 10)),
                    )
                    .show(ui, |ui| {
                        let error = !self.error.is_empty();
                        ui.horizontal_wrapped(|ui| {
                            if error {
                                ui.colored_label(design::Palette::new(self.dark).danger, "Fehler");
                            }
                            ui.add(
                                egui::Label::new(if error { &self.error } else { &self.message })
                                    .wrap(),
                            );
                            if ui.small_button("Schließen").clicked() {
                                if error {
                                    self.error.clear();
                                } else {
                                    self.message.clear();
                                }
                            }
                        });
                    });
            }
            if self.ssh_connected || !self.ssh_session.is_empty() || self.vnc_connected {
                egui::Panel::top("open-sessions")
                    .resizable(false)
                    .frame(
                        egui::Frame::new()
                            .fill(design::Palette::new(self.dark).navigation)
                            .inner_margin(egui::Margin::symmetric(10, 3)),
                    )
                    .show(ui, |ui| self.session_tabs(ui));
            }
            let session_workspace = self.session_workspace();
            egui::CentralPanel::default()
                .frame(egui::Frame::central_panel(ui.style()).inner_margin(
                    if session_workspace {
                        8.0
                    } else if ctx.content_rect().width() < 1000.0 {
                        12.0
                    } else {
                        20.0
                    },
                ))
                .show(ui, |ui| {
                    if session_workspace {
                        self.main_view(ui);
                        return;
                    }
                    if self.section == Section::Collection {
                        self.main_view(ui);
                        return;
                    }
                    let scroll_id = (
                        "workspace-content",
                        self.snapshot["context"]["id"].as_str(),
                        &self.selected,
                        self.section.as_str(),
                        (self.section == Section::Settings).then_some(self.settings_page),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt(scroll_id)
                        .show(ui, |ui| self.main_view(ui));
                });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::central_panel(ui.style()).fill(design::Palette::new(self.dark).navigation))
                .show(ui, |ui| self.lock_screen(ui));
        }
        if self.section != Section::Vnc { self.vnc_draft.clear(); }
        if self.vnc_connected && (self.section != Section::Vnc || self.selected != self.vnc_server) {
            self.vnc_input.release();
        }
        if self.unlocked && self.remote_poll.elapsed() > Duration::from_millis(100) {
            if self.ssh_connected && !self.busy.contains("ssh-io") {
                let mut input = std::mem::take(&mut self.ssh_pending);
                let mut chunk = input.drain(..input.len().min(65536)).collect::<Vec<_>>();
                self.ssh_pending = input;
                self.call("ssh-io", json!({"sessionId":self.ssh_session,"inputBase64":base64::engine::general_purpose::STANDARD.encode(&chunk)}));
                chunk.zeroize();
            }
            if self.vnc_connected && !self.busy.contains("vnc-io") {
                let events = self.vnc_input.batch();
                self.call("vnc-io", json!({"sessionId":self.vnc_session, "inputEvents":events}));
            }
            self.remote_poll = Instant::now();
        }
        self.dialogs(&ctx);
        self.command_palette(&ctx);
        #[cfg(feature = "ui-test")]
        ui_test::capture(self, &ctx);
    }
}
fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
fn vnc_key(key: egui::Key) -> Option<u32> {
    Some(match key {
        egui::Key::Enter => 0xff0d,
        egui::Key::Backspace => 0xff08,
        egui::Key::Tab => 0xff09,
        egui::Key::Escape => 0xff1b,
        egui::Key::ArrowLeft => 0xff51,
        egui::Key::ArrowUp => 0xff52,
        egui::Key::ArrowRight => 0xff53,
        egui::Key::ArrowDown => 0xff54,
        egui::Key::Delete => 0xffff,
        egui::Key::Home => 0xff50,
        egui::Key::End => 0xff57,
        egui::Key::PageUp => 0xff55,
        egui::Key::PageDown => 0xff56,
        _ => return None,
    })
}
fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("IT-Organizer Pro")
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([820.0, 620.0]);
    viewport = viewport.with_icon(branding::app_icon());
    #[cfg(feature = "ui-test")]
    if std::env::var("ITOP_UI_SIZE").unwrap_or_default() == "small" {
        viewport = viewport.with_inner_size([820.0, 620.0]);
    }
    #[cfg(feature = "ui-test")]
    if std::env::var_os("ITOP_UI_OFFSET_WINDOW").is_some() {
        viewport = viewport.with_position([150.0, 100.0]);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "de.stickelbroeck.itorganizer.native",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
    #[cfg(windows)]
    if let Err(error) = &result {
        let details = error.to_string();
        let advice = if details.to_lowercase().contains("opengl") {
            "Bitte den Grafiktreiber installieren oder aktualisieren. Die Oberfläche benötigt OpenGL 2.0 oder neuer."
        } else {
            "Die Oberfläche konnte nicht gestartet werden. Bitte die folgende Meldung bei der Fehlerbeschreibung angeben."
        };
        rfd::MessageDialog::new()
            .set_title("IT-Organizer Pro – Start fehlgeschlagen")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("{advice}\n\n{details}"))
            .show();
    }
    result
}
