use serde_json::Value;

/// Search only visible content; words may occur in different fields.
pub(super) struct Query(Vec<String>);
pub(super) fn normalize(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for ch in text.chars().flat_map(char::to_lowercase) {
        match ch {
            'ä' => result.push_str("ae"),
            'ö' => result.push_str("oe"),
            'ü' => result.push_str("ue"),
            'ß' => result.push_str("ss"),
            _ => result.push(ch),
        }
    }
    result
}
impl Query {
    pub fn new(text: &str) -> Self {
        Self(
            normalize(text)
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        )
    }
    pub fn matches(&self, text: &str) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let text = normalize(text);
        self.0.iter().all(|word| text.contains(word))
    }
    pub fn fields(&self, value: &Value, fields: &[&str]) -> bool {
        self.0.is_empty() || self.matches(&field_text(value, fields))
    }
    pub fn note(&self, note: &Value) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let mut text = field_text(note, &["title", "text", "date"]);
        if let Some(attachments) = note["attachments"].as_array() {
            for attachment in attachments {
                text.push(' ');
                text.push_str(&field_text(attachment, &["name"]));
            }
        }
        self.matches(&text)
    }
    pub fn matches_normalized(&self, text: &str) -> bool {
        self.0.iter().all(|word| text.contains(word))
    }
    #[cfg(test)]
    pub fn server(&self, server: &Value) -> bool {
        self.0.is_empty() || self.matches_normalized(&server_text(server))
    }
}
pub(super) fn server_text(server: &Value) -> String {
    let mut text = field_text(
        server,
        &[
            "name",
            "host",
            "user",
            "protocol",
            "project",
            "environment",
            "os",
            "role",
            "purpose",
            "owner",
            "network",
        ],
    );
    if let Some(port) = server["port"].as_u64() {
        let host = server["host"].as_str().unwrap_or_default();
        let user = server["user"].as_str().unwrap_or_default();
        let address_host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        text.push_str(&format!(
            " {port} {host}:{port} {user}@{host}:{port} {user}@{address_host}:{port}"
        ));
    }
    if let Some(services) = server["services"].as_array() {
        for service in services.iter().filter_map(Value::as_str) {
            text.push(' ');
            text.push_str(service);
        }
    }
    for (collection, fields) in [
        ("notes", &["title", "text"][..]),
        (
            "repositories",
            &["name", "remote", "path", "branch", "account", "notes"][..],
        ),
    ] {
        if let Some(entries) = server[collection].as_array() {
            for entry in entries.iter().filter(|entry| entry["archived"] != true) {
                text.push(' ');
                text.push_str(&field_text(entry, fields));
                if let Some(attachments) = entry["attachments"].as_array() {
                    for attachment in attachments {
                        text.push(' ');
                        text.push_str(&field_text(attachment, &["name"]));
                    }
                }
            }
        }
    }
    normalize(&text)
}
fn field_text(value: &Value, fields: &[&str]) -> String {
    fields
        .iter()
        .filter_map(|field| value[*field].as_str())
        .collect::<Vec<_>>()
        .join(" ")
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn words_cross_fields_and_ignore_case_spacing() {
        let server = json!({"name":"Apps-2", "host":"berlin.example", "environment":"Produktion", "services":["Nginx"]});
        assert!(Query::new("  PROD  berlin nginx ").server(&server));
        assert!(!Query::new("prod muenchen").server(&server));
        assert!(Query::new(" \t ").server(&server));
    }
    #[test]
    fn connection_addresses_match_as_pasted_from_the_workspace() {
        assert!(
            Query::new("deploy@berlin.example:2222")
                .server(&json!({"host":"berlin.example","user":"deploy","port":2222}))
        );
        assert!(
            Query::new("root@[2001:db8::7]:22")
                .server(&json!({"host":"2001:db8::7","user":"root","port":22}))
        );
    }
    #[test]
    fn german_alternative_spelling_and_unicode() {
        assert!(Query::new("muenchen STRASSE").matches("München, Straße"));
        assert!(Query::new("SCHLÜSSEL").matches("Schluessel"));
        assert!(Query::new("東京").matches("Server 東京"));
    }
    #[test]
    fn opaque_fields_and_archived_content_are_not_results() {
        let server = json!({"id":"hidden-identifier", "keyId":"internal-key", "favorite":true, "notes":[{"id":"internal-note", "title":"Wartung", "text":"Neustart abstimmen"},{"title":"Veralteter Hinweis", "archived":true}], "repositories":[{"id":"opaque-repo", "name":"Portal", "remote":"ssh://git.example/portal"}]});
        for query in [
            "hidden-identifier",
            "internal-key",
            "true",
            "favorite",
            "internal-note",
            "veralteter",
            "opaque-repo",
        ] {
            assert!(!Query::new(query).server(&server), "{query}");
        }
        assert!(Query::new("wartung neustart portal").server(&server));
        assert!(Query::new("git.example").server(&server));
        let note = json!({"id":"opaque-note", "title":"Handbuch", "text":"Wartung", "date":"2026-10-31", "attachments":[{"id":"opaque-file", "name":"Anleitung.pdf"}]});
        assert!(Query::new("2026-10 anleitung.pdf wartung").note(&note));
        assert!(!Query::new("opaque-file").note(&note));
    }
}
