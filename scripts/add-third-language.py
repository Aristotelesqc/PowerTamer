"""Add a temporary Polish catalog made from English, to prove that a language needs no code (#484).

Each one-line message with an argument gets the plural forms that Polish has and English has not.
CI runs the tests again with it. Never commit the result.
"""

import re
import shutil
from pathlib import Path

LOCALES = Path(__file__).resolve().parent.parent / "locales"
MESSAGE = re.compile(r"^([a-z][\w-]*) = (.*\{ \$([\w-]+) \}.*)$")


def translate(source: str) -> str:
    lines = source.splitlines()
    result = []
    for index, line in enumerate(lines):
        message = MESSAGE.match(line)
        continued = index + 1 < len(lines) and lines[index + 1].startswith((" ", "\t"))
        if message and not continued:
            key, text, argument = message.groups()
            result.append(f"{key} = {{ ${argument} ->")
            result.extend(f"    [{form}] {text}" for form in ("one", "few", "many"))
            result.extend([f"   *[other] {text}", "}"])
        else:
            result.append(line)
    return "\n".join(result) + "\n"


def main() -> None:
    target = LOCALES / "pl"
    shutil.copytree(LOCALES / "en", target)
    plurals = 0
    for file in sorted(target.glob("*.ftl")):
        text = translate(file.read_text(encoding="utf-8"))
        plurals += text.count("[few]")
        file.write_text(text, encoding="utf-8", newline="\n")
    if not plurals:
        raise SystemExit("no message of the third language has a plural")
    print(f"locales/pl: {plurals} messages with Polish plural forms")


if __name__ == "__main__":
    main()
