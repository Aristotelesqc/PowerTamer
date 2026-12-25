pwrtmr-help =
    pwrtmr status
        Check whether the running PowerTamer core responds.
    pwrtmr quit [--require-clean] [--no-wait]
        Ask PowerTamer to restore the monitors it manages and quit.
        --require-clean refuses to quit if restoration cannot be confirmed.
        --no-wait waits for the reply but skips waiting for the process to exit.
    --timeout <seconds>   Wait up to 30 seconds for quit or 15 for status by default.
    --kv                  Print key=value pairs (default).
    --json                Print one JSON object.
    --version             Show the build version.
    --help                Show this help.
