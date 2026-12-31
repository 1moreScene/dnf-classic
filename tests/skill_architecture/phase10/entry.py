"""复核同版 Citris-60 角色技能入口，复用仓库的原始映像映射和散列检查。"""
import hashlib
from pathlib import Path
import sys

import capstone

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


def instructions():
    """按原表记录入口地址、字段与使用顺序。只核实既有技能调用，不推定异常输入语义。"""
    game = OriginalPhysics()
    print('Citris-60', hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    for slot, expected in [(0x238, 0x6EC9B0), (0x78C, 0x6D9240)]:
        target = game.read_i(0xDF2044 + slot)
        print('CNFighter', hex(slot), hex(target))
        assert target == expected
    dragon = game.read_i(0x6F87B4 + (60 - 7) * 4)
    print('状态 60 退出', hex(dragon))
    assert dragon == 0x6EDAD0
    for label, start, end in [
        ('投掷状态', 0x4E8AED, 0x4E8CCE),
        ('物品准备', 0x58B66A, 0x58B75A),
        ('受身蹲伏', 0x4E937E, 0x4E940B),
        ('增益准备', 0x4E940B, 0x4E95AE),
        ('增益退出', 0x4E8976, 0x4E89CA),
        ('念气使用', 0x6D9240, 0x6D931E),
        ('蓄念炮', 0x6D9B50, 0x6D9BDE),
        ('前冲追击', 0x7686DE, 0x768765),
        ('格斗家退出', 0x6EC9B0, 0x6ECA01),
        ('雷龙退出', dragon, 0x6EDAFA),
        ('声音组', 0x6EDBB4, 0x6EDBBE),
        ('镜头', 0x650CD7, 0x650D08),
    ]:
        print(label)
        for i in md.disasm(bytes(game.cpu.mem_read(start, end - start)), start):
            print(f'{i.address:08X} {i.mnemonic} {i.op_str}')


if __name__ == '__main__':
    instructions()
