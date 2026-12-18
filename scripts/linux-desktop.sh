#!/bin/bash
# Ubuntu's own desktop (GNOME Shell, Ubuntu session mode, dock and tray) on X11 inside WSL2, for Linux live checks. A
# VirtualBox VM is not usable on a PC where WSL2 holds the hypervisor: it falls back to a slow mode and freezes.
# Display :1 is Xvfb (software GL, so GNOME Shell paints; Xephyr has none), user orbit; audio and microphone go
# through WSLg. Look at it with screenshots (import -window root) or a VNC viewer on x11vnc.
# usage (from Windows): wsl -d Ubuntu-24.04 -u root -- bash scripts/linux-desktop.sh install|start|stop
#        start stays in the foreground: WSL stops the distro, desktop included, once no wsl.exe is attached.
#        then run apps in it: wsl -d Ubuntu-24.04 -u root -- bash scripts/linux-desktop.sh run '<command>'
set -euo pipefail
U=orbit
W=${W:-1920}; H=${H:-1080}

case "${1:-}" in
install)
    [ "$(id -u)" = 0 ] || { echo "install needs root"; exit 1; }
    id $U >/dev/null 2>&1 || useradd -m -s /bin/bash -G sudo,audio,video $U
    loginctl enable-linger $U  # its systemd user manager and session bus run without a login
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -yq --no-install-recommends gnome-shell ubuntu-session gnome-shell-extension-ubuntu-dock \
        gnome-shell-extension-appindicator gnome-settings-daemon gnome-keyring at-spi2-core yaru-theme-gtk \
        yaru-theme-icon yaru-theme-gnome-shell fonts-ubuntu dbus-x11 dbus-user-session xvfb \
        libwebkit2gtk-4.1-0 libayatana-appindicator3-1 tesseract-ocr speech-dispatcher speech-dispatcher-espeak-ng \
        xdotool wmctrl x11-utils x11-xserver-utils imagemagick python3-tk python3-gi gir1.2-gtk-3.0 python3-psutil python3-pil
    echo "ok: installed"
    ;;
start)
    [ "$(id -u)" = 0 ] || { echo "start needs root"; exit 1; }
    uid=$(id -u $U)
    systemctl start user@$uid  # the session bus at /run/user/$uid/bus
    pgrep -f "Xvfb :1" >/dev/null || {
        su $U -c "nohup Xvfb :1 -screen 0 ${W}x${H}x24 -ac -noreset +extension GLX +extension RANDR >/tmp/xvfb.log 2>&1 &"
        for _ in $(seq 50); do [ -e /tmp/.X11-unix/X1 ] && break; sleep 0.1; done
    }
    env="DISPLAY=:1 XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus"
    env="$env XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=ubuntu:GNOME GNOME_SHELL_SESSION_MODE=ubuntu"
    env="$env PULSE_SERVER=unix:/mnt/wslg/PulseServer"
    su $U -c "$env dbus-update-activation-environment --systemd DISPLAY XDG_SESSION_TYPE XDG_CURRENT_DESKTOP PULSE_SERVER"
    su $U -c "$env gsettings set org.gnome.desktop.screensaver lock-enabled false; $env gsettings set org.gnome.desktop.session idle-delay 0"
    su $U -c "$env sh -c 'printf orbit | gnome-keyring-daemon --unlock --foreground --components=secrets' >/tmp/keyring.log 2>&1 &"
    su $U -c "$env nohup /usr/libexec/gsd-xsettings >/tmp/xsettings.log 2>&1 &"
    su $U -c "$env nohup gnome-shell --x11 --replace >/tmp/shell.log 2>&1 &"
    for _ in $(seq 100); do su $U -c "DISPLAY=:1 wmctrl -m" 2>/dev/null | grep -q GNOME && break; sleep 0.2; done
    su $U -c "DISPLAY=:1 wmctrl -m" | head -1
    exec sleep infinity
    ;;
wayland)
    # The same desktop as a GNOME Wayland session (Ubuntu's default): headless Mutter with one virtual monitor and XWayland
    # on :0. Apps run with "run-wl"; screenshots and input go through Mutter's own D-Bus APIs (scripts/linux-wl.py).
    [ "$(id -u)" = 0 ] || { echo "wayland needs root"; exit 1; }
    uid=$(id -u $U)
    systemctl start user@$uid
    env="XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus"
    env="$env XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=ubuntu:GNOME GNOME_SHELL_SESSION_MODE=ubuntu"
    env="$env PULSE_SERVER=unix:/mnt/wslg/PulseServer WAYLAND_DISPLAY=wayland-orbit DISPLAY=:0"
    su $U -c "$env dbus-update-activation-environment --systemd WAYLAND_DISPLAY DISPLAY XDG_SESSION_TYPE XDG_CURRENT_DESKTOP PULSE_SERVER"
    su $U -c "$env gsettings set org.gnome.desktop.screensaver lock-enabled false; $env gsettings set org.gnome.desktop.session idle-delay 0"
    su $U -c "$env sh -c 'printf orbit | gnome-keyring-daemon --unlock --foreground --components=secrets' >/tmp/keyring.log 2>&1 &"
    # WSLg mounts its own read-only /tmp/.X11-unix without the sticky bit, which XWayland refuses.
    if mount | grep -q " /tmp/.X11-unix type tmpfs (ro"; then umount /tmp/.X11-unix; fi
    mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
    su $U -c "$env nohup gnome-shell --wayland --headless --virtual-monitor ${W}x${H} --wayland-display=wayland-orbit \
        >/tmp/shell.log 2>&1 &"
    for _ in $(seq 100); do [ -S /run/user/$uid/wayland-orbit ] && break; sleep 0.2; done
    # No gnome-session here, so systemd never reaches graphical-session.target and refuses the GNOME portal: start it by
    # hand, then the portal front end that finds it on the bus.
    su $U -c "$env systemctl --user stop xdg-desktop-portal xdg-desktop-portal-gtk" || true
    su $U -c "$env nohup /usr/libexec/xdg-desktop-portal-gnome >/tmp/portal-gnome.log 2>&1 &"
    sleep 1
    su $U -c "$env nohup /usr/libexec/xdg-desktop-portal -r >/tmp/portal.log 2>&1 &"
    # Runs the custom shortcuts (Settings, Keyboard), which Orbit uses for its global keys on Wayland.
    su $U -c "$env nohup /usr/libexec/gsd-media-keys >/tmp/media-keys.log 2>&1 &"
    # Text scale for XWayland apps (Orbit's windows): GNOME passes text-scaling-factor to them as Xft.dpi through it.
    for _ in $(seq 50); do ls /run/user/$uid/.mutter-Xwaylandauth.* >/dev/null 2>&1 && break; sleep 0.2; done
    xa=$(ls /run/user/$uid/.mutter-Xwaylandauth.* 2>/dev/null | head -1)
    su $U -c "$env XAUTHORITY=$xa nohup /usr/libexec/gsd-xsettings >/tmp/xsettings-wl.log 2>&1 &"
    # The accessibility registry, without --use-gnome-session (there is no gnome-session here): screen readers and the
    # AT-SPI tree checks of #39 see no app without it.
    su $U -c "$env nohup /usr/libexec/at-spi2-registryd >/tmp/registryd.log 2>&1 &"
    ls /run/user/$uid/wayland-orbit /tmp/.X11-unix/
    exec sleep infinity
    ;;
run-wl)
    [ "$(id -u)" = 0 ] || { echo "run-wl needs root"; exit 1; }
    uid=$(id -u $U)
    cd /tmp
    xa=$(ls /run/user/$uid/.mutter-Xwaylandauth.* 2>/dev/null | head -1)
    exec runuser -u $U -- env HOME=/home/$U USER=$U LANG=C.UTF-8 WAYLAND_DISPLAY=wayland-orbit DISPLAY=:0 XAUTHORITY=$xa \
        XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus XDG_SESSION_TYPE=wayland \
        XDG_CURRENT_DESKTOP=ubuntu:GNOME PULSE_SERVER=unix:/mnt/wslg/PulseServer bash -c "$2"
    ;;
stop)
    pkill -u $U -f "gnome-shell|gsd-xsettings|gnome-keyring-daemon" || true
    pkill -f "Xvfb :1" || true
    echo "stopped"
    ;;
run)
    # Always through root: "wsl -u orbit" makes WSLg mount a new tmpfs over /run/user/<uid>, which hides the session bus.
    [ "$(id -u)" = 0 ] || { echo "run needs root: wsl -d Ubuntu-24.04 -u root"; exit 1; }
    uid=$(id -u $U)
    # Without WAYLAND_DISPLAY: WSLg sets it, and GTK would put windows on the Windows desktop instead of this one.
    cd /tmp
    exec runuser -u $U -- env -u WAYLAND_DISPLAY HOME=/home/$U USER=$U LANG=C.UTF-8 GDK_BACKEND=x11 DISPLAY=:1 \
        XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus XDG_SESSION_TYPE=x11 \
        XDG_CURRENT_DESKTOP=ubuntu:GNOME PULSE_SERVER=unix:/mnt/wslg/PulseServer bash -c "$2"
    ;;
*) echo "usage: $0 install|start|stop|run '<command>'"; exit 1 ;;
esac
