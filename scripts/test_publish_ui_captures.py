"""Unit tests for scripts/publish-ui-captures.py.

Run: python3 -m unittest scripts/test_publish_ui_captures.py
"""

import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "publish_ui_captures", Path(__file__).with_name("publish-ui-captures.py")
)
m = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = m
_spec.loader.exec_module(m)

COMMIT = "0123456789abcdef0123456789abcdef01234567"
FIRST = "chrome-default-monitors-en-light-960.png"
SECOND = "chrome-hdr-monitors-ar-XB-dark-480-text200.png"


class PublishTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.checkout = self.root / "ui-screenshots"
        self.checkout.mkdir()
        (self.checkout / "README.md").write_text("# Shots\n\n## Runs\n\n- older\n", encoding="utf-8")

    def captures(self, *names, browser="150.0.1", listed=None):
        directory = Path(tempfile.mkdtemp(dir=self.root))
        for name in names:
            (directory / name).write_bytes(m.PNG_SIGNATURE + name.encode())
        shots = [{"file": name} for name in (names if listed is None else listed)]
        (directory / "captures.json").write_text(
            json.dumps({"schema": "ui-captures/1", "browser": browser, "shots": shots}), encoding="utf-8"
        )
        return directory

    def publish(self, directory, url="https://example.test/1", request={}):
        return m.publish(directory, self.checkout, 500, COMMIT, url, request)

    def test_adds_the_captures_a_manifest_and_one_index_line(self):
        folder = self.publish(self.captures(FIRST))
        self.assertEqual(folder, self.checkout / "pr-500" / "0123456" / "chrome")
        self.assertTrue((folder / FIRST).exists())
        text = (folder / "MANIFEST.md").read_text(encoding="utf-8")
        self.assertIn("Chrome, not the real window", text)
        self.assertIn(f"| [{FIRST}]({FIRST}) | monitors | default | en | light | 960 px | 100 % |  | [150.0.1]", text)
        readme = (self.checkout / "README.md").read_text(encoding="utf-8")
        self.assertTrue(readme.startswith("# Shots\n\n## Runs\n\n- [pr-500/0123456/chrome]"))
        self.assertTrue(readme.endswith("- older\n"))

    def test_a_second_run_keeps_the_first_one(self):
        self.publish(self.captures(FIRST))
        folder = self.publish(self.captures(SECOND, browser="151.0"), url="https://example.test/2",
                              request={"click": "Example 27|Details", "profile": "exploratory", "expand": False})
        text = (folder / "MANIFEST.md").read_text(encoding="utf-8")
        self.assertIn(f"[{FIRST}]({FIRST}) | monitors | default | en | light | 960 px | 100 % |  | [150.0.1]", text)
        self.assertIn(
            f"[{SECOND}]({SECOND}) | monitors | hdr | ar-XB | dark | 480 px | 200 % "
            "| click Example 27&#124;Details; profile exploratory; expanders as they are | [151.0]", text)
        readme = (self.checkout / "README.md").read_text(encoding="utf-8")
        self.assertEqual(readme.count("MANIFEST.md"), 1)

    def test_refuses_what_the_capture_script_does_not_write(self):
        text = self.captures(FIRST)
        (text / FIRST).write_text("<svg/>", encoding="utf-8")
        extra = self.captures(FIRST)
        (extra / "run.sh").write_text("", encoding="utf-8")
        cases = {
            "not a PNG": text,
            "an extra file": extra,
            "a missing file": self.captures(listed=[FIRST]),
            "a file listed twice": self.captures(FIRST, listed=[FIRST, FIRST]),
            "another name": self.captures("window.png"),
            "no capture": self.captures(),
            "markup in the version": self.captures(FIRST, browser="1](x)"),
        }
        for name, directory in cases.items():
            with self.subTest(name), self.assertRaises(m.Refused):
                self.publish(directory)
        self.assertFalse((self.checkout / "pr-500").exists())

    def test_refuses_a_symbolic_link(self):
        directory = self.captures(FIRST)
        (directory / FIRST).rename(self.root / "elsewhere.png")
        (directory / FIRST).symlink_to(self.root / "elsewhere.png")
        with self.assertRaises(m.Refused):
            self.publish(directory)

    def test_a_request_adds_no_markup_to_the_manifest(self):
        self.assertEqual(m.view({"click": "[a](b)\n`c` <d>"}), "click &#91;a&#93;(b) &#96;c&#96; &#60;d&#62;")
        self.assertEqual(m.view({"click": "Réglages d’écran"}), "click Réglages d&#8217;écran")

    def test_refuses_a_commit_that_is_not_one(self):
        arguments = [str(self.captures(FIRST)), str(self.checkout), "--pull-request", "500", "--run-url", "x"]
        self.assertEqual(m.main([*arguments, "--commit", "../../x"]), 1)
        self.assertEqual(m.main([*arguments, "--commit", COMMIT]), 0)


if __name__ == "__main__":
    unittest.main()
