"""核实同版 1Ah 找不到受体的控制流、05h 的物件状态和频道转发边界。"""
from hashlib import sha256
from pathlib import Path
import sys

import capstone
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EIP

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


def verify(machine):
    """跟随虚表进入两个真实状态消费者，核对同一基础类写入和各自的出站请求。"""
    decoder = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    for table, receiver in [(0xD673D4, 0x6575E0), (0xD782E4, 0x64F850)]:
        assert machine.read_i(table + 0x238) == receiver
        assert machine.read_i(table + 0x2A0) == 0x4FC5B0
        assert machine.read_i(table + 0x2A4) == 0x4FD040
    for at, expected in [
        (0x945CFC, 'xor ebx, ebx'), (0x945D0D, 'call dword ptr [edx + 0x54]'),
        (0x945D18, 'call dword ptr [edx + 0x54]'), (0x945D23, 'call dword ptr [edx + 0x50]'),
        (0x945D2F, 'call dword ptr [edx + 0x68]'), (0x945D66, 'call 0x51cc50'),
        (0x945D6C, 'call 0xc5ba03'), (0x945D76, 'je 0x946ae0'),
        (0x945D8B, 'call dword ptr [edx + 0x2b0]'),
        (0x4FC5C4, 'call 0x4a8e70'), (0x4FC67A, 'mov dword ptr [esi + 0x484], eax'),
        (0x51E1F9, 'call dword ptr [edx + 0x2a4]'),
        (0x4FD05E, 'mov al, byte ptr [esi + 0x481]'),
        (0x4FD06C, 'cmp dword ptr [esi + 0x484], -1'),
        (0x4FD083, 'push 2'), (0x4FD085, 'push 5'),
        (0x4FD0C5, 'mov dl, byte ptr [esi + 0x484]'),
        (0x4FD0DA, 'lea eax, [esi + 0x488]'),
        (0x4FD14D, 'mov byte ptr [esi + 0x481], 1'),
        (0x942D5D, 'call 0x51cc50'), (0x942DBE, 'call dword ptr [edx + 0x238]'),
        (0x4AAB28, 'mov dword ptr [esi + 0x7f4], edi'),
        (0x6576BD, 'call 0x4aa9e0'), (0x6576DE, 'mov ecx, dword ptr [eax]'),
        (0x657722, 'mov ecx, dword ptr [edi + 4]'),
        (0x6577FD, 'mov eax, dword ptr [edx + 4]'),
        (0x657800, 'mov eax, dword ptr [eax + 8]'),
        (0x6F19F2, 'push 0'), (0x6F19F4, 'push 3'), (0x6F19F8, 'call dword ptr [edx + 0x2a0]'),
        (0x6E7590, 'call 0x4a8e70'), (0x6E7597, 'je 0x6e76a3'),
        (0x6E75CB, 'call 0x562690'), (0x6E760C, 'call 0x4d9b00'),
        (0x6E7626, 'call 0x407070'), (0x6E7644, 'call 0x4d9b00'),
        (0x6E765E, 'call 0x407070'), (0x6E766D, 'call 0x407070'),
        (0x6E7684, 'push 4'),
        (0x6E7686, 'call dword ptr [edx + 0x2a0]'),
        (0x650898, 'push 1'), (0x6508A1, 'call 0x406070'),
        (0x6508AF, 'push 2'), (0x6508B3, 'call dword ptr [edx + 0x2a0]'),
        (0x64F86A, 'call 0x4aa9e0'), (0x64F88D, 'mov edx, dword ptr [ecx]'),
        (0x64F89F, 'call dword ptr [edx + 0xfc]'),
        (0x650D0E, 'call dword ptr [edx + 0x170]'),
    ]:
        op = next(decoder.disasm(bytes(machine.cpu.mem_read(at, 15)), at))
        print(f'{at:08X} {op.mnemonic} {op.op_str}')
        assert f'{op.mnemonic} {op.op_str}' == expected


def branches(machine):
    """仅给出身份查找结果和状态参数，执行分派，不调用后续音效、粒子、伤害或网络接口。"""
    cpu = machine.cpu
    for result, end in [(0, 0x946AE0), (machine.obj, 0x945D7C)]:
        cpu.reg_write(UC_X86_REG_EAX, result)
        cpu.reg_write(UC_X86_REG_EBX, 0)
        cpu.emu_start(0x945D74, end, count=2)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
        print('1Ah 查询与类型转换后', bool(result), hex(end))
    for state, end in [(0, 0x657B8D), (2, 0x657ACE), (3, 0x657A1D), (4, 0x6576DB)]:
        cpu.reg_write(UC_X86_REG_EBX, state)
        cpu.emu_start(0x6576C2, end, count=7)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
        print('风暴', state, hex(end))
    for state, count in [(0, 0), (2, 0), (2, 1)]:
        args = machine.obj + 0x100
        cpu.mem_write(args + 4, args.to_bytes(4, 'little') + (args + 4*count).to_bytes(4, 'little'))
        cpu.reg_write(UC_X86_REG_EDI, args)
        cpu.reg_write(UC_X86_REG_EBX, state)
        end = 0x64F88D if count else 0x64F8B2
        cpu.emu_start(0x64F86F, end, count=14)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
        print('龙头', state, count, hex(end))


if __name__ == '__main__':
    digest = sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest()
    print('raw-exe/DNF.exe', digest)
    assert digest == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    image = OriginalPhysics()
    verify(image)
    branches(image)
    relay = ROOT / 'references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs'
    source = relay.read_text(encoding='utf-8-sig')
    relay_digest = sha256(relay.read_bytes()).hexdigest()
    print('PeerRelayServer.cs', relay_digest)
    assert relay_digest == 'd280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13'
    assert 'byte[] forwarded = frame[..length].ToArray();' in source
    assert 'destination.Output.Enqueue(forwarded)' in source
