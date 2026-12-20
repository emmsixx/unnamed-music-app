"""Read the workspace release and assign one numeric build to this distribution."""
import json
import os
from pathlib import Path
import re
import subprocess
from datetime import datetime, timezone


def release_version():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
        cwd=Path(__file__).resolve().parents[1],
    )
    versions = {package["version"] for package in json.loads(metadata)["packages"]}
    if len(versions) != 1:
        raise ValueError("All app crates must use the same workspace version")
    release = versions.pop()
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", release):
        raise ValueError("Expected a numeric major.minor.patch release")
    return release


def build_number(env, now=None):
    if env.get("GITHUB_ACTIONS") == "true":
        parts = [env.get(key, "") for key in ("GITHUB_RUN_NUMBER", "GITHUB_RUN_ATTEMPT")]
        if not all(re.fullmatch(r"[1-9][0-9]*", part) for part in parts):
            raise ValueError("Missing or invalid GitHub run number or attempt")
        return ".".join(parts)
    # Offline builds have their own three-component namespace. No git tag,
    # network access or machine-specific signing information is needed.
    instant = now or datetime.now(timezone.utc)
    return f"{instant:%Y%m%d}.{int(instant.strftime('%H%M%S'))}.{instant.microsecond}"


if __name__ == "__main__":
    print(release_version(), build_number(os.environ))
