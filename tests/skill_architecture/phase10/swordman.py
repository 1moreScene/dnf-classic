"""只读核对 Citris-60 鬼剑士技能的发动键组、维持分支及间隔计时。"""
from hashlib import sha256
import sys
from pathlib import Path

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_ECX, UC_X86_REG_FPCW

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / 'tests'), str(ROOT / 'tools')]
from equipment_effect_evidence import Archive, decode, registry
from reference_physics_exe import OriginalPhysics


def print_instructions(machine):
    """反汇编原版调用点和条件跳转，地址均为映像虚拟地址。"""
    print('Citris-60 raw-exe/DNF.exe SHA256', sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    for name, locations in (
        ('发动时写入键组', [0x78C26C, 0x78C273, 0x78C27F, 0x78C31F, 0x78C323, 0x78EB25, 0x78EB2C,
                     0x78EB38, 0x78EB94, 0x78EB98, 0x56B4E1, 0x56B4FB, 0x56B31D, 0x56B33C,
                     0x56B343, 0x56B684, 0x56B68D, 0x56B6FC, 0x56B703]),
        ('检查非空键组且各项均通过', [0x4DB3D0, 0x407764, 0xB47159, 0xB4715C, 0xB47161, 0xB47168,
                         0xB4716B, 0xB4716D, 0xB47172, 0xB47177, 0xB4717B, 0xB47184]),
        ('手动格挡', [0x78C34F, 0x78C355, 0x78C35A, 0x78C360, 0x78C366, 0x78C36E, 0x78C377,
                  0x78C37A, 0x78C37C, 0x78C387]),
        ('崩山击', [0x78EBE8, 0x78EBEE, 0x78EBF9, 0x78EC01, 0x78EC0A, 0x78EC0D, 0x78EC0F,
                 0x78EC11, 0x78EC17, 0x78EC35, 0x78EC3D, 0x78EC8F, 0x78EC93]),
        ('不动明王阵', [0x79F0BC, 0x79F0C1, 0x79F0C3, 0x79F0C5, 0x79F0C7, 0x79F0CD, 0x79F0D4,
                   0x79F0DB, 0x78D208, 0x78D20D, 0x78D20E, 0x78D214, 0x78D219, 0x78D21B,
                   0xB2FACB, 0xB2FAF2, 0x78D242, 0x78D247, 0x78D24D, 0x78D2AF]),
        ('幻影剑舞', [0x798DBF, 0x78F0E6, 0x78F0EB, 0x78F0F1]),
        ('崩山击连续攻击', [0x7980F8, 0x7980FC, 0x798107, 0x79810C, 0x798111, 0x798113, 0x798115,
                      0x798119, 0x79811D, 0x79811F, 0x798126, 0x798135, 0x789A72, 0x789E0A, 0x789E19]),
    ):
        print('\n' + name)
        for address in locations:
            insn = next(md.disasm(bytes(machine.cpu.mem_read(address, 15)), address, count=1))
            print(f'{address:08X} {insn.mnemonic} {insn.op_str}')


def stop_before_action(cpu, address, size, data):
    """在原版决定去向后停止，避免执行实际切换状态、绘制或网络调用。"""
    cpu.emu_stop()


def check_input(machine):
    """在原版角色键组中放入模拟按下值，替身只负责单条绑定的设备读数。"""
    cpu = machine.cpu
    assert machine.read_i(0xDF1844 + 0x75C) == 0x4DB3D0
    assert machine.read_i(0xD0A68C + 0x38) == 0xB47150
    assert machine.read_i(0xD0A68C + 0x30) == 0xB46FB0
    machine.write_i(machine.obj, 0xDF1844)
    machine.write_i(machine.obj + 0x2F58, machine.owner)
    machine.write_i(machine.owner, machine.owner_table)
    machine.write_i(machine.owner_table + 0x38, machine.read_i(0xD0A68C + 0x38))
    machine.write_i(machine.owner_table + 0x30, machine.code + 0x400)
    # 只读取参数指向的第一个字节作为该条绑定是否按下的返回值。
    cpu.mem_write(machine.code + 0x400, bytes.fromhex('8b442404 0fb600 c20400'))
    machine.write_i(machine.obj + 0x3540, 100)
    machine.write_i(machine.obj + 0x2EA0 + 4, machine.vector)
    for branch in (0x78C37E, 0x78C38D, 0x78EC1D, 0x78ECEA):
        cpu.hook_add(UC_HOOK_CODE, stop_before_action, begin=branch, end=branch)
    print('\n原始分支 EIP，崩山击模拟上限为 100')
    print('键组     格挡   崩山击60  崩山击100')
    for values in ((), (0,), (1,), (1, 0), (1, 1)):
        machine.write_i(machine.obj + 0x2EA0 + 8, machine.vector + 16 * len(values))
        for k, v in enumerate(values):
            machine.write_i(machine.vector + 16 * k, v)
        result = []
        for start, elapsed in ((0x78C362, 0), (0x78EBF3, 60), (0x78EBF3, 100)):
            cpu.reg_write(UC_X86_REG_ESI, machine.obj)
            cpu.reg_write(UC_X86_REG_ESP, machine.stop + 0x5000)
            cpu.reg_write(UC_X86_REG_EAX, elapsed)
            cpu.emu_start(start, machine.stop, count=160)
            result.append(cpu.reg_read(UC_X86_REG_EIP))
        print(f'{str(values):8}', *(f'{pos:06X}' for pos in result))
        assert result == ([0x78C38D, 0x78ECEA, 0x78EC1D] if values and all(values)
                          else [0x78C37E, 0x78EC1D, 0x78EC1D])


def check_timer(machine):
    """执行不动明王阵的计时器初始化及轮询，注入 BC3B90 返回的采样时刻。"""
    cpu = machine.cpu
    cpu.reg_write(UC_X86_REG_ESI, machine.obj)
    cpu.reg_write(UC_X86_REG_ESP, machine.stop + 0x5000)
    cpu.emu_start(0x79F0C1, 0x79F0E0, count=100)
    assert cpu.reg_read(UC_X86_REG_EIP) == 0x79F0E0
    samples = (0, 250, 900, 901)
    fired = []
    for now in samples:
        cpu.reg_write(UC_X86_REG_EAX, now)
        cpu.emu_start(0x78D20D, 0x78D219, count=100)
        assert cpu.reg_read(UC_X86_REG_EIP) == 0x78D219
        if cpu.reg_read(UC_X86_REG_EAX) & 255:
            fired.append(now)
    print('\n不动明王阵轮询时刻', samples, 'B2FAA0 触发时刻', fired)
    assert fired == [250, 900]


def scripts():
    """按原技能清单读取发动指令和本次使用的静态列。"""
    pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
    for skill in registry(pvf, registry(pvf, 'skill/skilllist.lst')[0]['path']):
        if skill['id'] not in (1, 65, 73, 74):
            continue
        data = pvf.read(skill['path'])
        text = ' '.join(decode(data)[1].split())
        print(skill['id'], skill['path'], sha256(data).hexdigest())
        for key in ('command', 'static data'):
            print(text[text.index('['+key+']'):text.index('[/'+key+']')])


def static(m):
    """检查两个技能的按键优先级、截断和调整速度通知位置，以及崩山击的周期初始化。"""
    print('Citris-60 x86 raw-exe/DNF.exe', sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest())
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    for a,b in ((0x78F086,0x78F0C0),(0x78D1DE,0x78D21B),(0x4E49B5,0x4E49BE),
                (0x4E4A3D,0x4E4A6B),(0x78F0E6,0x78F0F6),(0x78D240,0x78D252),
                (0x7980F8,0x79813A),(0x789E0A,0x789E28)):
        for inst in md.disasm(bytes(m.cpu.mem_read(a,b-a)),a):
            print(f'{inst.address:08X} {inst.mnemonic} {inst.op_str}')


def repeat(m):
    """仅在私有映像中替换 BC3B90 返回的角色时钟，用一条记录执行原过期判定、浮点计算和截断。"""
    cpu = m.cpu
    cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
    m.write_i(m.obj+0x2f08,m.vector)
    m.write_i(m.vector,m.table)
    cpu.mem_write(0xbc3b90,bytes([0xa1])+(m.vector+4).to_bytes(4,"little")+bytes([0xc3]))
    for origin in (0,0x7fffffff-500):
        for delta,expected in ((0,0),(250,4000),(333,3003),(1000,1000),(1001,0)):
            m.write_i(m.obj+0x2f0c,1)
            m.write_i(m.obj+0x2f10,0)
            m.write_i(m.obj+0x2f14,origin)
            m.write_i(m.table,origin)
            m.write_i(m.vector+4,origin+delta)
            cpu.reg_write(UC_X86_REG_ESP,m.stop+0x5000)
            cpu.reg_write(UC_X86_REG_ECX,m.obj)
            cpu.emu_start(0x78f0e6,0x78f0f6,count=300)
            assert cpu.reg_read(UC_X86_REG_EIP)==0x78f0f6
            result=cpu.reg_read(UC_X86_REG_EAX)
            print('原 4E4970 → 1000 → C5C294',origin,delta,result)
            assert result==expected


if __name__=='__main__':
    m=OriginalPhysics()
    print_instructions(m)
    static(m)
    check_input(m)
    check_timer(m)
    repeat(m)
    scripts()
