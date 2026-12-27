"""Minimal facial overlay dictionaries for desktop and MCP checks."""
import struct
import zlib


def write_rgba_png(path, color, size=4):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    pixels = (b"\0" + bytes(color) * size) * size
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def create_overlays(overlays):
    overlays.mkdir()
    for number in (6,7):
        stem=f"mp_fm_faov_eyebrowm_{number:03}"
        data=bytearray(1024)
        for position,target in [(48,64),(64,80),(120,240),(192,0x10000000)]:
            struct.pack_into("<I",data,position,0x50000000+target)
        data[56]=data[173]=1
        data[160]=data[162]=4
        data[168:172]=b"DXT1"
        data[240:240+len(stem)]=stem.encode()
        (overlays/(stem+".ytd")).write_bytes(bytes.fromhex("52534337 0d000000 00000008 000000d8")+zlib.compress(data)[2:-4])


def verify_bc3(file):
    from PIL import Image
    raw=file.read_bytes()
    assert raw[:8]==bytes.fromhex("52534337 0d000000")
    data=zlib.decompress(raw[16:],-15)
    def u32(i):
        return struct.unpack_from("<I",data,i)[0]
    def link(i):
        return u32(i)-0x50000000
    system,graphics=struct.unpack_from("<II",raw,8)
    assert system==0x20000 and graphics>>4==0xd002000
    assert len(data)==8192+(8192<<(graphics&15))
    assert u32(40)==u32(56)==0x10001
    descriptor=link(link(48))
    name=data[link(descriptor+40):].split(bytes(1),1)[0]
    assert name==file.stem.encode()
    h=0
    for c in name:
        h=((h+c)*1025)&0xffffffff
        h^=h>>6
    h=h*9&0xffffffff
    h^=h>>11
    assert (h*32769)&0xffffffff==u32(link(32))
    assert data[descriptor+88:descriptor+92]==b"DXT5"
    assert data[descriptor+93]==10
    assert u32(descriptor+112)==0x60000000
    w,h=struct.unpack_from("<HH",data,descriptor+80)
    assert (w,h)==(512,256)
    pos=8192
    for level in range(10):
        size=((w+3)//4)*((h+3)//4)*16
        image=Image.frombytes("RGBA",(w,h),data[pos:pos+size],"bcn",3)
        if w>=8:
            assert image.getpixel((0,0))[3]==255
            assert image.getpixel((w-1,0))[3]==0
        pos+=size
        w,h=max(w//2,1),max(h//2,1)


def assert_makeup_target(folder, target, name, expected, tattoo=False, reference=None):
    """Follow OPEN RPF directory spans, including the nested replacement archive."""
    def check_metadata(entries):
        if not tattoo:
            return
        shop = (reference/"shop_tattoo.meta").exists()
        assert ("TATTOO_SHOP_DLC_FILE" in entries.values()) == shop
        assert "PED_OVERLAY_FILE" in entries.values()
        for key, kind in entries.items():
            if kind in {"PED_OVERLAY_FILE","TATTOO_SHOP_DLC_FILE"}:
                yield key, (reference/key.split("/")[-1]).read_bytes()
    if target == "altv":
        import tomllib
        config = tomllib.loads((folder/"stream.toml").read_text())
        paths = list(folder.rglob(name))
        assert len(paths) == 1 and paths[0].read_bytes() == expected
        relative = paths[0].relative_to(folder).as_posix()
        import fnmatch
        assert any(fnmatch.fnmatchcase(relative, pattern) for pattern in config["files"]), config
        for registration, payload in check_metadata(config["meta"]):
            assert (folder/registration).read_bytes()==payload,registration
        return
    def entries(raw):
        assert raw[:4] == b"7FPR" and raw[12:16] == b"OPEN"
        count = int.from_bytes(raw[4:8], "little")
        names = raw[16+16*count:]
        pending = [(0, "")]
        while pending:
            index, parent = pending.pop()
            row = raw[16+16*index:32+16*index]
            word = lambda offset: int.from_bytes(row[offset:offset+4], "little")
            directory = word(4) == 0x7fffff00
            offset = word(0) if directory else word(0) & 0xffff
            leaf = names[offset:].split(b"\0", 1)[0].decode()
            path = parent+leaf
            if directory:
                pending.extend((i, path+"/" if path else "") for i in range(word(8), word(8)+word(12)))
            else:
                sector = int.from_bytes(row[5:8], "little")
                size = int.from_bytes(row[2:5], "little") if sector & 0x800000 else word(8)
                start = (sector & 0x7fffff)*512
                yield path, raw[start:start+size]
    outer = list(folder.rglob("dlc.rpf"))
    assert len(outer) == 1
    found = []
    contents = dict(entries(outer[0].read_bytes()))
    import xml.etree.ElementTree as ET
    mounts = ET.fromstring(contents["content.xml"])
    for path, raw in contents.items():
        if path.endswith(".rpf"):
            for inner, payload in entries(raw):
                if inner == name or inner.endswith("/"+name):
                    assert path.endswith("_tattoos.rpf" if tattoo else "_ped_mp_overlay_txds.rpf"), path
                    assert any(item.findtext("filename", "").endswith("/"+path.split("/")[-1])
                               and item.findtext("fileType") == "RPF_FILE"
                               and item.find("overlay").get("value") == "true"
                               for item in mounts.iter("Item")), path
                    found.append((inner, payload))
    assert len(found) == 1, [path for path, _ in found]
    # Resource archive entries retain the complete RSC7 dictionary.
    assert found[0][1] == expected

    registered = {item.findtext("filename","").split(":/")[-1]:item.findtext("fileType") for item in mounts.iter("Item")}
    for registration, payload in check_metadata(registered):
        assert contents[registration]==payload,registration


def create_ink(root):
    """Write a 4x4 design and matching single-entry Legacy RGBA dictionary."""
    png, ytd = root / "design.png", root / "template.ytd"
    raw = bytearray(1024)
    for at, pointer in [(48, 0x50000040), (64, 0x50000050), (120, 0x500000f0), (192, 0x60000000)]:
        struct.pack_into("<I", raw, at, pointer)
    for at, n in [(56, 1), (160, 4), (162, 4), (166, 16), (168, 21), (173, 1)]:
        raw[at] = n
    raw[240:244] = b"mark"
    ytd.write_bytes(bytes.fromhex("52534337 0d000000 00000008 000000d8") + zlib.compress(raw)[2:-4])
    write_rgba_png(png, (30, 45, 80, 120))
    return png, ytd
