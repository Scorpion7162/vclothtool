"""Two byte-identical models with 14 different textures each."""
import json
import os
from pathlib import Path


def create_pair(root):
    seed = root / "seed"
    seed.mkdir()
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    model = next(sample.glob("*jbib_000_u.ydd")).read_bytes()
    textures = []
    for path in sorted(sample.glob("*jbib_diff_*_uni.ytd")):
        pixels = path.read_bytes()
        if pixels not in textures:
            textures.append(pixels)
        if len(textures) == 28:
            break
    assert len(textures) == 28
    for index in range(2):
        (seed / f"model{index}.ydd").write_bytes(model)
    for index, pixels in enumerate(textures):
        (seed / f"texture{index}.ytd").write_bytes(pixels)
    rows = []
    for index in range(2):
        rows.append(dict(gender="male", slot="jbib", index=index,
                         model=f"model{index}.ydd", suffix="u", physics=None,
                         textures=[f"texture{i}.ytd" for i in range(index * 14, (index + 1) * 14)],
                         tags=[f"row-{index}"], source_group="source"))
    project = seed / "pack.vcloth"
    data = dict(addon=True, female=False, items=rows)
    project.write_text(json.dumps(data))
    return seed, project, data, model, textures
