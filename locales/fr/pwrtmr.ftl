pwrtmr-help =
    pwrtmr status
        Vérifie si PowerTamer est en cours d’exécution et répond.
    pwrtmr start [--no-wait]
        Lance PowerTamer en arrière-plan et attend qu’il réponde.
        --no-wait rend la main dès que PowerTamer est lancé.
    pwrtmr quit [--require-clean] [--no-wait]
        Demande à PowerTamer de restaurer les écrans qu’il gère et de quitter.
        --require-clean refuse de quitter si la restauration ne peut pas être confirmée.
        --no-wait attend la réponse sans attendre la fin du processus.
    pwrtmr get <section> [<réglage>...]
        Affiche les réglages d’une section, par exemple general ou keepAwake.
        --json affiche aussi ce que PowerTamer observe et les actions de la section.
    pwrtmr action <action> [<nom>=<texte>...] [<nom>:=<json>...]
        Exécute une action, par exemple : pwrtmr action general.set_theme theme=dark
        --expect-revision <nombre> refuse si la section a changé depuis cette révision.
    --timeout <secondes>  Délai par défaut de 30 secondes pour quit et de 15 pour les autres.
    --kv                  Affiche des paires clé=valeur (par défaut).
    --json                Affiche un seul objet JSON.
    --version             Affiche la version.
    --help                Affiche cette aide.
