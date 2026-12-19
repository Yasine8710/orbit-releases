"""Packs the release build of Orbit into Orbit-<version>.msix for the Microsoft Store (issue #131).

Run after `cargo build --release -p orbit-app`:  python scripts/msix.py
Upload the .msix unsigned: the Store signs it. The identity below comes from Partner Center (Product identity) and must
match it exactly. The package folder is left in target/release/msix so it can be registered for a local test:
  Add-AppxPackage -Register src/target/release/msix/AppxManifest.xml   (needs Developer Mode)
"""
import re
import shutil
import subprocess
from pathlib import Path

from PIL import Image

SRC = Path(__file__).resolve().parent.parent / "src"
NAME = "YassineAloui.OrbitAIRingMenu"
PUBLISHER = "CN=57920A01-1C2E-43C1-A3CF-A3C2D70DC3E8"
PUBLISHER_NAME = "Yassine Aloui"
DISPLAY = "Orbit: AI Ring Menu"
SDK = Path(r"C:\Program Files (x86)\Windows Kits\10\bin")

# The startup task id is read by orbit-win/src/autostart.rs: keep both in step.
MANIFEST = """<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap5="http://schemas.microsoft.com/appx/manifest/uap/windows10/5"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap5 rescap">
  <Identity Name="{name}" Publisher="{publisher}" Version="{version}" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>{display}</DisplayName>
    <PublisherDisplayName>{publisher_name}</PublisherDisplayName>
    <Logo>Assets\\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources><Resource Language="en-us" /></Resources>
  <Applications>
    <Application Id="Orbit" Executable="orbit.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="{display}" Description="A small tool that lives at your cursor."
        BackgroundColor="transparent" Square150x150Logo="Assets\\Square150x150Logo.png" Square44x44Logo="Assets\\Square44x44Logo.png" />
      <Extensions>
        <uap5:Extension Category="windows.startupTask">
          <uap5:StartupTask TaskId="OrbitStartup" Enabled="false" DisplayName="Orbit" />
        </uap5:Extension>
      </Extensions>
    </Application>
  </Applications>
  <Capabilities>
    <Capability Name="internetClient" />
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
</Package>
"""

# Store versions have four parts and the last must be 0.
version = re.search(r'^version = "(.+)"', (SRC / "crates/orbit-app/Cargo.toml").read_text("utf-8"), re.M)[1] + ".0"
rel = SRC / "target/release"
pkg = rel / "msix"
shutil.rmtree(pkg, ignore_errors=True)
(pkg / "Assets").mkdir(parents=True)
shutil.copy2(rel / "orbit.exe", pkg / "orbit.exe")
icon = Image.open(SRC / "ui/assets/icon.png").convert("RGBA")
for file, size in [("Square44x44Logo", 44), ("Square150x150Logo", 150), ("StoreLogo", 50)]:
    icon.resize((size, size), Image.LANCZOS).save(pkg / "Assets" / f"{file}.png")
    # The unplated size keeps the taskbar and Start icons free of a coloured tile.
    if size == 44:
        icon.resize((size, size), Image.LANCZOS).save(pkg / "Assets" / f"{file}.targetsize-44_altform-unplated.png")
(pkg / "AppxManifest.xml").write_text(
    MANIFEST.format(name=NAME, publisher=PUBLISHER, publisher_name=PUBLISHER_NAME, display=DISPLAY, version=version),
    "utf-8",
)
makeappx = max(SDK.glob("10.*/x64/makeappx.exe"))
out = rel / f"Orbit-{version}.msix"
subprocess.run([str(makeappx), "pack", "/o", "/d", str(pkg), "/p", str(out)], check=True, stdout=subprocess.DEVNULL)
print(out)
