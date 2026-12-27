"""Check the private Windows payload against the reviewed character and motion files."""
from hashlib import sha256
from pathlib import Path

# Both dictionaries match the supplied YCD files. The ZIP is the private
# character bundle. Review provenance before changing these fingerprints.
ASSETS = Path(__file__).resolve().parents[1] / "assets"
EXPECTED = {
    "freemode.zip": "fb1de500f7b4b4cdee524cdf724eb70801782f747060fc591a3aa7dfc28eb6cb",
    "motion/move_f@generic.ycd": "a12f37ac8ed1072c7752272c05048bb61f42a5da8490bc0532fb2564d67d8e6e",
    "motion/move_m@generic.ycd": "34c983fda30dd22b31aa590a5c1bc97cd693ef277a49771b8db51e195f8fd518",
}


def check_payload(exe, root=ASSETS):
    for name, expected in EXPECTED.items():
        asset = (root / name).read_bytes()
        if sha256(asset).hexdigest() != expected:
            raise ValueError(f"Unreviewed change to bundled asset {name}")
        if exe.count(asset) != 1:
            raise ValueError(f"Expected one embedded copy of {name}")


if __name__ == "__main__":
    import sys
    check_payload(Path(sys.argv[1]).read_bytes())
