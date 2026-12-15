"""Packs the release build of Orbit into Orbit-Portable-<version>.zip next to it.

Run after `cargo build --release -p orbit-app`:  python scripts/portable_zip.py
portable.txt makes the app keep its data next to itself (orbit-win/src/paths.rs), so it must stay in the zip.
"""
import re
import zipfile
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"
README = """Orbit portable

Unzip this folder anywhere you can write to, then run orbit.exe. Nothing to install.
Settings, history and API keys are kept in the "data" folder next to it.

Keep this file: without it Orbit stores its data in your Windows profile instead.
API keys are encrypted for your Windows account. On another PC or account, enter them again.
To update: quit Orbit and replace orbit.exe with the one from the new zip.
To remove: quit Orbit and delete this folder.
"""

version = re.search(r'^version = "(.+)"', (SRC / "crates/orbit-app/Cargo.toml").read_text("utf-8"), re.M)[1]
out = SRC / f"target/release/Orbit-Portable-{version}.zip"
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    z.write(SRC / "target/release/orbit.exe", "Orbit/orbit.exe")
    z.writestr("Orbit/portable.txt", README.replace("\n", "\r\n"))
print(out)
