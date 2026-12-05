use super::{Value, navigation::natural_cmp, s, search};
use std::collections::{HashMap, HashSet};

pub(super) struct Entry {
    pub id: String,
    pub host: String,
    pub project: String,
    pub environment: String,
    pub name: String,
    pub role: String,
    pub document: String,
    pub favorite: bool,
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TreeRow {
    Collection {
        first: usize,
        count: usize,
        expanded: bool,
    },
    Server(usize),
}

#[derive(Default, PartialEq)]
struct Filter {
    query: String,
    collection: Option<String>,
    environment: String,
    favorites: bool,
    archived: bool,
}

#[derive(Default)]
pub(super) struct ServerList {
    pub entries: Vec<Entry>,
    pub groups: Vec<String>,
    pub environments: Vec<String>,
    pub matches: Vec<usize>,
    pub rows: Vec<TreeRow>,
    pub other_scope_matches: usize,
    pub selected_rows: HashMap<String, usize>,
    pub group_rows: HashMap<String, usize>,
    archived_count: usize,
    by_id: HashMap<String, usize>,
    filter: Option<Filter>,
    pub collection_table: super::collection_ui::TableCache,
}

impl ServerList {
    pub fn new(servers: &[Value]) -> Self {
        let mut list = Self::default();
        for server in servers {
            let name = s(server, "name");
            let favorite = server["favorite"] == true;
            let archived = server["archived"] == true;
            list.archived_count += usize::from(archived);
            let project = s(server, "project");
            let environment = s(server, "environment");
            list.groups.push(project.clone());
            if !environment.is_empty() {
                list.environments.push(environment.clone());
            }
            list.entries.push(Entry {
                id: s(server, "id"),
                host: s(server, "host"),
                name,
                role: s(server, "role"),
                project,
                environment,
                favorite,
                archived,
                document: search::server_text(server),
            });
        }
        list.entries.sort_by(|a, b| {
            natural_cmp(&a.project, &b.project)
                .then_with(|| a.project.cmp(&b.project))
                .then_with(|| b.favorite.cmp(&a.favorite))
                .then_with(|| natural_cmp(&a.name, &b.name))
        });
        list.by_id = list
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.clone(), i))
            .collect();
        list.groups
            .sort_by(|a, b| natural_cmp(a, b).then_with(|| a.cmp(b)));
        list.groups.dedup();
        list.environments.sort();
        list.environments.dedup();
        list
    }

    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.by_id.get(id).map(|&i| &self.entries[i])
    }

    pub fn scope_size(&self, archived: bool) -> usize {
        if archived {
            self.archived_count
        } else {
            self.entries.len() - self.archived_count
        }
    }

    pub fn build_tree(&mut self, collapsed: &HashSet<String>) {
        self.rows.clear();
        self.selected_rows.clear();
        self.group_rows.clear();
        for group in self
            .matches
            .chunk_by(|a, b| self.entries[*a].project == self.entries[*b].project)
        {
            let first = group[0];
            let expanded = !collapsed.contains(&self.entries[first].project);
            let folder_row = self.rows.len();
            self.group_rows
                .insert(self.entries[first].project.clone(), folder_row);
            self.rows.push(TreeRow::Collection {
                first,
                count: group.len(),
                expanded,
            });
            for &entry in group {
                let row = if expanded {
                    self.rows.push(TreeRow::Server(entry));
                    self.rows.len() - 1
                } else {
                    folder_row
                };
                self.selected_rows
                    .insert(self.entries[entry].id.clone(), row);
            }
        }
    }

    pub fn visible_rows(&self, top: f32, bottom: f32, height: f32) -> std::ops::Range<usize> {
        let first = (top / height).floor() as usize;
        let end = (bottom / height).ceil() as usize;
        first.saturating_sub(1).min(self.rows.len())..end.saturating_add(1).min(self.rows.len())
    }

    pub fn filter(
        &mut self,
        query: &str,
        collection: Option<&str>,
        environment: &str,
        favorites: bool,
        archived: bool,
    ) -> bool {
        if self.filter.as_ref().is_some_and(|f| {
            f.query == query
                && f.collection.as_deref() == collection
                && f.environment == environment
                && f.favorites == favorites
                && f.archived == archived
        }) {
            return false;
        }
        self.collection_table.invalidate();
        self.filter = Some(Filter {
            query: query.into(),
            collection: collection.map(str::to_owned),
            environment: environment.into(),
            favorites,
            archived,
        });
        let query = search::Query::new(query);
        self.matches.clear();
        self.other_scope_matches = 0;
        for (entry, server) in self.entries.iter().enumerate() {
            if (favorites && !server.favorite)
                || collection.is_some_and(|group| group != server.project)
                || (!environment.is_empty() && environment != server.environment)
                || !query.matches_normalized(&server.document)
            {
                continue;
            }
            if server.archived != archived {
                self.other_scope_matches += 1;
                continue;
            }
            self.matches.push(entry);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn index_preserves_group_order_filters_and_searchable_notes() {
        let servers = [
            json!({"id":"a","name":"node10","project":"Gruppe 2","environment":"Produktion","notes":[{"title":"Vertrag","text":"München"}]}),
            json!({"id":"b","name":"node2","project":"Gruppe 2","environment":"Test","favorite":true,"notes":[{"text":"München"}]}),
            json!({"id":"c","name":"node1","project":"Gruppe 10","environment":"Test","archived":true}),
        ];
        let mut list = ServerList::new(&servers);
        assert_eq!(list.groups, ["Gruppe 2", "Gruppe 10"]);
        assert_eq!(list.environments, ["Produktion", "Test"]);
        assert!(list.filter("muenchen", None, "", false, false));
        assert_eq!(list.entries[list.matches[0]].id, "b");
        assert_eq!(list.entries[list.matches[1]].id, "a");
        assert!(!list.filter("muenchen", None, "", false, false));
        assert!(list.filter("muenchen", Some("Gruppe 2"), "Test", true, false));
        assert_eq!(list.matches.len(), 1);
        assert_eq!(list.entries[list.matches[0]].id, "b");
        assert!(list.filter("", None, "", false, true));
        assert_eq!(list.entries[list.matches[0]].id, "c");
        assert!(list.find("a").is_some());
        assert!(list.find("unbekannt").is_none());
    }

    #[test]
    fn other_scope_count_respects_the_same_search_and_filters() {
        let servers = [
            json!({"id":"a","name":"Knoten 1","project":"Betrieb","environment":"Test","favorite":true}),
            json!({"id":"b","name":"Knoten 2","project":"Betrieb","environment":"Test","favorite":true,"archived":true}),
            json!({"id":"c","name":"Knoten 3","project":"Labor","environment":"Test","favorite":true,"archived":true}),
            json!({"id":"d","name":"Knoten 4","project":"Betrieb","environment":"Produktion","favorite":true,"archived":true}),
            json!({"id":"e","name":"Datenbank","project":"Betrieb","environment":"Test","favorite":true,"archived":true}),
            json!({"id":"f","name":"Knoten 5","project":"Betrieb","environment":"Test","archived":true}),
        ];
        let mut list = ServerList::new(&servers);
        for (archive, visible) in [(false, "a"), (true, "b")] {
            list.filter("knoten", Some("Betrieb"), "Test", true, archive);
            assert_eq!(list.matches.len(), 1);
            assert_eq!(list.entries[list.matches[0]].id, visible);
            assert_eq!(list.other_scope_matches, 1);
        }
        list.filter("Knoten 2", None, "", false, false);
        assert!(list.matches.is_empty());
        assert_eq!(list.other_scope_matches, 1);
    }

    #[test]
    fn large_tree_only_paints_rows_in_and_next_to_the_viewport() {
        let servers = (0..3000).map(|i| json!({
            "id":i.to_string(), "name":format!("Server {i}"), "project":format!("Gruppe {}", i/5)
        })).collect::<Vec<_>>();
        let mut list = ServerList::new(&servers);
        list.filter("", None, "", false, false);
        list.build_tree(&HashSet::new());
        for (number, position) in [(0, 1), (5, 7), (1500, 1801), (2999, 3599)] {
            assert_eq!(list.selected_rows[&number.to_string()], position);
            assert_eq!(
                list.group_rows[&format!("Gruppe {}", number / 5)],
                position - 1 - (number % 5)
            );
            let y = position as f32 * 40.0;
            let range = list.visible_rows(y + 1.0, y + 145.0, 40.0);
            assert!(range.contains(&position));
            assert!(range.len() <= 6);
        }
        assert_eq!(list.visible_rows(1e6, 1e6 + 145.0, 40.0), 3600..3600);
    }

    #[test]
    fn collapsed_groups_keep_counts_selection_and_search_matches() {
        let servers = [
            json!({"id":"a","name":"Server 1"}),
            json!({"id":"b","name":"Server 2","project":"Labor"}),
            json!({"id":"c","name":"Server 3","project":"Labor"}),
        ];
        let mut list = ServerList::new(&servers);
        list.filter("", None, "", false, false);
        let collapsed = HashSet::from(["Labor".to_owned()]);
        list.build_tree(&collapsed);
        assert_eq!(list.matches.len(), 3);
        assert_eq!(list.rows.len(), 3);
        assert_eq!(
            list.rows[2],
            TreeRow::Collection {
                first: 1,
                count: 2,
                expanded: false
            }
        );
        assert_eq!(list.selected_rows["c"], 2);
        assert_eq!(list.group_rows["Labor"], 2);
        assert_eq!(list.group_rows[""], 0);
        list.filter("Server 3", None, "", false, false);
        list.build_tree(&HashSet::new());
        assert_eq!(
            list.rows,
            [
                TreeRow::Collection {
                    first: 2,
                    count: 1,
                    expanded: true
                },
                TreeRow::Server(2)
            ]
        );
        list.filter("", None, "", false, false);
        list.build_tree(&collapsed);
        assert_eq!(list.selected_rows["b"], list.selected_rows["c"]);
    }
}
