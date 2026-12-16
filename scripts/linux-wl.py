#!/usr/bin/env python3
"""Drives the headless GNOME Wayland desktop of scripts/linux-desktop.sh like a user: real key presses, pointer and
screenshots through GNOME Shell itself (a Clutter virtual keyboard and pointer), so Wayland apps and Orbit see the same
events a person makes. Run inside it: linux-desktop.sh run-wl 'python3 scripts/linux-wl.py <command> ...'
  shot FILE            whole desktop as PNG
  key ACCEL            press and release, GTK names: '<Control><Alt>space', 'Return', '<Control>a'
  hold ACCEL SECONDS   keep the keys down, then release (push to talk)
  type TEXT            type text
  move X Y | click [N] | drag X0 Y0 X1 Y1 | wheel DY
  windows              title, app id, Wayland or X11, focused, of every window
  eval JS              anything else
"""
import json
import sys

from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION)

# One keyboard and one pointer, made once and kept on `global` for the next calls.
SETUP = """
const Clutter = imports.gi.Clutter;
if (!global._orbitKb) {
  const seat = Clutter.get_default_backend().get_default_seat();
  global._orbitKb = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
  global._orbitPt = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
}
const kb = global._orbitKb, pt = global._orbitPt;
const now = () => GLib.get_monotonic_time();
const GLib = imports.gi.GLib;
"""


def ev(js):
    r = bus.call_sync("org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell", "Eval",
                      GLib.Variant("(s)", (js,)), None, Gio.DBusCallFlags.NONE, 10000, None)
    ok, out = r.unpack()
    if not ok:
        sys.exit("eval failed: " + out)
    return out


def keyvals(accel):
    """'<Control><Alt>space' -> keyvals to hold, in order."""
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk, Gdk
    key, mods = Gtk.accelerator_parse(accel)
    if not key:
        sys.exit("bad accelerator: " + accel)
    held = []
    for bit, name in [(Gdk.ModifierType.CONTROL_MASK, "Control_L"), (Gdk.ModifierType.MOD1_MASK, "Alt_L"),
                      (Gdk.ModifierType.SHIFT_MASK, "Shift_L"), (Gdk.ModifierType.SUPER_MASK, "Super_L")]:
        if mods & bit:
            held.append(Gdk.keyval_from_name(name))
    return held + [key]


def press(vals):
    js = SETUP + "".join(f"kb.notify_keyval(now(), {v}, Clutter.KeyState.PRESSED);" for v in vals)
    js += "".join(f"kb.notify_keyval(now(), {v}, Clutter.KeyState.RELEASED);" for v in reversed(vals))
    ev(js)


def main(a):
    cmd = a[0]
    if cmd == "shot":
        r = bus.call_sync("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot",
                          "Screenshot", GLib.Variant("(bbs)", (False, False, a[1])), None,
                          Gio.DBusCallFlags.NONE, 10000, None)
        print(r.unpack()[1])
    elif cmd == "key":
        press(keyvals(a[1]))
    elif cmd == "hold":  # hold ACCEL SECONDS: keys down, wait, keys up (push to talk)
        import time
        vals = keyvals(a[1])
        ev(SETUP + "".join(f"kb.notify_keyval(now(), {v}, Clutter.KeyState.PRESSED);" for v in vals))
        time.sleep(float(a[2]))
        ev(SETUP + "".join(f"kb.notify_keyval(now(), {v}, Clutter.KeyState.RELEASED);" for v in reversed(vals)))
    elif cmd == "type":
        for ch in a[1]:
            v = 0xff0d if ch == "\n" else (ord(ch) if ord(ch) < 0x100 else 0x1000000 | ord(ch))
            press([v])
    elif cmd == "move":
        ev(SETUP + f"pt.notify_absolute_motion(now(), {float(a[1])}, {float(a[2])});")
    elif cmd == "click":
        n = int(a[1]) if len(a) > 1 else 1
        import time
        ev(SETUP + f"pt.notify_button(now(), {n}, Clutter.ButtonState.PRESSED);")
        time.sleep(0.06)  # a press and release in one frame is not a click for every toolkit
        ev(SETUP + f"pt.notify_button(now(), {n}, Clutter.ButtonState.RELEASED);")
    elif cmd == "drag":
        import time
        x0, y0, x1, y1 = map(float, a[1:5])
        ev(SETUP + f"pt.notify_absolute_motion(now(), {x0}, {y0}); pt.notify_button(now(), 1, Clutter.ButtonState.PRESSED);")
        for i in range(1, 11):
            time.sleep(0.02)
            ev(SETUP + f"pt.notify_absolute_motion(now(), {x0 + (x1 - x0) * i / 10}, {y0 + (y1 - y0) * i / 10});")
        time.sleep(0.05)
        ev(SETUP + "pt.notify_button(now(), 1, Clutter.ButtonState.RELEASED);")
    elif cmd == "wheel":
        ev(SETUP + f"pt.notify_discrete_scroll(now(), {'Clutter.ScrollDirection.DOWN' if float(a[1]) > 0 else 'Clutter.ScrollDirection.UP'}, Clutter.ScrollSource.WHEEL);")
    elif cmd == "windows":
        out = ev("JSON.stringify(global.get_window_actors().map(a => { const w = a.meta_window; return "
                 "{title: w.get_title(), app: w.get_wm_class(), x11: w.get_client_type() === 1, "
                 "focus: w.has_focus(), rect: [w.get_frame_rect().x, w.get_frame_rect().y, "
                 "w.get_frame_rect().width, w.get_frame_rect().height]}; }))")
        for w in json.loads(json.loads(out)):
            print(json.dumps(w))
    elif cmd == "eval":
        print(ev(a[1]))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:] or ["help"])
