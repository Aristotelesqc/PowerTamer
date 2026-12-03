use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::core::IInspectable;

#[derive(Serialize)]
pub struct AccentRamp {
    accent: String,
    light1: String,
    light2: String,
    light3: String,
    dark1: String,
    dark2: String,
    dark3: String,
}

pub struct AccentSettings {
    settings: UISettings,
    subscription: Option<i64>,
}

impl AccentSettings {
    pub fn new(app: AppHandle) -> windows::core::Result<Self> {
        let settings = UISettings::new()?;
        let handler = TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
            let _ = app.emit_to("main", "accent-changed", ());
            Ok(())
        });
        let subscription = match settings.ColorValuesChanged(&handler) {
            Ok(token) => Some(token),
            Err(error) => {
                eprintln!("UI_ACCENT_SUBSCRIPTION_FAILED: {error}");
                None
            }
        };
        Ok(Self {
            settings,
            subscription,
        })
    }

    pub fn read(&self) -> windows::core::Result<AccentRamp> {
        let hex = |kind| {
            self.settings
                .GetColorValue(kind)
                .map(|color| format!("#{:02x}{:02x}{:02x}", color.R, color.G, color.B))
        };
        Ok(AccentRamp {
            accent: hex(UIColorType::Accent)?,
            light1: hex(UIColorType::AccentLight1)?,
            light2: hex(UIColorType::AccentLight2)?,
            light3: hex(UIColorType::AccentLight3)?,
            dark1: hex(UIColorType::AccentDark1)?,
            dark2: hex(UIColorType::AccentDark2)?,
            dark3: hex(UIColorType::AccentDark3)?,
        })
    }
}

impl Drop for AccentSettings {
    fn drop(&mut self) {
        if let Some(token) = self.subscription {
            let _ = self.settings.RemoveColorValuesChanged(token);
        }
    }
}
