pwrtmr-help =
    pwrtmr status
        Vérifie si PowerTamer est en cours d’exécution et répond.
    pwrtmr quit [--require-clean] [--no-wait]
        Demande à PowerTamer de restaurer les écrans qu’il gère et de quitter.
        --require-clean refuse de quitter si la restauration ne peut pas être confirmée.
        --no-wait attend la réponse sans attendre la fin du processus.
    --timeout <secondes>  Délai par défaut de 30 secondes pour quit et de 15 pour status.
    --kv                  Affiche des paires clé=valeur (par défaut).
    --json                Affiche un seul objet JSON.
    --version             Affiche la version.
    --help                Affiche cette aide.
