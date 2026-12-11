"""受限解释固定 EXE 的编号 1 分支，仅替代 GPU 调用，不启动客户端或执行本机机器码。"""
from __future__ import annotations

import argparse
import functools
import hashlib
import json
import struct
from pathlib import Path

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from capstone.x86 import X86_OP_IMM, X86_OP_MEM, X86_OP_REG
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH

OBJ, VTABLE, INPUT, CURSOR = 0x2000000, 0x2010000, 0x2020000, 0x2030000
STACK, GPU, STOP = 0x2040000, 0x2060000, 0x2070000


@functools.lru_cache(maxsize=1)
def baseline():
    """固定 EXE 字节版本，解释器始终读取原始指令而不是手抄的公式。"""
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError("EXE hash differs from researched baseline")
    return raw, offset


class Machine:
    """只支持本次分支所用整数指令，所有写入仅发生在 Python 字节缓冲区。"""

    def __init__(self, texture: int, flags: int, width: int, height: int):
        """建立独立对象、堆栈、输入、虚函数表与带行间隔的模拟纹理。"""
        self.raw, self.offset = baseline()
        self.engine = Cs(CS_ARCH_X86, CS_MODE_32)
        self.engine.detail = True
        self.regs = dict.fromkeys(("eax", "ebx", "ecx", "edx", "esi", "edi", "esp", "ebp"), 0)
        self.flags = dict(zf=False, cf=False, sf=False, of=False)
        self.blocks = {}
        self.texture, self.width, self.height = texture, width, height
        self.pitch = ((width * (texture // 8) + 7) // 8) * 8
        self.calls, self.set_pixels, self.allocations, self.frees = [], [], [], []
        self.executed = []
        for address, size in ((OBJ, 0x100), (VTABLE, 0x200), (INPUT, 0x1000), (CURSOR, 0x100),
                              (STACK, 0x10000), (GPU, max(64, self.pitch * height)), (0x116B000, 0x1000)):
            self.blocks[address] = bytearray(size)
        self.blocks[GPU][:] = b"\xa5" * len(self.blocks[GPU])
        self.write(OBJ, 4, VTABLE)
        for slot in (0x0C, 0x20, 0x64, 0x68):
            self.write(VTABLE + slot, 4, STOP + slot)
        self.write(OBJ + 0x10, 4, self.pitch)
        self.write(OBJ + 0x14, 4, GPU)
        self.write(OBJ + 0x18, 2, 1)
        self.write(OBJ + 0x1A, 2, 2)
        self.write(OBJ + 0x1C, 2, width)
        self.write(OBJ + 0x1E, 2, height)
        self.write(OBJ + 0x24, 2, width)
        self.write(OBJ + 0x26, 2, height)
        self.write(OBJ + 0x30, 4, flags)

    def bytes_at(self, address: int, size: int) -> bytes:
        """仅从已映射缓冲区或固定 PE 数据读取，不访问进程地址空间。"""
        for start, data in self.blocks.items():
            if start <= address and address + size <= start + len(data):
                return bytes(data[address - start:address - start + size])
        at = self.offset(address)
        if at + size > len(self.raw):
            raise ValueError("trace read exceeds PE")
        return self.raw[at:at + size]

    def read(self, address: int, size: int) -> int:
        """读取有界小端整数。"""
        return int.from_bytes(self.bytes_at(address, size), "little")

    def write_bytes(self, address: int, value: bytes):
        """禁止写入 PE 或任何未映射区域，防止宽松内存规则掩盖指令错误。"""
        for start, data in self.blocks.items():
            if start <= address and address + len(value) <= start + len(data):
                data[address - start:address - start + len(value)] = value
                return
        raise ValueError(f"trace write outside sandbox: {address:#x}, {len(value)}")

    def write(self, address: int, size: int, value: int):
        """按操作数宽度截断后写入小端整数。"""
        self.write_bytes(address, (value & ((1 << (size * 8)) - 1)).to_bytes(size, "little"))

    def register(self, name: str, value=None):
        """解释 x86 子寄存器的低位和高字节，写入时保留其他位。"""
        if name in self.regs:
            parent, bits, shift = name, 32, 0
        elif name in ("ax", "bx", "cx", "dx", "si", "di", "sp", "bp"):
            parent, bits, shift = "e" + name, 16, 0
        elif name in ("al", "bl", "cl", "dl", "ah", "bh", "ch", "dh"):
            parent, bits, shift = "e" + name[0] + "x", 8, 8 if name[1] == "h" else 0
        else:
            raise ValueError(f"unsupported register {name}")
        mask = (1 << bits) - 1
        if value is None:
            return (self.regs[parent] >> shift) & mask
        self.regs[parent] = ((self.regs[parent] & ~(mask << shift)) | ((value & mask) << shift)) & 0xFFFFFFFF

    def address(self, ins, operand) -> int:
        """计算普通寻址地址，不允许段寄存器或越界隐式访问。"""
        mem = operand.mem
        if mem.segment:
            raise ValueError("segment overrides are outside the trace scope")
        base = self.register(ins.reg_name(mem.base)) if mem.base else 0
        index = self.register(ins.reg_name(mem.index)) if mem.index else 0
        return (base + index * mem.scale + mem.disp) & 0xFFFFFFFF

    def operand(self, ins, op, value=None):
        """读写 Capstone 解码的寄存器或内存操作数。"""
        if op.type == X86_OP_REG:
            return self.register(ins.reg_name(op.reg), value)
        if op.type == X86_OP_IMM and value is None:
            return op.imm
        if op.type == X86_OP_MEM:
            address = self.address(ins, op)
            return self.read(address, op.size) if value is None else self.write(address, op.size, value)
        raise ValueError("unsupported operand")

    def arithmetic_flags(self, left, right, result, bits, subtraction=False):
        """设置本次条件跳转需要的零、进位、符号和溢出标志。"""
        mask, sign = (1 << bits) - 1, 1 << (bits - 1)
        value = result & mask
        overflow = ((left ^ right) & (left ^ value) & sign) if subtraction else (~(left ^ right) & (left ^ value) & sign)
        self.flags.update(zf=value == 0, sf=bool(value & sign), cf=left < right if subtraction else result > mask, of=bool(overflow))

    def hook(self, address: int, pc: int):
        """替代 GPU、临时行缓冲分配及日志调用，边界之外的调用一律拒绝。"""
        esp = self.regs["esp"]
        self.calls.append(address)
        if pc == 0xB9E7E6:
            return
        if address == STOP + 0x0C:
            assert (self.read(esp, 4), self.read(esp + 4, 4)) == (self.width, self.height)
            self.regs["eax"] = 0
            self.regs["esp"] += 8
        elif address in (STOP + 0x64, STOP + 0x68):
            self.regs["eax"] = 0
        elif address == STOP + 0x20:
            self.set_pixels.append([self.read(esp + i * 4, 4) for i in range(3)])
            self.regs["esp"] += 12
        elif address == 0xC487F8:
            size = self.read(esp, 4)
            if not 0 < size <= 65536:
                raise ValueError("trace allocation outside bounded row buffer")
            location = 0x2200000 + len(self.allocations) * 0x10000
            self.blocks[location] = bytearray(size)
            self.allocations.append((location, size))
            self.regs["eax"] = location
        elif address == 0xC5BC1F:
            self.frees.append(self.read(esp, 4))
        else:
            raise ValueError(f"unhandled EXE call {address:#x} at {pc:#x}")

    def run(self, start: int, args: list[int]) -> int:
        """解释真实 EXE 字节，遇到未列明指令、越界或步数上限立即失败。"""
        self.regs.update(ecx=OBJ, esp=STACK + 0xF000)
        for index, value in enumerate([STOP, *args]):
            self.write(self.regs["esp"] + index * 4, 4, value)
        pc = start
        for _ in range(20000):
            if pc == STOP:
                return self.regs["eax"]
            ins = next(self.engine.disasm(self.bytes_at(pc, 15), pc, count=1))
            self.executed.append(pc)
            op, operands, following = ins.mnemonic, ins.operands, pc + ins.size
            values = [self.operand(ins, o) for o in operands] if op not in ("lea", "rep movsd", "rep movsb", "nop") else []
            if op in ("mov", "movzx"):
                self.operand(ins, operands[0], values[1])
            elif op == "lea":
                self.operand(ins, operands[0], self.address(ins, operands[1]))
            elif op == "push":
                self.regs["esp"] -= 4
                self.write(self.regs["esp"], 4, values[0])
            elif op == "pop":
                value = self.read(self.regs["esp"], 4)
                self.regs["esp"] += 4
                self.operand(ins, operands[0], value)
            elif op in ("add", "sub", "cmp", "inc", "and", "or", "xor", "test", "shr", "shl", "imul"):
                left = values[0]
                right = 1 if op == "inc" else values[1]
                bits = operands[0].size * 8
                if op in ("add", "inc"): value = left + right
                elif op in ("sub", "cmp"): value = left - right
                elif op in ("and", "test"): value = left & right
                elif op == "or": value = left | right
                elif op == "xor": value = left ^ right
                elif op == "shr": value = left >> (right & 31)
                elif op == "shl": value = left << (right & 31)
                else: value = left * right
                old_cf = self.flags["cf"]
                self.arithmetic_flags(left, right, value, bits, op in ("sub", "cmp"))
                if op in ("and", "or", "xor", "test"):
                    self.flags.update(cf=False, of=False)
                if op == "inc": self.flags["cf"] = old_cf
                if op not in ("cmp", "test"): self.operand(ins, operands[0], value)
            elif op == "sete":
                self.operand(ins, operands[0], int(self.flags["zf"]))
            elif op in ("jmp", "je", "jne", "jb", "jbe", "jl"):
                f = self.flags
                condition = {"jmp": True, "je": f["zf"], "jne": not f["zf"], "jb": f["cf"],
                             "jbe": f["cf"] or f["zf"], "jl": f["sf"] != f["of"]}[op]
                if condition: following = values[0]
            elif op in ("rep movsd", "rep movsb"):
                length = self.regs["ecx"] * (4 if op.endswith("movsd") else 1)
                if length > 65536: raise ValueError("trace copy exceeds limit")
                self.write_bytes(self.regs["edi"], self.bytes_at(self.regs["esi"], length))
                self.regs["esi"] += length
                self.regs["edi"] += length
                self.regs["ecx"] = 0
            elif op == "call":
                self.hook(values[0], pc)
            elif op == "ret":
                following = self.read(self.regs["esp"], 4)
                self.regs["esp"] += 4 + (values[0] if values else 0)
            elif op != "nop":
                raise ValueError(f"unsupported trace instruction {pc:#x}: {op}")
            pc = following
        raise ValueError("EXE trace exceeded step limit")


def trace_cases() -> dict:
    """检查两种纹理类的六组标志状态，记录原指令得到的游标和坐标。"""
    if not __debug__:
        raise RuntimeError("instruction trace assertions require Python without -O")
    cases = []
    width, height, declared = 3, 2, 0xDEADBEEF
    for texture in (16, 32):
        for flags in (0, 8, 16):
            meta = Machine(texture, flags, width, height)
            meta.write_bytes(INPUT, struct.pack("<4I", 1, width, height, declared))
            returned = meta.run(0xB9A310 if texture == 16 else 0xB9E7A0, [INPUT, CURSOR])
            consumed = meta.read(CURSOR, 4)
            case = dict(texture=texture, flags=flags, metadata_return=returned, metadata_consumed=consumed,
                        saved_declared=meta.read(OBJ + 0x38, 4), metadata_instructions=meta.executed)
            if texture == 32 and flags == 0:
                assert (returned, consumed) == (4, 4)
                case["metadata_diagnostic"] = True
            else:
                stride = 4 if texture == 16 and flags == 16 else 2
                prefix = b"" if stride == 4 else struct.pack("<II", 0x1234FFFD, 4)
                pixels = bytes(range(width * height * stride))
                assert returned == 16 + len(prefix) + len(pixels) and consumed == 16
                assert meta.read(OBJ + 0x38, 4) == declared
                machine = Machine(texture, flags, width, height)
                machine.write_bytes(INPUT, prefix + pixels)
                machine.write(CURSOR, 4, INPUT)
                result = machine.run(0xB9A500 if texture == 16 else 0xB9DB50, [CURSOR])
                advanced = machine.read(CURSOR, 4) - INPUT
                x, y = struct.unpack("<hh", machine.bytes_at(OBJ + 0x20, 4))
                assert (result, advanced, x, y) == (1, len(prefix) + len(pixels), -3 if prefix else 0, 4 if prefix else 0)
                if texture == 16 and flags != 16:
                    for row in range(height):
                        assert machine.bytes_at(GPU + row * machine.pitch, width * 2) == pixels[row * width * 2:(row + 1) * width * 2]
                        assert machine.bytes_at(GPU + row * machine.pitch + width * 2, machine.pitch - width * 2) == b"\xa5" * (machine.pitch - width * 2)
                else:
                    assert len(machine.set_pixels) == width * height
                    assert [item[:2] for item in machine.set_pixels] == [[x, y] for y in range(height) for x in range(width)]
                    if stride == 4: assert [item[2] for item in machine.set_pixels] == list(struct.unpack("<6I", pixels))
                assert [address for address, _ in machine.allocations] == machine.frees
                case.update(payload_consumed=advanced, coordinate_prefix_bytes=len(prefix), stride=stride, trim=[x, y],
                            pitch=machine.pitch, pixel_set_calls=machine.set_pixels, allocations=machine.allocations,
                            payload_instructions=machine.executed)
            cases.append(case)
    return dict(exe_sha256=EXE_HASH, scope="Restricted integer instruction interpretation; GPU allocation/lock/setter, allocator and logger are hooks. No client execution or GPU equivalence claim.", cases=cases)


def main() -> int:
    """保存可重复的受限解释结果，并在任一指令或边界断言失败时返回非零。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/img-compression-1-trace.json")
    args = parser.parse_args()
    report = trace_cases()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Traced {len(report['cases'])} fixed EXE input states; all cursor, coordinate and row checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
