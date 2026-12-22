"""Portable checks for release assets and the unsigned Feather archive."""
import json
import plistlib
import runpy
import stat
import struct
import tempfile
import unittest
import zipfile
from datetime import datetime, timezone
from pathlib import Path

package = runpy.run_path(str(Path(__file__).with_name("package-ipa.py")))["package"]
build_number = runpy.run_path(str(Path(__file__).with_name("build_version.py")))["build_number"]
root = Path(__file__).resolve().parents[1]
project_plist = root / "apps" / "ios" / "Info.plist"


class AppIcons(unittest.TestCase):
    def check_png(self, data, size, color_type):
        self.assertEqual(data[:16], b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        self.assertEqual(struct.unpack_from(">IIBB", data, 16), (size, size, 8, color_type))
        self.assertEqual(data[-12:], b"\0\0\0\0IEND\xaeB\x60\x82")

    def test_iphone_catalog_has_a_square_opaque_rgb_source(self):
        folder = project_plist.parent / "Assets.xcassets" / "AppIcon.appiconset"
        (entry,) = json.loads((folder / "Contents.json").read_text())["images"]
        self.assertEqual(entry["platform"], "ios")
        self.assertEqual(entry["size"], "1024x1024")
        self.check_png((folder / entry["filename"]).read_bytes(), 1024, 2)

    def test_desktop_icon_covers_taskbar_and_explorer_sizes(self):
        data = (root / "assets" / "icon.ico").read_bytes()
        sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
        self.assertEqual(struct.unpack_from("<HHH", data), (0, 1, len(sizes)))
        for i, size in enumerate(sizes):
            width, height, length, offset = struct.unpack_from("<BB6xII", data, 6 + i * 16)
            self.assertEqual((width or 256, height or 256), (size, size))
            self.check_png(data[offset:offset + length], size, 6)


class BuildNumbers(unittest.TestCase):
    def test_new_run_and_rerun_have_distinct_builds(self):
        env = {"GITHUB_ACTIONS": "true", "GITHUB_RUN_NUMBER": "8", "GITHUB_RUN_ATTEMPT": "1"}
        self.assertEqual(build_number(env), "8.1")
        env["GITHUB_RUN_ATTEMPT"] = "2"
        self.assertEqual(build_number(env), "8.2")
        env.update(GITHUB_RUN_NUMBER="9", GITHUB_RUN_ATTEMPT="1")
        self.assertEqual(build_number(env), "9.1")
        for key in ["GITHUB_RUN_NUMBER", "GITHUB_RUN_ATTEMPT"]:
            for bad in ["", "0", "1.2", "bad", "1\n"]:
                with self.subTest(key=key, bad=bad), self.assertRaises(ValueError):
                    build_number({**env, key: bad})

    def test_offline_builds_use_a_distinct_numeric_namespace(self):
        now = datetime(2026, 12, 20, 7, 8, 2, 12, tzinfo=timezone.utc)
        self.assertEqual(build_number({}, now), "20261220.70802.12")
        self.assertNotEqual(build_number({}, now), build_number({}, now.replace(microsecond=13)))


class FeatherArchive(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.app = self.root / "Music.app"
        self.app.mkdir()
        self.archive = self.root / "out" / "test.ipa"
        self.binary = self.app / "Music"
        self.binary.write_bytes(b"archive-test-fixture")
        self.binary.chmod(0o755)
        # Start from the shipping plist. Substitute the fields supplied by Xcode.
        self.info = plistlib.loads(project_plist.read_bytes())
        self.info.update(
            CFBundleExecutable=self.binary.name,
            CFBundleIdentifier="example.changed.by.feather",
            CFBundleSupportedPlatforms=["iPhoneOS"],
            CFBundleShortVersionString="0.2.0",
            CFBundleVersion="8.2",
        )
        self.write_plist()

    def write_plist(self):
        (self.app / "Info.plist").write_bytes(plistlib.dumps(self.info, fmt=plistlib.FMT_BINARY))

    def package(self):
        package(self.app, self.archive, "0.2.0", "8.2")

    def test_device_defaults_support_resigning_and_local_playback(self):
        template = plistlib.loads(project_plist.read_bytes())
        self.assertEqual(template["CFBundleIdentifier"], "$(PRODUCT_BUNDLE_IDENTIFIER)")
        self.assertEqual(template["CFBundleExecutable"], "$(EXECUTABLE_NAME)")
        self.assertEqual(template["CFBundleShortVersionString"], "$(MARKETING_VERSION)")
        self.assertEqual(template["CFBundleVersion"], "$(CURRENT_PROJECT_VERSION)")
        self.assertEqual(template["UIBackgroundModes"], ["audio"])
        self.assertTrue(template["NSLocalNetworkUsageDescription"].strip())
        self.assertFalse(template.get("NSAppTransportSecurity", {}).get("NSAllowsArbitraryLoads"))

    def test_single_device_payload_preserves_executable_and_excludes_siblings(self):
        (self.root / "Music.app.dSYM").mkdir()
        (self.app / "Assets.car").write_bytes(b"resource")
        self.package()
        with zipfile.ZipFile(self.archive) as ipa:
            self.assertEqual(set(ipa.namelist()), {
                "Payload/", "Payload/Music.app/", "Payload/Music.app/Music",
                "Payload/Music.app/Info.plist", "Payload/Music.app/Assets.car",
            })
            mode = ipa.getinfo("Payload/Music.app/Music").external_attr >> 16
            self.assertTrue(mode & stat.S_IXUSR)
            self.assertEqual(plistlib.loads(ipa.read("Payload/Music.app/Info.plist")), self.info)

    def test_signed_or_nested_bundles_are_rejected_before_replacing_output(self):
        self.package()
        original = self.archive.read_bytes()
        for name in ("_CodeSignature", "embedded.mobileprovision", "Extra.app", "Extra.appex"):
            with self.subTest(name=name):
                artifact = self.app / name
                artifact.touch()
                with self.assertRaises(ValueError):
                    self.package()
                self.assertEqual(original, self.archive.read_bytes())
                artifact.unlink()

    def test_simulator_missing_audio_and_invalid_binary_are_rejected(self):
        for field, value in [
            ("CFBundleSupportedPlatforms", ["iPhoneSimulator"]),
            ("UIBackgroundModes", []),
            ("CFBundleExecutable", "../Music"),
        ]:
            with self.subTest(field=field):
                previous = self.info[field]
                self.info[field] = value
                self.write_plist()
                with self.assertRaises(ValueError):
                    self.package()
                self.info[field] = previous
        self.write_plist()
        self.binary.chmod(0o644)
        with self.assertRaises(ValueError):
            self.package()

    def test_mismatched_or_unexpanded_versions_cannot_replace_a_good_archive(self):
        self.package()
        original = self.archive.read_bytes()
        for key, value in [
            ("CFBundleShortVersionString", "0.1.0"),
            ("CFBundleVersion", "8.1"),
            ("CFBundleVersion", "$(CURRENT_PROJECT_VERSION)"),
        ]:
            with self.subTest(key=key, value=value):
                previous = self.info[key]
                self.info[key] = value
                self.write_plist()
                with self.assertRaises(ValueError):
                    self.package()
                self.info[key] = previous
                self.assertEqual(self.archive.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()
