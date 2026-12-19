"""复核原版 CNRDCursor 的图像索引、操作模式、物理按键和控件事件引用。"""
from collections import defaultdict
import hashlib
import json
import re
import struct
import sys

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe

sys.path.insert(0, str(ROOT / "tests"))
from reference_game_cursor_exe import OriginalGameCursor
from reference_npk import parse_img, read_index, filename_key, resolve

EVIDENCE = ROOT / "docs/resources/evidence"


def main():
    """将 REA 的静态引用与 PE 原始字节、隔离执行选帧和本地原素材索引交叉核对。"""
    exe = ROOT / "raw-exe/DNF.exe"
    raw, base, sections, offset = load_pe(exe)
    rea = json.loads((EVIDENCE / "cursor-xrefs.json").read_text(encoding="utf-8"))
    digest = hashlib.sha256(raw).hexdigest()
    assert digest == rea["exe_sha256"]
    _, _, rva, size, start = next(s for s in sections if s[0].rstrip(b"\0") == b".text")
    code = raw[start:start+size]
    origin = base + rva
    engine = Cs(CS_ARCH_X86, CS_MODE_32)

    def instructions(va, count):
        """只解码原节内指定范围，不在指令之间跳过无效字节。"""
        return list(engine.disasm_lite(raw[offset(va):offset(va)+count], va))

    def literals(number):
        """列出小端常量所在位置，偏移相同不保证为同一对象。"""
        return [origin + m.start() for m in re.finditer(re.escape(struct.pack("<I", number)), code)]

    def argument(va):
        """从调用前寻找最短的连续压参及寄存器设置，保留寄存器参数，不猜动态编号。"""
        for length in range(1, 91):
            byte = raw[offset(va)-length]
            if byte not in (0x6A, 0x68) and not 0x50 <= byte <= 0x57:
                continue
            rows = instructions(va-length, length)
            if not rows or rows[0][2] != "push" or sum(row[1] for row in rows) != length:
                continue
            if all(row[2] in ("mov", "lea", "xor", "add", "sub", "movzx", "movsx",
                              "inc", "and", "or", "test", "cmp") for row in rows[1:]):
                return rows[0][3]
        raise ValueError(hex(va))

    targets = (0xBB1B10, 0x94E0D0, 0x94E0E0, 0x94E130, 0x94F3A0, 0xA6BB70, 0xA6BAA0,
               0xA6C000, 0x953540, 0x953D70)
    calls = {key: [] for key in targets}
    for match in re.finditer(b"\xe8", code[:-4]):
        pos = match.start()
        va = origin + pos
        target = va + 5 + struct.unpack_from("<i", code, pos+1)[0]
        if target in calls:
            calls[target].append(va)
    for address, entry in rea["targets"].items():
        key = int(address, 16)
        refs = {int(value, 16) for value in entry["refs"]}
        if key in calls:
            assert refs == set(calls[key]), address
        else:
            assert all(struct.pack("<I", key) in raw[offset(v):offset(v)+12] for v in refs), address

    def group(site):
        """按紧邻调用的压参分组，有多条前驱的调用仍需结合正文核对。"""
        groups = defaultdict(list)
        for address in calls[site]:
            arg = argument(address)
            groups[str(int(arg, 0)) if arg[0].isdigit() else arg].append(hex(address))
        return dict(groups)

    def field_sites(field):
        """只收录确有该内存偏移的候选指令，和立即数、跳转相对偏移分开。"""
        found = {}
        for pos in literals(field):
            for delta in range(2, 5):
                rows = instructions(pos-delta, 14)
                if rows and f"+ {field:#x}]" in rows[0][3] and rows[0][1] >= delta+4:
                    address, _, op, operands = rows[0]
                    found[hex(address)] = f"{op} {operands}"
                    break
        return found

    images = group(0xBB1B10)
    assert len(images["3"]) == 23
    assert literals(0xD1ADDC) == [0x440527]
    assert raw[offset(0xD1ADDC):offset(0xD1ADDC)+52].decode("utf-16le") == "Sprite/Interface/Base.img\0"
    package = json.loads((ROOT / "dnf-client/town-player-resources.json").read_text(encoding="utf-8"))["packages"][0]
    path = ROOT / "dnf-client" / package["output"]
    with path.open("rb") as stream:
        entry = next(e for e in read_index(stream, path.stat().st_size, filename_key(exe))
                     if e["path"].lower() == "sprite/interface/base.img")
        stream.seek(entry["offset"])
        img = stream.read(entry["bytes"])
    img_hash = hashlib.sha256(img).hexdigest()
    assert img_hash == package["entries"][0]["sha256"]
    image = parse_img(img)
    cursor = OriginalGameCursor()
    modes = {}
    used = defaultdict(list)
    for kind in range(35):
        observed = {}
        for name, left, right in (("idle", False, False), ("left", True, False),
                                  ("right", False, True), ("both", True, True)):
            cursor.mouse_transition(left)
            cursor.mouse_transition(right, right=True)
            step = 180 if kind == 18 else 100
            frames = [cursor.render_control(kind, t)[0][-1] for t in range(0, 900 if kind == 18 else 1000, step)]
            observed[name] = frames
        assert observed["right"] == observed["idle"] and observed["both"] == observed["left"]
        modes[kind] = dict(step_ms=step, idle=observed["idle"], left=observed["left"])
        for index in set(observed["idle"] + observed["left"]):
            used[index].append(kind)
    for first, count in ((120, 4), (124, 4), (216, 4), (220, 3)):
        for index in range(first, first + count):
            used[index].append("0-hover")
    assert max(used) < len(image["frames"])
    frames = [dict(index=i, pixels=resolve(image, i)[0], cursor=used.get(i, []))
              for i in range(len(image["frames"]))]
    data = dict(exe_sha256=digest, img_sha256=img_hash,
                scope="E8 与 REA 交叉核对。压参分组只取线性前驱。字段偏移为候选。21、22 为强制输入，非业务可达性证明。类型 0 的悬停由独立用例核对。右键单按同空闲，双按同左键。附加图不计入 Base。",
                base_image_calls=images["3"], dynamic_index={k:v for k,v in images.items() if not k.isdigit()},
                setter_linear_arg=group(0x94E0D0),
                calls={hex(k):list(map(hex,v)) for k,v in calls.items() if k != 0xBB1B10},
                fields={hex(k):field_sites(k) for k in (0x199C, 0x19A0)},
                input_operand_addresses={hex(k):list(map(hex, literals(k))) for k in
                                         (0x12907CC, 0x12907D0, 0x12907D8, 0x12907DA)},
                modes=modes, frames=frames)
    (EVIDENCE / "cursor-dispatch.json").write_text(
        json.dumps(data, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(len(frames), len(used), len(images["3"]), len(calls[0x94E0D0]), data["dynamic_index"])


if __name__ == "__main__":
    main()
