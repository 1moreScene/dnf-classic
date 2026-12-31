"""复核 60 版末日风暴、念气波的物件回调、目标查找和状态选择。"""
import hashlib
from pathlib import Path
import sys

import capstone
from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESP

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


def callbacks(machine):
    """按本版虚表核对两个类型的碰撞、收状态、创建及技能效果入口。"""
    for table, slots in [
        (0xD673D4, {0x268: 0x657BC0, 0x2B0: 0x658A90, 0x374: 0x658B20}),
        (0xD5D154, {0x268: 0x64EA40, 0x238: 0x64E390, 0x374: 0x64E5F0}),
    ]:
        for slot, expected in slots.items():
            actual = machine.read_i(table + slot)
            print(f'{table:X} +{slot:X} -> {actual:X}')
            assert actual == expected


def consumers(machine):
    """核对发起方、身份查找、受体字段宽度和共用入口。坐标求值与状态写入单独记录。"""
    decoder = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    calls = {
        0x657C1B: 0x4A8E70, 0x657CFC: 0x5C37C0,
        0x945D66: 0x51CC50, 0x658AF5: 0x51CC50, 0x658B9F: 0x51CC50,
        0x658B0A: 0x6588A0, 0x658BB4: 0x6588A0,
        0x64EA8B: 0x4A8E70, 0x64EAB3: 0x4FF050, 0x64EAC9: 0x4FF080,
        0x64EADF: 0x4FF0B0, 0x64E3AA: 0x4AA9E0,
    }
    fields = {0x658AB5: 2, 0x658AC0: 2, 0x658AD3: 1}
    decoder.detail = True
    for at in (
        0x657BCB, 0x657C1B, 0x657C2D, 0x657CF8, 0x657CFC, 0x945D66, 0x945D8B,
        0x658A96, 0x658A9B, 0x658AB5, 0x658AC0, 0x658AD3, 0x658AF5, 0x658B0A, 0x658B9F, 0x658BB4,
        0x64EA63, 0x64EA69, 0x64EA8B, 0x64EAB3, 0x64EAC9, 0x64EADF, 0x64EAFC, 0x64EB00, 0x64EB2B,
        0x64E3AA, 0x4AAB28, 0x4AAB52, 0x64E45D, 0x64E46B,
    ):
        op = next(decoder.disasm(bytes(machine.cpu.mem_read(at, 15)), at))
        print(f'{at:08X} {op.mnemonic} {op.op_str}')
        if at in calls:
            assert op.mnemonic == 'call' and op.op_str == hex(calls[at])
        if at in fields:
            assert op.mnemonic == 'mov' and op.operands[1].size == fields[at]


def energy_states(machine):
    """从基础状态写入之后开始，仅执行技能选择分支，停止在实际动作处理之前。"""
    for state, expected in [(0, 0x64E4BE), (2, 0x64E49C), (3, 0x64E432), (4, 0x64E3C4)]:
        machine.cpu.reg_write(UC_X86_REG_EDI, state)
        machine.cpu.reg_write(UC_X86_REG_ESP, machine.obj + 0x8000)
        machine.cpu.emu_start(0x64E3AF, expected, count=7)
        assert machine.cpu.reg_read(UC_X86_REG_EIP) == expected
        print('念气波分支', state, hex(expected))


if __name__ == '__main__':
    game = OriginalPhysics()
    print('raw-exe/DNF.exe', hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
    callbacks(game)
    consumers(game)
    energy_states(game)
