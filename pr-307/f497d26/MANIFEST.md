# Lighting with a pending restore in a background session

2026-12-19. Native Tauri and WebView2, release build of #307 at f497d262eb7334f379354d1d8a93c4c09ae0b85d (dev parent 101df51). The UI is unchanged. Only the isolated mock's normal Lighting fixture is patched to simulate a reachable server, an owed restore, no console and unknown displays. No real OpenRGB calls or session changes. The empty base profile and off toggle are fixture defaults.

Apply fixture.patch with git apply in a disposable checkout at the revision above. Build with cargo build --release --locked -p powertamer and pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked. Run Capture-MockWindow.ps1 with both binaries, the conformance profile, check.js as GeometryTest and GeometryOptions containing the captures directory.

The French dark run checks the warning and disabled Retry, Capture and Check now, then returns via Home. The English light run checks narrow wrapping. Both use the solid background stand-in and reduced motion. No horizontal page overflow. This is presentation evidence only. Actual RDP transitions (#387), hardware, Narrator and Contrast Themes remain unverified.
- powertamer-ui.exe 10665984 bytes SHA256 2259A82E850E673B4532ABEC7DF91173DCFC9A59985EE920780E4063AAD8BD56
- powertamer.exe 1548288 bytes SHA256 F06C60D7076786D49ECA220370C01A2AB3C059785DED769DF8D0089300C700BD
