"""Called by test_windows_dialog.py --project-frame --ux-viewport, on its temporary project."""

import time

from PIL import ImageChops


def verify_viewport(command, shot, key, send, project_file):
    manifest = project_file.read_bytes()
    centre = (315, 130, 850, 674)

    def frame(label):
        return shot("viewport-" + label).convert("RGB")

    def changed(a, b, box=centre, threshold=10):
        delta = ImageChops.difference(a.crop(box), b.crop(box)).convert("L")
        return sum(delta.histogram()[threshold + 1:])

    def divider(image):
        # A narrow bright separator runs the entire preview height, including
        # the empty space above the shoulders and below the trousers.
        extent = range(130, 671, 12)
        best, x = max(
            (sum(min(image.getpixel((x, y))) >= 154 for y in extent), x)
            for x in range(435, 750)
        )
        assert best >= len(extent) * 0.9, ("Missing divider", best, x)
        return x

    before = frame("studio")
    command("Neutral lighting")
    neutral = frame("neutral")
    assert changed(before, neutral) > 600, "Neutral lighting did not change the model"
    command("Overcast lighting")
    overcast = frame("overcast")
    assert changed(neutral, overcast) > 600, "Overcast lighting did not change the model"
    command("Game preview lighting")
    pinned = frame("game")
    assert changed(overcast, pinned) > 600, "Game preview did not change the model"
    command("Pin render")
    command("Night lighting")
    live = frame("night")
    assert changed(pinned, live) > 1200
    command("after wipe")
    wipe = frame("wipe")
    x = divider(wipe)
    left, right = (315, 130, x - 10, 674), (x + 10, 130, 850, 674)
    assert changed(wipe, pinned, left) < 100 and changed(wipe, live, left) > 500
    assert changed(wipe, live, right) < 100 and changed(wipe, pinned, right) > 500

    def mouse(message, held, u):
        send(message, held, u | (400 << 16))
        time.sleep(0.04)

    mouse(0x200, 0, x)
    mouse(0x201, 1, x)
    for step in range(1, 11):
        mouse(0x200, 1, x + 8 * step)
    mouse(0x202, 0, x + 80)
    moved = frame("moved")
    assert abs(divider(moved) - x - 80) <= 4, "Divider did not track the drag"
    assert changed(moved, pinned, (x + 10, 130, x + 70, 674)) < 100
    key(27)
    assert changed(frame("escape"), live) < 100, "Escape did not restore live view"
    command("Clear pinned render")
    command("Studio lighting")
    full = frame("full")
    command("Ground shadow")
    shadow = frame("shadow")
    assert changed(full, shadow, (315, 520, 850, 745), 2) > 150, "No ground shadow"
    command("Ground shadow")
    command("Fit view")
    fit = frame("fit")
    assert changed(full, fit) > 1200, "Fit view did not focus the garment"
    command("Reset camera")
    reset = frame("reset")
    assert changed(full, reset) < 100, "Reset did not recover the full outfit"
    assert project_file.read_bytes() == manifest
    print("Lighting, pinned/live wipe, divider drag, Escape, shadow and garment framing verified")
