"""从固定 EXE 导出 NPK、IMG 读取链的地址、指令、常量和虚函数表证据。"""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
import tempfile
from pathlib import Path

from exe_disasm import ROOT, export, load_pe
from npk_img_probe import EXE_HASH, filename_key

# 区间用于复核指定逻辑，不把每个区间的结尾误称为完整函数边界。
RANGES = [
    (0xB81BB0, 0xB81D70, "NPK header, directory and filename XOR"),
    (0xB81D70, 0xB81F80, "NPK directory enumeration"),
    (0xB82430, 0xB82550, "NPK virtual path lookup and absolute seek"),
    (0xB82C20, 0xB82F90, "common resource open, packed and loose sources"),
    (0xB83190, 0xB83340, "NPK hash lookup"),
    (0xB83A30, 0xB83DA3, "NPK insertion and duplicate replacement"),
    (0xBC7BC0, 0xBC7C70, "wide character lowercase helper"),
    (0xBAC3F0, 0xBAC790, "IMG file open and 32-byte header validation"),
    (0xBAC930, 0xBACB9A, "IMG v2 file index and payload offsets"),
    (0xBAD2B0, 0xBAD7D0, "IMG v2 memory index and links"),
    (0xBADB10, 0xBADE80, "IMG memory header and v1/v2 dispatch"),
    (0xBAAFA0, 0xBAB360, "image factory by color code"),
    (0xBA8BC0, 0xBA8E20, "texture constructors and D3D format constants"),
    (0xB9A120, 0xB9A500, "16-bit texture file and memory metadata"),
    (0xB9A500, 0xB9A920, "shared pixel decompression and row copy"),
    (0xB9E540, 0xB9EA00, "32-bit texture file and memory metadata"),
    (0xB9BD30, 0xB9BD90, "mode 2 dispatch to shared pixel decoder"),
    (0xB99150, 0xB99220, "mode 2 file pixel read entry"),
    (0xBD8460, 0xBD8510, "shared zlib uncompress-shaped helper"),
    (0xB96590, 0xB966E0, "texture lock and unlock"),
    (0xB967B0, 0xB96850, "draw demand load and empty image predicate"),
    (0xB968B0, 0xB96B30, "texture creation and dimensions"),
    (0xBB0130, 0xBB0220, "pack demand load route"),
    (0xBB0220, 0xBB0520, "image demand load and cache route"),
    (0xBAF030, 0xBAF540, "pack payload seek, empty image skip and virtual read"),
    (0xBCBAF0, 0xBCBB90, "public image draw dispatch"),
    (0xB96C50, 0xB96E80, "image draw consumer"),
    (0xB96E80, 0xB97130, "image transformed draw consumer"),
]


def build(exe: Path) -> dict:
    """重建静态证据，强制核对 EXE 哈希后才解释固定虚拟地址。"""
    raw, _, _, offset = load_pe(exe)
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError("EXE hash differs from researched baseline")
    with tempfile.TemporaryDirectory() as folder:
        output = Path(folder) / "instructions.json"
        export(exe, [(a, b) for a, b, _ in RANGES], output)
        result = json.loads(output.read_text(encoding="utf-8"))
    for block, (_, _, description) in zip(result["ranges"], RANGES, strict=True):
        block["purpose"] = description

    def u32(address: int) -> int:
        """从 PE 原始数据读取指定虚拟地址的小端指针或常量。"""
        return struct.unpack_from("<I", raw, offset(address))[0]

    def ascii_string(address: int) -> str:
        """读取有 NUL 结尾的 EXE ASCII 常量。"""
        begin = offset(address)
        return raw[begin:raw.index(0, begin)].decode("ascii")

    key_address = u32(0x107D714)
    key = filename_key(exe)
    result["filename_key"] = dict(pointer_va="0x0107D714", data_va=f"0x{key_address:08X}",
                                  code_units=256, operation="xor encoded byte with low byte of UTF-16 code unit; stop on decoded NUL",
                                  low_bytes_hex=key.hex(), sha256=hashlib.sha256(key).hexdigest())
    result["strings"] = [dict(va=f"0x{a:08X}", value=ascii_string(a))
                         for a in (0xEE3738, 0xEC18AC, 0xEE6DAC, 0xEEC294)]
    slots = (0x0C, 0x64, 0x68, 0x70, 0x74, 0x78, 0x7C, 0x80, 0x84, 0xA0, 0xA4, 0xA8)
    tables = []
    for address in (0xEE62EC, 0xEE63A4, 0xEE645C, 0xEE6514):
        locator = u32(address - 4)
        descriptor = u32(locator + 12)
        tables.append(dict(va=f"0x{address:08X}", complete_object_locator_va=f"0x{locator:08X}",
                           type_descriptor_va=f"0x{descriptor:08X}", rtti_name=ascii_string(descriptor + 8),
                           slots={f"0x{s:02X}": f"0x{u32(address + s):08X}" for s in slots}))
    result["texture_vtables"] = tables
    result["factory_switch"] = dict(selector_va="0x00BAB444", branch_table_va="0x00BAB420", cases=[
        dict(color=code, selector=raw[offset(0xBAB444 + code - 1)],
             handler=f"0x{u32(0xBAB420 + raw[offset(0xBAB444 + code - 1)] * 4):08X}")
        for code in (14, 15, 16)])
    result["normal_frame_ref_sentinel"] = dict(va="0x0107E5F8", value=u32(0x107E5F8))
    result["scope"] = "Fixed local EXE static disassembly only. No original client execution, GPU image comparison or pristine official binary authenticity proof."
    return result


def write(document: dict, output: Path):
    """保存结构化证据及便于人工查看的反汇编，不复制资源正文。"""
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(document, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    lines = []
    for block in document["ranges"]:
        lines.append(f"\n{block['start']}..{block['end']} {block['purpose']} SHA256={block['sha256']}")
        lines.extend(f"{i['va']} {i['mnemonic']:8} {i['operands']}" for i in block["instructions"])
    output.with_suffix(".txt").write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    """导出或只读核对已提交的静态证据，检查模式不更新基准。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "docs/resources/evidence/npk-img-exe.json")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    document = build(ROOT / "raw-exe/DNF.exe")
    if args.check:
        if document != json.loads(args.output.read_text(encoding="utf-8")):
            print("NPK/IMG EXE evidence differs")
            return 1
        print(f"NPK/IMG EXE evidence matches: {len(document['ranges'])} ranges")
    else:
        write(document, args.output)
        print(f"Wrote {len(document['ranges'])} ranges to {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
