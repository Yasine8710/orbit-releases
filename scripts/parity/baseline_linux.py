"""Linux pictures and numbers to compare with the Windows baseline (#34), same scenes and settings as baseline_win.py.
usage (inside the X11 session): python3 scripts/parity/baseline_linux.py <path to orbit> <output folder> [numbers|pictures|no-selection|extra]
Needs python3-tk, python3-gi, python3-psutil, python3-pil, xdotool and wmctrl (scripts/linux-vm-guest.sh installs them).
Runs Orbit with scratch XDG folders and a local mock OpenAI-compatible server; the user's settings and keys are not read.
Any other Orbit must be closed first (single instance, and it owns the shortcuts). Drives the app with real key presses
through XTest. Logs timings and sizes only, never text."""
import contextlib, os, subprocess, sys, time

import baseline_win as b
from PIL import ImageGrab

b.EXE_NAME = "orbit"
# Two processes: on X11 the selection belongs to a client, so a backdrop in the same process would still "own" the text.
# GTK, not Tk: Tk gives the keyboard focus away when a window opens between it and the pointer, as the answer card does.
BACKDROP = r'''
import gi, tempfile; gi.require_version("Gtk", "3.0")
from gi.repository import Gtk
from PIL import Image, ImageDraw
im = Image.new("RGB", (3840, 2160), "#6b7a8f"); d = ImageDraw.Draw(im)
for i in range(0, 3840, 80): d.rectangle((i, 0, i + 39, 2160), fill="#7d8ca1")  # stripes show the glass blur
f = tempfile.mktemp(suffix=".png"); im.save(f)
w = Gtk.Window(title="orbit-parity-backdrop"); s = Gtk.ScrolledWindow(); s.set_policy(Gtk.PolicyType.EXTERNAL, Gtk.PolicyType.EXTERNAL)
s.add(Gtk.Image.new_from_file(f)); w.add(s); w.fullscreen(); w.show_all(); Gtk.main()
'''
TARGET = r'''
import tkinter as tk
r = tk.Tk(); r.title("%s"); r.geometry("900x300+200+200")
t = tk.Text(r, font=("Segoe UI", 14)); t.pack(fill="both", expand=True)
t.insert("1.0", "The quick brown fox jumps over the lazy dog near the river bank.")
def sel(_=None): t.tag_add("sel", "1.0", "end-1c"); t.focus_set()
r.bind("<F10>", sel)
r.after(300, sel); r.mainloop()
''' % b.TARGET_TITLE


def run(*args):
    return subprocess.run(args, capture_output=True, text=True).stdout


def windows(pid):
    """Mapped windows of a process tree: (id, title, (left, top, right, bottom)). WebKitGTK windows belong to Orbit itself."""
    out = []
    for line in run("wmctrl", "-lp").splitlines():
        f = line.split(None, 4)
        if len(f) < 4 or int(f[2]) != pid: continue
        # wmctrl -G mixes in frame offsets under Mutter; xwininfo gives the absolute position.
        info = dict(l.strip().split(": ", 1) for l in run("xwininfo", "-id", f[0]).splitlines() if ": " in l)
        x, y = int(info["Absolute upper-left X"]), int(info["Absolute upper-left Y"])
        w, h = int(info["Width"]), int(info["Height"])
        if w > 40 and h > 40 and info.get("Map State") == "IsViewable":  # same filter as Windows: skips tiny helpers
            out.append((f[0], f[4] if len(f) > 4 else "", (x, y, x + w, y + h)))
    return out


def find_title(title):
    ids = run("xdotool", "search", "--onlyvisible", "--name", f"^{title}$").split()
    return ids[0] if ids else None


def fg_safe():
    """The window in front is the test window, the backdrop or the test Orbit (Tk sets no _NET_WM_PID, so by title)."""
    w = run("xdotool", "getactivewindow").strip()
    if not w: return False
    try: pid = int(run("xdotool", "getwindowpid", w).strip())
    except ValueError: pid = 0
    return pid in b.SAFE_PIDS or run("xdotool", "getwindowname", w).strip() in (b.TARGET_TITLE, "orbit-parity-backdrop")


def send(*keys):
    if not fg_safe():
        w = run("xdotool", "getactivewindow").strip()
        raise SystemExit(f"stopped: another app is in front ({run('xdotool', 'getwindowname', w).strip() or 'none'}), no key sent")
    subprocess.run(["xdotool", "key", "--clearmodifiers", *keys])


def key(*names):
    send("+".join({"ctrl": "ctrl", "alt": "alt", "shift": "shift", "space": "space", "esc": "Escape", "tab": "Tab",
                   "down": "Down", "right": "Right"}.get(n, n) for n in names))


def focus_target(title=b.TARGET_TITLE):
    subprocess.run(["wmctrl", "-a", title]); time.sleep(0.25)
    if title == b.TARGET_TITLE: send("F10")  # selects the text again
    subprocess.run(["xdotool", "mousemove", "1300", "650"])  # the ring and card open at the pointer, clear of the test window


def screen(box=None):
    return ImageGrab.grab(box, xdisplay=os.environ.get("DISPLAY"))


def show_settings():
    b.wait(lambda: find_title(b.SETTINGS_TITLE))
    time.sleep(1.2); subprocess.run(["wmctrl", "-a", b.SETTINGS_TITLE]); time.sleep(0.3)


def scratch_env(scratch):
    env = {"XDG_CONFIG_HOME": scratch / "config", "XDG_DATA_HOME": scratch / "share", "XDG_CACHE_HOME": scratch / "cache"}
    for d in env.values(): d.mkdir(exist_ok=True)
    return {k: str(d) for k, d in env.items()}


@contextlib.contextmanager
def large_text():
    schema = ["org.gnome.desktop.interface", "text-scaling-factor"]
    old = run("gsettings", "get", *schema).strip()
    try:
        subprocess.run(["gsettings", "set", *schema, "1.5"]); time.sleep(1)
        yield
    finally:
        subprocess.run(["gsettings", "set", *schema, old or "1.0"])


for f in (windows, find_title, key, focus_target, screen, show_settings, scratch_env, large_text):
    setattr(b, f.__name__, f)
b.TARGET = TARGET

if __name__ == "__main__":
    backdrop = subprocess.Popen([sys.executable, "-I", "-c", BACKDROP]); b.SAFE_PIDS.add(backdrop.pid); time.sleep(1.0)
    try: b.main()
    finally: backdrop.kill()
