pwrtmr-help =
    pwrtmr status
        Check whether the running PowerTamer core responds.
    pwrtmr start [--no-wait]
        Start PowerTamer in the background and wait until it responds.
        --no-wait returns as soon as it is launched.
    pwrtmr quit [--require-clean] [--no-wait]
        Ask PowerTamer to restore the monitors it manages and quit.
        --require-clean refuses to quit if restoration cannot be confirmed.
        --no-wait waits for the reply but skips waiting for the process to exit.
    pwrtmr get <section> [<setting>...]
        Show the settings of a section, for example general or keepAwake.
        --json also shows what PowerTamer observes and the actions of the section.
    pwrtmr action <action> [<name>=<text>...] [<name>:=<json>...]
        Run an action, for example: pwrtmr action general.set_theme theme=dark
        --expect-revision <number> refuses if the section has changed since that revision.
    --timeout <seconds>   Wait up to 30 seconds for quit or 15 for the others by default.
    --kv                  Print key=value pairs (default).
    --json                Print one JSON object.
    --version             Show the build version.
    --help                Show this help.
