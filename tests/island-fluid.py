"""Headless check of the Fluid island's motion: loads the real bar page with a mock bridge and samples every frame.

Run: python tests/island-fluid.py   (needs Playwright for Python and Microsoft Edge)
Checks: the resting drop is small, peek grows it and it settles back; opening springs to the bar's size, never leaving the 12 px margin Rust keeps around it, and
reports "settled"; folding is a timed curve with no overshoot, and the island has no countdown line; a window coming out of the island (the island reaches down to it, Find grows
from the island's width and folds back into it); an app opening (the island holds it, then folds; a refusal is said); Classic leaves the page's own transitions
alone; no page errors.
"""
import json
import os
import sys
from playwright.sync_api import sync_playwright

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bridge = open(os.path.join(root, 'src', 'ui', 'bridge.js'), encoding='utf8').read()
CFG = {'theme': 'black', 'mode': 'hidden', 'motion': 'lively', 'indicator': True, 'modules': ['start', 'apps', 'clock', 'settings'], 'pinned': []}


def stub(island):
    cfg = dict(CFG, island=island)
    return ('window.__sent=[];window.ipc={postMessage(m){const o=JSON.parse(m);window.__sent.push(o.ch);'
            'if(o.id){setTimeout(()=>window.__resolve(o.id,%s),0);}}};' % json.dumps(cfg))


# Records the island's animated values on every frame for `ms` milliseconds.
RECORD = '''(ms) => new Promise((done) => {
  const out = [], t0 = performance.now();
  const f = (now) => {
    const T = window.__fluidTest.trk;
    out.push({ t: now - t0, left: T.left.v, top: T.top.v, width: T.width.v, height: T.height.v, rt: T.rt.v, rb: T.rb.v });
    if (now - t0 < ms) requestAnimationFrame(f); else done(out);
  };
  requestAnimationFrame(f);
})'''

fails = []


def check(ok, msg):
    print(('ok   ' if ok else 'FAIL ') + msg)
    if not ok:
        fails.append(msg)


with sync_playwright() as p:
    b = p.chromium.launch(channel='msedge')

    pg = b.new_page(viewport={'width': 1440, 'height': 500})
    errs = []
    pg.on('pageerror', lambda e: errs.append(str(e)))
    pg.add_init_script(stub('fluid') + bridge)
    pg.goto('file:///' + root.replace('\\', '/') + '/src/ui/bar/bar.html')
    pg.wait_for_timeout(700)
    check(pg.evaluate('document.documentElement.dataset.island') == 'fluid', 'config switches the page to Fluid')

    rest = pg.evaluate('(() => { const T = window.__fluidTest.trk; return { w: T.width.v, h: T.height.v }; })()')

    # Peek.
    pg.evaluate('window.__emit("bar-peek", { on: true })')
    rec = pg.evaluate(RECORD, 900)
    end = rec[-1]
    check(abs(rest['w'] - 46) < 0.6 and abs(rest['h'] - 14) < 0.6, 'the resting drop is 46 x 14 px')
    check(end['width'] > rest['w'] + 20 and abs(end['height'] - 28) < 0.6, 'peek grows the drop into a pill with the time')
    check(max(r['width'] for r in rec) <= end['width'] + 3.1, 'peek overshoot stays within 3 px')
    pg.evaluate('window.__emit("bar-peek", { on: false })')
    rec = pg.evaluate(RECORD, 900)
    check(abs(rec[-1]['width'] - rest['w']) < 0.6, 'peek settles back')

    # Open.
    pg.evaluate('window.__sent.length = 0')
    pg.evaluate('window.__emit("bar-open")')
    rec = pg.evaluate(RECORD, 1800)
    end = rec[-1]
    target_w = pg.evaluate('document.getElementById("content").offsetWidth')
    check(abs(end['width'] - target_w) < 0.6 and abs(end['height'] - 44) < 0.6, 'open reaches the bar size (%s x 44)' % target_w)
    over = max(r['width'] for r in rec) - target_w
    check(0 <= over <= 9.01, 'open overshoots by %.1f px, within the 12 px margin' % over)
    check(all(r['height'] <= 44 + 9.01 for r in rec), 'open height stays inside the margin')
    check(max(r['rt'] for r in rec) <= 22 + 9.01 and min(r['rt'] for r in rec) >= -0.01, 'corner radius stays sane')
    check('bar-settled' in pg.evaluate('window.__sent'), 'the page reports that it settled')
    check(pg.evaluate('window.__fluidTest.trk.neck.v') < 0.5, 'the liquid neck has let go once the bar is open')
    check(float(pg.evaluate('document.getElementById("g-isl").getAttribute("width")')) > 100, 'the liquid layer follows the bar')

    # Fold: a timed curve, never past its target.
    pg.evaluate('window.__emit("bar-close")')
    rec = pg.evaluate(RECORD, 1200)
    widths = [r['width'] for r in rec]
    check(abs(widths[-1] - rest['w']) < 0.6, 'fold returns to the compact pill')
    check(min(widths) >= rest['w'] - 0.5, 'fold has no bounce')
    check(all(a >= b - 0.01 for a, b in zip(widths, widths[1:])), 'fold only gets narrower')

    # A new target in mid-air keeps going (interruptible).
    pg.evaluate('window.__emit("bar-open")')
    pg.wait_for_timeout(120)
    pg.evaluate('window.__emit("bar-close")')
    rec = pg.evaluate(RECORD, 1200)
    check(abs(rec[-1]['width'] - rest['w']) < 0.6 and all(v == v for r in rec for v in r.values()), 'interrupting an opening folds cleanly')

    check(pg.evaluate('document.getElementById("fold")') is None, 'no countdown line in the page')

    # The voice on the island.
    pg.evaluate('window.__emit("bar-voice", { mode: "listen" })')
    pg.wait_for_timeout(50)
    pg.evaluate('window.__emit("bar-voice", { mode: "level", level: 0.6 })')
    pg.wait_for_timeout(600)
    st = pg.evaluate('({ on: document.getElementById("island").classList.contains("voice"), s: document.getElementById("c-voice").dataset.s, label: document.getElementById("v-label").textContent, h: parseFloat(document.querySelector(".vbars i:nth-child(3)").style.height), w: window.__fluidTest.trk.width.v })')
    check(st['on'] and st['s'] == 'listen' and st['label'] == 'Listening', 'listening shows on the island')
    check(st['h'] > 10, 'the capsules follow the microphone level')
    check(st['w'] >= 150, 'the island widens for the voice')
    pg.evaluate('window.__emit("bar-voice", { mode: "status", label: "Transcribing" })')
    check(pg.evaluate('document.getElementById("c-voice").dataset.s') == 'think', 'working state')
    pg.evaluate('window.__emit("bar-voice", { mode: "system" })')
    check(pg.evaluate('document.getElementById("v-label").textContent') == 'Reading aloud', 'reading aloud state')
    pg.evaluate('window.__emit("bar-voice", { mode: "end" })')
    pg.wait_for_timeout(700)
    check(not pg.evaluate('document.getElementById("island").classList.contains("voice")') and abs(pg.evaluate('window.__fluidTest.trk.width.v') - rest['w']) < 0.6, 'the voice leaves and the drop rests again')

    # A window opening out of the island: the island reaches down to the window's top edge (68 + 8 px), then draws back up.
    pg.evaluate('window.__sent.length = 0')
    pg.evaluate('window.__emit("bar-launch", { kind: "chat" })')
    rec = pg.evaluate(RECORD, 900)
    top = max(r['height'] for r in rec)
    check(74 <= top <= 80.01, 'the island reaches the window (%.1f px, inside the 80 px Rust keeps clickable)' % top)
    check(all(abs(r['width'] - rest['w']) < 0.6 for r in rec), 'it stays as wide as the island, which is where the window starts')
    check(abs(rec[-1]['height'] - rest['h']) < 0.6 and 'bar-settled' in pg.evaluate('window.__sent'), 'it draws back up and the page settled')
    pg.evaluate('window.__emit("bar-launch", { kind: "in" })')
    rec = pg.evaluate(RECORD, 700)
    check(max(r['width'] for r in rec) > rest['w'] + 3 and abs(rec[-1]['width'] - rest['w']) < 0.6, 'a window going back in makes the island swell once')

    # An app opening from the bar: the island holds its icon and name until Rust sees its window.
    apps = [{'key': 'notes', 'name': 'Notes', 'pinned': True, 'count': 0, 'unread': 0, 'canPin': True, 'wins': []},
            {'key': 'term', 'name': 'Terminal', 'pinned': True, 'count': 1, 'running': True, 'unread': 0, 'canPin': True, 'wins': [{'h': 7, 't': 'x'}]}]
    pg.evaluate('(a) => window.__emit("bar-sys", { apps: a })', apps)
    pg.wait_for_timeout(100)
    pg.evaluate('document.querySelector("#apps .app[data-key=term]").click()')
    check(not pg.evaluate('document.getElementById("island").classList.contains("launch")'), 'bringing a running app forward shows nothing on the island')
    pg.evaluate('document.querySelector("#apps .app[data-key=notes]").click()')
    pg.wait_for_timeout(1000)  # the first time the capsule is drawn costs headless Edge a slow frame
    st = pg.evaluate('({ on: document.getElementById("island").classList.contains("launch"), s: document.getElementById("c-launch").dataset.s, label: document.getElementById("l-label").textContent, letter: document.getElementById("l-icon").textContent, line: document.querySelector("#apps .app[data-key=notes]").classList.contains("opening"), w: window.__fluidTest.trk.width.v, h: window.__fluidTest.trk.height.v })')
    check(st['on'] and st['s'] == 'wait' and st['label'] == 'Opening Notes' and st['letter'] == 'N', 'a pinned app that is not running shows "Opening Notes" on the island')
    check(st['line'], 'its icon on the bar breathes while it opens')
    check(st['w'] >= 168 and abs(st['h'] - 36) < 0.6, 'the island widens to hold it (%.0f x %.0f)' % (st['w'], st['h']))
    pg.evaluate('window.__emit("bar-sys", { notice: { id: 99, kind: "info", app: "Orbit", title: "Hello", body: "A notice" } })')
    pg.wait_for_timeout(100)
    check(pg.evaluate('getComputedStyle(document.getElementById("c-notice")).display') != 'none' and pg.evaluate('getComputedStyle(document.getElementById("c-launch")).display') == 'none', 'a notice arriving meanwhile is shown, not hidden behind it')
    pg.evaluate('document.getElementById("c-notice").click()')
    pg.wait_for_timeout(500)
    check(pg.evaluate('getComputedStyle(document.getElementById("c-launch")).display') != 'none', 'and the opening app is back once it is gone')
    pg.evaluate('window.__emit("bar-sys", { launch: "opened" })')
    check(pg.evaluate('document.getElementById("c-launch").dataset.s') == 'done', 'the window showed: the icon sinks toward it')
    pg.wait_for_timeout(900)
    check(not pg.evaluate('document.getElementById("island").classList.contains("launch")') and abs(pg.evaluate('window.__fluidTest.trk.width.v') - rest['w']) < 0.6, 'then the island folds back to rest')
    check(not pg.evaluate('document.querySelector("#apps .app.opening")'), 'and the icon stops breathing')
    pg.evaluate('document.querySelector("#apps .app[data-key=notes]").click()')
    pg.evaluate('window.__emit("bar-sys", { launch: "failed" })')
    pg.wait_for_timeout(100)
    st = pg.evaluate('({ s: document.getElementById("c-launch").dataset.s, label: document.getElementById("l-label").textContent })')
    check(st['s'] == 'fail' and st['label'] == "Couldn't open Notes", 'a refused start says so')
    pg.wait_for_timeout(3200)
    check(not pg.evaluate('document.getElementById("island").classList.contains("launch")'), 'and leaves after a moment')
    pg.evaluate('window.__emit("bar-sys", { launch: "opened" })')
    check(not pg.evaluate('document.getElementById("island").classList.contains("launch")'), 'a late answer from Rust changes nothing')

    # The volume keys: the island shows the level instead of Windows' pop-up.
    pg.evaluate('window.__emit("bar-osd", { level: 64, muted: false })')
    pg.wait_for_timeout(700)
    st = pg.evaluate('({ on: document.getElementById("island").classList.contains("osd"), v: document.getElementById("o-v").textContent, w: window.__fluidTest.trk.width.v })')
    check(st['on'] and st['v'] == '64%' and abs(st['w'] - 214) < 1, 'volume keys show the level on the island')
    pg.wait_for_timeout(1500)
    check(not pg.evaluate('document.getElementById("island").classList.contains("osd")'), 'the volume leaves the island again')

    # The Windows key: Orbit's Start opens under the Start button once the bar has unfolded, and starts an app from the list.
    pg.evaluate('window.__emit("bar-sys", { startApps: [{ name: "Notepad", id: "np" }, { name: "Calculator", id: "calc" }] })')
    pg.evaluate('window.__emit("bar-start-open")')
    pg.evaluate('window.__emit("bar-open")')
    pg.wait_for_timeout(900)
    check(pg.evaluate('document.querySelectorAll("#panel .sapp").length') == 2, 'Orbit Start lists the apps')
    pg.evaluate('window.__sent.length = 0')
    pg.evaluate('document.querySelector("#panel .sapp").click()')
    check('bar-start-app' in pg.evaluate('window.__sent'), 'a click starts the app')
    check(pg.evaluate('document.getElementById("l-label").textContent') == 'Opening Notepad', 'a Start app shows opening on the island')
    pg.wait_for_timeout(100)
    check(pg.evaluate('document.querySelectorAll("body > img, body > .letter").length') == 1, 'its icon flies toward the Start button')
    pg.wait_for_timeout(400)
    check(pg.evaluate('document.querySelectorAll("body > img, body > .letter").length') == 0 and not pg.evaluate('document.getElementById("panel").classList.contains("on")'), 'then the card closes')
    pg.evaluate('window.__emit("bar-sys", { launch: "timeout" })')
    pg.evaluate('window.__emit("bar-close")')
    pg.wait_for_timeout(500)
    check(not errs, 'no page errors %s' % errs[:2])
    pg.close()

    # Classic is untouched.
    pg = b.new_page(viewport={'width': 1440, 'height': 500})
    errs = []
    pg.on('pageerror', lambda e: errs.append(str(e)))
    pg.add_init_script(stub('classic') + bridge)
    pg.goto('file:///' + root.replace('\\', '/') + '/src/ui/bar/bar.html')
    pg.wait_for_timeout(700)
    check(pg.evaluate('document.documentElement.dataset.island') == 'classic', 'Classic stays Classic')
    check(pg.evaluate('document.getElementById("pill").style.borderRadius') == '', 'Classic leaves the corners to CSS')
    pg.evaluate('window.__emit("bar-peek", { on: true })')
    pg.wait_for_timeout(200)
    check(not pg.evaluate('document.getElementById("island").classList.contains("peek")'), 'Classic ignores peek')
    pg.evaluate('window.__emit("bar-launch", { kind: "find" })')
    pg.wait_for_timeout(120)
    check(pg.evaluate('document.getElementById("island").style.height') == '76px', 'Classic reaches down to the window too')
    pg.wait_for_timeout(1300)
    check(pg.evaluate('document.getElementById("island").style.height') != '76px', 'and draws back up')
    check(not errs, 'no page errors in Classic %s' % errs[:2])
    pg.close()

    # The window side: Find grows out of the island's width in its colour, and goes back into it.
    pg = b.new_page(viewport={'width': 720, 'height': 480})
    errs = []
    pg.on('pageerror', lambda e: errs.append(str(e)))
    pg.add_init_script(stub('fluid') + bridge)
    pg.goto('file:///' + root.replace('\\', '/') + '/src/ui/find/find.html')
    pg.wait_for_timeout(500)
    pg.evaluate('window.__emit("win-enter", { from: 46, ink: "#08080a" })')
    pg.wait_for_timeout(20)
    st = pg.evaluate('({ clip: getComputedStyle(document.documentElement).clipPath, ink: [...document.body.children].some((e) => e.style.background.includes("8, 8, 10")) })')
    check(st['ink'] and 'inset' in st['clip'], 'Find starts as the island: its colour, clipped to it (%s)' % st['clip'][:40])
    pg.wait_for_timeout(600)
    st = pg.evaluate('({ clip: getComputedStyle(document.documentElement).clipPath, ink: [...document.body.children].some((e) => e.style.background.includes("8, 8, 10")) })')
    check(st['clip'] == 'none' and not st['ink'], 'then it is the window, nothing left over')
    pg.evaluate('window.__emit("win-leave", { to: 46 })')
    pg.wait_for_timeout(300)
    check('inset' in pg.evaluate('getComputedStyle(document.documentElement).clipPath'), 'closing folds it back into the island and it stays there until hidden')
    pg.evaluate('window.dispatchEvent(new Event("focus"))')
    check(pg.evaluate('getComputedStyle(document.documentElement).clipPath') == 'none', 'shown again another way, it is whole')
    pg.evaluate('window.__emit("win-enter", { from: 46, still: true })')
    check(pg.evaluate('document.getAnimations().length') == 0, 'motion off: no animation')
    check(not errs, 'no page errors in Find %s' % errs[:2])
    b.close()

print('\n%d failed' % len(fails) if fails else '\nall passed')
sys.exit(1 if fails else 0)
