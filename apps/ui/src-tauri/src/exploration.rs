//! Mock-only exploration adapter gate (ADR 0022 section 3).
//!
//! The adapter holds illustrative state for design experiments in memory. It is only reachable
//! on a connection the Rust bridge has verified for the exploratory profile, and every command
//! is bound to that connection's generation (the bridge's connection epoch). A disconnect clears
//! the epoch, so a result from a replaced connection can never read or repopulate a new one. The
//! adapter never supplies section snapshots, action descriptors or applied-state observations.

use std::collections::BTreeMap;
use std::sync::Mutex;

use powertamer_contracts::{ErrorCode, MockProfile, RpcError};
use serde::Serialize;
use serde_json::json;
use tauri::State;
use tokio::sync::watch;

type Result<T> = std::result::Result<T, RpcError>;

const MAX_ENTRIES: usize = 64;
const MAX_KEY_BYTES: usize = 64;
const MAX_VALUE_BYTES: usize = 16 * 1024;

pub(crate) struct Exploration {
    /// The profile this process was launched for. Neither the page nor a request can change it.
    profile: Option<MockProfile>,
    epoch: watch::Receiver<Option<String>>,
    state: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    generation: Option<String>,
    entries: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Admission {
    eligible: bool,
    profile: Option<&'static str>,
    /// The generation to present with later commands. Present only while eligible.
    connection_epoch: Option<String>,
}

impl Exploration {
    pub(crate) fn new(
        profile: Option<MockProfile>,
        epoch: watch::Receiver<Option<String>>,
    ) -> Self {
        Self {
            profile,
            epoch,
            state: Mutex::default(),
        }
    }

    fn current_generation(&self) -> Option<String> {
        if self.profile == Some(MockProfile::Exploratory) {
            self.epoch.borrow().clone()
        } else {
            None
        }
    }

    fn admission(&self) -> Admission {
        let connection_epoch = self.current_generation();
        Admission {
            eligible: connection_epoch.is_some(),
            profile: self.profile.map(MockProfile::as_str),
            connection_epoch,
        }
    }

    fn admit(&self, generation: &str) -> Result<()> {
        if self.current_generation().as_deref() == Some(generation) {
            Ok(())
        } else {
            Err(RpcError::with_details(
                ErrorCode::ActionUnavailable,
                json!({"unavailable_reason": "exploration_not_admitted"}),
            ))
        }
    }

    fn get(&self, generation: &str, key: &str) -> Result<Option<String>> {
        self.admit(generation)?;
        let state = self.state.lock().unwrap();
        // State from another generation is never visible to this one.
        Ok((state.generation.as_deref() == Some(generation))
            .then(|| state.entries.get(key).cloned())
            .flatten())
    }

    fn set(&self, generation: &str, key: &str, value: &str) -> Result<()> {
        check_key(key)?;
        if value.len() > MAX_VALUE_BYTES {
            return Err(RpcError::new(ErrorCode::OutOfBounds));
        }
        self.admit(generation)?;
        let mut state = self.state.lock().unwrap();
        // Check again under the lock, before committing, so a disconnect that happened while
        // this call waited cannot repopulate state for a newer generation.
        self.admit(generation)?;
        if state.generation.as_deref() != Some(generation) {
            state.entries.clear();
            state.generation = Some(generation.to_owned());
        }
        if !state.entries.contains_key(key) && state.entries.len() >= MAX_ENTRIES {
            return Err(RpcError::new(ErrorCode::OutOfBounds));
        }
        state.entries.insert(key.to_owned(), value.to_owned());
        Ok(())
    }
}

fn check_key(key: &str) -> Result<()> {
    if (1..=MAX_KEY_BYTES).contains(&key.len())
        && key.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
    {
        Ok(())
    } else {
        Err(RpcError::new(ErrorCode::InvalidParams))
    }
}

#[tauri::command]
pub(crate) fn exploration_admission(exploration: State<'_, Exploration>) -> Admission {
    exploration.admission()
}

#[tauri::command]
pub(crate) fn exploration_get(
    exploration: State<'_, Exploration>,
    connection_epoch: String,
    key: String,
) -> Result<Option<String>> {
    exploration.get(&connection_epoch, &key)
}

#[tauri::command]
pub(crate) fn exploration_set(
    exploration: State<'_, Exploration>,
    connection_epoch: String,
    key: String,
    value: String,
) -> Result<()> {
    exploration.set(&connection_epoch, &key, &value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(profile: Option<MockProfile>) -> (Exploration, watch::Sender<Option<String>>) {
        let (epoch, current) = watch::channel(None);
        (Exploration::new(profile, current), epoch)
    }

    fn code(result: Result<impl std::fmt::Debug>) -> ErrorCode {
        result.unwrap_err().error_code
    }

    #[test]
    fn only_a_verified_exploratory_connection_is_eligible() {
        for profile in [None, Some(MockProfile::Conformance)] {
            let (exploration, epoch) = adapter(profile);
            epoch.send_replace(Some("one".into()));
            let admission = exploration.admission();
            assert!(!admission.eligible);
            assert_eq!(admission.connection_epoch, None);
            assert_eq!(
                code(exploration.set("one", "k", "v")),
                ErrorCode::ActionUnavailable
            );
            assert_eq!(
                code(exploration.get("one", "k")),
                ErrorCode::ActionUnavailable
            );
        }
        let (exploration, epoch) = adapter(Some(MockProfile::Exploratory));
        // Launched for exploration but not connected: not eligible.
        assert!(!exploration.admission().eligible);
        epoch.send_replace(Some("one".into()));
        assert_eq!(
            exploration.admission(),
            Admission {
                eligible: true,
                profile: Some("exploratory"),
                connection_epoch: Some("one".into())
            }
        );
    }

    #[test]
    fn a_guessed_or_stale_generation_is_refused() {
        let (exploration, epoch) = adapter(Some(MockProfile::Exploratory));
        epoch.send_replace(Some("one".into()));
        assert_eq!(
            code(exploration.set("guess", "k", "v")),
            ErrorCode::ActionUnavailable
        );
        exploration.set("one", "k", "v").unwrap();
        assert_eq!(exploration.get("one", "k").unwrap().as_deref(), Some("v"));
        // Disconnect revokes eligibility and the old generation stops working at once.
        epoch.send_replace(None);
        assert!(!exploration.admission().eligible);
        assert_eq!(
            code(exploration.get("one", "k")),
            ErrorCode::ActionUnavailable
        );
        assert_eq!(
            code(exploration.set("one", "k", "late")),
            ErrorCode::ActionUnavailable
        );
    }

    #[test]
    fn a_new_generation_never_sees_or_receives_state_from_the_old_one() {
        let (exploration, epoch) = adapter(Some(MockProfile::Exploratory));
        epoch.send_replace(Some("one".into()));
        exploration.set("one", "draft", "old").unwrap();
        epoch.send_replace(None);
        epoch.send_replace(Some("two".into()));
        assert_eq!(exploration.get("two", "draft").unwrap(), None);
        // A late result from the superseded generation cannot repopulate the new one.
        assert_eq!(
            code(exploration.set("one", "draft", "late")),
            ErrorCode::ActionUnavailable
        );
        assert_eq!(exploration.get("two", "draft").unwrap(), None);
        exploration.set("two", "draft", "new").unwrap();
        assert_eq!(
            exploration.get("two", "draft").unwrap().as_deref(),
            Some("new")
        );
    }

    #[test]
    fn keys_and_values_are_bounded() {
        let (exploration, epoch) = adapter(Some(MockProfile::Exploratory));
        epoch.send_replace(Some("one".into()));
        for key in ["", "Upper", "a b", "é", &"a".repeat(MAX_KEY_BYTES + 1)] {
            assert_eq!(
                code(exploration.set("one", key, "v")),
                ErrorCode::InvalidParams,
                "{key:?}"
            );
        }
        assert_eq!(
            code(exploration.set("one", "k", &"x".repeat(MAX_VALUE_BYTES + 1))),
            ErrorCode::OutOfBounds
        );
        for index in 0..MAX_ENTRIES {
            exploration.set("one", &format!("k{index}"), "v").unwrap();
        }
        assert_eq!(
            code(exploration.set("one", "extra", "v")),
            ErrorCode::OutOfBounds
        );
        // Replacing an existing key is still allowed at capacity.
        exploration.set("one", "k0", "w").unwrap();
    }
}
