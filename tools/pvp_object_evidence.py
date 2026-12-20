"""逐行复核同版选图登记、MAP 行号、OBJ 构造器及关键指令区间。"""
import argparse
import json
import re
import struct
from breakable_evidence import ROOT, OUTPUT, digest, load_pe
from town_area_resources import Archive
from item_script_research import registry

FILE = OUTPUT.with_name("pvp-objects.json")
RANGES = (
    (0x4A8E70, 0x4A8EAA), (0x4A9980, 0x4A9A30), (0x4FAF50, 0x4FB010),
    (0x4FB7F0, 0x4FB930), (0x4FED50, 0x4FEE30), (0x579A50, 0x579AB0),
    (0x5B0160, 0x5B04D0), (0x6069D0, 0x606B30), (0x61DF20, 0x61E0D0),
    (0x4AB330, 0x4AB460), (0x51D8C0, 0x51DB10), (0x4F8700, 0x4F87A0), (0x4FA3A0, 0x4FAB70), (0x51FC50, 0x51FF80),
    (0x5BBDB0, 0x5BBFC4), (0x60A5C0, 0x60A640), (0x60ABD0, 0x60AEC0),
    (0x60E5C0, 0x60F030), (0x629050, 0x6292D0), (0x631490, 0x6324F0),
    (0x632E90, 0x632F50), (0x634DE0, 0x635920), (0x635F20, 0x639250),
    (0x6BC8F0, 0x6BCDC0), (0x942C54, 0x942CF0), (0x944433, 0x944500),
    (0x43E3E0, 0x43E410), (0x43E480, 0x43E490), (0x4A5CA0, 0x4A5CC0),
    (0x4BA9B0, 0x4BAA70), (0x4BB110, 0x4BB120), (0x4BD1F0, 0x4BD3C0),
    (0x4BF9E0, 0x4BFC40), (0x4CDBE0, 0x4CDC00), (0x4CF280, 0x4CF2A0),
    (0x4DB2B0, 0x4DB310), (0x4FB010, 0x4FB388), (0x4FB700, 0x4FB7F0),
    (0x50FC30, 0x50FFF6), (0x942E5A, 0x942F00),
    (0x4FEE30, 0x4FEF54), (0x51CC50, 0x51CD40), (0x56BDB0, 0x56BF60),
    (0x56C470, 0x56C600), (0x7ACCE0, 0x7ACFF0), (0x93FD00, 0x93FF80),
    (0x944500, 0x944790), (0xBDED10, 0xBDED20), (0xBDF010, 0xBDF1B0),
    (0xBDF380, 0xBDF510), (0xFECCEC, 0xFECCF4),
    (0x94500B, 0x945200), (0x9459A1, 0x945A00), (0xFD65CC, 0xFD65EC),
)


def dispatch(raw, offset):
    """逐槽核对碰撞、精灵回调、控制者和类别。额外保留调用指令，避免只核对代码区摘要。"""
    def u32(va):
        """从映像虚拟地址读取一个 32 位指针。"""
        return struct.unpack_from("<I", raw, offset(va))[0]

    expected = {
        0xD1CB34: {4: 0x942550, 0x44: 0x93FD00},
        0xDF1844: {0x34: 0x4CF280, 0x16C: 0x4CDBE0, 0x1CC: 0x4DB2B0, 0x1D0: 0x43E3F0, 0x424: 0x4BA9B0},
        0xDF48A4: {0x16C: 0x4BB110, 0x1D0: 0x43E3F0, 0x274: 0x7ACCE0, 0x424: 0x4BA9B0, 0x428: 0x4BF9E0},
        0xDA226C: {0x3C8: 0x631490, 0x3CC: 0x6316C0},
        0xDA31CC: {0x24C: 0x629270, 0x268: 0x629220},
    }
    for n in range(7):
        expected[0xDAE76C + n * 0x3D8] = {0x248: 0x4FED50, 0x24C: 0x4FB7F0,
            0x268: 0x636E40 + n * 0xF0, 0x2EC: 0x43E480, 0x3B8: 0x638590}
    for n in range(8):
        expected[0xDB0254 + n * 0x3D8] = {0x268: 0x635F20, 0x3B8: 0x638810, 0x3D0: 0x636010}
    for table, slots in expected.items():
        for slot, address in slots.items():
            assert u32(table + slot) == address, (hex(table), hex(slot))
    for va, code in [(0x50FF36, "6a026a06"), (0x4FB215, "6a026a13"), (0xBDF08C, "ff5204"),
                     (0xBDF172, "ff5204"), (0x944736, "ff9068020000")]:
        assert raw.startswith(bytes.fromhex(code), offset(va))
    for category, text in [(23, "[lugaru]"), (24, "[fixture]")]:
        assert raw.startswith((text + "\0").encode("utf-16le"), offset(u32(0xFECC90 + 4*category)))
    return {f"{table:X}": {f"+{slot:X}": f"{u32(table+slot):X}" for slot in slots}
            for table, slots in expected.items()}


def collect():
    """用独立 PVF 读者保留所有原行位置。0 号选项单列，不作为实际战场。"""
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    source = ROOT / "dnf-client/Script.pvf"
    base = json.loads(OUTPUT.read_bytes())
    assert digest(raw) == base["exe_sha256"] and digest(source.read_bytes()) == base["pvf_sha256"]
    pvf = Archive.open(source)
    ctors = json.loads(FILE.with_name("passive-lifecycle-exe.json").read_bytes())["allocated_constructors"]
    by_id = {i: k for k, values in ctors.items() for i in values}
    order = pvf.read("etc/pvpmapbasicdata.etc").split(b"[/pvp map order]")[0]
    random, *order = map(int, re.findall(rb"\d+", order))
    maps = {r["id"]: r["path"] for r in registry(pvf, "map/map.lst")}
    objects = {r["id"]: r["path"] for r in registry(pvf, "passiveobject/passiveobject.lst")}
    def template(index):
        """每个模板独立核对构造器、整数槽和整份原始脚本。"""
        obj = pvf.read(objects[index])
        data = re.search(rb"\[int data\](.*?)\[/int data\]", obj, re.S)
        return dict(path=objects[index], constructor=by_id[index], sha256=digest(obj),
                    integers=list(map(int, re.findall(rb"-?\d+", data[1]))) if data else [])

    scenes, templates = {}, {}
    for key in order:
        block = pvf.read(maps[key]).split(b"[passive object]")[1].split(b"[/passive object]")[0]
        numbers = list(map(int, re.findall(rb"-?\d+", block)))
        assert len(numbers) % 4 == 0
        rows = [numbers[n:n + 4] for n in range(0, len(numbers), 4)]
        scenes[str(key)] = dict(path=maps[key], rows=rows)
        for index, *_ in rows:
            if str(index) not in templates:
                templates[str(index)] = template(index)
    children = {n*100+i for n in range(20, 27) for i in (0, 1, 2, 10, 11, 12)}
    for index in (4650, 4651, 4652):
        data = templates[str(index)]["integers"]
        children.update(data[2:2 + data[1]])
    children.update((48012, 48045))
    server = ROOT / "references/Citris60-Server/src/Citris60.Server/Rules/World/WorldAndPvpPackets.cs"
    return dict(exe_sha256=digest(raw), pvf_sha256=base["pvf_sha256"], pvf_version=pvf.version,
                packet_source_sha256=digest(server.read_bytes()), random=random, maps=scenes, templates=templates,
                children={str(i): template(i) for i in sorted(children)},
                dispatch=dispatch(raw, offset),
                relay_sha256=digest((server.parents[2]/"Net/PeerRelayServer.cs").read_bytes()),
                ranges={f"{a:X}..{b:X}": digest(raw[offset(a):offset(b)]) for a, b in RANGES})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    data = collect()
    if parser.parse_args().check:
        assert data == json.loads(FILE.read_bytes())
    else:
        FILE.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
