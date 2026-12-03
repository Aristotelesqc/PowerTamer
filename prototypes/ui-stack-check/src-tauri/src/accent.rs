use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccentRamp {
    pub accent: String,
    pub light1: String,
    pub light2: String,
    pub light3: String,
    pub dark1: String,
    pub dark2: String,
    pub dark3: String,
}

impl Default for AccentRamp {
    fn default() -> Self {
        Self {
            accent: "#0078d4".to_owned(),
            light1: "#0091f8".to_owned(),
            light2: "#4cc2ff".to_owned(),
            light3: "#99ebff".to_owned(),
            dark1: "#0067c0".to_owned(),
            dark2: "#003e92".to_owned(),
            dark3: "#001a68".to_owned(),
        }
    }
}

#[cfg(windows)]
pub struct AccentWatcher {
    _settings: windows::UI::ViewManagement::UISettings,
    _token: i64,
}

#[cfg(not(windows))]
pub struct AccentWatcher;

#[cfg(windows)]
fn read_from_ui_settings(
    settings: &windows::UI::ViewManagement::UISettings,
) -> windows::core::Result<AccentRamp> {
    use windows::UI::ViewManagement::UIColorType;

    let fmt = |kind: UIColorType| -> windows::core::Result<String> {
        let color = settings.GetColorValue(kind)?;
        Ok(format!("#{:02x}{:02x}{:02x}", color.R, color.G, color.B))
    };

    Ok(AccentRamp {
        accent: fmt(UIColorType::Accent)?,
        light1: fmt(UIColorType::AccentLight1)?,
        light2: fmt(UIColorType::AccentLight2)?,
        light3: fmt(UIColorType::AccentLight3)?,
        dark1: fmt(UIColorType::AccentDark1)?,
        dark2: fmt(UIColorType::AccentDark2)?,
        dark3: fmt(UIColorType::AccentDark3)?,
    })
}

pub fn read_accent_ramp() -> Result<AccentRamp, String> {
    #[cfg(windows)]
    {
        windows::UI::ViewManagement::UISettings::new()
            .and_then(|settings| read_from_ui_settings(&settings))
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    Err("UISettings requires Windows".to_owned())
}

pub fn watch_accent_changes(app: AppHandle) -> Option<AccentWatcher> {
    #[cfg(windows)]
    {
        use windows::Foundation::TypedEventHandler;
        use windows::UI::ViewManagement::UISettings;
        use windows::core::IInspectable;

        let settings = UISettings::new().ok()?;
        let handler = TypedEventHandler::<UISettings, IInspectable>::new(move |sender, _| {
            if let Some(ui) = sender.as_ref()
                && let Ok(ramp) = read_from_ui_settings(ui)
            {
                let _ = app.emit("accent-changed", ramp);
            }
            Ok(())
        });
        let token = settings.ColorValuesChanged(&handler).ok()?;
        Some(AccentWatcher {
            _settings: settings,
            _token: token,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Some(AccentWatcher)
    }
}
