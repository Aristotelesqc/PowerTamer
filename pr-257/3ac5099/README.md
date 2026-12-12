# Observation in the exploratory preview

Native composition 3ac5099df7bd45fe64cf29a28e4eb2c78873636e combines the [previous Home, Settings and hardware composition](../../pr-256/4a93856)
at 4a93856e39d71ea6d598dc611faec1b968cb235e with PR #257 at 77d81b25b234a834f04b50bc4651cabdfa4856c0.
The merge reuses the admitted connection epoch for Home and Activity and
keeps the existing shared adapter, navigation, catalogs and test manifest.
The build uses the local channel and launches both executables with the
exploratory profile and the isolated exploratory-observation tag.

- [Active Observation and decision, English light](activity-observing-en-light.png)
- [Unresolved recovery, French dark at 480 px and 200% text](activity-unresolved-fr-dark-480-200.png)
- [Native geometry report](geometry-report.json)

Four Windows WebView2 invariants passed. The walkthrough verified keyboard
activation, preparation and observing states, the timestamped example,
Activity and Home navigation, stopping from Home, and unresolved recovery.
Chrome also verified fresh state after reconnect and conformance exclusion.
The captures use the solid Mica fallback. The global switch and decisions
are illustrative and last only for the verified mock connection.
Production observation, recovery and history, per-module scope, tray
integration, Narrator and actual Windows Contrast Themes remain open.

## Executable SHA-256

- powertamer.exe BB70503A58A030A234A0A2DED4EDCD630E23E25BDCAFBCDF235544852696285D
- powertamer-ui.exe B374AEB33839A6A678B0BD1EFC842FF4C8D6E7E6E2A429C7F1BC4E1840279FDF
