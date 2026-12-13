"""只读导出固定版本 EXE 的指令和原始字节，供 ANI 格式证据复核。"""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
from pathlib import Path

from capstone import Cs, CS_ARCH_X86, CS_MODE_32

ROOT = Path(__file__).resolve().parents[1]


def load_pe(path: Path):
    """读取 PE32 节表并提供虚拟地址至文件偏移的映射。"""
    data = path.read_bytes()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    assert data[:2] == b"MZ" and data[pe:pe + 4] == b"PE\0\0"
    optional = pe + 24
    assert struct.unpack_from("<H", data, optional)[0] == 0x10B
    base = struct.unpack_from("<I", data, optional + 28)[0]
    table = optional + struct.unpack_from("<H", data, pe + 20)[0]
    sections = [struct.unpack_from("<8s4I", data, table + i * 40)
                for i in range(struct.unpack_from("<H", data, pe + 6)[0])]

    def offset(va: int) -> int:
        """将映像中的虚拟地址映射到有原始数据的文件节。"""
        for _, _, rva, size, raw in sections:
            if base + rva <= va < base + rva + size:
                return raw + va - base - rva
        raise ValueError(f"VA outside raw sections: {va:#x}")

    return data, base, sections, offset


def export(path: Path, ranges: list[tuple[int, int]], output: Path, ani_tables: bool = False):
    """导出指定地址范围的反汇编和 SHA-256，不执行来源程序。"""
    raw, base, _, offset = load_pe(path)
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.skipdata = True
    records = []
    for start, end in ranges:
        chunk = raw[offset(start):offset(end - 1) + 1]
        records.append(dict(start=f"0x{start:08X}", end=f"0x{end:08X}",
                            sha256=hashlib.sha256(chunk).hexdigest(),
                            instructions=[dict(va=f"0x{a:08X}", size=n, mnemonic=m, operands=o)
                                          for a, n, m, o in engine.disasm_lite(chunk, start)]))
    document = dict(exe_sha256=hashlib.sha256(raw).hexdigest(), image_base=f"0x{base:08X}",
                    scope="static disassembly only; no runtime or renderer validation", ranges=records)
    if ani_tables:
        tables = {}
        for name, selector, branches, first, count in (("global", 0xADC198, 0xADC184, 0, 19),
                                                       ("frame", 0xADC1EC, 0xADC1AC, 1, 27)):
            cases = []
            for code in range(first, first + count):
                index = raw[offset(selector + code - first)]
                target = struct.unpack_from("<I", raw, offset(branches + index * 4))[0]
                cases.append(dict(code=code, handler=f"0x{target:08X}"))
            tables[name] = dict(selector_va=f"0x{selector:08X}", branch_table_va=f"0x{branches:08X}", cases=cases)
        names = []
        for address in (0xE9115C, 0xEC2E7C, 0xEC2E8C, 0xEC2EA4, 0xEC2EC0, 0xEC2ED8, 0xEC2EEC,
                        0xEC2F08, 0xEC2F24, 0xEC2F40, 0xEC2F5C, 0xEC2F6C, 0xEC2F90, 0xEC2FB0,
                        0xEC2FC0, 0xEC2FE0, 0xEC2FFC, 0xEC3014, 0xEC302C, 0xEC303C, 0xEC3050,
                        0xEC2AB8, 0xEC2E1C, 0xE97EAC, 0xEC2DC8, 0xEC2D9C, 0xEC2D78, 0xEC2D54,
                        0xD20834, 0xEC1FEC, 0xEC1FD4, 0xEC1FC8, 0xEC1FC0, 0xEC1FA8, 0xEC2D38,
                        0xEC2D28, 0xD46444, 0xEC2D10, 0xEC2D00, 0xEC2CEC, 0xEC2CE4):
            start = end = offset(address)
            while raw[end:end + 2] != b"\0\0":
                end += 2
                if end + 2 > len(raw):
                    raise ValueError("unterminated EXE UTF-16 string")
            names.append(dict(va=f"0x{address:08X}", value=raw[start:end].decode("utf-16le")))
        # 文本表没有选择表。用初始化指令实际压入的字符串和写入的编号配对。
        strings = {int(entry["va"], 16): entry["value"] for entry in names}
        cases = []
        tag = None
        for va, _, mnemonic, operands in engine.disasm_lite(raw[offset(0xADC2B4):offset(0xADCA08)], 0xADC2B4):
            if mnemonic == "push" and operands.startswith("0x") and int(operands, 16) in strings:
                tag = strings[int(operands, 16)]
            if mnemonic == "mov" and operands.startswith("dword ptr [eax], "):
                operand = operands.split(", ")[1]
                # ADC258 和 ADC25A 分别初始化 EBX 和 EDI。
                code = {"ebx": 0, "edi": 7}[operand] if operand in ("ebx", "edi") else int(operand, 0)
                if not tag or code != len(cases):
                    raise ValueError(f"unexpected ANI text registration at {va:#x}")
                target = struct.unpack_from("<I", raw, offset(0xADDA64 + code * 4))[0]
                cases.append(dict(code=code, tag=tag, assignment=f"0x{va:08X}", handler=f"0x{target:08X}"))
                tag = None
        document.update(switch_tables=tables, unicode_strings=names,
                        text_switch_table=dict(branch_table_va="0x00ADDA64", cases=cases))
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    output.with_suffix(".txt").write_text("\n".join(
        f"{line['va']} {line['mnemonic']:8} {line['operands']}"
        for block in records for line in block["instructions"]) + "\n", encoding="utf-8")


def main():
    """处理地址区间参数并生成可复核的静态证据文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "raw-exe/DNF.exe")
    parser.add_argument("--range", action="append", required=True, help="hex-start:hex-end (exclusive)")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ani-tables", action="store_true", help="Export baseline ANI switch tables and tag strings")
    args = parser.parse_args()
    export(args.exe, [tuple(int(v, 0) for v in r.split(":")) for r in args.range], args.output, args.ani_tables)


if __name__ == "__main__":
    main()
