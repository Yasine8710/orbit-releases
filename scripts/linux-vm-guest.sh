#!/bin/bash
# Run once inside the Ubuntu VM as root after scripts/linux-vm.ps1: X11 session with auto login for user orbit (Wayland
# checks switch WaylandEnable back on), the tools Orbit uses (tray library, Tesseract, Speech Dispatcher, GNOME Keyring) and the
# check helpers (xdotool, wmctrl). Reboots at the end.
set -euo pipefail
[ "$(id -u)" = 0 ] || { echo "run with sudo"; exit 1; }
conf=/etc/gdm3/custom.conf
sed -i -E 's/^#?\s*WaylandEnable=.*/WaylandEnable=false/; s/^#?\s*AutomaticLoginEnable\s*=.*/AutomaticLoginEnable=true/; s/^#?\s*AutomaticLogin\s*=.*/AutomaticLogin=orbit/' "$conf"
grep -q '^WaylandEnable=false' "$conf" || sed -i 's/^\[daemon\]/[daemon]\nWaylandEnable=false/' "$conf"
grep -q '^AutomaticLogin=orbit' "$conf" || sed -i 's/^\[daemon\]/[daemon]\nAutomaticLoginEnable=true\nAutomaticLogin=orbit/' "$conf"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -yq libwebkit2gtk-4.1-0 libayatana-appindicator3-1 tesseract-ocr speech-dispatcher gnome-keyring xdotool wmctrl x11-utils python3-tk python3-psutil python3-pil
usermod -aG vboxsf orbit
# Never lock the screen or blank it during checks.
sudo -u orbit dbus-run-session gsettings set org.gnome.desktop.screensaver lock-enabled false || true
sudo -u orbit dbus-run-session gsettings set org.gnome.desktop.session idle-delay 0 || true
echo "ok: rebooting into an X11 session"
reboot
