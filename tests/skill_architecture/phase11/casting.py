"""只读复核 Citris-60 施法、卫星射线退出和正义审判引导的原版指令。"""
import hashlib
from pathlib import Path
import sys

import capstone

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


def instructions():
    """核对同版字段、虚函数、状态跳表和直接调用，拒收规则由项目回归单独检查。"""
    game = OriginalPhysics()
    print('Citris-60', hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    priest = game.read_i(0x77952C + (10 - 5) * 4)
    assert priest == 0x775568
    ranges = [
        ('施法阶段、类型与编号', 0x4E8AED, 0x4E8B40),
        ('卫星射线退出', 0x70C423, 0x70C458),
        ('卫星射线中断', 0x70C5CA, 0x70C5E0),
        ('卫星射线出手', 0x7191D4, 0x7191F4),
        ('圣职者公共入口', 0x774D12, 0x774D2A),
        ('圣职者施法分派', priest, 0x775590),
        ('正义审判跳跃许可', 0x75CBA1, 0x75CC09),
        ('正义审判结束条件', 0x76AD3F, 0x76AD9E),
    ]
    code = {}
    for label, start, end in ranges:
        print(label)
        for i in md.disasm(bytes(game.cpu.mem_read(start, end - start)), start):
            code[i.address] = f'{i.mnemonic} {i.op_str}'
            print(f'{i.address:08X} {code[i.address]}')
    for address, expected in [
        (0x4E8AED, '0x2cf0'), (0x4E8B08, 'call 0x404540'), (0x4E8B16, 'jne 0x4e8dd1'),
        (0x4E8B22, '0x2cf8'), (0x4E8B31, '0x2cfc'), (0x4E8B3B, 'call 0x404540'),
        (0x70C423, 'cmp eax, 0x36'), (0x70C441, '0x108'), (0x70C447, ', 0xa'),
        (0x70C44B, 'je 0x70ce6d'), (0x70C453, 'jmp 0x70c5ca'),
        (0x70C5CA, 'call 0x402180'), (0x70C5D1, 'jne 0x70ce6d'),
        (0x70C5DB, 'call 0x4e47e0'), (0x7191D4, 'call 0x4e48a0'),
        (0x774D12, 'call 0x4d16d0'), (0x774D23, '0x77952c'),
        (0x775568, '0x2cf8'), (0x775578, '0x2cfc'), (0x775588, '0x6a0'),
        (0x75CBB8, 'cmp eax, 0x51'), (0x75CBBD, '0x2cf0'), (0x75CBC8, 'cmp eax, ebx'),
        (0x75CBCC, 'jmp 0x75cc03'), (0x75CC03, '0x2330'),
        (0x76AD41, '0x2308'), (0x76AD4F, 'jne 0x76ad8f'),
        (0x76AD51, '0x3804'), (0x76AD59, 'je 0x76ad7d'),
        (0x76AD63, 'cmp eax, 4'), (0x76AD66, 'je 0x76ad8f'),
        (0x76AD76, 'cmp eax, 5'), (0x76AD79, 'jne 0x76ad9e'),
        (0x76AD83, 'call 0xbc3b90'), (0x76AD88, 'cmp eax, 0x3e8'),
        (0x76AD8D, 'jl 0x76ad9e'), (0x76AD98, '0x2a0'),
    ]:
        assert expected in code[address], f'{address:X} {code[address]}'


if __name__ == '__main__':
    instructions()
