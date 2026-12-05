cli-help =
    Utilisation : powertamer [action] [options]

    PowerTamer démarre si aucune action n’est indiquée.

    Actions
      --help                       Afficher cette aide.
      --version                    Afficher l’identifiant de la version.
      --list-monitors              Lister les écrans détectés et leurs identifiants de ressource.
      --opt-in <resource_id>       Activer la gestion d’un écran pendant que PowerTamer est arrêté.
      --opt-out <resource_id>      Désactiver la gestion d’un écran pendant que PowerTamer est arrêté.
      --keep-awake on|off          Enregistrer le réglage de veille pendant que PowerTamer est arrêté.
      --restore-owned              Rétablir l’état des écrans pris en charge pendant que PowerTamer est arrêté.
      --autostart on|off|status    Modifier ou afficher la tâche d’ouverture de session de l’utilisateur.
      --uninstall                  Rétablir l’état des écrans pris en charge et supprimer la tâche d’ouverture de session.
      --forget <record_id|all>     Supprimer les entrées irrécupérables du journal pendant que PowerTamer est arrêté.

    Options
      --log-dir <path>             Définir le dossier de base des journaux.
      --journal-dir <path>         Définir le dossier du journal de récupération.
      --config-dir <path>          Définir le dossier de configuration au démarrage, pour lister les écrans ou pour modifier les réglages.
      --wake-at-lock true|false    Indiquer si un écran peut se rallumer à l’écran de verrouillage lors de l’activation ou de la désactivation de sa gestion.
