"""在隔离 CPU 核对 Citris-60 圣职者受体的四维换算、愈合波动、武器附加和净化顺序。"""
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from mage_evidence import Archive, decode
from reference_ani import parse as parse_ani


def bits(value):
    """将浮点实参按原栈宽度传入 4E1900。"""
    return struct.unpack('<I', struct.pack('<f', value))[0]


class PriestBlessing(unittest.TestCase):
    """只替换数据源、随机数、角色的虚接口及设备，保留原生运算和筛选循环。"""

    @classmethod
    def setUpClass(cls):
        """原始 SD、SKL 和 EXE 使用同一客户端。"""
        cls.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def test_priest_scale(self):
        """执行 4E1900 到 C5C294，覆盖四维、零分母、正负数和 SD 波动的全部一百个桶。"""
        m = OriginalGameWindows()
        actor, vt = m.manager, m.manager+0x1000
        m.write(actor, vt)
        m.write(vt+0x368, m.stop+0x100)
        m.cpu.mem_write(m.stop+0x100, b'\x8b\xc1\xc2\x04\x00')
        for getter, stat in zip([0x4c43d0, 0x4c4440, 0x4f3110, 0x4f3180], [0, -101, 250, 500]):
            m.cpu.mem_write(getter, b'\xb8'+struct.pack('<i', stat)+b'\xc3')
        m.cpu.mem_write(0x92b830, b'\xa1'+struct.pack('<I',actor+4)+b'\xc3')
        sd = decode(self.pvf.read('data/skill/priest.sd'))[1]
        span = float(re.search(r'`heal random range`\s*([0-9.]+)', sd)[1])

        def execute(base, kind, divisor, width, roll):
            """直接用原函数返回的 x87 值执行调用者的浮点截断。"""
            m.write(actor+4, roll)
            m.write(m.stack, 0xc5c294, bits(base), kind, divisor, bits(width), m.stop)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX, actor)
            m.cpu.emu_start(0x4e1900, m.stop, count=1000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            return m.cpu.reg_read(UC_X86_REG_EAX)

        for base, kind, denominator, value in [
            (6, 0, 500, 6), (15, 1, 500, 11), (6, 2, 500, 9), (15, 3, 500, 30),
            (6, 2, 1000, 7), (15, 3, 1000, 22), (15, 3, 0, 15)
        ]:
            self.assertEqual(execute(base, kind, denominator, 0, 0), value)
        totals = [execute(26, 2, 250, span, k) for k in range(100)]
        self.assertEqual((len(totals), min(totals), max(totals)), (100, 49, 54))
        self.assertEqual(totals, sorted(totals))

    def test_striking_weapon(self):
        """从 5E3620 初始化的实际字段经 5B6790 插值，截到 AD7F30 调用前核对图形效果。"""
        m = OriginalGameWindows()
        obj, head, layer = [m.manager+i*0x1000 for i in (1, 2, 3)]
        m.write(obj, 0xde4b24)
        self.assertEqual(m.read(0xde4b24+8), 0x5e3710)
        self.assertEqual(m.read(0xde4b24+0x98), 0x5b65f0)
        m.call(0x5b65b0, obj)
        m.cpu.reg_write(UC_X86_REG_ECX, obj)
        m.cpu.emu_start(0x5e3681, 0x5e36ab, count=20)
        self.assertEqual([m.read(obj+k) for k in (0x70,0x74,0x78,0x7c,0x80,0x84,0x88)],
                         [2,1,0x6400ffff,0xdc00ffff,250,1,0xffffffff])
        m.write(obj+0xb0, head, head+4)
        m.write(head, layer)
        for elapsed,alpha in [(0,100),(125,160),(250,220),(375,160),(500,100)]:
            m.cpu.reg_write(UC_X86_REG_EBX, obj)
            m.cpu.reg_write(UC_X86_REG_ESI, obj+0x70)
            m.cpu.reg_write(UC_X86_REG_EDI, elapsed)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-256)
            m.cpu.emu_start(0x5b684a,0x5b6627,count=1000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x5b6627)
            sp=m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), layer)
            self.assertEqual([m.read(sp+i*4) for i in range(7)],
                             [1,2,1,alpha<<24|0xffff,alpha<<24|0xffffff,1,0])
        for category in [0x1e,0x29]:
            self.assertEqual(m.read(0xfd63d8+category*4),1)
        # +8 仅操作 ATK +108，不调用武器伤害开关或 CNChangeStatus。
        m.write(m.stack,m.stop,layer)
        m.cpu.reg_write(UC_X86_REG_ECX,obj)
        m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
        m.cpu.emu_start(0x5e3710,0x46f370,count=16)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX),layer+0x108)
        self.assertEqual(m.read(m.cpu.reg_read(UC_X86_REG_ESP)+4),obj+0xcc)

    def test_cure_selection(self):
        """保留 75D2E2…75D33E 的名额、等级和优先级判断；原始 SKL 提供异常顺序。"""
        m=OriginalGameWindows()
        raw=decode(self.pvf.read('skill/priest/cure.skl'))[1]
        table=list(map(int,re.search(r'\[static data\]([^[]+)',raw)[1].split()))
        self.assertEqual(len(table[3:]), table[2])
        actor,vt,skill,appendage,slot=[m.manager+i*0x1000 for i in range(5)]
        m.write(actor,vt)
        m.write(slot,vt)
        m.write(vt+0x434,m.stop+0x100)
        m.write(vt+0x430,m.stop+0x200)
        m.write(vt+0x18,m.stop+0x300)
        for pc in [0x562570,m.stop+0x100,m.stop+0x200,m.stop+0x300,0x5baed0]:
            m.cpu.mem_write(pc,bytes.fromhex('c20800' if pc==0x562570 else 'c20400'))
        levels={4:20,0:19,5:8,1:12}
        selected=[]
        cursor=[]

        def stub(cpu,pc,_size,_data):
            """让原始选择循环访问受控槽，记录实际加入附加对象的编号。"""
            value=m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
            if pc==0x562570:
                cpu.reg_write(UC_X86_REG_EAX,table[value])
            elif pc==m.stop+0x100:
                cpu.reg_write(UC_X86_REG_EAX,int(value in levels))
            elif pc==m.stop+0x200:
                cursor.append(value)
                cpu.reg_write(UC_X86_REG_EAX,slot)
            elif pc==m.stop+0x300:
                cpu.reg_write(UC_X86_REG_EAX,levels[cursor.pop()])
            elif pc==0x5baed0:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),appendage)
                selected.append(value)

        m.cpu.hook_add(UC_HOOK_CODE,stub)
        for count,level,expected in [(1,19,[0]),(2,19,[0,5]),(3,20,[4,0,5]),(2,9,[5])]:
            selected.clear()
            m.write(m.stack-0x2c,level,skill,count,table[2],0,appendage,0,0)
            for reg,val in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,actor),(UC_X86_REG_EBP,m.stack),
                            (UC_X86_REG_ESP,m.stack-256)]:
                m.cpu.reg_write(reg,val)
            m.cpu.emu_start(0x75d2e2,0x75d33e,count=2000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x75d33e)
            self.assertEqual(selected,expected)
        # 51327 的虚表和宿主取值由净化的对象扫描先于普通异常处理。
        self.assertEqual(m.read(m.read(0xd98b34-4)+12),0xfdd470)
        self.assertEqual(m.read(0xd98b34+0x198),0x43ed20)
        self.assertEqual(m.read(0xd98b34+0x170),0x4aba40)

    def test_striking_flash(self):
        """执行 5E3830 的主体和附层循环，验证同一 AD7F30 存储先着青色再被闪光帧覆盖。"""
        m = OriginalGameWindows()
        obj, actor, vt, ani, body, weapon, head, node = [
            m.manager + i * 0x1000 for i in range(8)
        ]
        model = parse_ani(self.pvf.read('character/priest/effect/animation/striking/buff1.ani'))
        start = sum(p['value']['value'] for f in model['frames'][:6]
                    for p in f['parameters'] if p['tag'] == '[DELAY]')
        m.write(obj + 4, actor)
        m.write(obj + 0xd4, ani)
        m.write(actor, vt)
        m.write(vt + 0x100, m.stop + 0x100)
        m.write(body + 0x134, head, 1)
        m.write(head, node)
        m.write(node, head)
        m.write(node + 0x10, weapon)
        m.cpu.mem_write(m.stop + 0x100, bytes([0xb8]) + struct.pack('<I', body) + bytes([0xc3]))
        # 截止在可回收的图形附加分配器，不执行原窗口的堆管理。
        m.cpu.mem_write(0x401e80, bytes([0xc3]))
        m.cpu.mem_write(0x402000, bytes([0xc3]))
        m.cpu.hook_add(UC_HOOK_CODE, m.allocate, begin=0x401e80, end=0x401e80)
        m.cpu.mem_write(0x5b6790, bytes([0xc3]))
        m.cpu.mem_write(0xad6f00, bytes([0xb8]) + struct.pack('<I', start) + bytes.fromhex('c20400'))
        m.cpu.mem_write(0x4d9a80, bytes([0xa1]) + struct.pack('<I', ani + 4) + bytes([0xc3]))
        for frame, elapsed, alpha in [(3, 0, 0), (4, 0, 100), (5, 0, 100), (6, start, 100),
                                      (9, start + (start + 100) // 2, 50), (10, 0, 0)]:
            m.write(ani + 0xf8, frame)
            m.write(ani + 4, elapsed)
            m.call(0xad7f30, body, 0, 0, 0, 0, 0, 0, 0)
            m.call(0xad7f30, weapon, 1, 2, 1, 0x6400ffff, 0x64ffffff, 1, 0)
            cell = m.read(weapon + 0x12c)
            m.call(0x5e3830, obj)
            self.assertEqual(m.read(weapon + 0x12c), cell)
            if alpha:
                for layer in [body, weapon]:
                    info = m.read(layer + 0x12c)
                    self.assertEqual(m.read(info + 4), 5)
                    self.assertEqual(m.read(info + 12), 0xff009bff)
                    self.assertEqual(m.read(info + 16), alpha << 24 | 0xffffff)
            else:
                self.assertEqual(m.read(body + 0x12c), 0)
                self.assertEqual(m.read(cell + 4), 2)

    def test_support_query(self):
        """用 75BDC0 及三个真实虚表检查 22 的 APC 条件。外来有效附加按受体计入，失效后不计。"""
        m = OriginalGameWindows()
        actor, vector, data, row = [m.manager+n*0x1000 for n in (0, 4, 5, 6)]
        m.write(actor, 0xdf389c)
        m.write(actor+0x158, 1)
        m.write(actor+0x1b90, vector)
        m.write(vector+4, data, data+4)
        m.write(data, row)
        check = m.read(0xdf389c+0x778)
        self.assertEqual(check, 0x75bdc0)
        for table, name in [(0xd1fe4c, 'CNChangeHp'), (0xd1feec, 'CNChangeMp'),
                            (0xd20634, 'CNRemoveActiveStatus')]:
            type_info = m.read(m.read(table-4)+12)
            rtti = f'.?AV{name}@@'.encode()
            self.assertEqual(m.cpu.mem_read(type_info+8, len(rtti)), rtti)
            self.assertEqual(m.read(table+0x50), 0x578f40)
            self.assertEqual(m.read(table+0x68), 0x4712b0)
            m.write(row, table)
            for target, source, valid, expected in [
                    (actor, data, 1, 1), (data, actor, 1, 0), (actor, actor, 0, 0)]:
                m.write(row+4, target)
                m.write(row+0x38, source)
                m.write(row+0x50, valid)
                self.assertEqual(m.call(check, actor, 22) & 255, expected)
                self.assertEqual(m.call(check, actor, 51) & 255, 0)

    def test_first_recovery_scale(self):
        """执行 5AEC84…5AED06 两次，场景列 2 只在首次更新按实际受体身份读取。"""
        m = OriginalGameWindows()
        obj, target, scene = [m.manager+i*0x1000 for i in (1, 2, 3)]
        m.write(obj+4, target)
        m.write(obj+0x38, target+0x200)
        m.write(obj+0x70, bits(26))
        m.write(0x108bdd8, scene)
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x4ae1f0, bytes.fromhex('c20400'))
        calls = []

        def boundary(cpu, pc, _size, _data):
            """保留 +80 与 +8C 选路，记录两种倍率读取的压栈顺序及写入字段。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            if pc == 0x4ae1f0:
                calls.append((pc, cpu.reg_read(UC_X86_REG_ECX), m.read(m.read(stack+4))))
            else:
                calls.append((pc, m.read(stack+4), m.read(stack+8)))

        for pc in [0x44abc0, 0x44ab70]:
            m.cpu.mem_write(pc, bytes.fromhex('d9e8c3'))
        for pc in [0x44abc0, 0x44ab70, 0x4ae1f0]:
            m.cpu.hook_add(UC_HOOK_CODE, boundary, begin=pc, end=pc)
        for mode, args in [(3, (0x44abc0, target, 2)), (4, (0x44ab70, 2, target))]:
            for enabled in [0, 1]:
                calls.clear()
                m.write(scene+0x18, mode)
                m.write(obj+0x80, enabled)
                m.write(obj+0x8c, 0)
                for _ in range(2):
                    for reg, value in [(UC_X86_REG_ESI, obj), (UC_X86_REG_EBP, m.stack),
                                       (UC_X86_REG_ESP, m.stack-0x100)]:
                        m.cpu.reg_write(reg, value)
                    m.cpu.emu_start(0x5aec84, 0x5aed0d, count=150)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5aed0d)
                self.assertEqual(calls, [args, (0x4ae1f0, obj+0x70, bits(1))] if enabled else [])

    def test_heal_delivery(self):
        """按 51、55 的 SKL 时间执行 5AEE66…5AEF86，核对受体 +40C 的差量、时序及参数。"""
        m = OriginalGameWindows()
        obj, actor, vt = [m.manager+i*0x1000 for i in (1, 2, 3)]
        m.write(obj+4, actor)
        m.write(obj+0x38, 0x1234)
        m.write(actor, vt)
        m.write(vt+0x240, m.stop+0x100)
        m.write(vt+0x40c, m.stop+0x200)
        for getter in [0x402180, 0xbc3b90]:
            m.cpu.mem_write(getter, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(m.stop+0x200, bytes.fromhex('c20c00'))
        requests = []

        def boundary(cpu, pc, _size, _data):
            """只代替累计量字段的写入与受体 HP 接口，插值、两次截断和相减仍用原指令。"""
            if pc == 0x5aef09:
                m.write(obj+0x84, cpu.reg_read(UC_X86_REG_EDI))
                cpu.reg_write(UC_X86_REG_EIP, 0x5aef47)
            else:
                frame = cpu.reg_read(UC_X86_REG_ESP)
                args = [m.read(frame+i) for i in (4, 8, 12)]
                requests.append((cpu.reg_read(UC_X86_REG_ECX), *args))
                m.write(actor+4, args[0])

        for pc in [0x5aef09, m.stop+0x200]:
            m.cpu.hook_add(UC_HOOK_CODE, boundary, begin=pc, end=pc)
        for name, mode in [('slowheal', 5), ('fastheal', 2)]:
            raw = decode(self.pvf.read(f'skill/priest/{name}.skl'))[1]
            table = list(map(int, re.search(r'\[level info\]([^[]+)', raw)[1].split()))
            self.assertEqual(table[0], 2)
            for duration, total in zip(table[1::2], table[2::2]):
                m.write(obj+0x70, bits(total))
                m.write(obj+0x78, duration)
                m.write(obj+0x84, 0)
                m.write(obj+0x90, mode)
                m.write(actor+4, 100)
                delivered = 0
                for time in [0, 1, duration//2, duration//2, duration-1, duration+1]:
                    requests.clear()
                    m.write(obj+8, time)
                    for reg, value in [(UC_X86_REG_ESI, obj), (UC_X86_REG_EBP, m.stack),
                                       (UC_X86_REG_ESP, m.stack-0x100)]:
                        m.cpu.reg_write(reg, value)
                    m.cpu.emu_start(0x5aee66, 0x5af27e, count=500)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5af27e)
                    now = total*min(time, duration)//duration
                    expected = [] if delivered == now else [(actor, 100+now, 0, 0x1234)]
                    self.assertEqual(requests, expected, (name, total, time))
                    self.assertEqual(m.read(obj+0x84), now)
                    delivered = now

    def test_heal_projection(self):
        """执行 5AE985 至绘制，检查屏幕坐标减去带小数的高度后才截断的顺序。"""
        m = OriginalGameWindows()
        obj, actor, vt, ani = [m.manager + i * 0x1000 for i in range(4)]
        m.write(obj + 4, actor)
        m.write(obj + 0xb0, ani)
        m.write(actor, vt)
        m.write(vt + 0xf0, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, bytes([0xa1]) + struct.pack('<I', actor + 4)
                        + bytes.fromhex('c20400'))
        for height, y, expected in [(100, 340, 279), (91, 340, 285), (100, 20, -40)]:
            m.write(actor + 4, height)
            m.write(m.stack + 0xc, 420, y)
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 128)
            m.cpu.emu_start(0x5ae985, 0x5ae9be, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5ae9be)
            self.assertEqual(m.read(m.cpu.reg_read(UC_X86_REG_ESP) + 8), expected & 0xffffffff)

    def test_attack_dispatch(self):
        """复查角色、剑阵、近身幻影斩击和枪弹的 +8 调用，远程剑气只复制 ATK。"""
        m = OriginalGameWindows()
        for vt, name in [
            (0xde4b24, 'CNStriking'), (0xd1fe4c, 'CNChangeHp'),
            (0xd20634, 'CNRemoveActiveStatus'), (0xd20144, 'CNChangeStatus'),
        ]:
            rtti = m.read(m.read(vt - 4) + 12) + 8
            expected = f'.?AV{name}@@'.encode('ascii') + bytes([0])
            self.assertEqual(m.cpu.mem_read(rtti, len(expected)), expected)
        for vt, name, install, site in [
            (0xd78dac, 'CNHundredSwordHit', 0x6444d0, 0x644558),
            (0xd74fec, 'CNIllusionSlashMelee', 0x6462b0, 0x646338),
            (0xd75384, 'CNIllusionSlashWave', 0x4fd250, None),
            (0xd60034, 'CNGunnerBullet', 0x6774f0, 0x677b18),
        ]:
            rtti = m.read(m.read(vt - 4) + 12) + 8
            expected = f'.?AV{name}@@'.encode('ascii') + bytes([0])
            self.assertEqual(m.cpu.mem_read(rtti, len(expected)), expected)
            self.assertEqual(m.read(vt + 0x1a4), install)
            if site is not None:
                self.assertEqual(m.cpu.mem_read(site, 1), bytes([0xe8]))
                self.assertEqual((site + 5 + m.read(site + 1)) & 0xffffffff, 0x4c5bd0)
        self.assertEqual(0x4bec1e + 5 + m.read(0x4bec1f), 0x4c5bd0)

    def test_cure_request(self):
        """执行 5BAD95…5BADDE 两次，核对首次复查、受体自身来源、解除实参及去重。"""
        m = OriginalGameWindows()
        recipient, vt, effect, selected = [m.manager + i * 0x1000 for i in range(4)]
        m.write(recipient, vt)
        m.write(effect + 4, recipient)
        m.write(effect + 0x78, selected, selected + 8)
        m.write(selected, 0, 5)
        m.write(vt + 0x434, m.stop + 0x100)
        m.write(vt + 0x428, m.stop + 0x200)
        # 释放后第一个槽先被其他来源清掉，只有第二个槽仍存在。
        m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('8b442404 c20400'))
        m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('c21c00'))
        received = []

        def request(cpu, _pc, _size, _data):
            """截取 +428 调用的 this 与七个参数。"""
            self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), recipient)
            sp = cpu.reg_read(UC_X86_REG_ESP)
            received.append([m.read(sp + i * 4) for i in range(1, 8)])

        m.cpu.hook_add(UC_HOOK_CODE, request, begin=m.stop + 0x200, end=m.stop + 0x200)
        for _ in range(2):
            m.cpu.reg_write(UC_X86_REG_EDI, effect)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x5bad95, 0x5badde, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5badde)
            self.assertEqual(received, [[5, 0, recipient, 0, 0, 0, 0]])


if __name__=='__main__':
    unittest.main()
