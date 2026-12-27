"""Run with an EXE argument and VCLOTH_EMBEDDED_YDD set to male berd_018_u.ydd."""
import json
import os
from pathlib import Path
import shutil
import tempfile

from PIL import Image

from test_uv_repack import call


def main():
    fixture = Path(os.environ["VCLOTH_EMBEDDED_YDD"]).resolve(strict=True)
    os.environ["VCLOTH_CPU_ONLY"] = "1"
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        model = root / fixture.name
        shutil.copyfile(fixture, model)
        project = root / "pack.vcloth"
        project.write_text(json.dumps(dict(addon=True, items=[dict(
            gender="male", slot="berd", suffix="u", index=18,
            model=model.name, textures=[])])), encoding="utf-8")

        for width, height in ((320, 480), (480, 320)):
            image = call("preview_item", project, item=0, width=width,
                         height=height, transparent=True)
            assert isinstance(image, Image.Image) and image.size == (width, height)
            bounds = image.getchannel("A").getbbox()
            assert bounds is not None, (width, height, "empty preview")
            left, top, right, bottom = bounds
            margins = (left, top, width - right, height - bottom)
            assert all(margin > 0 for margin in margins), (width, height, bounds)
            assert abs(margins[0] - margins[2]) <= 3, (width, height, margins)
            assert abs(margins[1] - margins[3]) <= 3, (width, height, margins)
            print(f"{width}x{height}: alpha bounds {bounds}, margins {margins}")


if __name__ == "__main__":
    main()
