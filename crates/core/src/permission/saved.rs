//! Project-scoped saved approvals — native counterpart of
//! `packages/core/src/permission/saved.ts` (the TS SQLite-backed service).
//!
//! The native port persists the small ruleset as JSON in the state directory;
//! CRUD, project scoping and `psv_` ids mirror the TS contracts.

use opencode_util::{paths, uid};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTime {
    pub created: u64,
    pub updated: u64,
}

/// `PermissionSaved.Info` on the wire (`{ id, projectID, action, resource, time }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedApproval {
    pub id: String,
    #[serde(rename = "projectID")]
    pub project_id: String,
    pub action: String,
    pub resource: String,
    pub time: SavedTime,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SavedError {
    NotFound(String),
    Conflict { id: String, action: String, resource: String },
}

impl SavedError {
    pub fn message(&self) -> String {
        match self {
            Self::NotFound(id) => format!("saved permission not found: {id}"),
            Self::Conflict {
                action, resource, ..
            } => format!("saved permission already exists for {action}:{resource}"),
        }
    }
}

/// Store keyed by project id so one project's "always allow" never leaks into another.
#[derive(Debug, Default)]
pub struct SavedStore {
    by_project: HashMap<String, Vec<SavedApproval>>,
    /// Test stores never touch the user's state directory.
    pub ephemeral: bool,
}

impl SavedStore {
    /// In-memory store that never touches the user's state directory.
    pub fn ephemeral() -> Self {
        Self {
            by_project: HashMap::new(),
            ephemeral: true,
        }
    }

    pub fn load() -> Self {
        let path = Self::path();
        let by_project = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<HashMap<String, Vec<SavedApproval>>>(&text).ok())
            .unwrap_or_default();
        Self {
            by_project,
            ephemeral: false,
        }
    }

    fn path() -> std::path::PathBuf {
        paths::state_dir().join("saved-permissions.json")
    }

    fn flush(&self) {
        if self.ephemeral {
            return;
        }
        if let Some(parent) = Self::path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.by_project) {
            let _ = std::fs::write(Self::path(), text);
        }
    }

    pub fn list(&self, project_id: Option<&str>) -> Vec<SavedApproval> {
        // Several services share the same project file; re-read it so an
        // "always" reply in one session is visible to the others immediately.
        if !self.ephemeral {
            if let Ok(text) = std::fs::read_to_string(Self::path()) {
                if let Ok(rows) = serde_json::from_str::<HashMap<String, Vec<SavedApproval>>>(&text) {
                    return Self::filter_rows(&rows, project_id);
                }
            }
        }
        Self::filter_rows(&self.by_project, project_id)
    }

    fn filter_rows(
        rows: &HashMap<String, Vec<SavedApproval>>,
        project_id: Option<&str>,
    ) -> Vec<SavedApproval> {
        match project_id {
            Some(id) => rows.get(id).cloned().unwrap_or_default(),
            None => rows.values().flatten().cloned().collect(),
        }
    }

    fn reload(&mut self) {
        if self.ephemeral {
            return;
        }
        if let Ok(text) = std::fs::read_to_string(Self::path()) {
            if let Ok(rows) = serde_json::from_str::<HashMap<String, Vec<SavedApproval>>>(&text) {
                self.by_project = rows;
            }
        }
    }

    /// Insert one row per resource, ignoring duplicates (TS `onConflictDoNothing`).
    pub fn add(&mut self, project_id: &str, action: &str, resources: &[String]) {
        if resources.is_empty() {
            return;
        }
        self.reload();
        let rows = self.by_project.entry(project_id.to_owned()).or_default();
        let now = opencode_util::now_ms().max(0) as u64;
        for resource in resources {
            if rows
                .iter()
                .any(|item| item.action == action && item.resource == *resource)
            {
                continue;
            }
            rows.push(SavedApproval {
                id: uid("psv"),
                project_id: project_id.to_owned(),
                action: action.to_owned(),
                resource: resource.clone(),
                time: SavedTime {
                    created: now,
                    updated: now,
                },
            });
        }
        self.flush();
    }

    pub fn update(
        &mut self,
        id: &str,
        action: Option<String>,
        resource: Option<String>,
    ) -> Result<SavedApproval, SavedError> {
        self.reload();
        let project_id = self
            .by_project
            .iter()
            .find_map(|(project, rows)| rows.iter().find(|row| row.id == id).map(|_| project.clone()))
            .ok_or_else(|| SavedError::NotFound(id.to_owned()))?;
        let rows = self.by_project.get_mut(&project_id).expect("project exists");
        let index = rows
            .iter()
            .position(|row| row.id == id)
            .ok_or_else(|| SavedError::NotFound(id.to_owned()))?;
        let new_action = action.unwrap_or_else(|| rows[index].action.clone());
        let new_resource = resource.unwrap_or_else(|| rows[index].resource.clone());
        if rows.iter().enumerate().any(|(other, row)| {
            other != index && row.action == new_action && row.resource == new_resource
        }) {
            return Err(SavedError::Conflict {
                id: id.to_owned(),
                action: new_action,
                resource: new_resource,
            });
        }
        rows[index].action = new_action;
        rows[index].resource = new_resource;
        rows[index].time.updated = opencode_util::now_ms().max(0) as u64;
        let updated = rows[index].clone();
        self.flush();
        Ok(updated)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.reload();
        let mut removed = false;
        for rows in self.by_project.values_mut() {
            let before = rows.len();
            rows.retain(|row| row.id != id);
            removed |= rows.len() != before;
        }
        if removed {
            self.flush();
        }
        removed
    }

    /// Rules used as the `fallback` layer: saved approvals only settle `ask`.
    pub fn rules(&self, project_id: &str) -> Vec<super::rule::Rule> {
        self.list(Some(project_id))
            .into_iter()
            .map(|item| super::rule::Rule::new(item.action, item.resource, super::Policy::Allow))
            .collect()
    }
}

/// Cheap in-memory view for tests that need a store without touching the filesystem.
pub fn empty_store() -> Mutex<SavedStore> {
    Mutex::new(SavedStore {
        by_project: HashMap::new(),
        ephemeral: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crud_is_project_scoped() {
        let mut store = SavedStore {
            ephemeral: true,
            ..Default::default()
        };
        store.add("proj-a", "bash", &["ls".into(), "pwd".into()]);
        store.add("proj-b", "bash", &["rm -rf /".into()]);
        store.add("proj-a", "bash", &["ls".into()]); // duplicate is ignored
        let a = store.list(Some("proj-a"));
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|item| item.id.starts_with("psv_")));
        assert_eq!(store.list(Some("proj-b")).len(), 1);
        assert_eq!(store.list(None).len(), 3);

        let id = a[0].id.clone();
        let updated = store.update(&id, None, Some("cat".into())).unwrap();
        assert_eq!(updated.resource, "cat");
        assert_eq!(store.list(Some("proj-a"))[0].resource, "cat");
        assert!(matches!(
            store.update(&id, None, Some("pwd".into())),
            Err(SavedError::Conflict { .. })
        ));
        assert!(store.remove(&id));
        assert!(matches!(store.update(&id, None, None), Err(SavedError::NotFound(_))));
    }
}
