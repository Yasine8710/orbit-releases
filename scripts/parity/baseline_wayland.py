"""baseline_linux.py on the GNOME Wayland desktop (#40): same scenes, numbers and pictures, but windows, keys, pointer and
screenshots go through GNOME Shell (org.gnome.Shell.Eval and its Screenshot API, as scripts/linux-wl.py) instead of
xdotool and wmctrl, which only see X11. A key press is one D-Bus call from this process, like SendInput on Windows.
usage (inside it): linux-desktop.sh run-wl 'python3 scripts/parity/baseline_wayland.py <path to orbit> <out> [numbers|...]'
Logs timings and sizes only, never text."""
import json, os, sys, tempfile, time

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gio, GLib
from PIL import Image

import baseline_linux as L
import baseline_win as b

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
SETUP = """const Clutter = imports.gi.Clutter, GLib = imports.gi.GLib;
if (!global._orbitKb) { const seat = Clutter.get_default_backend().get_default_seat();
  global._orbitKb = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
  global._orbitPt = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE); }
const kb = global._orbitKb, pt = global._orbitPt, now = () => GLib.get_monotonic_time();
"""
KEYVAL = {"ctrl": 0xFFE3, "alt": 0xFFE9, "shift": 0xFFE1, "space": 0x20, "esc": 0xFF1B, "tab": 0xFF09, "down": 0xFF54,
          "right": 0xFF53, "F10": 0xFFC7}
SAFE_TITLES = (b.TARGET_TITLE, "orbit-parity-backdrop")


def ev(js):
    r = bus.call_sync("org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell", "Eval", GLib.Variant("(s)", (js,)),
                      None, Gio.DBusCallFlags.NONE, 10000, None)
    ok, out = r.unpack()
    if not ok: raise SystemExit("GNOME Shell eval failed: " + out)
    return json.loads(out) if out else None


def windows(pid):
    """Shown windows of Orbit, X11 (XWayland) or Wayland: (id, title, (left, top, right, bottom)); same >40 px filter."""
    out = ev("JSON.stringify(global.get_window_actors().filter(a => a.visible && a.meta_window.get_pid() === %d)"
             ".map(a => { const w = a.meta_window, r = w.get_frame_rect();"
             " return [w.get_id(), w.get_title() || '', [r.x, r.y, r.x + r.width, r.y + r.height]]; }))" % pid)
    return [(i, t, tuple(r)) for i, t, r in json.loads(out) if r[2] - r[0] > 40 and r[3] - r[1] > 40]


def find_title(title):
    out = json.loads(ev("JSON.stringify(global.get_window_actors().map(a => a.meta_window)"
                        ".filter(w => w.get_title() === %s).map(w => w.get_id()))" % json.dumps(title)))
    return out[0] if out else None


def press(vals):
    """Presses only if the focused window is the test window, the backdrop or the test Orbit, all in one call."""
    js = SETUP + "const f = global.display.focus_window;"
    js += "if (!f || !(%s.includes(f.get_pid()) || %s.includes(f.get_title()))) JSON.stringify(f ? f.get_title() : 'none'); else {" % (
        json.dumps(sorted(b.SAFE_PIDS)), json.dumps(list(SAFE_TITLES)))
    js += "".join(f"kb.notify_keyval(now(), {v}, Clutter.KeyState.PRESSED);" for v in vals)
    js += "".join(f"kb.notify_keyval(now(), {v}, Clutter.KeyState.RELEASED);" for v in reversed(vals)) + "''; }"
    blocked = ev(js)
    if blocked: raise SystemExit(f"stopped: another app is in front ({json.loads(blocked)}), no key sent")


def key(*names):
    press([KEYVAL.get(n) or ord(n) for n in names])


def activate(title):
    ev("const w = global.get_window_actors().map(a => a.meta_window).find(w => w.get_title() === %s);"
       "if (w) w.activate(global.get_current_time()); ''" % json.dumps(title))


def focus_target(title=b.TARGET_TITLE):
    activate(title); time.sleep(0.25)
    if title == b.TARGET_TITLE: key("F10")  # selects the text again
    ev(SETUP + "pt.notify_absolute_motion(now(), 1300, 650); ''")  # the ring and card open at the pointer


def screen(box=None):
    with tempfile.TemporaryDirectory() as d:  # GNOME Shell writes the file itself, so it needs a path, not an open file
        f = os.path.join(d, "shot.png")
        bus.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot",
                      "Screenshot", GLib.Variant("(bbs)", (False, False, f)), None, Gio.DBusCallFlags.NONE, 10000, None)
        im = Image.open(f); im.load()
    return im.crop(box) if box else im


def show_settings():
    b.wait(lambda: find_title(b.SETTINGS_TITLE))
    time.sleep(1.2); activate(b.SETTINGS_TITLE); time.sleep(0.3)


def scratch_env(scratch):
    # GNOME reads Orbit's shortcuts from the desktop's own settings database, which sits under XDG_CONFIG_HOME: a scratch
    # one would hide them from it. Orbit's own data goes to ORBIT_RS_DATA either way.
    return {k: v for k, v in L.scratch_env(scratch).items() if k != "XDG_CONFIG_HOME"}


for f in (windows, find_title, key, focus_target, screen, show_settings, scratch_env):
    setattr(b, f.__name__, f)

def text200(exe, out):
    """#39: the windows of the 150% Windows set, at GNOME text scale 2.0 (restored afterwards)."""
    import contextlib, subprocess
    from pathlib import Path

    @contextlib.contextmanager
    def scale():
        k = ["org.gnome.desktop.interface", "text-scaling-factor"]
        old = subprocess.run(["gsettings", "get", *k], capture_output=True, text=True).stdout.strip()
        try: subprocess.run(["gsettings", "set", *k, "2.0"]); time.sleep(1); yield
        finally: subprocess.run(["gsettings", "set", *k, old or "1.0"])

    with scale():
        for style in ("ring", "list"):
            p, env, _ = b.launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), b.settings_for("light", "en", style))
            try: b.shoot(exe, p, env, Path(out) / "light-en-text200", style)
            finally: b.stop(p)


if __name__ == "__main__":
    import subprocess
    backdrop = subprocess.Popen([sys.executable, "-I", "-c", L.BACKDROP]); b.SAFE_PIDS.add(backdrop.pid); time.sleep(1.0)
    try:
        if sys.argv[3:] == ["text200"]:
            import threading
            from http.server import ThreadingHTTPServer
            srv = ThreadingHTTPServer(("127.0.0.1", b.PORT), b.Mock); threading.Thread(target=srv.serve_forever, daemon=True).start()
            tgt = subprocess.Popen([sys.executable, "-I", "-c", b.TARGET]); b.SAFE_PIDS.add(tgt.pid); time.sleep(1.5)
            try: text200(sys.argv[1], sys.argv[2])
            finally: tgt.kill(); srv.shutdown()
        else:
            b.main()
    finally: backdrop.kill()
