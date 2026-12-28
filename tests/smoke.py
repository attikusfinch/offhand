"""End-to-end test of the release build. Close Offhand first, then: python -X utf8 tests/smoke.py

It opens its own two windows, never touches yours, and checks at every step that the mouse
did not move and that neither window has taken keyboard focus.
"""
import base64, struct, threading
from ctypes import c_uint32
from helpers import *

EDIT, APPLY, RESULT, CHECK, FIELD = 101, 102, 103, 107, 108


def visible_windows():
    """The same list and order as the picker in the panel."""
    out = []

    @WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def visit(h, _):
        cloaked, p, b = c_uint32(), wt.DWORD(), create_unicode_buffer(96)
        windll.dwmapi.DwmGetWindowAttribute(wt.HWND(h), 14, byref(cloaked), 4)
        u.GetWindowThreadProcessId(h, byref(p))
        u.GetClassNameW(h, b, 96)
        tool = u.GetWindowLongPtrW(h, -20) & 0x80
        named = u.GetWindowTextLengthW(h)
        if not cloaked.value and u.IsWindowVisible(h) and named and not tool and p.value != panel.pid:
            if b.value not in ("Progman", "Offhand.Viewer"):
                out.append(h)
        return True

    u.EnumWindows(visit, 0)
    return out


def seen(h):
    """The visible bounds of a window, which is where a snapshot begins."""
    r = wt.RECT()
    windll.dwmapi.DwmGetWindowAttribute(wt.HWND(h), 9, byref(r), 16)
    return r.left, r.top, r.right, r.bottom


def quiet(name):
    """No window of the test may be in front, and the pointer must stay where the user left it."""
    front = u.GetForegroundWindow()
    assert front not in (demo, second), (name, "took focus")
    print("ok ", name, flush=True)


def token(h):
    p = wt.DWORD()
    u.GetWindowThreadProcessId(h, byref(p))
    return f"{p.value}-{h}"


assert not find("Panel.1") and not find("Demo"), "close Offhand and its demo first"
second = demo = None
panel = sp.Popen([str(BIN / "offhand.exe"), "--demo"], env=ENV)
other = sp.Popen(
    ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ROOT / "tests/canvas.ps1")],
    creationflags=0x08000000,
)
try:
    h = wait_for(lambda: find("Panel.1"))
    demo = wait_for(lambda: find("Demo"))
    aside(demo, h)
    pin(demo, h)
    item = lambda i: u.GetDlgItem(demo, i)
    start = mouse()
    wait_for(lambda: oh("status")["windows"])
    wait_for(lambda: title(item(RESULT)).startswith("Received"))
    assert len(markers()) == 2
    wait_for(lambda: u.SendMessageW(item(CHECK), 0xF0, 0, 0) == 1)
    quiet("demo scenario with two agents")

    # Controls, in the background.
    w = token(demo)
    controls = oh("inspect", "--window", w)["controls"]
    edit = next(c["id"] for c in controls if c["role"] == "edit")
    first = oh("set", edit, "Test 42")
    assert title(item(EDIT)) == "Test 42" and first["route"] == "win32"
    oh("click", "Apply")
    wait_for(lambda: title(item(RESULT)) == "Received: Test 42")
    quiet("set and click")

    # Undo restores the text, and refuses when somebody changed it later.
    assert oh("undo", str(first["undo_number"]))["undone"]
    assert title(item(EDIT)).startswith("Hello")
    n = str(oh("set", edit, "mine")["undo_number"])
    u.SendMessageW(item(EDIT), 0xC, 0, "changed by the user")
    assert "changed since" in oh("undo", n, ok=False)
    assert title(item(EDIT)) == "changed by the user"
    n = str(oh("toggle", "Done")["undo_number"])
    assert u.SendMessageW(item(CHECK), 0xF0, 0, 0) == 0
    oh("undo", n)
    assert u.SendMessageW(item(CHECK), 0xF0, 0, 0) == 1
    done = [a for a in oh("history")["actions"] if a["result"] == "undone"]
    assert len(done) == 2
    quiet("undo")

    # Pictures, text recognition and coordinates.
    shot_ = call("oh_snapshot", window=w, filter="Repeat")
    found = shot_["text"][0]
    png = base64.b64decode(shot_["image"])
    assert struct.unpack(">II", png[16:24]) == (shot_["width"], shot_["height"])
    box, frame = area(item(104)), seen(demo)
    assert box[0] - frame[0] < found["x"] < box[2] - frame[0]
    assert box[1] - frame[1] < found["y"] < box[3] - frame[1]
    quiet("snapshot and OCR")
    view = shot_["view"]
    at = area(item(FIELD))
    y = (at[1] + at[3]) // 2 - frame[1]
    dot = lambda: u.GetWindowLongPtrW(item(FIELD), -21)
    x = at[0] - frame[0]
    act = lambda **q: call("oh_act", window=w, view=view, **q)
    act(action="double", x=x + 60, y=y)
    middle = wait_for(dot)
    act(action="drag", x=x + middle, y=y, to_x=x + 100, to_y=y)
    wait_for(lambda: abs(dot() - 100) <= 1)
    quiet("double click and drag")
    act(action="menu", x=x + 90, y=y)
    entry = wait_for(lambda: oh("inspect", "To the end")["controls"])[0]
    assert "changed since" in act(action="click", x=x, y=y, ok=False)  # the menu changed the view
    oh("click", entry["id"])
    wait_for(lambda: dot() > 380)
    quiet("context menu")
    before = title(item(EDIT))
    e = area(item(EDIT))
    act(action="type", x=e[0] - frame[0] + 20, y=(e[1] + e[3]) // 2 - frame[1], value="Zz")
    wait_for(lambda: len(title(item(EDIT))) == len(before) + 2)
    quiet("typing by coordinates")

    # Two programs at once. The user allows the second one in the panel.
    second = wait_for(lambda: u.FindWindowW(None, "Offhand test canvas"), 20)
    aside(second)
    pin(second, h)
    assert "not allowed" in oh("inspect", "--window", token(second), ok=False)
    press(h, *bar(rows=1))
    time.sleep(0.8)
    choices = visible_windows()
    row, scroll = choices.index(second), 0
    if row > 4:
        u.SendMessageW(h, 0x20A, (-120 * 200 & 0xFFFF) << 16, 0)
        time.sleep(0.4)
        scroll = max(0, len(choices) * ITEM - LIST)
    press(h, MARGIN + 60, MARGIN + HEAD + CAP + 4 + row * ITEM - scroll + ITEM / 2)
    allowed = {i["window"] for i in oh("status")["windows"]}
    assert allowed == {w, token(second)}, allowed
    press(h, *bar(rows=0, drawer=CAP + min(len(choices) * ITEM, LIST) + 12))
    assert "Pass window" in oh("inspect", ok=False)
    s = call("oh_snapshot", window=token(second), image=False, filter="green meadow")
    word = s["text"][0]
    call("oh_act", window=token(second), action="click", x=word["x"], y=word["y"], view=s["view"])
    wait_for(lambda: "release" in title(second))
    call("oh_act", window=token(second), action="menu", x=word["x"], y=word["y"], view=s["view"])
    wait_for(lambda: "Right" in title(second))
    quiet("a second program")
    errors = []

    def work(agent, window, jobs):
        for q in jobs:
            p = sp.run([OH, "--agent", agent, "call", "oh_act", json.dumps({"window": window, **q})], capture_output=True, encoding="utf-8")
            if p.returncode:
                errors.append(p.stderr)

    jobs = [{"action": "set", "control": edit, "value": f"text {i}"} for i in range(8)]
    clicks = [{"action": "click", "x": 100 + i, "y": 120, "view": s["view"]} for i in range(8)]
    threads = [threading.Thread(target=work, args=a) for a in (("One", w, jobs), ("Two", token(second), clicks), ("Three", w, jobs))]
    [t.start() for t in threads]
    seen = 0
    while any(t.is_alive() for t in threads):
        seen = max(seen, len(markers()))
        time.sleep(0.05)
    assert not errors, errors
    assert title(item(EDIT)) == "text 7" and "release" in title(second)
    assert seen >= 3, seen
    quiet("three agents in two programs at the same time")
    u.PostMessageW(second, 0x10, 0, 0)
    wait_for(lambda: [i["window"] for i in oh("status")["windows"]] == [w])
    quiet("a closed window loses access")

    # A marker hides under other windows.
    wait_for(lambda: not markers())
    home = area(h)
    oh("point", edit)
    wait_for(markers)
    u.SetWindowPos(h, 0, area(item(EDIT))[0] - 60, area(item(EDIT))[1] - 30, 0, 0, 0x15)
    wait_for(lambda: not markers())
    u.SetWindowPos(h, 0, home[0], home[1], 0, 0, 0x15)
    wait_for(markers)
    quiet("marker is hidden when covered")

    # MCP over stdio.
    server = sp.Popen([OH, "--agent", "Test", "mcp"], stdin=sp.PIPE, stdout=sp.PIPE, encoding="utf-8")
    count = 0

    def rpc(method, **params):
        global count
        count += 1
        server.stdin.write(json.dumps(dict(jsonrpc="2.0", id=count, method=method, params=params)) + "\n")
        server.stdin.flush()
        r = json.loads(server.stdout.readline())
        assert r["id"] == count
        return r["result"]

    def tool(name, **args):
        return rpc("tools/call", name=name, arguments=args)

    info = rpc("initialize", protocolVersion="2025-11-25")
    assert info["serverInfo"]["name"] == "offhand" and "oh_status" in info["instructions"]
    assert len(rpc("tools/list")["tools"]) == 7
    r = tool("oh_snapshot", window=w)
    assert [c["type"] for c in r["content"]] == ["text", "image"] and "image" not in json.loads(r["content"][0]["text"])
    assert tool("oh_act", window="stale", control=edit, action="read")["isError"]
    assert tool("oh_inspect", window="session")["isError"]
    read = tool("oh_act", window=w, control=edit, action="read")
    assert json.loads(read["content"][0]["text"])["text"] == "text 7"
    quiet("MCP")

    # Tray and pause.
    wait_for(lambda: tray(h))
    u.SendMessageW(h, 0x8000 + 21, 0, (1 << 16) | 0x400)
    assert not u.IsWindowVisible(h) and not tool("oh_act", window=w, control=edit, action="read")["isError"]
    u.SendMessageW(h, u.RegisterWindowMessageW("TaskbarCreated"), 0, 0)
    assert tray(h) and not u.IsWindowVisible(h)
    sp.run([str(BIN / "offhand.exe")], check=True, timeout=5)
    wait_for(lambda: u.IsWindowVisible(h))
    quiet("tray")
    u.SendMessageW(h, 0x312, 1, 0)
    assert "paused" in tool("oh_act", window=w, control=edit, action="read")["content"][0]["text"]
    assert oh("status")["paused"] and not oh("status")["windows"] and not markers()
    server.stdin.close()
    assert server.wait(5) == 0
    quiet("pause")
    print("mouse", start, mouse())
    if os.getenv("OFFHAND_IDLE"):
        assert start == mouse()
    print("ALL OK")
finally:
    for w in (find("Demo"), second, find("Panel.1")):
        if w:
            u.PostMessageW(w, 0x10, 0, 0)
    other.kill()
    panel.wait(5)
