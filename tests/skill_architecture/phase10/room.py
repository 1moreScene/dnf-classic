"""逐条复核本地 Citris-60 牵引创建、附着入口及魔力印记坐标。"""
from pathlib import Path
import hashlib
import sys

import capstone

root = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(root / 'tests'))
from reference_physics_exe import OriginalPhysics


def verify():
    """只读固定哈希映像，保留指令边界及直接调用断言，间接调用仅记录实际位移。"""
    machine = OriginalPhysics()
    decoder = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    lines = ['Citris-60 raw-exe/DNF.exe SHA256 ' + hashlib.sha256((root / 'raw-exe/DNF.exe').read_bytes()).hexdigest()]
    for label, start, end, call, target in [
        ('极速飓风拳', 0x76FB8E, 0x76FC7D, 0x76FC65, 0x5AC4A0),
        ('刺拳猛击', 0x77282F, 0x7728BA, 0x77289E, 0x5AC4A0),
        ('范围牵引分发', 0x5AC550, 0x5AC5E3, 0x5AC5A9, 0x5AC9A0),
        ('神圣组合拳', 0x75EDAE, 0x75EEAD, 0x75EE7C, 0x5AC9A0),
        ('远古粒子炮', 0x65CA30, 0x65CB2E, 0x65CADE, 0x5AC9A0),
        ('魔力印记控制权、朝向和半高', 0x5D9BC6, 0x5D9C8A, 0x5D9BDE, 0x4A8E70),
    ]:
        ops = list(decoder.disasm(bytes(machine.cpu.mem_read(start, end - start)), start))
        assert ops[-1].address + ops[-1].size == end
        assert any(op.address == call and op.mnemonic == 'call' and op.op_str == hex(target) for op in ops)
        lines.append(label)
        lines.extend(f'{op.address:08X} {op.mnemonic} {op.op_str}' for op in ops)
    print('\n'.join(lines))


if __name__ == '__main__':
    verify()
