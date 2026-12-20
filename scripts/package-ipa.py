"""Zip exactly one unsigned iPhone application, preserving its executable mode."""
import os
import plistlib
import re
import stat
import sys
import tempfile
import zipfile
from pathlib import Path


def package(app: Path, output: Path, release: str, build: str) -> None:
    with (app / "Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    executable = info["CFBundleExecutable"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", release) or info.get("CFBundleShortVersionString") != release:
        raise ValueError("Unexpected app release")
    if not re.fullmatch(r"[0-9]+(\.[0-9]+){1,2}", build) or info.get("CFBundleVersion") != build:
        raise ValueError("Unexpected app build number")
    if app.suffix != ".app" or info.get("CFBundlePackageType") != "APPL":
        raise ValueError("Expected an application bundle")
    if info.get("CFBundleSupportedPlatforms") != ["iPhoneOS"]:
        raise ValueError("Expected an iPhone device build")
    if "audio" not in info.get("UIBackgroundModes", []):
        raise ValueError("Background playback is missing")
    if Path(executable).name != executable or not (app / executable).is_file():
        raise ValueError("Invalid app executable")
    if not os.access(app / executable, os.X_OK):
        raise ValueError("The app executable must be executable")
    files = sorted(app.rglob("*"))
    for path in files:
        if path.name in {"embedded.mobileprovision", "_CodeSignature", "CodeResources"}:
            raise ValueError("The app bundle contains signing material")
        if path.is_symlink() or path.suffix in {".app", ".appex"}:
            raise ValueError("Unexpected nested app, extension or symlink")
    output.parent.mkdir(parents=True, exist_ok=True)
    prefix = f"Payload/{app.name}/"
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        archive = Path(tmp) / "unsigned.ipa"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as ipa:
            ipa.write(app.parent, "Payload/")
            ipa.write(app, prefix)
            for path in files:
                ipa.write(path, prefix + path.relative_to(app).as_posix())
        with zipfile.ZipFile(archive) as ipa:
            mode = ipa.getinfo(prefix + executable).external_attr >> 16
            if ipa.testzip() or not mode & stat.S_IXUSR:
                raise ValueError("Invalid IPA or missing executable mode")
        archive.replace(output)


if __name__ == "__main__":
    package(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], sys.argv[4])
