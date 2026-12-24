//! Pure target resolution and the "send only on change" controller (ADR 0032 section 4).

use super::config::LightingConfig;

/// Observations that can activate a rule. Display-off is the only one wired so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Observed {
    /// `None` until Windows has reported a display state: nothing is sent before it is known
    /// (ADR 0032 §4, priority rule 5).
    pub display_off: Option<bool>,
}

/// Returns the profile that should be loaded, or `None` when the integration is off or the
/// display state is not known yet.
pub fn resolve(config: &LightingConfig, observed: &Observed) -> Option<String> {
    if !config.enabled {
        return None;
    }
    let base = config.base_profile.as_ref()?;
    let display_off = observed.display_off?;
    // Highest priority first (ADR 0032 §4, priority rule 1). Display-off is the only trigger so far.
    if display_off && let Some(profile) = &config.display_off_profile {
        return Some(profile.clone());
    }
    Some(base.clone())
}

/// Tracks what PowerTamer last loaded so that a command is sent only when the target changes
/// and a failed command is retried at the next event.
#[derive(Debug, Default)]
pub struct Controller {
    /// `Some(name)` after a successful load. `None` means PowerTamer has loaded nothing and
    /// the lighting is assumed to be the base profile.
    loaded: Option<String>,
    /// A load may have reached OpenRGB without being confirmed (failure after the packet was
    /// written, or another active profile reported): the real lighting is unknown, so the next
    /// resolution sends its target whatever it is (ADR 0032 §4, rule 4).
    unknown: bool,
    /// Back on the console: another session may have changed the lighting, so the next
    /// resolution sends its target. Unlike `unknown`, this alone owes no restore, because
    /// PowerTamer did not change the lighting.
    resync: bool,
}

impl Controller {
    /// Returns the profile to load for these observations, if a command is needed.
    pub fn next(&self, config: &LightingConfig, observed: &Observed) -> Option<String> {
        let target = resolve(config, observed)?;
        if self.unknown || self.resync {
            return Some(target);
        }
        let current = self.loaded.as_ref().or(config.base_profile.as_ref());
        (current != Some(&target)).then_some(target)
    }

    pub fn record_loaded(&mut self, name: &str, config: &LightingConfig) {
        self.unknown = false;
        self.resync = false;
        self.loaded = if config.base_profile.as_deref() == Some(name) {
            None
        } else {
            Some(name.to_owned())
        };
    }

    /// Forgets what was loaded: the lighting is back on the base profile.
    pub fn clear(&mut self) {
        self.loaded = None;
        self.unknown = false;
        self.resync = false;
    }

    /// The lighting is no longer known: the next event sends its target, whatever it is.
    pub fn forget(&mut self) {
        self.unknown = true;
    }

    /// Back on the console: send the next target even if it matches what was last loaded.
    pub fn resync(&mut self) {
        self.resync = true;
    }

    /// True while the lighting may be away from the base profile because of PowerTamer.
    pub const fn restore_owed(&self) -> bool {
        self.loaded.is_some() || self.unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> LightingConfig {
        LightingConfig {
            enabled: true,
            base_profile: Some("Jour".into()),
            display_off_profile: Some("Nuit".into()),
            ..LightingConfig::default()
        }
    }

    const OFF: Observed = Observed {
        display_off: Some(true),
    };
    const ON: Observed = Observed {
        display_off: Some(false),
    };

    #[test]
    fn disabled_resolves_nothing() {
        let mut disabled = config();
        disabled.enabled = false;
        assert_eq!(resolve(&disabled, &OFF), None);
    }

    #[test]
    fn display_off_picks_rule_and_on_returns_to_base() {
        let config = config();
        assert_eq!(resolve(&config, &OFF).as_deref(), Some("Nuit"));
        assert_eq!(resolve(&config, &ON).as_deref(), Some("Jour"));
    }

    #[test]
    fn display_off_without_rule_keeps_base() {
        let mut config = config();
        config.display_off_profile = None;
        assert_eq!(resolve(&config, &OFF).as_deref(), Some("Jour"));
    }

    #[test]
    fn unknown_display_state_resolves_nothing() {
        assert_eq!(resolve(&config(), &Observed::default()), None);
        assert_eq!(
            Controller::default().next(&config(), &Observed::default()),
            None
        );
    }

    #[test]
    fn startup_with_display_on_sends_nothing() {
        assert_eq!(Controller::default().next(&config(), &ON), None);
    }

    #[test]
    fn one_command_per_change_and_no_duplicates() {
        let config = config();
        let mut controller = Controller::default();
        assert_eq!(controller.next(&config, &OFF).as_deref(), Some("Nuit"));
        controller.record_loaded("Nuit", &config);
        assert!(controller.restore_owed());
        assert_eq!(controller.next(&config, &OFF), None);
        assert_eq!(controller.next(&config, &ON).as_deref(), Some("Jour"));
        controller.record_loaded("Jour", &config);
        assert!(!controller.restore_owed());
        assert_eq!(controller.next(&config, &ON), None);
    }

    #[test]
    fn failed_load_is_retried_at_next_event() {
        let config = config();
        let controller = Controller::default();
        // The load for OFF failed, so nothing was recorded: the next event asks again.
        assert_eq!(controller.next(&config, &OFF).as_deref(), Some("Nuit"));
        assert_eq!(controller.next(&config, &OFF).as_deref(), Some("Nuit"));
    }

    #[test]
    fn a_forgotten_state_sends_the_target_even_if_it_was_last_recorded() {
        let config = config();
        let mut controller = Controller::default();
        controller.record_loaded("Nuit", &config);
        controller.forget();
        assert!(controller.restore_owed());
        assert_eq!(controller.next(&config, &OFF).as_deref(), Some("Nuit"));
        controller.record_loaded("Nuit", &config);
        assert_eq!(controller.next(&config, &OFF), None);
    }

    #[test]
    fn a_resync_sends_the_target_once_and_owes_nothing() {
        let config = config();
        let mut controller = Controller::default();
        controller.resync();
        assert!(!controller.restore_owed());
        assert_eq!(controller.next(&config, &ON).as_deref(), Some("Jour"));
        controller.record_loaded("Jour", &config);
        assert_eq!(controller.next(&config, &ON), None);
    }
}
