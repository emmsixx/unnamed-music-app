#!/usr/bin/env python3
"""Prepare a simulator-only Xcode project with the app's current SwiftUI screens."""

import re
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


ROOT = Path(__file__).resolve().parents[1]
IOS = ROOT / "apps/ios"
UI = IOS / "Tests/Simulator"
PROJECT = UI / "MusicChecks.xcodeproj"


def simulator_models(bindings):
    # Keep the value types in step with UniFFI. The fixture supplies the
    # session and lists. No handles, converters or native binary are linked.
    names = (
        "AppSnapshot DiscoveryView LogEvent PlaylistView PlaylistsView "
        "RateLimits ReleaseView TrackView Action RepeatMode RequestStage "
        "AccountView QualityOption StreamQuality VolumeLeveling SleepTimer Favorite"
    )
    parts = ["// Generated for the offline UI checks.\nimport Foundation"]
    for name in names.split():
        pattern = rf"^public (?:struct|enum) {name}\b.*?^}}"
        match = re.search(pattern, bindings, re.MULTILINE | re.DOTALL)
        if not match:
            raise SystemExit(f"Missing {name}. Refresh bindings with ./scripts/generate-swift.sh.")
        parts.append(match[0])
    return "\n\n".join(parts) + "\n"


def main():
    bindings = IOS / "Generated/music_ffi.swift"
    if not bindings.is_file():
        raise SystemExit("Run ./scripts/generate-swift.sh first.")
    models = IOS / "Generated/SimulatorModels.swift"
    models.write_text(simulator_models(bindings.read_text()))
    # Only package files referenced by the test targets. Never copy the
    # Generated directory, signing settings, user data or local Xcode state.
    project = PROJECT / "project.pbxproj"
    sources = {
        (UI / name).resolve()
        for name in re.findall(r'path = "([^"]+\.swift)";', project.read_text())
    }
    screens = set((IOS / "Music").glob("*.swift")) - {
        IOS / "Music/AudioHost.swift", IOS / "Music/OutputController.swift"
    }
    expected = screens | {
        UI / "FixtureSession.swift", UI / "MusicUITests.swift", IOS / "Tests/Snapshot.swift", models
    }
    if sources != expected:
        names = ", ".join(sorted(p.name for p in sources ^ expected))
        raise SystemExit(f"Review the simulator target's source list for {names}.")
    archive = ROOT / "dist/UnnamedMusic-iPhone-UI-Checks.zip"
    archive.parent.mkdir(exist_ok=True)
    base = Path("iPhone UI Checks")
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as output:
        output.write(UI / "README.md", base / "README.md")
        for entry in sorted(sources | {project, PROJECT / "xcshareddata/xcschemes/MusicChecks.xcscheme"}):
            output.write(entry, base / entry.relative_to(IOS))
    print(f"Open {PROJECT.relative_to(ROOT)} locally or unpack {archive.relative_to(ROOT)} on a Mac.")


if __name__ == "__main__":
    main()
