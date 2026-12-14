"""Toca el centro del elemento con ese resource-id, desplazando la pantalla
hacia abajo si aún no está a la vista (pantallas pequeñas del laboratorio).

    python3 -I tests/lab/tap-id.py SERIAL RESOURCE_ID [desplazamientos]

Sale con 0 si lo tocó y con 1 si no apareció.
"""
import re
import subprocess
import sys
import time

serial, rid = sys.argv[1], sys.argv[2]
swipes = int(sys.argv[3]) if len(sys.argv) > 3 else 4


def adb(*args):
    return subprocess.run(["adb", "-s", serial, *args], capture_output=True, text=True).stdout


def screen():
    m = re.search(r"(\d+)x(\d+)", adb("shell", "wm", "size"))
    return (int(m.group(1)), int(m.group(2))) if m else (320, 640)


w, h = screen()
for attempt in range(swipes + 1):
    adb("shell", "uiautomator", "dump", "/sdcard/tap-id.xml")
    xml = adb("shell", "cat", "/sdcard/tap-id.xml")
    for node in re.findall(r"<node [^>]*>", xml):
        if f'resource-id="{rid}"' not in node:
            continue
        l, t, r, b = map(int, re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', node).groups())
        if b <= h and t < b:
            adb("shell", "input", "tap", str((l + r) // 2), str((t + b) // 2))
            sys.exit(0)
    if attempt < swipes:
        adb("shell", "input", "swipe", str(w // 2), str(h * 7 // 8), str(w // 2), str(h // 4), "400")
        time.sleep(1)
sys.exit(1)
