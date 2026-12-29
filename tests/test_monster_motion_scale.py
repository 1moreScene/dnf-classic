"""原版工厂、倍率来源、实例变化与宽屏绘制回归。"""
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from monster_motion_scale import generate, OUTPUT, REPORT


class MonsterScale(unittest.TestCase):
    """执行同版本映像的分派和状态分支，检查游戏端的实际消费。"""

    def test_factory(self):
        """复核直接调用、原工厂继承与虚表覆盖，逐登记比较 MOB 参数。"""
        source, report = generate()
        self.assertEqual(source, OUTPUT.read_text())
        self.assertEqual(report, REPORT.read_text())

    def test_coward(self):
        """846355 初始化为 1 时，两个方向都被 846698 拦下。"""
        m = OriginalGameWindows()
        m.write(m.manager + 0x3020, 0x3f800000)
        for flag in (0, 1, 0):
            m.call(0x846670, m.manager, flag)
            self.assertEqual(m.read(m.manager + 0x3020), 0x3f800000)

    def test_growth(self):
        """保留原四席遍历、比较、计算和封顶，只替换外部方法，记录新旧倍率、等级和声音。"""
        m = OriginalGameWindows()
        obj, vt, seats, actor, entries = (m.manager + offset for offset in (0, 0x4000, 0x5000, 0x6000, 0x7000))
        m.write(obj, vt)
        m.write(0x108c6cc, seats)
        m.write(seats + 0x10, actor, 0, 0, actor + 0x400)
        calls = []

        def capture(cpu, address, size, data):
            """读取 thiscall 第一个栈参数的位串。"""
            calls.append((address, m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

        def stub(address, value, pop=0):
            """替代外部对象方法，保持原栈平衡。"""
            m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc2' + struct.pack('<H', pop))

        for seat in (0, 1):
            player = actor + seat * 0x400
            m.write(player + 0x288, player)
            m.write(player, player + 4)
            m.write(player + 4 + 0x3e8, player + 0x300)
            stub(player + 0x300, player + 0x20)
        for off, value in [(0x388, obj), (0x368, obj)]:
            m.write(vt + off, vt + 0x800 + off)
            stub(vt + 0x800 + off, value, 4 if off == 0x368 else 0)
        stub(0x402180, 32)
        sound = vt + 0x900
        m.write(vt + 0x118, sound)
        for entry, pop in [(0x470f90, 4), (0x470da0, 4), (0x837f20, 4), (sound, 16)]:
            stub(entry, 0, pop)
            m.cpu.hook_add(UC_HOOK_CODE, capture, begin=entry, end=entry)
        for i in (0, 1):
            effect = entries + 0x100 * (i+1)
            m.write(effect, effect + 4)
            m.write(effect + 4 + 0x74, effect + 0x90)
            stub(effect + 0x90, i)
        m.write(entries, entries+0x100, entries+0x200, entries+0x200)

        def bits(rate):
            """按原单精度函数参数比较。"""
            return struct.unpack('<I', struct.pack('<f', rate))[0]

        steps = 0
        for left, right, grow in [(1, 1, False), (2, 2, True), (2, 2, False), (3, 2, True),
                                  (1, 1, False), (1, 2, True), (2, 2, True), (3, 2, True), (3, 3, False)]:
            for i, count in enumerate((left, right)):
                m.write(actor + 0x400*i + 0x24, entries, entries + 4*count)
            calls.clear()
            m.call(0x838860, obj)
            expected = []
            if grow:
                expected = [(0x470f90, bits(1 + steps/10)), (0x470da0, bits(1 + (steps+1)/10)),
                            (0x837f20, 33), (sound, 0xe799d4), (sound, 0xe799c4)]
                steps += 1
            self.assertEqual(calls, expected)
            self.assertEqual(m.read(obj + 0x303c), steps)
            self.assertEqual(m.read(obj + 0x3040), left + right - 2)

    def test_attachment(self):
        """执行原动作表遍历和 +3B0。保留空槽，并检查直接绘制入口的镜像坐标。"""
        m = OriginalGameWindows()
        obj, table = m.manager, m.manager + 0x5000
        m.write(obj + 0x1b2c, table, table + 12)
        m.write(table, table + 0x100, 0, table + 0x200)
        calls = []

        def record(cpu, address, size, data):
            """记录真正收到倍率的动画实例以及首个参数。"""
            calls.append((cpu.reg_read(UC_X86_REG_ECX), m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

        for addr, pop in ((0xaddac0, 4), (0xad5c10, 0), (0xadb2a0, 4)):
            m.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=0xaddac0, end=0xaddac0)
        m.call(0x470da0, obj + 0x1af4, 0x3fc00000)
        slots = [m.call(0x7a6ff0, obj, i) for i in range(3)]
        self.assertEqual(slots, [table + 0x100, 0, table + 0x200])
        self.assertEqual([row for row in calls if row[0] >= table], [(slots[i], 0x3fc00000) for i in (0, 2)])
        for mirror in (0, 1):
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100),
                               (UC_X86_REG_EDI, table), (UC_X86_REG_EBX, 400)]:
                m.cpu.reg_write(reg, value)
            m.write(m.stack - 6, mirror)
            m.write(m.stack - 12, 230)
            m.write(table + 12, slots[0], 30, -85, 0)
            m.cpu.emu_start(0x4a7269, 0x4a72a0, count=40)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual((m.read(sp + 4), m.read(sp + 8)), (370 if mirror else 430, 145))

    def test_larva(self):
        """7EE8CD 至 7EE91B 直接执行原浮点计算和下限分支，在批量设置图像前读两轴。"""
        m = OriginalGameWindows()
        obj, vt = m.manager, m.manager + 0x5000
        m.write(obj, vt)
        m.write(vt + 0x240, vt + 0x500)
        m.write(vt + 0x388, 0x7a68c0)
        m.cpu.mem_write(vt + 0x500, b'\x8b\x41\x04\xc3')
        m.write(obj + 0x3018, 100)
        m.cpu.mem_write(obj + 0x3008, struct.pack('<ff', 0.8, 0.4))
        for hp, rate in [(100, 0.8), (75, 0.6), (50, 0.4), (1, 0.4)]:
            m.write(obj + 4, hp)
            for reg, v in [(UC_X86_REG_ESI, obj), (UC_X86_REG_EDI, 0),
                           (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100)]:
                m.cpu.reg_write(reg, v)
            m.cpu.emu_start(0x7ee8cd, 0x7ee91b, count=60)
            self.assertEqual(m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 8), struct.pack('<ff', rate, rate))

    def test_nugol_states(self):
        """执行 7EDC10 → 7EC730 原状态分派，记录主体、附层、定时参数与嵌套状态请求。"""
        m = OriginalGameWindows()
        obj, vt, table, args = [m.manager + n for n in (0, 0x4000, 0x7000, 0x8000)]
        m.write(obj, vt)
        m.write(obj + 0x1d8, 1085)
        m.write(obj + 0x1b2c, table, table + 14*4)
        m.write(table, *[table + 0x100 + i*16 for i in range(14)])
        m.write(vt + 0x3b0, 0x7a6ff0)
        m.write(args + 4, args + 32)
        calls = []

        def capture(cpu, address, size, user):
            """捕捉虚方法入口的栈参。"""
            offset, size = user
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append((offset, [m.read(sp + 4*i + 4) for i in range(size)]))

        for off, count in [(0x23c, 0), (0xfc, 1), (0x104, 10), (0x1d8, 1), (0x118, 4),
                           (0x2a0, 5), (0x2a4, 0), (0x108, 1), (0x36c, 1), (0x368, 1),
                           (0xad9bc0, 1), (0xbc3c70, 0), (0xbc3bf0, 2), (0x50ef20, 4)]:
            addr = off if off > 0x10000 else vt + 0x1000 + off*4
            if off < 0x10000:
                m.write(vt + off, addr)
            m.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', obj if off == 0x368 else 0) + b'\xc2' + struct.pack('<H', count*4))
            m.cpu.hook_add(UC_HOOK_CODE, capture, (off, count), begin=addr, end=addr)

        def run(state, slot=0, entry=0x7edc10):
            """从外层换态入口进入，保留父类分支和真实 ETC 寻址。"""
            calls.clear()
            m.write(args + 32, slot)
            m.call(entry, obj, state, args, 0, 0)

        def parameters(off):
            """取原调用的参数行。"""
            return [v for k, v in calls if k == off]

        for slot, next_state in [(1, 19), (2, 23)]:
            run(8, slot)
            self.assertEqual(parameters(0x2a0)[0][0], next_state)
        for state, body, layer, timer in [(19, 5, None, None), (20, 6, 12, 0), (21, 7, None, None),
                                           (23, 5, None, None), (24, 6, 13, 5)]:
            run(state)
            self.assertEqual(parameters(0xfc), [[m.read(table + 4 * body)]])
            self.assertEqual(parameters(0x1d8), [] if timer is None else [[timer]])
            self.assertEqual(parameters(0x104), [] if layer is None else [[100, m.read(table + 4 * layer), 0, 0, 0, 0, 0, 0, 0, 1]])

        # 只执行父类的动画选择。HP 恢复表由独立的游戏端状态用例检查。
        for state, body in [(17, 0), (18, 1)]:
            run(state, entry=0x7ec730)
            self.assertEqual(parameters(0xfc), [[m.read(table + 4 * body)]])
            layers = [(row[0], row[1]) for row in parameters(0x104)]
            self.assertEqual(layers, [] if state == 17 else [
                (0xffffff9c, m.read(table + 4 * 11)), (100, m.read(table + 4 * 10))])

    def test_nugol_draw(self):
        """执行原 7EAFD0，记录前后景槽、主体相对次序、世界投影和固定翻面。"""
        m = OriginalGameWindows()
        obj, vt, table = [m.manager + n for n in (0, 0x4000, 0x7000)]
        m.write(obj, vt)
        m.write(obj + 0x1b2c, table, table + 14*4)
        m.write(table, *[table + 0x100 + i*16 for i in range(14)])
        m.write(vt + 0x3b0, 0x7a6ff0)
        m.write(vt + 0x23c, vt + 0x1000)
        m.write(vt + 0x38c, vt + 0x1100)
        m.write(vt + 0xfc, vt + 0x1200)
        calls = []

        def draw(cpu, address, size, data):
            """在绘制器边界记录主体或动画指针和后三个参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append((cpu.reg_read(UC_X86_REG_ECX), *[m.read(sp + i) for i in (8, 12, 16)]))

        for addr, pop in [(vt + 0x1100, 0), (vt + 0x1200, 4), (0xadabe0, 0),
                          (0x5052d0, 16), (0xad9230, 16)]:
            m.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
        for addr in (0x5052d0, 0xad9230):
            m.cpu.hook_add(UC_HOOK_CODE, draw, begin=addr, end=addr)
        m.cpu.mem_write(vt + 0x1000, b'\x8b\x41\x04\xc3')
        for underground, state in [(0, 0), (0, 20), (0, 18), (1, 0), (1, 17)]:
            m.write(obj + 0x3020, underground)
            m.write(obj + 4, state)
            for front in (0, 1):
                calls.clear()
                m.call(0x7eafd0, obj, front, 399, 220, 0)
                expected = [(obj, 399, 220, 0)]
                if not underground or state == 17:
                    expected.insert(front, (m.read(table + 4*(9-front)), 399, 220, 1))
                self.assertEqual(calls, expected, (underground, state, front))

    def test_nugol_laser(self):
        """执行 6C8650 的 +104 注册循环，核对 30546 的每段两层与偏移。"""
        m = OriginalGameWindows()
        obj, vt, table = [m.manager + n for n in (0, 0x4000, 0x7000)]
        m.write(obj, vt)
        m.write(obj + 0xf4, table)
        m.write(table, 100, 101, 102)
        m.write(vt + 0x104, vt + 0x1000)
        m.cpu.mem_write(vt + 0x1000, b'\xc2\x28\x00')
        calls = []

        def attach(cpu, address, size, data):
            """分别记录图层、动画指针和两个偏移。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append(tuple(m.read(sp + i) for i in (4, 8, 12, 16)))

        m.cpu.hook_add(UC_HOOK_CODE, attach, begin=vt + 0x1000, end=vt + 0x1000)
        m.write(m.stack, 0, 30)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ECX, obj)
        m.cpu.emu_start(0x6c8650, 0x6c86d9, count=3000)
        self.assertEqual(calls, [(0, 100, 0, 0)] +
                         [(0, a, i * 100, 0) for i in range(30) for a in (101, 102)])

    def test_game(self):
        """检查模板、三维框、战斗实例和 854×480 的双向绘制。"""
        cargo = ['cargo']
        for package in ('dnf-game', 'dnf-client'):
            for setting in ('opt-level=0', 'debug=0'):
                cargo.extend(['--config', f'profile.test.package.{package}.{setting}'])
        subprocess.run([*cargo, 'test', '--locked', '--offline', '-p', 'dnf-game', '-p', 'dnf-client',
                        '--lib', '--', 'monster_scale', 'monster_height', 'tau_beast', 'rebirth_zealot',
                        'purgatory_zombie', 'hakudo', 'nugol', 'underfoot_light_and_hammer', 'underfoot_souleater',
                        'monster_salvo_peer', 'spine_starfish', 'summoner_monsters_king', 'vilmark_cow', 'vilmark_robot', 'screaming_cave'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
