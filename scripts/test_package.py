"""Portable checks for the Feather archive. No signing certificate required."""
import plistlib
import runpy
import stat
import tempfile
import unittest
import zipfile
from pathlib import Path

package = runpy.run_path(str(Path(__file__).with_name("package-ipa.py")))["package"]
project_plist = Path(__file__).resolve().parents[1] / "apps" / "ios" / "Info.plist"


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
        )
        self.write_plist()

    def write_plist(self):
        (self.app / "Info.plist").write_bytes(plistlib.dumps(self.info, fmt=plistlib.FMT_BINARY))

    def test_device_defaults_support_resigning_and_local_playback(self):
        template = plistlib.loads(project_plist.read_bytes())
        self.assertEqual(template["CFBundleIdentifier"], "$(PRODUCT_BUNDLE_IDENTIFIER)")
        self.assertEqual(template["CFBundleExecutable"], "$(EXECUTABLE_NAME)")
        self.assertEqual(template["UIBackgroundModes"], ["audio"])
        self.assertTrue(template["NSLocalNetworkUsageDescription"].strip())
        self.assertFalse(template.get("NSAppTransportSecurity", {}).get("NSAllowsArbitraryLoads"))

    def test_single_device_payload_preserves_executable_and_excludes_siblings(self):
        (self.root / "Music.app.dSYM").mkdir()
        (self.app / "Assets.car").write_bytes(b"resource")
        package(self.app, self.archive)
        with zipfile.ZipFile(self.archive) as ipa:
            self.assertEqual(set(ipa.namelist()), {
                "Payload/", "Payload/Music.app/", "Payload/Music.app/Music",
                "Payload/Music.app/Info.plist", "Payload/Music.app/Assets.car",
            })
            mode = ipa.getinfo("Payload/Music.app/Music").external_attr >> 16
            self.assertTrue(mode & stat.S_IXUSR)
            self.assertEqual(plistlib.loads(ipa.read("Payload/Music.app/Info.plist")), self.info)

    def test_signed_or_nested_bundles_are_rejected_before_replacing_output(self):
        package(self.app, self.archive)
        original = self.archive.read_bytes()
        for name in ("_CodeSignature", "embedded.mobileprovision", "Extra.app", "Extra.appex"):
            with self.subTest(name=name):
                artifact = self.app / name
                artifact.touch()
                with self.assertRaises(ValueError):
                    package(self.app, self.archive)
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
                    package(self.app, self.archive)
                self.info[field] = previous
        self.write_plist()
        self.binary.chmod(0o644)
        with self.assertRaises(ValueError):
            package(self.app, self.archive)


if __name__ == "__main__":
    unittest.main()
