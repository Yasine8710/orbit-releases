"""Linux pictures and numbers to compare with the Windows baseline (#34), same scenes and settings as baseline_win.py.
usage (inside the X11 session): python3 scripts/parity/baseline_linux.py <path to orbit> <output folder> [numbers|pictures|no-selection|extra]
Needs python3-tk, python3-gi, python3-psutil, python3-pil, xdotool and wmctrl (scripts/linux-vm-guest.sh installs them).
Runs Orbit with scratch XDG folders and a local mock OpenAI-compatible server; the user's settings and keys are not read.
Any other Orbit must be closed first (single instance, and it owns the shortcuts). Drives the app with real key presses
through XTest. Logs timings and sizes only, never text."""
import json, os, statistics, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import psutil
from PIL import ImageGrab

PORT = 18081
TARGET_TITLE = "orbit-parity-target"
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
''' % TARGET_TITLE

# ---- mock provider: records when each request arrives -------------------------------------------------------------
posts = []


class Mock(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        body = json.dumps({"object": "list", "data": [{"id": "mock/fast-model", "object": "model"}]}).encode()
        self.send_response(200); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)

    def do_POST(self):
        posts.append(time.perf_counter())
        self.rfile.read(int(self.headers.get("content-length", 0)))
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
        for w in ["Le ", "renard ", "brun ", "rapide ", "saute ", "par-dessus ", "le ", "chien ", "paresseux."]:
            self.wfile.write(f"data: {json.dumps({'choices': [{'delta': {'content': w}}]})}\n\n".encode())
            self.wfile.flush(); time.sleep(0.03)
        self.wfile.write(b"data: [DONE]\n\n")


# ---- windows and keys ---------------------------------------------------------------------------------------------
def run(*args):
    return subprocess.run(args, capture_output=True, text=True).stdout


def windows(pid, visible=True):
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


SAFE_PIDS = set()  # key presses go only to these processes: the test window and the test Orbit
LAUNCHED = []


def fg_safe():
    """The window in front is the test window, the backdrop or the test Orbit (Tk sets no _NET_WM_PID, so by title)."""
    w = run("xdotool", "getactivewindow").strip()
    if not w: return False
    try: pid = int(run("xdotool", "getwindowpid", w).strip())
    except ValueError: pid = 0
    return pid in SAFE_PIDS or run("xdotool", "getwindowname", w).strip() in (TARGET_TITLE, "orbit-parity-backdrop")


def send(*keys):
    if not fg_safe():
        w = run("xdotool", "getactivewindow").strip()
        raise SystemExit(f"stopped: another app is in front ({run('xdotool', 'getwindowname', w).strip() or 'none'}), no key sent")
    subprocess.run(["xdotool", "key", "--clearmodifiers", *keys])


def key(*names):
    send("+".join({"ctrl": "ctrl", "alt": "alt", "shift": "shift", "space": "space", "esc": "Escape", "tab": "Tab",
                   "down": "Down", "right": "Right"}.get(n, n) for n in names))


def focus_target(title=TARGET_TITLE):
    subprocess.run(["wmctrl", "-a", title]); time.sleep(0.25)
    if title == TARGET_TITLE: send("F10")  # selects the text again
    subprocess.run(["xdotool", "mousemove", "1300", "650"])  # the ring and card open at the pointer, clear of the test window


def wait(cond, timeout=5.0, step=0.005):
    t = time.perf_counter()
    while time.perf_counter() - t < timeout:
        v = cond()
        if v: return v, time.perf_counter() - t
        time.sleep(step)
    return None, timeout


def grab(pid, path, title=None):
    ws = [w for w in windows(pid) if title is None or w[1] == title]
    if not ws: print("  no window for", path.name); return
    l = min(w[2][0] for w in ws); t = min(w[2][1] for w in ws); r = max(w[2][2] for w in ws); b = max(w[2][3] for w in ws)
    path.parent.mkdir(parents=True, exist_ok=True)
    ImageGrab.grab((l, t, r, b), xdisplay=os.environ.get("DISPLAY")).save(path)


def close_all(pid):
    for _ in range(3):
        if not windows(pid): return
        key("esc"); time.sleep(0.3)


# ---- one run ------------------------------------------------------------------------------------------------------
def launch(exe, scratch, settings, tour_done=True, measure_start=False):
    data = scratch / "data"; data.mkdir(parents=True, exist_ok=True)
    (data / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
    for m in ["first-run-ack"] + (["tutorial-done"] if tour_done else []):
        (data / m).write_text("seen")
    env = dict(os.environ, ORBIT_RS_DATA=str(data))
    for k, sub in (("XDG_CONFIG_HOME", "config"), ("XDG_DATA_HOME", "share"), ("XDG_CACHE_HOME", "cache")):
        (scratch / sub).mkdir(exist_ok=True); env[k] = str(scratch / sub)
    p = subprocess.Popen([exe], env=env); SAFE_PIDS.add(p.pid); LAUNCHED.append(p)
    if not measure_start:
        time.sleep(3); return p, env, None
    # Cold start: launch until the shortcut first opens the ring (pressed every 100 ms until it does).
    t0 = time.perf_counter()
    focus_target()
    while time.perf_counter() - t0 < 20 and not windows(p.pid):
        key("ctrl", "alt", "space"); wait(lambda: windows(p.pid), timeout=0.1)
    first = time.perf_counter() - t0
    close_all(p.pid)
    return p, env, first


def stop(p):
    for c in psutil.Process(p.pid).children(recursive=True):
        try: c.kill()
        except psutil.Error: pass
    p.kill(); p.wait()


def settings_for(theme, lang, style="ring"):
    return {"provider": "custom", "customUrl": f"http://127.0.0.1:{PORT}/v1", "model": "mock/fast-model",
            "theme": theme, "uiLanguage": lang, "menuStyle": style, "checkUpdates": False,
            "popupAutoCloseSeconds": 0, "highlightPointer": False, "language": "French"}


def pictures(exe, out, theme, lang):
    scratch = Path(tempfile.mkdtemp(prefix="orbit-parity-"))
    d = out / f"{theme}-{lang}"
    for style in ("ring", "list"):
        p, env, _ = launch(exe, scratch / style, settings_for(theme, lang, style))
        try: shoot(exe, p, env, d, style)
        finally: stop(p)
    print("pictures:", d)


def shoot(exe, p, env, d, style):
    focus_target(); key("ctrl", "alt", "space")
    wait(lambda: windows(p.pid)); time.sleep(0.6)
    grab(p.pid, d / f"{style}.png")
    if style == "ring":
        key("1"); time.sleep(2.0); grab(p.pid, d / "card.png")
        close_all(p.pid)
        key("alt", "q"); wait(lambda: windows(p.pid)); time.sleep(1.0)
        grab(p.pid, d / "chat.png", "Orbit chat"); key("alt", "q"); time.sleep(0.5)
        subprocess.Popen([exe], env=env).wait(10)  # second launch opens Settings
        wait(lambda: find_title("Orbit settings"))
        time.sleep(1.2); subprocess.run(["wmctrl", "-a", "Orbit settings"]); time.sleep(0.3)
        key("tab")
        for i in range(6):
            time.sleep(0.6); grab(p.pid, d / f"settings-{i + 1}.png", "Orbit settings"); key("down")


def private_mb(pid):
    # Unique set size of Orbit and every WebKit child, the Linux match for Windows' private working set.
    procs = [psutil.Process(pid)] + psutil.Process(pid).children(recursive=True)
    return len(procs), round(sum(x.memory_full_info().uss for x in procs) / 2**20, 1)


def no_selection(exe, out):
    """The plain backdrop has no text: the ring opens without a selection, and an action opens the paste box."""
    for theme in ("light", "dark"):
        for lang in ("en", "ar"):
            d = out / f"{theme}-{lang}"
            p, _, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for(theme, lang))
            try:
                focus_target("orbit-parity-backdrop"); key("ctrl", "alt", "space")
                wait(lambda: windows(p.pid)); time.sleep(0.8); grab(p.pid, d / "no-selection.png")
                key("1"); time.sleep(1.2); grab(p.pid, d / "paste-box.png"); close_all(p.pid)
            finally: stop(p)


def region_and_text_scale(exe, out):
    """The Screenshot region picker, and the main windows at GNOME's 150% text size (restored afterwards)."""
    p, env, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en"))
    try:
        focus_target(); key("ctrl", "alt", "space"); wait(lambda: windows(p.pid)); time.sleep(0.6)
        send("9"); time.sleep(1.2)  # 9 = Screenshot
        ImageGrab.grab(xdisplay=os.environ.get("DISPLAY")).save(out / "light-en" / "region-picker.png")
        subprocess.run(["xdotool", "key", "Escape"]); time.sleep(0.5)
    finally: stop(p)
    schema = ["org.gnome.desktop.interface", "text-scaling-factor"]
    old = run("gsettings", "get", *schema).strip()
    try:
        subprocess.run(["gsettings", "set", *schema, "1.5"]); time.sleep(1)
        for style in ("ring", "list"):
            p, env, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en", style))
            try: shoot(exe, p, env, out / "light-en-text150", style)
            finally: stop(p)
    finally:
        subprocess.run(["gsettings", "set", *schema, old or "1.0"])


def numbers(exe, out):
    p, _, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en"))
    try: time.sleep(10); idle = private_mb(p.pid)  # launch() already waited 3 s: 13 s untouched
    finally: stop(p)
    scratch = Path(tempfile.mkdtemp(prefix="orbit-parity-"))
    p, env, first = launch(exe, scratch, settings_for("light", "en"), measure_start=True)
    try:
        res = measure(p, first)
        res["idle_processes"], res["idle_private_mb"] = idle
        time.sleep(5); res["after_use_processes"], res["after_use_private_mb"] = private_mb(p.pid)
    finally: stop(p)
    p, _, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en"), tour_done=False)
    try: time.sleep(4); grab(p.pid, out / "light-en" / "tour.png")
    finally: stop(p)
    print(json.dumps(res), flush=True)
    out.mkdir(parents=True, exist_ok=True)
    (out / "numbers.json").write_text(json.dumps(res, indent=1), encoding="utf-8")


def measure(p, first):
    res = {"cold_start_to_ring_ms": round(first * 1000)}
    time.sleep(1)
    ring, req = [], []
    for i in range(10):
        focus_target(); time.sleep(0.3)
        key("ctrl", "alt", "space")
        _, dt = wait(lambda: windows(p.pid)); ring.append(dt * 1000)
        time.sleep(0.4)
        if i < 5:
            n = len(posts); t = time.perf_counter(); key("1")
            ok, _ = wait(lambda: len(posts) > n)
            if ok: req.append((posts[-1] - t) * 1000)
            else: print("  no request after the action key", flush=True)
            time.sleep(1.5)
        close_all(p.pid); time.sleep(0.5)
    res["shortcut_to_ring_visible_ms_median"] = round(statistics.median(ring), 1)
    res["shortcut_to_ring_visible_ms_all"] = [round(x, 1) for x in ring]
    res["action_key_to_request_ms_median"] = round(statistics.median(req), 1) if req else None
    res["action_key_to_request_ms_all"] = [round(x, 1) for x in req]
    return res


def main():
    exe, out = sys.argv[1], Path(sys.argv[2])
    if any(x.info["name"] == "orbit" for x in psutil.process_iter(["name"])):
        sys.exit("close the running Orbit first")
    srv = ThreadingHTTPServer(("127.0.0.1", PORT), Mock); threading.Thread(target=srv.serve_forever, daemon=True).start()
    bd = subprocess.Popen([sys.executable, "-I", "-c", BACKDROP]); SAFE_PIDS.add(bd.pid); time.sleep(1.0)
    tgt = subprocess.Popen([sys.executable, "-I", "-c", TARGET]); SAFE_PIDS.add(tgt.pid); time.sleep(1.5)
    only = sys.argv[3] if len(sys.argv) > 3 else ""
    try:
        if only in ("", "numbers"): numbers(exe, out)
        if only in ("", "pictures"):
            for theme in ("light", "dark"):
                for lang in ("en", "ar"):
                    pictures(exe, out, theme, lang)
        if only in ("", "no-selection"): no_selection(exe, out)
        if only in ("", "extra"): region_and_text_scale(exe, out)
    finally:
        tgt.kill(); bd.kill(); srv.shutdown()
        for p in LAUNCHED:  # an Orbit left running by a stopped run
            if p.poll() is None: stop(p)


if __name__ == "__main__":
    main()
