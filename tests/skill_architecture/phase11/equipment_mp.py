"""固定 Citris-60 同版映像，复核装备整数累加和技能说明的 MP 来源。"""
import hashlib
from pathlib import Path
import struct
import sys

import capstone
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                              UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


def inspect(game, start, end, required):
    """核对调用地址、实际成员、源和目标，拒绝错位或来自其他版本的指令。"""
    cpu = game.cpu
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    code = {i.address: f'{i.mnemonic} {i.op_str}' for i in md.disasm(bytes(cpu.mem_read(start, end-start)), start)}
    for address, pattern in required.items():
        assert pattern in code[address], (hex(address), code[address], pattern)
        print(f'{address:08X}', code[address])


def equipment(m):
    """核对三件装备使用各自的临时属性，公共回调按整数增加与撤销。"""
    for table, callback in [(0xD391C4, 0x59F3E0), (0xD399A4, 0x59F8D0), (0xD393BC, 0x59F580)]:
        for slot, target in [(0xD0, 0x590B60), (0xD4, 0x590C70), (0xFC, 0x4F78A0), (0x118, 0x4F7A10),
                             (0x128, 0x4F7900), (0x1EC, callback)]:
            assert m.read_i(table+slot) == target
            print(f'{table:X}+{slot:X} -> {target:X}')
    inspect(m, 0x59F3E0, 0x59F50B, {0x59F42A:'+ 0x128',0x59F432:'call 0x4f98f0',
            0x59F44E:'push 9',0x59F452:'+ 0x44c',0x59F470:'+ 0x44c',0x59F47A:'+ 0xfc',0x59F480:'+ 0x90',
            0x59F4A3:'+ 0x95c',0x59F4D0:'0x28',0x59F4F0:'+ 0x8f4'})
    inspect(m, 0x59F8D0, 0x59FAA8, {0x59F91A:'+ 0x128',0x59F922:'call 0x4f98f0',
            0x59F93E:'push 9',0x59F942:'+ 0x44c',0x59F950:'push 0x12',0x59F954:'call 0x470bd0',
            0x59F969:'call 0x441a70',0x59F986:'+ 0x44c',0x59F990:'+ 0xfc',
            0x59F9B9:'+ 0x95c',0x59FA42:'+ 0x95c',0x59FA8E:'+ 0x8f4'})
    inspect(m, 0x59F580, 0x59F6C0, {0x59F588:'+ 0x148',0x59F59A:'+ 0x134',
            0x59F5EC:'+ 0x128',0x59F5F4:'call 0x4f98f0',0x59F610:'push 9',0x59F614:'+ 0x44c',
            0x59F632:'+ 0x44c',0x59F63C:'+ 0xfc',0x59F665:'+ 0x95c',0x59F6B2:'+ 0x8f4'})
    inspect(m, 0x59E70B, 0x59E725, {0x59E711: 'call 0x590950', 0x59E720: 'call 0x590970'})
    inspect(m, 0x590970, 0x590989, {0x590979: 'ecx + 0x13bc'})
    inspect(m, 0x590B60, 0x590C65, {0x590B82:'esi + 0x13bc',0x590BA9:'call 0x45d430',0x590BF0:'ebp + 0x14',
            0x590BF5:'je 0x590c5e',0x590BFF:'0x1ec',0x590C09:'+ 0x8cc',0x590C0F:'+ 0x170',
            0x590C17:'call 0x45cab0',0x590C2A:'edi + 0xf8',0x590C3C:'edi + 0xf0',
            0x590C47:'esi + 0x790',0x590C51:'0x36c'})
    inspect(m, 0x4F78A0, 0x4F78A7, {0x4F78A0: 'lea eax, [ecx + 0x170]'})
    inspect(m, 0x4F7900, 0x4F7907, {0x4F7900: 'ecx + 0x790'})
    inspect(m, 0x45CAB0, 0x45CB31, {0x45CAB8:'esi, dword ptr [ebp + 8]',0x45CAEF:'edi + 0x28',
            0x45CAF3:'esi + 0x28',0x45CAF6:'call 0xbd3b00',0x45CB1F:'edi + 0x90',
            0x45CB26:'esi + 0x90',0x45CB2C:'call 0xbd3b00'})
    inspect(m, 0xBD3B00, 0xBD3B35, {0xBD3B33:'add ebx, esi'})
    inspect(m, 0x590C70, 0x590CD0, {0x590CB1:'call 0x45d430',0x590CC3:'0x36c'})
    inspect(m, 0x45D430, 0x45D4B2, {0x45D476:'call 0x46f640',0x45D4AC:'call 0x46f640'})
    for start, end, expected in [(0x59F48B,0x59F49C,20),(0x59F9A1,0x59F9B2,25),
                                 (0x59FA2A,0x59FA3B,51),(0x59F64D,0x59F65E,51)]:
        assert product(m,start,end,103)==expected


def weapon_slot(m):
    """执行原 +44C(9)。只过滤默认实例，本查询没有耐久门。输入为已装好的槽，不模拟破损过程。"""
    for table in (0xDF2044, 0xDF2844):
        assert m.read_i(table + 0x44C) == 0x4DEB40
    # 角色重算时使用默认件的路径，只替换本次调用的寄存器，不写穿戴槽。
    inspect(m, 0x4CF6D0, 0x4CF6DF, {0x4CF6DA: 'call 0x4bff90'})
    inspect(m, 0x4BFF90, 0x4BFFA8, {0x4BFFA3: 'call 0x4bfd60'})
    inspect(m, 0x4BFD60, 0x4BFDAD, {0x4BFD75: 'esi + 0xa94', 0x4BFD82: 'esi + 0x1db0',
            0x4BFD9B: '+ 0xbc', 0x4BFDAB: 'jne 0x4bfd90'})
    inspect(m, 0x4F7A10, 0x4F7A3C, {0x4F7A13: 'esi + 0x130', 0x4F7A22: 'esi + 0x700'})
    inspect(m, 0x46B7D0, 0x46B8C5, {0x46B7F0: '+ 0x118', 0x46B7F8: 'je 0x46b858',
            0x46B821: '+ 0x638', 0x46B827: 'mov esi, eax', 0x46B84B: '+ 0xbc', 0x46B8BA: 'esi + 0x170'})
    inspect(m, 0x46BA70, 0x46BA7F, {0x46BA79: '+ 0xc8'})
    inspect(m, 0x45B885, 0x45B8C7, {0x45B885: 'esi + 0x28', 0x45B889: 'edi + 0x28',
            0x45B8B5: 'esi + 0x90', 0x45B8BC: 'edi + 0x2a8'})
    inspect(m, 0x4BFDF2, 0x4BFE6D, {0x4BFDF7: 'esi + 0xa94', 0x4BFDFD: 'esi + 0x1004',
            0x4BFE06: 'call 0x4c4aa0', 0x4BFE59: 'esi + 0x1004', 0x4BFE5F: 'esi + 0x1574',
            0x4BFE68: 'call 0x4c4aa0'})
    inspect(m, 0x4C4AE4, 0x4C4AF0, {0x4C4AE4: 'edi + 0x28', 0x4C4AE8: 'esi + 0x28'})
    inspect(m, 0x4C5777, 0x4C5785, {0x4C5777: 'edi + 0x2a8', 0x4C577D: 'esi + 0x2a8'})
    inspect(m, 0x7A6880, 0x7A6897, {0x7A6886: '0x570', 0x7A688C: '0x524'})
    inspect(m, 0x4DEB40, 0x4DEB94, {0x4DEB47: 'cmp esi, 0x17', 0x4DEB76: 'esi*4 + 0x1db0',
            0x4DEB7D: 'esi*4 + 0x2ba8', 0x4DEB86: 'cmp eax, edx', 0x4DEB8E: 'and eax, ecx'})
    cpu = m.cpu
    stack = m.obj + 0x3000
    default, actual = m.obj + 0x4000, m.obj + 0x5000
    m.write_i(m.owner + 0x2BA8 + 9*4, default)
    for item, expected in ((0, 0), (default, 0), (actual, actual)):
        m.write_i(m.owner + 0x1DB0 + 9*4, item)
        cpu.mem_write(stack, struct.pack('<II', m.stop, 9))
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.reg_write(UC_X86_REG_ECX, m.owner)
        cpu.emu_start(0x4DEB40, m.stop, count=50)
        assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
        assert cpu.reg_read(UC_X86_REG_EAX) == expected
        print(f'4DEB40 slot 9 {item:X} default {default:X} -> {expected:X}')


def counter_sources(m):
    """把角色和物件调装备的路径，与目标结算时实际读取的攻击实体分开核对。"""
    inspect(m, 0x9446D5, 0x944772, {0x9446D9: '+ 0x1d4', 0x9446E3: 'mov edi, eax',
            0x944736: '+ 0x268', 0x94474E: 'push edi', 0x944751: '+ 0x274', 0x94476C: '+ 0x26c'})
    inspect(m, 0x7A7E30, 0x7A7E33, {0x7A7E30: 'mov eax, ecx'})
    for table in (0xDF2044, 0xDF2844):
        for slot, target in ((0x1D4, 0x7A7E30), (0x1E0, 0x7A6C30), (0x1E4, 0x7A6C50),
                             (0x314, 0x4FD290), (0x36C, 0x4CF6D0)):
            assert m.read_i(table + slot) == target
    assert m.read_i(0xDF2844 + 0x268) == 0x70A2B0 and m.read_i(0xDF2844 + 0x26C) == 0x7080D0
    inspect(m, 0x70A2B0, 0x70AE72, {0x70AE6D: 'call 0x4cdb80'})
    inspect(m, 0x4CDB80, 0x4CDB9B, {0x4CDB96: 'call 0x4dc770'})
    inspect(m, 0x4DC770, 0x4DC7C1, {0x4DC7BC: 'call 0x4beac0'})
    inspect(m, 0x4BEAC0, 0x4BEB52, {0x4BEAE1: 'esi + 0x1db0', 0x4BEB25: 'push 1', 0x4BEB34: '+ 0xd0',
            0x4BEB49: 'add edi, 4', 0x4BEB50: 'jne 0x4beaf0'})
    inspect(m, 0x7080D0, 0x7082A2, {0x70829D: 'call 0x4bbcf0'})
    inspect(m, 0x4BBCF0, 0x4BBD51, {0x4BBD3C: 'push 0', 0x4BBD4B: '+ 0xd0'})
    # 物件各项拒绝条件及实参由 tests/test_damage_number.py 的 test_passive_attack_success 执行。
    inspect(m, 0x4AA888, 0x4AA9BD, {0x4AA888: 'esi + 0x514', 0x4AA89A: '+ 0x1a8',
            0x4AA8E4: 'ebp + 0x10', 0x4AA8F3: '+ 0x2b8', 0x4AA912: 'push 0x111',
            0x4AA926: 'call 0x4a8e70', 0x4AA948: '+ 0x44c', 0x4AA992: 'push 1', 0x4AA99A: '+ 0xd0'})
    inspect(m, 0x4F98F0, 0x4F9970, {0x4F9919: 'ebp + 0xc', 0x4F991F: '+ 0x1a8',
            0x4F9927: 'esi + 0x1c', 0x4F9947: 'esi + 8', 0x4F9953: 'esi + 0xec', 0x4F996A: '+ 0x480'})
    inspect(m, 0x7A6C30, 0x7A6C61, {0x7A6C3C: 'jmp 0x4c43d0', 0x7A6C5C: 'jmp 0x4c45e0'})
    # 原版普通枪弹有命中时重新取主人的分支。它发生在进入公共装备回调前。
    inspect(m, 0x6797D0, 0x6797EA, {0x6797E5: 'call 0x4aa360'})
    inspect(m, 0x67BB40, 0x67BB6C, {0x67BB67: 'call 0x4aa360'})
    inspect(m, 0x679F42, 0x67A016, {0x679F52: '+ 0x2b8', 0x679F6F: '+ 0x1e0',
            0x679F75: 'esi + 0x7a8', 0x679F7F: '+ 0x1e4', 0x679F85: 'esi + 0x7ac', 0x67A011: 'call 0x4aa6d0'})
    inspect(m, 0x67BF50, 0x67C1EE, {0x67C1E9: 'call 0x4aa6d0'})
    # 怪物和角色受击都把原攻击者作为第 4 个参数传入 +314。
    assert m.read_i(0xDF48A4 + 0x274) == 0x7ACCE0 and m.read_i(0xDF48A4 + 0x314) == 0x7AB5F0
    inspect(m, 0x7ACF09, 0x7ACF19, {0x7ACF14: 'call 0x50a220'})
    inspect(m, 0x50B150, 0x50B163, {0x50B156: 'ebp + 8', 0x50B15B: 'push eax', 0x50B15E: 'call 0x4c1660'})
    assert m.read_i(0xDF2844 + 0x274) == 0x6FD4D0
    inspect(m, 0x6FD4D0, 0x6FD4D9, {0x6FD4D4: 'jmp 0x4d1390'})
    inspect(m, 0x4D1390, 0x4D13CA, {0x4D13BD: 'ebp + 8', 0x4D13C5: 'call 0x4ef1a0'})
    inspect(m, 0x4EF1A0, 0x4EF3F5, {0x4EF1BD: 'ebp + 8', 0x4EF3ED: 'push edi', 0x4EF3F0: 'call 0x4c1660'})
    inspect(m, 0x4C1A2A, 0x4C1C32, {0x4C1A2A: 'edi, dword ptr [ebp + 8]', 0x4C1A40: 'call 0x4f98f0',
            0x4C1C20: 'push edi', 0x4C1C2C: '+ 0x314'})
    inspect(m, 0x7AB5F0, 0x7AB616, {0x7AB5F6: 'ebp + 0x14', 0x7AB611: 'call 0x5074e0'})
    inspect(m, 0x5074E0, 0x507506, {0x5074E6: 'ebp + 0x14', 0x507501: 'call 0x4fd290'})
    inspect(m, 0x4FD290, 0x4FD828, {0x4FD29B: 'esi, dword ptr [ebp + 0x14]',
            0x4FD7BA: '+ 0x1e4', 0x4FD7CA: 'ebp - 0x1b5', 0x4FD812: '+ 0x1e0', 0x4FD822: 'ebp - 0x1a5'})
    inspect(m, 0x4FE703, 0x4FE714, {0x4FE707: 'ebp - 0x1e4', 0x4FE70F: 'call 0x9373f0'})


def object_stats(m):
    """执行原属性复制和结算取值两段。用给定的角色返回值隔开装备更新，不执行完整战斗。"""
    cpu, frame = m.cpu, m.obj + 0x2000
    m.write_i(m.owner, m.owner_table)
    for slot, getter in ((0x1E0, 0x43ED70), (0x1E4, 0x43ED80)):
        m.write_i(m.owner_table + slot, getter)
    for table, copy, hit in ((0xD11AD4, 0x4AA360, 0x4AA6D0), (0xD63634, 0x4AA360, 0x4AA6D0),
                             (0xD4CB04, 0x4AA360, 0x4AA6D0), (0xD60034, 0x6797D0, 0x679B30),
                             (0xD603CC, 0x67BB40, 0x67BF50)):
        for slot, target in ((0x1D4, 0x7A7E30), (0x1E0, 0x43ED70), (0x1E4, 0x43ED80),
                             (0x268, hit), (0x364, copy)):
            assert m.read_i(table + slot) == target
        m.write_i(m.obj, table)
        cpu.mem_write(m.owner + 0x7A8, struct.pack('<ii', 43, 103))
        cpu.mem_write(m.obj + 0x7A8, bytes(8))
        cpu.reg_write(UC_X86_REG_EBP, frame)
        cpu.reg_write(UC_X86_REG_ESP, frame - 0x800)
        cpu.reg_write(UC_X86_REG_ESI, m.owner)
        cpu.reg_write(UC_X86_REG_EDI, m.obj)
        cpu.emu_start(0x4AA3A9, 0x4AA3C9, count=40)
        assert cpu.reg_read(UC_X86_REG_EIP) == 0x4AA3C9
        assert (m.read_i(m.obj + 0x7A8), m.read_i(m.obj + 0x7AC)) == (43, 103)
        cpu.mem_write(m.owner + 0x7A8, struct.pack('<ii', 64, 154))
        cpu.reg_write(UC_X86_REG_ESI, m.obj)
        cpu.emu_start(0x4FD7B6, 0x4FD828, count=90)
        assert cpu.reg_read(UC_X86_REG_EIP) == 0x4FD828
        strength, weapon = (struct.unpack('<f', cpu.mem_read(frame - k, 4))[0] for k in (0x1A5, 0x1B5))
        assert (strength, weapon) == (43., 103.)
        print(f'{table:X} 4AA3A9 -> 4FD7B6 owner=(64,154) object=({strength},{weapon})')


def equipment_order():
    """运行角色的穿戴循环、三件各自的 +D0、+1EC、武器查询和撤销，检查后续槽读取的武器值。"""
    m = OriginalPhysics()
    cpu = m.cpu
    # 独立内存夹具。沿用 reference_fighter_armor_exe.py 的普通整数与浮点容器接口。
    # 套装、目标类型和破招作为输入，跳过无关事件与角色重算，只观测装备实例本身。
    for address, code in (
        (0x402180, '8b01c3'), (0x438B60, 'd901c3'), (0x404540, '8b4424048b108911c20400'),
        (0xBD3B00, '8b4424048b000101c20400'), (0x46F640, '8b4424048b002901c20400'),
        (0x46F370, '8b442404d900d801d919c20400'), (0x46F490, '8b442404d901d820d919c20400'),
        (0x46C030, 'c21800'), (0x4CF6D0, 'c20400'), (0x4F7960, 'b001c3'),
        (0xC5BA03, '8b442404c3'), (0x4F98F0, 'b001c3'), (0x441A70, 'b001c20400'),
        (m.code + 0x500, 'b001c20400'),
    ):
        cpu.mem_write(address, bytes.fromhex(code))
    m.write_i(m.owner, 0xDF2844)
    m.write_i(m.owner + 0xB4, 0x111)
    m.write_i(m.obj, m.table)
    m.write_i(m.table + 0x2C, m.code + 0x500)
    weapon, jacket, ring, default = (m.obj + k for k in (0x4000, 0x6000, 0x8000, 0xA000))
    m.write_i(m.owner + 0x2BA8 + 9*4, default)
    m.write_i(default, 0xD29DFC)
    m.write_i(default + 0x828, 1)
    m.write_i(default + 0x124, 9)
    # 默认件使用与当前件不同的夹具值，便于区分本件增量和默认基值。
    m.write_i(default + 0x170 + 0x90, 19)
    m.write_i(default + 0x170 + 0x28, 3)
    for slot, item, vtable in ((9, weapon, 0xD391C4), (11, jacket, 0xD393BC), (18, ring, 0xD399A4)):
        m.write_i(m.owner + 0x1DB0 + slot*4, item)
        m.write_i(item, vtable)
        m.write_i(item + 0x790, m.owner)
        m.write_i(item + 0x124, slot)
        m.write_i(item + 0x828, 1)
        m.write_i(item + 0x13BC, 1)
        m.write_i(item + 0x77C, 1)
    m.write_i(weapon + 0x170 + 0x90, 103)
    m.write_i(weapon + 0x170 + 0x28, 43)

    def run(start, end):
        """仅执行角色穿戴槽的循环，不执行之后的其他物件分派。"""
        stack = m.obj + 0x3000
        cpu.mem_write(stack, struct.pack('<IIII', m.stop, m.obj, 0, 0))
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.reg_write(UC_X86_REG_ECX, m.owner)
        cpu.emu_start(start, end, count=50000)
        assert cpu.reg_read(UC_X86_REG_EIP) == end

    def values():
        """返回各实例 +FC 指向的物攻和力量，尚未叠加角色自身倍率。"""
        return [(m.read_i(item + 0x170 + 0x90), m.read_i(item + 0x170 + 0x28))
                for item in (weapon, jacket, ring)]

    def owner_values():
        """执行原 +BC 到 +C8 的选件、物攻和力量投影、角色取值。跳过其他属性和技能修正。"""
        stack, sheet = m.obj + 0x3000, m.owner + 0xA94
        cpu.mem_write(sheet, bytes(0x570))
        for slot in (9, 11, 18):
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_EBX, sheet)
            cpu.reg_write(UC_X86_REG_EDI, m.owner + 0x1DB0 + slot*4)
            cpu.emu_start(0x4BFD90, 0x46BA79, count=400)
            assert cpu.reg_read(UC_X86_REG_EIP) == 0x46BA79
            item = cpu.reg_read(UC_X86_REG_ECX)
            assert m.read_i(m.read_i(item) + 0xC8) == 0x45B7C0
            args = cpu.reg_read(UC_X86_REG_ESP)
            assert m.read_i(args) == item + 0x170 and m.read_i(args + 4) == sheet
            cpu.reg_write(UC_X86_REG_ESI, m.read_i(args))
            cpu.reg_write(UC_X86_REG_EDI, m.read_i(args + 4))
            cpu.emu_start(0x45B885, 0x45B8C7, count=100)
            assert cpu.reg_read(UC_X86_REG_EIP) == 0x45B8C7
        # 以普通容器代替 4C4AA0 的复制，中间层不施加额外状态。角色倍率输入取一。
        cpu.mem_write(sheet + 0x30, struct.pack('<f', 1.))
        cpu.mem_write(sheet + 0x2B0, struct.pack('<f', 1.))
        cpu.mem_write(m.owner + 0x1574, bytes(cpu.mem_read(sheet, 0x570)))
        result = []
        for slot in (0x1E4, 0x1E0):
            m.write_i(stack, m.stop)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_ECX, m.owner)
            cpu.emu_start(m.read_i(m.read_i(m.owner) + slot), m.stop, count=500)
            assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
            result.append(cpu.reg_read(UC_X86_REG_EAX))
        return tuple(result)

    cpu.mem_write(0x470BD0, b'\xa0' + struct.pack('<I', m.code + 0x600) + b'\xc2\x04\x00')
    # 输入已穿戴的实际武器。以任意非零耐久上限验证 +118，两次命中间清除实例增量。
    m.write_i(weapon + 0x130, 25)
    for durability, human in ((25, False), (25, True), (0, False), (0, True)):
        m.write_i(weapon + 0x700, durability)
        stack = m.obj + 0x3000
        m.write_i(stack, m.stop)
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.reg_write(UC_X86_REG_ECX, weapon)
        cpu.emu_start(m.read_i(m.read_i(weapon) + 0x118), m.stop, count=50)
        assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
        assert cpu.reg_read(UC_X86_REG_EAX) == int(durability == 0)
        m.write_i(m.code + 0x600, human)
        run(0x4BEAC0, 0x4BEB52)
        print(f'4BEAC0 durability={durability}/25 human={human} slots 9/11/18 (physical,strength)={values()}')
        assert values() == [(123, 51), (61, 25), (30, 12) if human else (61, 25)]
        applied = owner_values()
        run(0x4BBCF0, 0x4BBD69)
        assert values() == [(103, 43), (0, 0), (0, 0)]
        cleared = owner_values()
        print(f'4BFD90 +BC/+C8 -> owner +1E4/+1E0 (physical,strength)={applied} cleared={cleared}')
        if durability:
            assert cleared == (103, 43) and applied == ((214, 88) if human else (245, 101))
        else:
            assert cleared == (19, 3) and applied == ((110, 40) if human else (141, 53))
    # 沿用第十阶段复审的双件基数，不穿套装，目标不触发人型倍率。
    m.write_i(m.owner + 0x1DB0 + 11*4, 0)
    m.write_i(weapon + 0x700, 25)
    m.write_i(weapon + 0x170 + 0x90, 100)
    m.write_i(weapon + 0x170 + 0x28, 40)
    m.write_i(m.code + 0x600, 0)
    run(0x4BEAC0, 0x4BEB52)
    assert values() == [(120, 48), (0, 0), (60, 24)]
    print(f'4BEAC0 slots 9/18 base=(100,40) (physical,strength)={values()}')
    run(0x4BBCF0, 0x4BBD69)
    assert values() == [(100, 40), (0, 0), (0, 0)]


def product(m, start, stop, base, rate=None):
    """仅执行原本的乘法和整数截断指令。上游已求出的物攻或 MP 基数作为输入。"""
    cpu=m.cpu
    frame=m.obj+0x1000
    cpu.reg_write(UC_X86_REG_EBP,frame)
    cpu.reg_write(UC_X86_REG_ESP,m.obj+0x3000)
    cpu.reg_write(UC_X86_REG_EAX,base)
    if rate is not None:
        cpu.mem_write(frame-4,struct.pack('<i',base))
        cpu.mem_write(frame+12,struct.pack('<f',rate))
    cpu.emu_start(start,stop,count=80)
    result=cpu.reg_read(UC_X86_REG_EAX)
    print(f'{start:X}…{stop:X}',base,rate,result)
    return result


def preview(m):
    """说明页以模式表选基础消耗，再从本机角色查技能号对应的 MP 倍率。"""
    inspect(m,0x9DAA60,0x9DAC11,{0x9DAB0E:'call 0x565ba0',0x9DAB9C:'call 0x9d9430',0x9DABC8:'call 0x9d9430'})
    inspect(m,0x9D9430,0x9D9464,{0x9D9453:'0x10dc134',0x9D945F:'- 0x30'})
    inspect(m,0x9D994A,0x9D99A0,{0x9D9955:'- 0x30',0x9D995F:'call 0x5631f0',
        0x9D996F:'- 0x30',0x9D9977:'call 0x5631f0',0x9D9983:'push 0',0x9D9988:'call 0x5631f0',
        0x9D999B:'call 0x563340'})
    inspect(m,0x563272,0x5632D2,{0x56327A:'je 0x563333',0x563281:'esi + 8',0x56328A:'mov ecx, edi',
        0x56328C:'call 0x566160',0x5632CC:'fmul'})
    inspect(m,0x566160,0x5661A2,{0x56616F:'+ 0x2a2c',0x566175:'call 0x4974d0',0x566197:'call 0x438b60'})
    inspect(m,0x70B43A,0x70B510,{0x70B43C:'push 0x15',0x70B477:'call 0x562690',
        0x70B4B9:'call 0x562570',0x70B4C9:'+ 0x2a2c',0x70B4EF:'fmul',0x70B502:'call 0x72b3f0'})
    inspect(m,0x72B3F0,0x72B454,{0x72B449:'0x2a2c',0x72B44F:'call 0x72aa30'})
    for rate,expected in [(1.,76),(0.88,66)]:
        assert product(m,0x563319,0x563329,76,rate)==expected


if __name__=='__main__':
    image=OriginalPhysics()
    print('Citris-60',hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest())
    equipment(image)
    weapon_slot(image)
    counter_sources(image)
    object_stats(image)
    equipment_order()
    preview(image)
