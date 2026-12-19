"""Ende-zu-Ende-Test (nur temporär): Hotkey ⌃⌥T, Bereich aufziehen, Ergebnis abwarten."""
import subprocess
import sys
import time

import Quartz as Q

out = sys.argv[1]


def shot(name):
    subprocess.run(["screencapture", "-x", f"{out}/{name}.png"])


def key_t():
    for down in (True, False):
        e = Q.CGEventCreateKeyboardEvent(None, 17, down)  # T
        Q.CGEventSetFlags(e, Q.kCGEventFlagMaskControl | Q.kCGEventFlagMaskAlternate)
        Q.CGEventPost(Q.kCGHIDEventTap, e)
        time.sleep(0.05)


def mouse(kind, x, y):
    e = Q.CGEventCreateMouseEvent(None, kind, (x, y), Q.kCGMouseButtonLeft)
    Q.CGEventPost(Q.kCGHIDEventTap, e)


def preview_bounds():
    for w in Q.CGWindowListCopyWindowInfo(Q.kCGWindowListOptionOnScreenOnly, Q.kCGNullWindowID):
        if w.get("kCGWindowOwnerName") == "Preview" and w.get("kCGWindowLayer") == 0:
            b = w["kCGWindowBounds"]
            if b["Height"] > 100:
                return b
    return None


b = preview_bounds()
print("Preview-Fenster:", b)
shot("1_vorher")
key_t()
time.sleep(3)
shot("2_overlay")
if b:
    x1, y1 = b["X"] + 10, b["Y"] + 40
    x2, y2 = b["X"] + b["Width"] - 10, b["Y"] + b["Height"] - 10
else:
    x1, y1, x2, y2 = 100, 100, 700, 400
print("Ziehen von", (x1, y1), "nach", (x2, y2))
mouse(Q.kCGEventMouseMoved, x1, y1)
time.sleep(0.3)
mouse(Q.kCGEventLeftMouseDown, x1, y1)
for i in range(1, 21):
    mouse(Q.kCGEventLeftMouseDragged, x1 + (x2 - x1) * i / 20, y1 + (y2 - y1) * i / 20)
    time.sleep(0.03)
mouse(Q.kCGEventLeftMouseUp, x2, y2)
for i in range(12):
    time.sleep(1)
    if i in (1, 5, 11):
        shot(f"3_nachher_{i}s")
print("Zwischenablage:", subprocess.run(["pbpaste"], capture_output=True, text=True).stdout)
