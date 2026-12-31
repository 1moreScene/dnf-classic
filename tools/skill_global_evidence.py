"""在本地复核第二轮 153 个 0627 登记入口，导出直接分支及关键字段读写，供人工追查。"""
import argparse
import hashlib
import json
import re
from pathlib import Path

from capstone import CS_ARCH_X86, CS_MODE_32, Cs
from exe_disasm import load_pe
from skill_globals import DOC, ROOT, review, rows

PE = ROOT / "artifacts/squirrel60/0627/0627-static.pe"
ORIGINAL = ROOT / "raw-exe/DNF.exe"
# 只解码本次证据中的确定指令边界，不跨版本套用偏移。
SITES = {
    "0627": {
        0x5A3AB9: "+ 0x12]", 0x5A3AD0: "+ 0x16]",
        0x5A55BC: "- 0x78]", 0x5A55E5: "- 0x56]", 0x5A55E8: "- 0x70], 1",
        0x5A55F6: "push 9", 0x5A5650: "push 0x73",
        0x5DE19B: "call 0x8685d0", 0x5DE1C9: "call 0x57f870", 0x57F895: "call 0x124fb40",
        0x124FB5C: "jge", 0x124FB6F: "setl", 0x5DE1E4: "jg ", 0x5DE20B: "jge",
        0x5B0713: "call 0x86b7b0", 0x86B83E: "jns 0x86b84c", 0x86B842: "+ 0x204]",
        0x113F418: "call 0xd5d240", 0x113F377: "push 0x113f320", 0x113F363: "call 0xd5d240",
        0x12D12CB: "+ 0xf8]", 0x12D1329: "+ 0xfc]", 0x12D135F: "+ 0x100]",
        0x12D1388: "+ 0x10c]", 0x12D13BD: "+ 0x138]", 0x56AEF4: "+ 0x100]",
        0x56AF23: "+ 0x10c]", 0x5ADF1A: "+ 0x100]", 0x5AE1EA: "+ 0x10c]",
        0x5AE21F: "+ 0x10c]", 0x5AE24A: "+ 0x138]", 0x5A5168: "call 0x8a55f0",
        0x5A47C5: "call 0x8a55f0", 0x8A5755: "+ 0x18]", 0x8D91F4: "+ 0x378]",
        0x8D924F: "+ 0x378]",
    },
    "60": {
        0x84FF09: "- 0x5a]", 0x84FF63: "- 0x56]", 0x84FF66: "- 0x6c]",
        0x674BAD: "- 0x6c]", 0x674BDC: "- 0x64], 1", 0x674BF4: "- 0x4a]",
        0x674C01: "push 9", 0x674C4C: "push 0x67", 0x6756A0: "+ 0x22], 0x64",
        0x68CFAB: "call 0x4fb700", 0x68CFEE: "call 0x92ad50", 0x92AD6C: "jge",
        0x92AD7F: "setl", 0x68D004: "+ 0x8f0]", 0x68D02E: "jge",
        0x8A2967: "+ 0x178]", 0x8A29EE: "+ 0x17c]", 0x8A2A14: "call 0x899580",
        0x8A2A23: "+ 0x180]", 0x8A2A2F: "call 0x899610", 0x8A2A3E: "+ 0x188]",
    },
}


def load(path, edition):
    """文件指纹必须与复核记录一致，避免在其他版本误读同一地址。"""
    raw, _, _, offset = load_pe(path)
    sha = hashlib.sha256(raw).hexdigest()
    lines = (DOC / "globals-review.md").read_text().splitlines()
    if not any(sha in line and str(path.relative_to(ROOT)) in line for line in lines):
        raise ValueError(f"{edition} 文件与取证记录不一致 {sha}")
    engine = Cs(CS_ARCH_X86, CS_MODE_32)

    def decode(address):
        """只读单条指令，不能解码时停止并给出地址。"""
        start = offset(address)
        one = next(engine.disasm_lite(raw[start:start + 15], address, count=1), None)
        if one is None:
            raise ValueError(f"{edition} 无法解码 {address:X}")
        _, size, mnemonic, operands = one
        return size, mnemonic, operands

    observations = {}
    for address, expected in SITES[edition].items():
        _, mnemonic, operands = decode(address)
        instruction = f"{mnemonic} {operands}"
        if expected not in instruction:
            raise ValueError(f"{edition} {address:X} 与证据不符 {instruction}")
        observations[f"{address:08X}"] = instruction
    return decode, {"sha256": sha, "instructions": observations}


def entry(decode, start):
    """沿直接条件分支和函数内短跳读取，记录外部尾跳及调用，不把被调函数并进入口。"""
    pending = [start]
    seen = {}
    while pending:
        address = pending.pop()
        while address not in seen:
            if len(seen) >= 8192:
                raise ValueError(f"请检查入口边界 {start:X}")
            size, name, operand = decode(address)
            seen[address] = (name, operand)
            if name.startswith("j") and operand.startswith("0x"):
                target = int(operand, 16)
                if name != "jmp" or start <= target < address + 0x300:
                    pending.append(target)
            if name in ("ret", "jmp", "int3"):
                break
            address += size
    targets = []
    for addr, (name, operand) in sorted(seen.items()):
        if name not in ("call", "jmp") or not operand.startswith("0x"):
            continue
        target = int(operand, 16)
        if name == "jmp" and target in seen:
            continue
        if target not in targets:
            targets.append(target)
    return seen, targets


def main():
    """对照登记表的传入地址与复核表列出的直接目标，按需写出逐条反汇编。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    _, items = rows()
    reviewed = review(items)
    decode, later = load(PE, "0627")
    _, original = load(ORIGINAL, "60")
    report = {"0627": later, "60": original, "entries": {}}
    table = {}
    for line in (DOC / "globals-review.md").read_text().splitlines():
        if line.startswith("| A"):
            key, _, _, va, *_ = (s.strip() for s in line.strip("|").split("|"))
            table[key] = [int(x, 16) for x in re.findall(r"[0-9A-F]+", va)]
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
    for key in reviewed:
        start, *expected = table[key]
        seen, targets = entry(decode, start)
        if targets[:2] != expected:
            raise ValueError(f"{key} 直接目标与核对表不符")
        report["entries"][key] = {"va": f"{start:08X}", "instructions": len(seen),
                                  "direct": [f"{v:08X}" for v in targets]}
        if args.output:
            record = "".join(f"{va:08X} {m} {op}\n" for va, (m, op) in sorted(seen.items()))
            (args.output / f"{key}.txt").write_text(record)
    if args.output:
        (args.output / "evidence.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"已核对两版指纹、{len(reviewed)} 个入口及 {sum(map(len, SITES.values()))} 处指令")


if __name__ == "__main__":
    main()
