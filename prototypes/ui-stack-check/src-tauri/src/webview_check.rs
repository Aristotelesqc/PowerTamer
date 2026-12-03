use fluent_bundle::FluentArgs;
use serde::Serialize;

use crate::i18n::I18nCatalogs;

pub const MIN_WEBVIEW2_VERSION: &str = "135.0.0.0";
const MIN_WEBVIEW2_PARTS: [u32; 4] = [135, 0, 0, 0];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebViewStatus {
    pub current: String,
    pub minimum: String,
    pub supported: bool,
    pub error_message: Option<String>,
}

pub fn parse_version_quad(version: &str) -> Option<[u32; 4]> {
    let mut parts = [0_u32; 4];
    let mut count = 0_usize;
    for segment in version.trim().split('.') {
        if count >= 4 {
            return None;
        }
        let parsed = segment.parse::<u32>().ok()?;
        parts[count] = parsed;
        count += 1;
    }
    if count == 0 { None } else { Some(parts) }
}

pub fn evaluate_webview_version(
    detected: Option<&str>,
    catalogs: &I18nCatalogs,
    locale: Option<&str>,
) -> WebViewStatus {
    let current = detected.unwrap_or("unknown").to_owned();
    let supported = parse_version_quad(&current)
        .map(|quad| quad >= MIN_WEBVIEW2_PARTS)
        .unwrap_or(false);

    let error_message = if supported {
        None
    } else {
        let mut args = FluentArgs::new();
        args.set("current", current.as_str());
        args.set("minimum", MIN_WEBVIEW2_VERSION);
        Some(catalogs.format(locale, "diagnostics-webview-unsupported", Some(&args)))
    };

    WebViewStatus {
        current,
        minimum: MIN_WEBVIEW2_VERSION.to_owned(),
        supported,
        error_message,
    }
}

pub fn check_runtime_webview(catalogs: &I18nCatalogs, locale: Option<&str>) -> WebViewStatus {
    let detected = tauri::webview_version().ok();
    evaluate_webview_version(detected.as_deref(), catalogs, locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_respects_floor() {
        let catalogs = I18nCatalogs::new();

        let below = evaluate_webview_version(Some("134.0.3124.85"), &catalogs, Some("en"));
        assert!(!below.supported);
        assert!(
            below
                .error_message
                .as_deref()
                .is_some_and(|msg| msg.contains("134.0.3124.85") && msg.contains("135.0.0.0"))
        );

        let equal = evaluate_webview_version(Some("135.0.0.0"), &catalogs, Some("en"));
        assert!(equal.supported);
        assert!(equal.error_message.is_none());

        let above = evaluate_webview_version(Some("146.0.3800.12"), &catalogs, Some("fr"));
        assert!(above.supported);
        assert!(above.error_message.is_none());
    }
}
