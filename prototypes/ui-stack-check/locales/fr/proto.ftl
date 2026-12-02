common-window-title = PowerTamer — Prototype de vérification de la stack UI
common-app-heading = Vérification de la stack UI PowerTamer
common-app-subtitle = Vérification empirique des ADR 0001–0003 et du ticket #29
common-language-label = Langue de l’interface
common-language-en = English
common-language-fr = Français

bootstrap-error-heading = Échec de la vérification au démarrage
bootstrap-error-badge = Erreur d’initialisation
bootstrap-error-timeout = Délai d’attente dépassé après { $seconds } s en attendant la réponse du backend Rust.
bootstrap-error-failed = Impossible d’initialiser l’état du prototype : { $detail }
bootstrap-retry = Réessayer
bootstrap-retrying = Nouvelle tentative…

status-rust-banner =
    Cœur Rust ({ $locale }) : { $count ->
        [one] { $count } échantillon de télémétrie diffusé
       *[other] { $count } échantillons de télémétrie diffusés
    }
status-backdrop-mica = Arrière-plan : Mica (Windows 11)
status-backdrop-solid = Arrière-plan : repli opaque (sans Mica)

diagnostics-heading = Contrôles d’exécution et de sécurité
diagnostics-webview-ok = WebView2 { $current } (minimum requis : { $minimum }) — OK
diagnostics-webview-unsupported = WebView2 { $current } est inférieur au minimum requis { $minimum }. Veuillez mettre à jour Microsoft Edge WebView2 Runtime.
diagnostics-trusted-types-active = Trusted Types actif (création de politique bloquée par trusted-types 'none')
diagnostics-trusted-types-inactive = API Trusted Types non détectée
diagnostics-global-tauri-hidden = window.__TAURI__ masqué (withGlobalTauri: false)
diagnostics-global-tauri-exposed = window.__TAURI__ est exposé !
diagnostics-prototype-frozen = Object.prototype figé (freezePrototype: true)
diagnostics-prototype-mutable = Object.prototype n’est PAS figé

accent-heading = Rampe d’accent Windows (WinRT UISettings)
accent-swatch-base = Accent
accent-swatch-light1 = Clair 1
accent-swatch-light2 = Clair 2
accent-swatch-light3 = Clair 3
accent-swatch-dark1 = Sombre 1
accent-swatch-dark2 = Sombre 2
accent-swatch-dark3 = Sombre 3

telemetry-heading = Flux de télémétrie simulée (~1 Hz via Tauri Channel)
telemetry-error-badge = Erreur de flux
telemetry-error-heading = Mises à jour en direct indisponibles
telemetry-error-subscribe = Impossible de s’abonner aux mises à jour en direct : { $detail }
telemetry-figure-caption = Données d’onde de test simulées (CPU et GPU en W, palier) — pas de télémétrie matérielle réelle
telemetry-pause = Mettre en pause
telemetry-resume = Reprendre le flux
telemetry-status-streaming = En direct
telemetry-status-paused = En pause
telemetry-samples-count =
    { $count ->
        [one] { $count } échantillon reçu
       *[other] { $count } échantillons reçus
    }
telemetry-latest-reading = Dernière mesure : CPU { $cpu } W, GPU { $gpu } W ({ $tier })
telemetry-table-summary = Échantillons récents de télémétrie simulée (tableau accessible)
telemetry-col-time = Heure
telemetry-col-cpu = CPU (W)
telemetry-col-gpu = GPU (W)
telemetry-col-tier = Palier
telemetry-series-cpu = CPU (W)
telemetry-series-gpu = GPU (W)
telemetry-tier-active = Actif
telemetry-tier-away = Absent
telemetry-tier-drowsy = Assoupi
