"""#39: what a screen reader gets from Orbit on GNOME Wayland: role and accessible name of every interactive element of
the ring, card, chat and Settings, and how many have no name. Needs the AT-SPI registry (linux-desktop.sh wayland starts it).
usage (inside it, Orbit running with a test provider, a window with selected text named probe-target in front):
  linux-desktop.sh run-wl 'python3 scripts/parity/a11y_tree.py <orbit pid> <command that opens Settings>'
Logs roles and names of Orbit's own controls only, never selected text."""
import json, os, subprocess, sys, time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

W = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "linux-wl.py")
ROLES = {"push button", "toggle button", "check box", "radio button", "combo box", "entry", "text", "password text",
         "spin button", "slider", "link", "menu item", "list item", "page tab", "switch", "heading", "dialog", "alert"}


def key(accel): subprocess.run(["python3", W, "key", accel])


def orbit_apps(pid):
    d = Atspi.get_desktop(0)
    return [d.get_child_at_index(i) for i in range(d.get_child_count())
            if d.get_child_at_index(i) and d.get_child_at_index(i).get_process_id() == pid]


def walk(node, depth, out):
    if node is None or depth > 40: return
    try:
        role, name = node.get_role_name(), (node.get_name() or "").strip()
        states = node.get_state_set()
        showing = states.contains(Atspi.StateType.SHOWING)
    except Exception:
        return
    if showing and role in ROLES:
        if not name and role in ("text", "entry", "combo box"):
            # Fields are often named by their label relation.
            for r in node.get_relation_set() or []:
                if r.get_relation_type() == Atspi.RelationType.LABELLED_BY and r.get_n_targets():
                    name = "(label) " + (r.get_target(0).get_name() or "")
        out.append((role, name[:70]))
    for i in range(min(node.get_child_count(), 400)):
        walk(node.get_child_at_index(i), depth + 1, out)


def dump(pid, label):
    out = []
    for app in orbit_apps(pid):
        for i in range(app.get_child_count()):
            walk(app.get_child_at_index(i), 0, out)
    unnamed = [o for o in out if not o[1]]
    print(f"== {label}: {len(out)} elements, {len(unnamed)} without a name")
    for role, name in out:
        print(f"   {role:14} {name or '!! NO NAME'}")
    return len(out), len(unnamed)


pid = int(sys.argv[1])
res = {}
time.sleep(1)
subprocess.run(["python3", W, "eval", "const w = global.get_window_actors().map(a => a.meta_window).find(w => w.get_title() === 'probe-target'); if (w) w.activate(global.get_current_time()); ''"], capture_output=True)
time.sleep(0.4)
key("<Control><Alt>space"); time.sleep(1.0); res["ring"] = dump(pid, "ring")
key("1"); time.sleep(2.5); res["card"] = dump(pid, "card")
key("Escape"); time.sleep(0.6)
key("<Alt>q"); time.sleep(1.5); res["chat"] = dump(pid, "chat")
key("<Alt>q"); time.sleep(0.6)
subprocess.Popen(sys.argv[2:]).wait(10); time.sleep(3); res["settings"] = dump(pid, "settings")
print(json.dumps(res))
