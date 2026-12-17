"""Times computer-control tasks end to end (issue #77). Presses Enter on every prompt.

Usage: python scripts/agent_bench.py <label> [task index ...]
Needs a test build (debug assertions on; CARGO_PROFILE_DEV_OPT_LEVEL=3 for real timings), ORBIT_EXE pointing at it and
ORBIT_BENCH_DIR at a scratch folder whose data/ holds settings.json with "agentControl": true and a secrets.json with a
Gemini key. It takes over the mouse and keyboard: stay off the PC. Logs hold durations only."""
import ctypes, json, os, re, subprocess, sys, time
from pathlib import Path

EXE = os.environ["ORBIT_EXE"]
S = Path(os.environ["ORBIT_BENCH_DIR"])
TASKS = [
    ("open_app", "open Notepad"),
    ("open_site", "open the website example.com in the browser"),
    ("type_doc", "open Notepad and type: Hello from Orbit"),
    ("multi_step", "open Notepad, write a shopping list with milk, eggs and bread on separate lines, then select all the text and copy it"),
    ("click_ui", "open Notepad, then open its settings with the gear button"),
]
u32 = ctypes.windll.user32

def enter():
    u32.keybd_event(0x0D, 0, 0, 0); time.sleep(0.03); u32.keybd_event(0x0D, 0, 2, 0)

def notepads():
    out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq notepad.exe", "/FO", "CSV", "/NH"], capture_output=True, text=True, encoding="mbcs", errors="ignore").stdout
    return {l.split('","')[1] for l in out.splitlines() if l.lower().startswith('"notepad')}

def show_desktop():
    # Win+D, so the run starts on the desktop and never on the terminal that runs it.
    u32.keybd_event(0x5B, 0, 0, 0); u32.keybd_event(0x44, 0, 0, 0); time.sleep(0.05)
    u32.keybd_event(0x44, 0, 2, 0); u32.keybd_event(0x5B, 0, 2, 0); time.sleep(0.8)

def run(name, task):
    before = notepads()
    show_desktop()
    logf = S / f"{name}.log"
    env = dict(os.environ, ORBIT_RS_DATA=str(S / "data"), LOCALAPPDATA=str(S / "local"), ORBIT_AGENT_TASK=task,
               ORBIT_AGENT_DENY="WindowsTerminal,OpenConsole,conhost,powershell,pwsh,cmd,bash,mintty,Code,claude,Claude")
    with open(logf, "w") as log:
        p = subprocess.Popen([EXE], env=env, stdout=log, stderr=subprocess.STDOUT)
        asked, t0 = 0, time.time()
        try:
            while time.time() - t0 < 180:
                time.sleep(0.2)
                text = logf.read_text(errors="ignore")
                n = text.count("agent asking")
                if n > asked:
                    time.sleep(0.6)  # the prompt registers Enter right after it is drawn
                    enter(); asked = n
                if "agent run_ms" in text:
                    break
            time.sleep(1)
        finally:
            p.kill()
    for pid in notepads() - before:
        subprocess.run(["taskkill", "/PID", pid, "/F"], capture_output=True)
    lines = [l for l in logf.read_text(errors="ignore").splitlines() if l.startswith(("agent", "voice"))]
    steps = [l for l in lines if l.startswith("agent step=")]
    total = next((l for l in lines if "run_ms" in l), "agent run_ms=? status=?")
    ask = sum(int(m) for m in re.findall(r"ask_ms=(\d+)", "\n".join(lines)))
    run_ms = int(re.search(r"run_ms=(\d+)", total).group(1)) if "run_ms=" in total and "?" not in total else None
    reqs = [l for l in lines if l.startswith("agent request")]
    if reqs:  # one line per model request since the several-steps change
        model = sum(int(m) for m in re.findall(r"model_ms=(\d+)", "\n".join(reqs)))
        n_req, pics = len(reqs), sum("view=picture" in l or "picture=true" in l for l in reqs)
    else:
        model = sum(int(m) for m in re.findall(r"model_ms=(\d+)", "\n".join(steps)))
        n_req, pics = len(steps) + 1, len(steps) + 1
    return {"task": name, "status": total.split("status=")[-1], "requests": n_req, "pictures": pics, "steps": len(steps),
            "total_ms_minus_prompts": None if run_ms is None else run_ms - ask, "model_ms_steps": model, "lines": lines}

if __name__ == "__main__":
    label = sys.argv[1]
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,40}", label):
        sys.exit("label: letters, digits, - and _ only")  # it becomes a file name
    pick = [int(i) for i in sys.argv[2:]] or range(len(TASKS))
    out = []
    for i in pick:
        r = run(*TASKS[i]); out.append(r)
        print(json.dumps({k: v for k, v in r.items() if k != "lines"}), flush=True)
        time.sleep(2)
    (S / f"bench-{label}.json").write_text(json.dumps(out, indent=1))
