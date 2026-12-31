"""复查 Citris-60 场景登记、范围名单与牵引光环。仅执行隔离映像内的原指令。"""
from pathlib import Path
import hashlib
import struct
import sys

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP,
    UC_X86_REG_ESI, UC_X86_REG_ESP,
)

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


def inspect(m):
    """逐条检查角色虚表、关键调用和操作数，所有地址均为原映像虚拟地址。"""
    print('Citris-60 raw-exe/DNF.exe SHA256', hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
    dis = Cs(CS_ARCH_X86, CS_MODE_32)
    assert m.read_i(0x4BE384) == 0x4BE267
    for off, dst in [(0x4, 0x4CDCF0), (0x1D0, 0x43E3F0), (0x2B0, 0x6E2230), (0x308, 0x7A6FB0), (0x400, 0x7A6D30)]:
        assert m.read_i(0xDF2044 + off) == dst
        print(f'格斗家 DF2044 +{off:X} → {dst:X}')
    for addr, expected in [
        (0x56BF3C, 'push 2'), (0x56BF54, 'call 0x4df210'),
        (0x4DF3A0, 'call 0x51daa0'), (0x4DF3BA, 'call 0x51daa0'),
        (0x4DF4A2, 'call 0x51f090'), (0xB1A339, 'call 0x4df210'),
        (0x434D57, 'push 0x111'), (0x434D5D, 'call 0x51f090'),
        (0x434EBD, 'push 1'), (0x434EC1, 'call 0xb48ba0'), (0x434ED1, 'call 0xb48b70'),
        (0xB48BB4, 'call 0x7e52c0'), (0xB48B87, 'push 0xb48b20'), (0xB48B57, 'call 0x7e52c0'),
        (0x7E533D, 'call 0xb48d40'), (0xB48D77, 'call dword ptr [eax + 4]'),
        (0x4CDD33, 'call 0x4be230'), (0x4BE246, 'jmp dword ptr [eax*4 + 0x4be380]'),
        (0x4BE272, 'call 0x4c4a50'), (0x4BE291, 'call 0x4c4a50'),
        (0x4C4A53, 'mov edx, dword ptr [ecx + 0x2120]'), (0x7A6FC3, 'lea ecx, [esi + 0x211c]'),
        (0x7A6FC9, 'call 0x402180'), (0x40218D, 'mov ecx, dword ptr [edi + 4]'),
        (0x434EC6, 'push 0x9c4'), (0x434ED6, 'push 0x9c4'), (0x434EDD, 'call 0x4bf220'),
        (0x7A6D30, 'add ecx, 0x1e18'), (0x7A6FBA, 'call 0x4f91c0'),
        (0x6F9098, 'call 0x4ea230'), (0x6F90B7, 'call 0x4f8e50'),
        (0x6F9FBA, 'call 0x4ea230'), (0x79EEE9, 'call 0x4ea230'), (0x776ABD, 'call 0x4ea230'),
        (0x4EA34B, 'call dword ptr [edx + 0x400]'), (0x4EA382, 'call dword ptr [edx + 0x308]'),
        (0x4EA3DE, 'call 0x4fb700'), (0x4FB7B2, 'call dword ptr [edx + 0x1d0]'),
        (0x4F8E5D, 'push 0x1a'), (0x945D66, 'call 0x51cc50'),
        (0x945D8B, 'call dword ptr [edx + 0x2b0]'),
        (0x6E2976, 'call 0x4ea520'), (0x7866C4, 'call 0x4ea520'),
        (0x7609E1, 'call 0x4ea520'), (0x7397F4, 'call 0x4ea520'),
        (0x4EA614, 'call 0x51cc50'), (0x6E2AD7, 'cmp eax, 0x2c'),
        (0x6E2B3E, 'call 0x5c3480'), (0x6E2B78, 'call dword ptr [ebx + 0x50]'),
        (0x57844A, 'jmp 0x578320'), (0x578363, 'mov ecx, dword ptr [edi + 0x90]'),
        (0x578371, 'mov eax, dword ptr [edi + 0x94]'), (0x5783DA, 'call dword ptr [edx + 0xc]'),
        (0x5783E7, 'call dword ptr [eax + 0x10]'), (0x5783F2, 'call dword ptr [edx + 0x400]'),
        (0x5783FF, 'call 0x578030'), (0x578415, 'call 0x578260'),
        (0x76FC65, 'call 0x5ac4a0'), (0x77289E, 'call 0x5ac4a0'),
        (0x5AC5A9, 'call 0x5ac9a0'), (0x75EE7C, 'call 0x5ac9a0'), (0x65CADE, 'call 0x5ac9a0'),
    ]:
        op = next(dis.disasm(bytes(m.cpu.mem_read(addr, 15)), addr))
        line = f'{op.mnemonic} {op.op_str}'
        assert line == expected, (hex(addr), line, expected)
        print(f'{addr:X} {line}')


def exercise(m):
    """从挑衅的控制权检查走到发送，再以相同字节执行接收；场上名单和各虚方法读值由夹具提供。"""
    c, write, read = m.cpu, m.write_i, m.read_i
    stack, room, entries, buf, seq, result = 0x20F0000, 0x20A0000, 0x20A1000, 0x20A2000, 0x20A3000, 0x20A4000
    caster, enemy, ally, dead, revived = [0x2070000 + i * 0x5000 for i in range(5)]
    actors = [caster, enemy, ally, dead, revived]
    write(room + 0x90, entries)
    write(room + 0x94, entries + len(actors) * 4)
    write(0x10929E4, 1)
    write(0x10929D4, buf)
    write(0x10929D0, 1024)
    write(0x10929FC, 1)
    write(0x108BDD8, room)
    write(room + 0x18, 4)
    for idx, actor in enumerate(actors):
        write(entries + idx * 4, actor)
        write(actor, m.table)
        write(actor + 0xD4, room)
        write(actor + 0x1E18, int(actor == dead))
        write(actor + 0x211C, int(actor == revived))
        write(actor + 0x48, 11 + idx)
    # 读取技能直径、控制权、类别、距离、双标识、无异常属性来源。保留原版队号、死亡、敌我与名单写入。
    for off, code in [(8, '31c0c20800'), (0x2C, 'b801000000c20400'), (0x40, 'b811010000c3'),
                      (0x44, '8b4148c3'), (0x2B8, '31c0c3')]:
        ptr = m.code + 0x400 + off * 4
        write(m.table + off, ptr)
        c.mem_write(ptr, bytes.fromhex(code))
    for off in (0x1D0, 0x400, 0x308):
        write(m.table + off, read(0xDF2044 + off))
    c.mem_write(0x4A8E70, bytes.fromhex('b801000000c3'))
    c.mem_write(0x562690, bytes.fromhex('b890010000c22000'))
    c.mem_write(0x402180, bytes.fromhex('8b01c3'))
    c.mem_write(0xC5ABE3, b'\xc3')
    c.mem_write(0x499C80, bytes.fromhex('c20400'))
    c.mem_write(0x498410, bytes.fromhex('c20c00'))
    c.mem_write(0x51CC50, bytes.fromhex('c20800'))
    seen = []

    def storage(cpu, addr, size, data):
        """替换临时向量分配和按双标识取对象的房间接口；复核受击资格查询次数。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if addr == 0x7A6FB0:
            seen.append(cpu.reg_read(UC_X86_REG_ECX))
        elif addr == 0x51CC50:
            assert read(sp + 4) == 0x111
            # 观察端首个目标已离场，另一名目标仍在；接收时不按当前位置再圈选。
            cpu.reg_write(UC_X86_REG_EAX, revived if read(sp + 8) == read(revived + 0x48) else 0)
        else:
            vec = cpu.reg_read(UC_X86_REG_ECX)
            if not read(vec + 4):
                write(vec + 4, seq)
                write(vec + 8, seq)
                write(vec + 12, seq + 32)
            end = read(vec + 8)
            write(end, read(read(sp + (4 if addr == 0x499C80 else 12))))
            write(vec + 8, end + 4)

    for addr in (0x499C80, 0x498410, 0x51CC50, 0x7A6FB0):
        c.hook_add(UC_HOOK_CODE, storage, begin=addr, end=addr)
    for team in (0, 1):
        for actor in actors:
            write(actor + 0x47C, team if actor in (caster, ally) else 1 - team)
        c.reg_write(UC_X86_REG_ESP, stack)
        c.reg_write(UC_X86_REG_EBP, stack + 0x400)
        c.reg_write(UC_X86_REG_ESI, caster)
        c.emu_start(0x6F9057, 0x6F90B7, count=10000)
        assert c.reg_read(UC_X86_REG_EIP) == 0x6F90B7 and not seen
        sp = c.reg_read(UC_X86_REG_ESP)
        assert [read(sp + i * 4) for i in range(7)] == [caster, 0x111, 11, 44, buf, 10, 1]
        ids = struct.unpack('<5H', c.mem_read(buf, 10))
        assert ids == (2, 0x111, 12, 0x111, 15), ids
        c.mem_write(result, bytes(16))
        c.mem_write(stack, struct.pack('<III', m.stop, result, buf))
        c.reg_write(UC_X86_REG_ESP, stack)
        c.reg_write(UC_X86_REG_ECX, caster)
        c.emu_start(0x4EA520, m.stop, count=2000)
        assert c.reg_read(UC_X86_REG_EIP) == m.stop
        assert read(result + 8) - read(result + 4) == 4 and read(seq) == revived
        print(f'挑衅 队伍={team} 发送={ids} 受击资格查询={len(seen)} 离场后接收={read(revived + 0x48)}')


    # 对照组只固定普通受击框检查为真，执行角色 +308 本身，确认相同的两名对手在该入口会被区分。
    c.mem_write(0x4F91C0, bytes.fromhex('b801000000c20400'))
    for target in (enemy, revived):
        c.mem_write(stack, struct.pack('<II', m.stop, caster))
        c.reg_write(UC_X86_REG_ESP, stack)
        c.reg_write(UC_X86_REG_ECX, target)
        c.emu_start(0x7A6FB0, m.stop, count=100)
        assert c.reg_read(UC_X86_REG_EIP) == m.stop
        ok = c.reg_read(UC_X86_REG_EAX) & 0xFF
        assert ok == int(target == enemy)
        print(f'受击对照 目标={read(target + 0x48)} +308={ok}')
    assert seen == [enemy, revived]


if __name__ == '__main__':
    machine = OriginalPhysics()
    inspect(machine)
    exercise(machine)
