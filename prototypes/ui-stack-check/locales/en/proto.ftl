common-window-title = PowerTamer — UI Stack Verification Prototype
common-app-heading = PowerTamer UI Stack Check
common-app-subtitle = Empirical verification of ADR 0001–0003 and issue #29
common-language-label = Interface language
common-language-en = English
common-language-fr = Français

bootstrap-error-heading = Startup check failed
bootstrap-error-badge = Bootstrap error
bootstrap-error-timeout = Timed out after { $seconds } s while waiting for the Rust backend to respond.
bootstrap-error-failed = Could not initialize the prototype state: { $detail }
bootstrap-retry = Retry
bootstrap-retrying = Retrying…

status-rust-banner =
    Rust core ({ $locale }): { $count ->
        [one] { $count } telemetry sample streamed
       *[other] { $count } telemetry samples streamed
    }
status-backdrop-mica = Backdrop: Mica (Windows 11)
status-backdrop-solid = Backdrop: Solid fallback (no Mica)

diagnostics-heading = Runtime & Security Checks
diagnostics-webview-ok = WebView2 { $current } (minimum required: { $minimum }) — OK
diagnostics-webview-unsupported = WebView2 { $current } is below the required minimum { $minimum }. Please update Microsoft Edge WebView2 Runtime.
diagnostics-trusted-types-active = Trusted Types enforced (policy creation blocked by trusted-types 'none')
diagnostics-trusted-types-inactive = Trusted Types API not detected
diagnostics-global-tauri-hidden = window.__TAURI__ hidden (withGlobalTauri: false)
diagnostics-global-tauri-exposed = window.__TAURI__ is exposed!
diagnostics-prototype-frozen = Object.prototype is frozen (freezePrototype: true)
diagnostics-prototype-mutable = Object.prototype is NOT frozen

accent-heading = Windows Accent Ramp (WinRT UISettings)
accent-swatch-base = Accent
accent-swatch-light1 = Light 1
accent-swatch-light2 = Light 2
accent-swatch-light3 = Light 3
accent-swatch-dark1 = Dark 1
accent-swatch-dark2 = Dark 2
accent-swatch-dark3 = Dark 3

telemetry-heading = Simulated Telemetry Stream (~1 Hz via Tauri Channel)
telemetry-error-badge = Stream error
telemetry-error-heading = Live updates unavailable
telemetry-error-subscribe = Could not subscribe to live updates: { $detail }
telemetry-figure-caption = Simulated test waveform data (CPU & GPU W, power tier) — not real hardware telemetry
telemetry-pause = Pause stream
telemetry-resume = Resume stream
telemetry-status-streaming = Streaming
telemetry-status-paused = Paused
telemetry-samples-count =
    { $count ->
        [one] { $count } sample received
       *[other] { $count } samples received
    }
telemetry-latest-reading = Latest: CPU { $cpu } W, GPU { $gpu } W ({ $tier })
telemetry-table-summary = Recent simulated telemetry samples (accessible table)
telemetry-col-time = Time
telemetry-col-cpu = CPU (W)
telemetry-col-gpu = GPU (W)
telemetry-col-tier = Tier
telemetry-series-cpu = CPU (W)
telemetry-series-gpu = GPU (W)
telemetry-tier-active = Active
telemetry-tier-away = Away
telemetry-tier-drowsy = Drowsy
