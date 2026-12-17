"""Unit tests for scripts/check-machine-data.py.

Run: python3 -m unittest scripts/test_check_machine_data.py

Sample values are assembled at run time so that this file passes the scanner itself.
"""

import importlib.util
import struct
import sys
import unittest
import zlib
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "check_machine_data", Path(__file__).with_name("check-machine-data.py")
)
m = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = m
_spec.loader.exec_module(m)

USERS = "Us" + "ers"
REAL_PATH = "C:\\" + USERS + "\\jdoe\\AppData\\Local\\PowerTamer\\logs"
REAL_INSTANCE = "\\\\?\\DISPLAY#AUS2700#5&" + "1a2b3c4d" + "&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"
REAL_HOST = "DESK" + "TOP-K3J9QX2"
REAL_SID = "S-1-5-21-" + "-".join(["3623811015", "3361044348", "30300820", "1013"])
REAL_SERIAL = 'serial_' + 'number: "' + 'MM7A21' + '00918"'


def kinds(text):
    return [kind for kind, _ in m.scan_text(text)]


class RealValuesAreFound(unittest.TestCase):
    def test_profile_path(self):
        self.assertEqual(kinds(f"log at {REAL_PATH}"), ["Windows profile path with a user name"])
        self.assertTrue(kinds(REAL_PATH.replace("\\", "/")))
        self.assertTrue(kinds(REAL_PATH.replace("\\", "\\\\")))

    def test_instance_id(self):
        self.assertEqual(kinds(REAL_INSTANCE), ["monitor instance ID"])
        self.assertTrue(kinds("DISPLAY\\MSI3CD6\\5&" + "31b3ccc9&0&UID4354"))

    def test_hostname_sid_and_serial(self):
        self.assertEqual(kinds(f"host {REAL_HOST}"), ["default Windows computer name"])
        self.assertEqual(kinds(REAL_SID), ["machine or user SID"])
        self.assertEqual(kinds(REAL_SERIAL), ["serial number"])


class PlaceholdersPass(unittest.TestCase):
    def test_repository_fixtures(self):
        for text in (
            "C:\\" + USERS + "\\example\\AppData\\Local\\PowerTamer\\logs\\session-1",
            "C:\\" + USERS + "\\<name>\\AppData",
            "%LOCALAPPDATA%\\PowerTamer\\bin\\",
            "$env:LOCALAPPDATA\\PowerTamer",
            "\\\\?\\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}",
            "\\\\?\\DISPLAY#SIM0001#5&10000000&0&UID1#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}",
            "S-1-5-21-100-200-300-1001",
            "edid_model_id: Some(\"AUS2700\")",
            "serial_number(self.numeric)",
            'serial_number: "XXXXXXXX"',
        ):
            with self.subTest(text=text):
                self.assertEqual(kinds(text), [])

    def test_allow_marker(self):
        self.assertEqual(kinds(f"{REAL_INSTANCE} <!-- machine-data: allow (quoted example) -->"), [])


def png(*chunks):
    def chunk(ctype, body):
        return struct.pack(">I", len(body)) + ctype + body + b"\0\0\0\0"

    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", b"\0" * 13)
    for ctype, body in chunks:
        data += chunk(ctype, body)
    return data + chunk(b"IEND", b"")


class PngChunks(unittest.TestCase):
    def test_text_chunks_are_decoded_and_scanned(self):
        data = png(
            (b"tEXt", b"Source\0" + REAL_HOST.encode()),
            (b"zTXt", b"Comment\0\0" + zlib.compress(REAL_PATH.encode())),
            (b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0" + REAL_INSTANCE.encode()),
        )
        found = sorted(f.kind for f in m.scan_blob("shot.png", data, "shot.png"))
        self.assertEqual(
            found,
            ["Windows profile path with a user name", "default Windows computer name", "monitor instance ID"],
        )

    def test_clean_png_and_non_png(self):
        self.assertEqual(m.scan_blob("a.png", png((b"tEXt", b"Software\0Playwright")), "a.png"), [])
        self.assertEqual(m.png_text_chunks(b"not a png"), [])


class Patches(unittest.TestCase):
    def test_only_added_lines_with_their_numbers(self):
        patch = "\n".join(
            [
                "+++ b/docs/note.md",
                "@@ -3,0 +4,2 @@",
                f"+fine line",
                f"+machine {REAL_HOST}",
                f"-{REAL_SID}",
            ]
        )
        found = m.scan_patch(patch, "abc")
        self.assertEqual([(f.where, f.kind) for f in found], [("docs/note.md:5 (abc)", "default Windows computer name")])


if __name__ == "__main__":
    unittest.main()
