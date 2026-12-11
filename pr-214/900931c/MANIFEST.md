# PR 214 at 900931c, native review 2026-12-11

Windows Tauri/WebView2 release build of the pushed commit, core in `--mock` mode, on a Windows
11 workstation in dark mode (apps and system), with a solid black desktop, so Mica renders as the
flat theme colour.

- **On-screen captures of the real window** (`window-*.png`, title bar included, edges trimmed):
  forced Light (`window-light-*`, FR and EN), forced Dark (`window-dark-*`, FR), Follow Windows
  (`window-auto-*`, FR), on Status, Tiers, Keep-awake and General, plus `window-light-after-restart`
  (Light survives a window relaunch). The Dark and Follow Windows title bars look dimmed because the
  window was not in the foreground.
- **Startup, forced Light with Windows dark:** the window was sampled at about 60 Hz from its first
  visible frame. Over the desktop the first frames go #191919, #A0A0A0, #D1D1D1, #F3F3F3 within about
  50 ms; over a white sheet behind the window they go #FFFFFF, #FAFAFA, #F7F7F7, #F5F5F5, #F3F3F3.
  The window is painted light from its first frame and only fades in, so no dark flash was seen at
  this sampling rate. Mock core, so the startup path of the real core is the same UI code.
- CDP page captures (`theme-*.png`) and `geometry-theme-choice.json`: Follow Windows, Light and
  Dark choices in FR and EN set the page theme; four quick clicks end on the last choice.
- Live-window review: 332 passed, 0 failed, 41 captures.

| Executable | SHA-256 |
| --- | --- |
| powertamer-ui.exe | ee5c2c81822798bfbf1f6ccd6591e38462bbc0f591c130ace99425b055c02e60 |
| powertamer.exe | 428ac95d4f7696f4a63927f1402f6928f6697dc10c3feb94d1bf1df45fa88b87 |
