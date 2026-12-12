"""Headless check of the now playing card in the open bar: loads the real bar page with a mock bridge and feeds it media sessions.

Run: python tests/now-playing.py   (needs Playwright for Python and Microsoft Edge)
Checks: no session hides the card; no cover shows the note tile, a cover fades in, a broken one falls back; the time is moved on
from the player's update time; the line glides while playing and stands still while paused; a click seeks; a stream with no
length hides the line and the time; with motion off the line steps without a transition; no page errors.
"""
import base64
import json
import os
import struct
import sys
import zlib
from playwright.sync_api import sync_playwright

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bridge = open(os.path.join(root, 'src', 'ui', 'bridge.js'), encoding='utf8').read()
CFG = {'theme': 'black', 'mode': 'hidden', 'motion': 'lively', 'island': 'classic', 'indicator': True,
       'modules': ['start', 'media', 'clock', 'settings'], 'pinned': []}
def png():
    """A 2 x 2 red PNG."""
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    raw = b''.join(b'\x00' + b'\xff\x00\x00' * 2 for _ in range(2))
    body = chunk(b'IHDR', struct.pack('>IIBBBBB', 2, 2, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')
    return 'data:image/png;base64,' + base64.b64encode(b'\x89PNG\r\n\x1a\n' + body).decode()


PNG = png()


def stub(cfg):
    return ('window.__sent=[];window.ipc={postMessage(m){const o=JSON.parse(m);window.__sent.push(o);'
            'if(o.id){setTimeout(()=>window.__resolve(o.id,%s),0);}}};' % json.dumps(cfg))


fails = []


def check(ok, msg):
    print(('ok   ' if ok else 'FAIL ') + msg)
    if not ok:
        fails.append(msg)


SCALE = '(() => { const t = getComputedStyle(document.getElementById("m-prog-i")).transform; return t === "none" ? 1 : parseFloat(t.slice(7)); })()'


def media(pg, **m):
    pg.evaluate('(m) => window.__emit("bar-sys", m)', m)
    pg.wait_for_timeout(120)


def text(pg, el):
    return pg.evaluate('document.getElementById("%s").textContent' % el)


def hidden(pg, el):
    return pg.evaluate('(() => { const e = document.getElementById("%s"); return e.hidden || !e.offsetWidth; })()' % el)


with sync_playwright() as p:
    b = p.chromium.launch(channel='msedge')

    def page(cfg):
        pg = b.new_page(viewport={'width': 1440, 'height': 400})
        errs = []
        pg.on('pageerror', lambda e: errs.append(str(e)))
        pg.add_init_script(stub(cfg) + bridge)
        pg.goto('file:///' + root.replace('\\', '/') + '/src/ui/bar/bar.html')
        pg.wait_for_timeout(500)
        pg.evaluate('window.__emit("bar-open")')
        pg.wait_for_timeout(700)
        return pg, errs

    pg, errs = page(CFG)
    check(hidden(pg, 'media'), 'no session: the card is hidden')

    now = pg.evaluate('Date.now()')
    track = {'title': 'Song', 'artist': 'Band', 'playing': True, 'pos': 60000, 'dur': 180000, 'at': now - 5000, 'seek': True}
    media(pg, media=track, mediaArt=None)
    check(not hidden(pg, 'media'), 'a session shows the card')
    check(text(pg, 'm-title') == 'Song' and text(pg, 'm-artist') == 'Band', 'title and artist')
    check(not hidden(pg, 'm-cover') and not pg.evaluate('document.getElementById("m-art").classList.contains("on")'),
          'no cover: the note tile shows')
    check(text(pg, 'm-time') == '1:05 / 3:00', 'the time is moved on from the update time (%s)' % text(pg, 'm-time'))
    a = pg.evaluate(SCALE)
    pg.wait_for_timeout(600)
    bb = pg.evaluate(SCALE)
    check(abs(a - 65 / 180) < 0.01, 'the line starts where the track is (%.3f)' % a)
    check(bb > a + 0.001, 'the line glides while playing (%.4f -> %.4f)' % (a, bb))
    media(pg, mediaArt=PNG)
    pg.wait_for_timeout(100)
    check(pg.evaluate('document.getElementById("m-art").classList.contains("on")'), 'a cover fades in')
    media(pg, mediaArt='data:image/png;base64,AAAA')
    pg.wait_for_timeout(100)
    check(not pg.evaluate('document.getElementById("m-art").classList.contains("on")'), 'a broken cover leaves the note tile')

    media(pg, media=dict(track, playing=False, pos=90000, at=pg.evaluate('Date.now()') - 9000))
    a = pg.evaluate(SCALE)
    pg.wait_for_timeout(500)
    check(abs(pg.evaluate(SCALE) - a) < 1e-6 and abs(a - 0.5) < 0.01, 'paused: the line stands still at the reported place')
    check(text(pg, 'm-time') == '1:30 / 3:00', 'paused: the time is not moved on')
    check(pg.evaluate('document.getElementById("media").classList.contains("paused")'), 'paused: the cover shrinks')

    box = pg.evaluate('(() => { const r = document.getElementById("m-prog").getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; })()')
    pg.mouse.click(box[0] + box[2] * 0.25, box[1] + box[3] / 2)
    pg.wait_for_timeout(100)
    seeks = [s for s in pg.evaluate('window.__sent') if s.get('ch') == 'bar-media' and 'seek' in json.dumps(s)]
    check(len(seeks) == 1, 'a click on the line seeks')
    check(text(pg, 'm-time') in ('0:44 / 3:00', '0:45 / 3:00'), 'the seek shows at once (%s)' % text(pg, 'm-time'))

    media(pg, media=dict(track, pos=0, dur=0, at=None))
    check(hidden(pg, 'm-prog') and text(pg, 'm-time') == '', 'a stream with no length hides the line and the time')
    media(pg, media=None)
    check(hidden(pg, 'media'), 'the session ends: the card hides')
    check(not errs, 'no page errors %s' % errs)

    pg, errs = page(dict(CFG, motion='off'))
    media(pg, media=dict(track, at=pg.evaluate('Date.now()')))
    check(pg.evaluate('getComputedStyle(document.getElementById("m-prog-i")).transitionDuration') in ('0s', ''), 'motion off: no glide')
    a = pg.evaluate(SCALE)
    pg.wait_for_timeout(1150)
    check(pg.evaluate(SCALE) > a, 'motion off: the line still steps each second')
    check(not errs, 'no page errors with motion off %s' % errs)
    b.close()

print('%d failed' % len(fails) if fails else 'all passed')
sys.exit(1 if fails else 0)
