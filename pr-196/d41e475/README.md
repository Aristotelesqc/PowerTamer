# Radio primitive in the native Tiers page

These Windows Tauri/WebView2 captures exercise #196 at the assembled #197 source
d41e475b1c355fed5fcacff84f408286e224ac1b. The primitive head is 6e6120d4b8d4e7c4cf5935cd0e0953216c63a357.
The [full run and source manifest](../../pr-197/d41e475/) identify the published inputs and executable hashes.

- [Balanced and descriptive alternatives](default-tiers-en-light-960.png)
- [Checked and unavailable Custom option](default-tiers-custom-en-dark-600.png)
- [French Tiers at 200 percent text](default-tiers-fr-dark-480-limits-text-200.png)

Light and dark are emulated in native WebView2. Screenshots use the solid WinUI
Mica fallback. The controlled pending/rejection and accessibility tree regressions in
[PR #196](https://github.com/Aristotelesqc/PowerTamer/pull/196#issuecomment-7584817708)
are separate Chrome checks. Narrator and actual Windows Contrast Themes remain unverified.
