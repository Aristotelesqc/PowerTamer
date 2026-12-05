cli-help =
    Usage: powertamer [action] [options]

    PowerTamer starts when no action is specified.

    Actions
      --help                       Show this help.
      --version                    Show the build identity.
      --list-monitors              List detected monitors and their resource IDs.
      --opt-in <resource_id>       Enable management for one monitor while the core is stopped.
      --opt-out <resource_id>      Disable management for one monitor while the core is stopped.
      --keep-awake on|off          Save the keep-awake setting while the core is stopped.
      --restore-owned              Restore owned monitor state while the core is stopped.
      --autostart on|off|status    Change or show the current user's logon task.
      --uninstall                  Restore owned monitor state and remove the logon task.
      --forget <record_id|all>     Discard unrecoverable journal records while the core is stopped.

    Options
      --log-dir <path>             Set the base log directory.
      --journal-dir <path>         Set the recovery journal directory.
      --config-dir <path>          Set the configuration directory for startup, monitor listing or configuration edits.
      --wake-at-lock true|false    Set whether a monitor can wake at the lock screen when opting in or out.
