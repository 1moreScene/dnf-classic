"""从固定 Citris EXE 的 RTTI 复核业务窗口及公共界面类，不执行来源程序。"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
from collections import defaultdict
from pathlib import Path

from capstone import Cs, CS_ARCH_X86, CS_MODE_32

from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH


def inventory(exe: Path) -> dict:
    """校验完整对象定位器、继承描述符及虚表，区分类存在性和游戏内可达性。"""
    raw, base, sections, offset = load_pe(exe)
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError("EXE version mismatch")

    def address(position: int) -> int:
        """将文件偏移映射至实际有原始正文的节。"""
        for _, _, rva, size, start in sections:
            if start <= position < start + size:
                return base + rva + position - start
        raise ValueError("file offset outside PE sections")

    def integers(va: int, count: int) -> tuple:
        """读取固定版本的三十二位地址字段。"""
        return struct.unpack_from("<" + str(count) + "I", raw, offset(va))

    descriptors = {}
    for match in re.finditer(rb"\.\?A[UV][^\0]{1,220}@@\0", raw):
        descriptors[address(match.start()) - 8] = match.group()[:-1].decode("ascii")
    pointers = defaultdict(list)
    # RTTI 和虚表位于非代码节；四字节对齐来自本 EXE 的 PE32 ABI。
    for name, _, rva, size, start in sections:
        if name.startswith(b".text"):
            continue
        for index, (value,) in enumerate(struct.iter_unpack("<I", raw[start:start + size - size % 4])):
            if base <= value < base + len(raw) * 2:
                pointers[value].append(base + rva + index * 4)
    classes = []
    for descriptor, name in descriptors.items():
        for reference in pointers.get(descriptor, []):
            try:
                locator = reference - 12
                signature, displacement, constructor_displacement, kind, hierarchy = integers(locator, 5)
                if signature or displacement > 65535 or constructor_displacement > 65535 or kind != descriptor:
                    continue
                hs, attributes, count, array = integers(hierarchy, 4)
                if hs or not 1 <= count <= 256:
                    continue
                bases = []
                for record in integers(array, count):
                    base_descriptor = integers(record, 1)[0]
                    bases.append(descriptors[base_descriptor])
                tables = []
                for pointer in pointers.get(locator, []):
                    table = pointer + 4
                    methods = []
                    for index in range(256):
                        target = integers(table + index * 4, 1)[0]
                        if not 0x401000 <= target < 0xD00000:
                            break
                        methods.append({"offset": index * 4, "target": f"0x{target:08X}"})
                    if methods:
                        tables.append({"vtable": f"0x{table:08X}", "methods": methods})
                if tables:
                    classes.append(dict(name=name, type_descriptor=f"0x{descriptor:08X}",
                                        complete_object_locator=f"0x{locator:08X}",
                                        displacement=displacement, class_hierarchy=f"0x{hierarchy:08X}",
                                        attributes=attributes, bases=bases, tables=tables))
            except (ValueError, KeyError, struct.error):
                continue
    selected = [row for row in classes if any(name in row["bases"] for name in (
        ".?AVIRDWindow@@", ".?AVCNRDBaseInterface@@", ".?AVCNRDInterfaceManager@@",
        ".?AVIRDPopupWindow@@", ".?AVCNWindow@nengine@@", ".?AVCNFrame@nengine@@",
        ".?AVCNMenu@nengine@@", ".?AVCNRDUIAutomationSystem@@"))
        or re.search(r"(Window|Interface|Menu|Frame).*@@$", row["name"])]
    named_candidates = sorted(name for name in descriptors.values()
                              if re.search(r"(Window|Interface|Menu|Frame).*@@$", name))
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    tables = {int(table["vtable"], 16): row["name"] for row in classes for table in row["tables"]}

    def constructor_type(target: int) -> dict:
        """仅用构造函数入口内的虚表赋值关联类型，不按相邻函数或资源名猜测。"""
        assignments = []
        for va, size, mnemonic, operands in engine.disasm_lite(raw[offset(target):offset(target) + 768], target):
            if mnemonic == "mov" and operands.startswith("dword ptr ["):
                literal = operands.rsplit(", ", 1)[-1]
                if literal.startswith("0x") and int(literal, 16) in tables:
                    assignments.append(dict(va=f"0x{va:08X}", vtable=literal, name=tables[int(literal, 16)]))
            if mnemonic.startswith("ret"):
                break
        return dict(constructor=f"0x{target:08X}", vtable_assignments=assignments)

    popups = []
    for kind in range(191):
        branch = integers(0x9946D8 + kind * 4, 1)[0]
        calls = []
        allocation = None
        instructions = list(engine.disasm_lite(raw[offset(branch):offset(branch) + 160], branch))
        for index, (va, size, mnemonic, operands) in enumerate(instructions):
            if mnemonic == "call" and operands.startswith("0x"):
                target = int(operands, 16)
                if target == 0x401E80 and index:
                    previous = instructions[index - 1]
                    if previous[2] == "push":
                        allocation = int(previous[3], 0)
                else:
                    calls.append(dict(call_va=f"0x{va:08X}", **constructor_type(target)))
            if mnemonic.startswith("ret"):
                break
        popups.append(dict(id=kind, branch=f"0x{branch:08X}",
                           capacity=integers(0xEAF280 + kind * 4, 1)[0],
                           allocation_bytes=allocation, calls=calls))
    resident = {}
    resident_names = {row['name'] for row in classes if '.?AVIRDWindow@@' in row['bases']}
    latest = None
    for va, size, mnemonic, operands in engine.disasm_lite(raw[offset(0x9555B0):offset(0x956CEE)], 0x9555B0):
        if mnemonic == "call" and operands.startswith("0x"):
            target = int(operands, 16)
            if target != 0x401E80:
                candidate = constructor_type(target)
                if any(item['name'] in resident_names for item in candidate["vtable_assignments"]):
                    latest = candidate
        if mnemonic == "mov" and operands.startswith("dword ptr ["):
            literal = operands.rsplit(", ", 1)[-1]
            if literal.startswith("0x") and tables.get(int(literal, 16)) in resident_names:
                latest = dict(vtable_assignments=[dict(va=f"0x{va:08X}", vtable=literal, name=tables[int(literal, 16)])])
            match = re.fullmatch(r"dword ptr \[esi(?: \+ (0x[0-9a-f]+))?\], (eax|ebx|edi)", operands)
            if match and match[1]:
                field = int(match[1], 16)
                if 0x70 <= field < 0xD0:
                    resident[(field - 0x70) // 4] = dict(id=(field - 0x70) // 4,
                        store_va=f"0x{va:08X}", field=f"0x{field:X}",
                        type_evidence=latest if match[2] != "ebx" else None)
    return dict(exe_sha256=EXE_HASH, image_base=f"0x{base:08X}",
                scope="Validated RTTI inventory of window, popup, interface, frame and menu families plus name-based candidates in this fixed binary; not runtime reachability or complete behavior",
                type_descriptors=len(descriptors), validated_rtti_records=len(classes),
                named_candidates=named_candidates,
                resident_window_slots=[resident.get(index, dict(id=index, type_evidence=None)) for index in range(24)],
                popup_factory=dict(entry="0x00991E10", switch_table="0x009946D8",
                                   capacity_table="0x00EAF280", types=popups),
                classes=sorted(selected, key=lambda row: (row["name"], row["displacement"])))


def main() -> None:
    """生成确定性清单或核对既有证据；不修改 EXE、PVF 或来源素材。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    output = ROOT / "docs/resources/evidence/game-window-rtti.json"
    document = inventory(ROOT / "raw-exe/DNF.exe")
    body = json.dumps(document, ensure_ascii=False, indent=2) + "\n"
    if args.check:
        if output.read_text(encoding="utf-8") != body:
            raise ValueError("game window RTTI evidence differs")
    else:
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(body, encoding="utf-8")
    print(json.dumps(dict(classes=len(document["classes"]), checked=args.check)))


if __name__ == "__main__":
    main()
