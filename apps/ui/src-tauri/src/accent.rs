use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows::Foundation::TypedEventHandler;
use windows::UI::Color;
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
}

impl AccentRamp {
    fn read(
        get_color: impl Fn(UIColorType) -> windows::core::Result<Color>,
    ) -> windows::core::Result<Self> {
        let read_hex = |kind| get_color(kind).map(hex);
        Ok(Self {
            accent: read_hex(UIColorType::Accent)?,
            light1: read_hex(UIColorType::AccentLight1)?,
            light2: read_hex(UIColorType::AccentLight2)?,
            light3: read_hex(UIColorType::AccentLight3)?,
            dark1: read_hex(UIColorType::AccentDark1)?,
            dark2: read_hex(UIColorType::AccentDark2)?,
        })
    }
}

fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.R, color.G, color.B)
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
        AccentRamp::read(|kind| self.settings.GetColorValue(kind))
    }
}

impl Drop for AccentSettings {
    fn drop(&mut self) {
        if let Some(token) = self.subscription {
            let _ = self.settings.RemoveColorValuesChanged(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_zero_padded_lowercase_rgb_without_alpha() {
        let color = Color {
            A: 0x80,
            R: 0x00,
            G: 0x0b,
            B: 0xfe,
        };
        assert_eq!(hex(color), "#000bfe");
    }

    #[test]
    fn maps_all_six_frontend_accent_slots() {
        let ramp = AccentRamp::read(|kind| {
            let red = match kind {
                UIColorType::Accent => 1,
                UIColorType::AccentLight1 => 2,
                UIColorType::AccentLight2 => 3,
                UIColorType::AccentLight3 => 4,
                UIColorType::AccentDark1 => 5,
                UIColorType::AccentDark2 => 6,
                _ => panic!("unexpected UIColorType"),
            };
            Ok(Color {
                A: 255,
                R: red,
                G: 0,
                B: 0,
            })
        })
        .unwrap();

        assert_eq!(ramp.accent, "#010000");
        assert_eq!(ramp.light1, "#020000");
        assert_eq!(ramp.light2, "#030000");
        assert_eq!(ramp.light3, "#040000");
        assert_eq!(ramp.dark1, "#050000");
        assert_eq!(ramp.dark2, "#060000");
    }

    #[test]
    fn reads_ramp_when_dark3_is_unavailable() {
        const E_FAIL: windows::core::HRESULT = windows::core::HRESULT(0x8000_4005_u32 as i32);

        let ramp = AccentRamp::read(|kind| {
            if kind == UIColorType::AccentDark3 {
                return Err(windows::core::Error::from_hresult(E_FAIL));
            }
            Ok(Color::default())
        });

        assert!(ramp.is_ok());
    }
}
