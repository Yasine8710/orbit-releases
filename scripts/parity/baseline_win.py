"""Windows baseline for the Linux version (#24): pictures of every window and the numbers Linux must match.
usage: py -3 scripts/parity/baseline_win.py <path to orbit.exe> <output folder> [numbers|pictures|no-selection|extra]
Runs Orbit with a scratch data folder and a local mock OpenAI-compatible server; the user's settings and keys are not read.
Any other Orbit must be closed first (single instance, and it owns the shortcuts). Drives the app with real key presses.
Logs timings and sizes only, never text. baseline_linux.py reuses this file and replaces the functions that touch the system."""
import contextlib, ctypes, json, os, statistics, subprocess, sys, tempfile, threading, time
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import psutil
from PIL import ImageGrab

if sys.platform == "win32":
    user32 = ctypes.windll.user32
    ctypes.windll.shcore.SetProcessDpiAwareness(2)  # physical pixels, same as the screen grab

PORT = 18081
VK = {"ctrl": 0x11, "alt": 0x12, "shift": 0x10, "space": 0x20, "esc": 0x1B, "tab": 0x09, "down": 0x28,
      "right": 0x27, "1": 0x31, "9": 0x39, "q": 0x51}
TARGET_TITLE = "orbit-parity-target"
SETTINGS_TITLE = "Orbit settings"
EXE_NAME = "orbit.exe"
TARGET = r'''
import tkinter as tk
bg = tk.Tk(); bg.title("orbit-parity-backdrop"); bg.attributes("-fullscreen", True)
c = tk.Canvas(bg, highlightthickness=0, bg="#6b7a8f"); c.pack(fill="both", expand=True)
for i in range(0, 4000, 80): c.create_rectangle(i, 0, i + 40, 4000, fill="#7d8ca1", width=0)  # stripes show the glass blur
r = tk.Toplevel(bg); r.title("%s"); r.geometry("900x300+200+200")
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
def windows(pid, visible=True):
    out = []
    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(h, _):
        p = wintypes.DWORD(); user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and (not visible or user32.IsWindowVisible(h)):
            r = wintypes.RECT(); user32.GetWindowRect(h, ctypes.byref(r))
            n = ctypes.create_unicode_buffer(256); user32.GetWindowTextW(h, n, 256)
            if r.right - r.left > 40 and r.bottom - r.top > 40:  # skips Orbit's 16x16 helper window
                out.append((h, n.value, (r.left, r.top, r.right, r.bottom)))
        return True
    user32.EnumWindows(cb, 0)
    return out


def find_title(title):
    h = user32.FindWindowW(None, title)
    return h or None


SAFE_PIDS = set()  # key presses go only to these processes: the test window and the test Orbit


def fg_pid():
    p = wintypes.DWORD(); user32.GetWindowThreadProcessId(user32.GetForegroundWindow(), ctypes.byref(p))
    return p.value


def key(*names):
    if fg_pid() not in SAFE_PIDS:
        raise SystemExit("stopped: another app is in front, no key sent")
    for n in names: user32.keybd_event(VK[n], 0, 0, 0)
    for n in reversed(names): user32.keybd_event(VK[n], 0, 2, 0)


def focus_target(title=TARGET_TITLE):
    h = find_title(title)
    # An input event lets this process move the foreground; F24 does nothing anywhere (Alt would open Tk's system menu).
    user32.keybd_event(0x87, 0, 0, 0); user32.keybd_event(0x87, 0, 2, 0)
    user32.SetForegroundWindow(h); time.sleep(0.25); key_raw(0x79)  # F10 selects the text again
    user32.SetCursorPos(1300, 650)  # the ring and card open at the pointer: same spot every time, clear of the test window


def key_raw(vk):
    if fg_pid() not in SAFE_PIDS:
        raise SystemExit("stopped: another app is in front, no key sent")
    user32.keybd_event(vk, 0, 0, 0); user32.keybd_event(vk, 0, 2, 0)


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
    screen((l, t, r, b)).save(path)


def screen(box=None):
    return ImageGrab.grab(box, all_screens=True)


def close_all(pid):
    for _ in range(3):
        if not windows(pid): return
        key("esc"); time.sleep(0.3)


def show_settings():
    wait(lambda: find_title(SETTINGS_TITLE) and user32.IsWindowVisible(find_title(SETTINGS_TITLE)))
    time.sleep(1.2); user32.SetForegroundWindow(find_title(SETTINGS_TITLE)); time.sleep(0.3)


def scratch_env(scratch):
    (scratch / "roaming").mkdir(exist_ok=True); (scratch / "local").mkdir(exist_ok=True)
    return {"APPDATA": str(scratch / "roaming"), "LOCALAPPDATA": str(scratch / "local")}


# ---- one run ------------------------------------------------------------------------------------------------------
def launch(exe, scratch, settings, tour_done=True, measure_start=False):
    data = scratch / "data"; data.mkdir(parents=True, exist_ok=True)
    (data / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
    for m in ["first-run-ack"] + (["tutorial-done"] if tour_done else []):
        (data / m).write_text("seen")
    env = dict(os.environ, ORBIT_RS_DATA=str(data), **scratch_env(scratch))
    p = subprocess.Popen([exe], env=env); SAFE_PIDS.add(p.pid)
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
            show_settings(); key("tab")
            for i in range(6):
                time.sleep(0.6); grab(p.pid, d / f"settings-{i + 1}.png", SETTINGS_TITLE); key("down")


def private_mb(pid):
    # Private working set (psutil "uss") of Orbit and every WebView2 child, the measure used in results/benchmarks.md.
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
    """The Screenshot region picker, and the main windows at 150% Windows text size (restored afterwards)."""
    p, env, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en"))
    try:
        focus_target(); key("ctrl", "alt", "space"); wait(lambda: windows(p.pid)); time.sleep(0.6)
        key("9"); time.sleep(1.2)  # 9 = Screenshot
        screen().save(out / "light-en" / "region-picker.png"); key("esc"); time.sleep(0.5)
    finally: stop(p)
    with large_text():
        for style in ("ring", "list"):
            p, env, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en", style))
            try: shoot(exe, p, env, out / "light-en-text150", style)
            finally: stop(p)


@contextlib.contextmanager
def large_text():
    import winreg
    k = winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Accessibility", 0, winreg.KEY_READ | winreg.KEY_SET_VALUE)
    try: old = winreg.QueryValueEx(k, "TextScaleFactor")[0]
    except OSError: old = None
    try:
        winreg.SetValueEx(k, "TextScaleFactor", 0, winreg.REG_DWORD, 150)  # read by a freshly started WebView2
        yield
    finally:
        if old is None: winreg.DeleteValue(k, "TextScaleFactor")
        else: winreg.SetValueEx(k, "TextScaleFactor", 0, winreg.REG_DWORD, old)
        winreg.CloseKey(k)


def numbers(exe, out):
    p, _, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en"))
    try: time.sleep(10); idle = private_mb(p.pid)  # launch() already waited 3 s: 13 s untouched
    finally: stop(p)
    scratch = Path(tempfile.mkdtemp(prefix="orbit-parity-"))
    p, env, first = launch(exe, scratch, settings_for("light", "en"), measure_start=True)
    try:
        res = measure(p, first)
        res["idle_processes"], res["idle_private_ws_mb"] = idle
        time.sleep(5); res["after_use_processes"], res["after_use_private_ws_mb"] = private_mb(p.pid)
    finally: stop(p)
    p, _, _ = launch(exe, Path(tempfile.mkdtemp(prefix="orbit-parity-")), settings_for("light", "en"), tour_done=False)
    try: time.sleep(4); grab(p.pid, out / "light-en" / "tour.png")
    finally: stop(p)
    print(json.dumps(res), flush=True)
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
    if any(x.info["name"] == EXE_NAME for x in psutil.process_iter(["name"])):
        sys.exit("close the running Orbit first")
    srv = ThreadingHTTPServer(("127.0.0.1", PORT), Mock); threading.Thread(target=srv.serve_forever, daemon=True).start()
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
        tgt.kill(); srv.shutdown()


if __name__ == "__main__":
    main()
