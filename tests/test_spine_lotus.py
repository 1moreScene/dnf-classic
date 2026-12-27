"""核对长脚罗特斯的 EXE 原调用、两份 PVF、重新打包的音效和实际战斗。"""
import struct
import subprocess
import unittest
from ctypes import c_int32

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
from spine_lotus_resources import prepare, load_sources
import test_expeller
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP


class Lotus(unittest.TestCase):
    """隔离同版 CNLotus，保留 EXE 实际附层选择、原槽号和参数向量。"""

    def test_natural_mode(self):
        """820410 连续检查四次。只模拟外部控制、状态、随机和请求接手，保留原顺序、除数及阈值。"""
        from audit_monster_behavior import declarations
        mob = declarations(Archive.open(ROOT / 'dnf-client/Script.pvf').read('monster/lotus/lotus.mob'))
        rates = list(map(int, mob['[int data]'][0]))
        self.assertEqual(rates, [10, 10, 10, 10])
        m = OriginalGameWindows()
        obj, vt, data = m.manager, 0xe37f94, 0x2030000
        m.write(obj, vt)
        m.write(obj + 0x3008, *rates)
        m.write(obj + 0x22dc, 0)
        self.assertEqual(m.read(vt + 0x60c), 0x820410)
        calls, draws, requests = [], [], []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        stub(0x50b180)
        stub(0x81efd0)
        stub(m.read(vt + 0x618), 1)
        request = m.read(vt + 0x2a0)
        stub(request, 5)
        for i, address in enumerate((0x4a8e70, m.read(vt + 0x2a8), m.read(vt + 0x23c), 0x92b830)):
            m.cpu.mem_write(address, struct.pack('<BIB', 0xa1, data + 4*i, 0xc3))

        def draw(cpu, pc, size, user):
            """每次实际调用才使用下一个测试值。"""
            m.write(data + 12, draws.pop(0))

        def submit(cpu, pc, size, user):
            """读取原 407070 构成的单元素向量，模拟 +2A8 对待处理请求的可见性。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            state, vector = m.read(sp + 4), m.read(sp + 8)
            self.assertEqual(m.read(vector + 8) - m.read(vector + 4), 4)
            requests.append((state, m.read(m.read(vector + 4))))
            m.write(data + 4, state)

        m.cpu.hook_add(UC_HOOK_CODE, draw, begin=0x92b830, end=0x92b830)
        m.cpu.hook_add(UC_HOOK_CODE, submit, begin=request, end=request)
        for control, pending, current, hit in (
            (0, 0, 0, None), (1, 8, 0, None), (1, 0, 8, None),
            (1, 0, 0, 0), (1, 0, 0, 1), (1, 0, 0, 2), (1, 0, 0, 3), (1, 0, 0, 4),
        ):
            calls.clear()
            requests.clear()
            if hit is not None:
                draws.extend([310] * hit + ([309] if hit < 4 else []))
            m.write(data, control, pending, current)
            m.call(0x820410, obj)
            self.assertEqual(calls[:2], [(0x50b180,), (m.read(vt + 0x618), 23)])
            self.assertEqual(calls[-1], (0x81efd0,))
            self.assertEqual(requests, [(8, 12 + hit)] if hit is not None and hit < 4 else [])
            self.assertFalse(draws)

    def test_natural_candidates(self):
        """从原 MOB 和 ANI 还原各行，执行原 50B76C 枚举、505800 判定、504E30 范围及 +2A0 入参。"""
        from audit_monster_behavior import declarations
        from reference_ani import parse
        from test_monster_control import OriginalMaster
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        mob = declarations(pvf.read('monster/lotus/lotus.mob'))
        motions = mob['[attack motion]'][0]
        kinds = list(map(int, mob['[attack kind]'][0]))
        self.assertEqual((len(motions), len(kinds)), (17, 17 * 12))
        u = OriginalMaster()
        c = u.cpu
        row, target, random = 0x2060000, 0x2061000, 0x2062000
        u.write(u.obj + 0x2610, row, row + 17 * 96)
        u.write(u.obj + 0x1b1c, u.arr, u.arr + 17 * 4)
        u.write(u.obj + 0x25fc, -1)
        u.write(u.world + 0x90, u.arr, u.arr + 4)
        u.write(u.arr, target)
        for offset, original in [(0x6ac, 0x50b660), (0x62c, 0x505800), (0x6bc, 0x504e30)]:
            self.assertEqual(u.read(0xe37f94 + offset), original)
            u.write(u.table + offset, original)
        # 与 test_ai_attack_area 共用同一目标头布局，宽 20、深 12，坐标由下面的样本决定。
        for slot, code in {
            0x98: '8b4104 c3', 0x9c: '8b4108 c3', 0xcc: '8b4118 c3',
            0x1d0: '31c0 c3', 0x208: 'b814000000 c3', 0x20c: 'b80c000000 c3',
            0x23c: '31c0 c3', 0x400: '31c0 c3', 0x46c: 'b001 c20400', 0x488: '31c0 c20400',
        }.items():
            address = 0x2063000 + slot * 8
            u.write(u.table + slot, address)
            c.mem_write(address, bytes.fromhex(code))
        c.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        c.mem_write(0x4fb700, bytes.fromhex('b001 c20400'))
        c.mem_write(0x4f8df0, bytes.fromhex('31c0 c3'))
        c.mem_write(0x4a8e70, bytes.fromhex('b001 c3'))
        c.mem_write(0x92b830, struct.pack('<BIB', 0xa1, random, 0xc3))
        for i, motion in enumerate(motions):
            block = row + 96*i
            rates = kinds[12*i:12*i + 12]
            self.assertEqual(rates, ([30, 0, 0, 1] if i < 12 else [0, 50, 0, 1] if i == 16 else [0]*4) + [0]*8)
            u.write(block, rates[3])
            for j, rate in enumerate(rates[:3]):
                c.mem_write(block + 8 + 8*j, struct.pack('<f', rate))
            outer = [0]*4
            for frame in parse(pvf.read('monster/lotus/' + motion.lower()))['frames']:
                for box in frame['boxes']:
                    if box['tag'] == '[ATTACK BOX]':
                        x, y, _, w, h, _ = box['value']['value']
                        outer = list(map(max, outer, [x + w, -x, -y, y + h]))
            for j, edge in enumerate(outer):
                u.write(block + 0x28 + 16*j, edge)
            for delta in (5, 6):
                u.write(target, u.table, 500 - outer[0] - delta, 100, 0x111)
                for n in (0, 2999, 3000, 4999, 5000):
                    u.write(random, n)
                    expected = n < 5000 if i == 16 else i < 12 and delta == 5 and n < 3000
                    self.assertEqual(u.call(0x505800, u.obj, i) & 255, expected, (i, delta, n))
        # 精神攻击通过第二列，前十二行在同一站位都通过第一列。最后一次抽取实际候选数组。
        u.write(target, u.table, 400, 100, 0x111)
        for n, expected in enumerate([*range(12), 16]):
            u.write(random, n)
            c.reg_write(UC_X86_REG_EBP, u.stack)
            c.reg_write(UC_X86_REG_ESP, u.stack - 0x100)
            c.reg_write(UC_X86_REG_ESI, u.obj)
            c.emu_start(0x50b76c, 0x50b83f, count=30000)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x50b83f)
            sp = c.reg_read(UC_X86_REG_ESP)
            vector = u.read(sp + 4)
            self.assertEqual((u.read(sp), u.read(vector + 8) - u.read(vector + 4), u.read(u.read(vector + 4))),
                             (8, 4, expected))

    def test_animations(self):
        """820750 初始化，81EA40 全部攻击动作及连击，保留 +3B0，拦截 +104、+108、+118。"""
        m = OriginalGameWindows()
        obj, vt, slots = m.manager, 0xe37f94, 0x2020000
        m.write(obj, vt)
        ptrs = [0x2030000 + 0x100 * i for i in range(36)]
        m.write(obj + 0x1b2c, slots, slots + len(ptrs) * 4)
        m.write(slots, *ptrs)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        add, remove, sound = (m.read(vt + offset) for offset in (0x104, 0x108, 0x118))
        stub(add, 10)
        stub(remove, 1)
        stub(sound, 4)

        def layers():
            """解析实际参数，核对无偏移、速度继承和附加动画下标。"""
            actual = []
            for addr, *args in calls:
                if addr == add:
                    self.assertEqual(args[2:], [0] * 7 + [1])
                    actual.append((ptrs.index(args[1]), c_int32(args[0]).value))
            return actual

        arms = [-600, -100, 200, 300]
        effects = [-590, -90, 210, 310]
        # 仅执行构造入口至最后一次挂层，略过后续的 MOB 和资源管理器。
        m.cpu.reg_write(UC_X86_REG_ECX, obj)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x820750, 0x82095b, count=10000)
        self.assertEqual(layers(), list(enumerate([-500, -400, -300, -100, -100])) + list(enumerate(arms, 10)))
        # 与入态时的 81EA40 分开，核对 820B30 按当前槽分派的实际更新入口。
        branches = [m.read(0x820de0 + 4*i) for i in m.cpu.mem_read(0x820df8, 17)]
        self.assertEqual(branches, [0x820b86]*8 + [0x820c1a, 0x820bc9]
                         + [0x820bc2]*2 + [0x820c54]*4 + [0x820cf2])
        for slot in range(17):
            for mode in ([-1, 1] if slot < 8 else [-1]):
                calls.clear()
                m.write(obj + 0x302c, mode)
                m.call(0x81ea40, obj, slot)
                sounds = [bytes(m.cpu.mem_read(c[1], 64)).decode('utf-16le', 'replace').split('\0')[0]
                          for c in calls if c[0] == sound]
                if slot < 8 or slot == 9:
                    self.assertEqual(sounds, ['TRAP_OCTOPUS_SWING'], (slot, mode))
                elif slot == 8:
                    self.assertEqual(sounds, ['LOTUS_TWIST', 'LOTUS_READY'])
                elif 12 <= slot <= 15:
                    self.assertEqual(sounds, ['LOTUS_READY'])
                else:
                    self.assertEqual(sounds, [])
                expected = []
                idle = [10, 11, 12, 13]
                if slot < 8:
                    arm, length = divmod(slot, 2)
                    index = 32 + arm - 4 * length
                    idle = [10 + arm]
                    expected.append((index, arms[arm]))
                    if mode == -1:
                        expected.append((index - 8, effects[arm]))
                elif slot == 9:
                    expected = list(enumerate(arms, 32))
                elif slot in (10, 11):
                    idle = []
                    expected = [(slot + 8, -200)]
                    self.assertEqual((m.read(obj + 0x3028), m.read(obj + 0x302c)), (6, slot - 10))
                elif slot == 16:
                    expected = [(17, -200), (16, 400)]
                self.assertEqual(layers(), expected, (slot, mode))
                self.assertEqual([ptrs.index(c[1]) for c in calls if c[0] == remove and c[1] in ptrs[10:14]], idle)

    def test_continuation(self):
        """820660 检查控制端和动画末帧，执行原向量构造，读取 +2A0 请求中的攻击下标。"""
        m = OriginalGameWindows()
        obj, vt, body, roll = m.manager, 0xe37f94, 0x2030000, 0x2040000
        m.write(obj, vt)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        stub(m.read(vt + 0x100), 0, body)
        stub(m.read(vt + 0x2a0), 5)
        m.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', roll) + b'\xc3')
        m.cpu.mem_write(0x4a8e70, b'\xa1' + struct.pack('<I', roll+4) + b'\xc3')
        for finished, master in [(0, 1), (1, 0), (1, 1)]:
            m.write(body + 0x168, finished * 0x20)
            for mode, expected in enumerate([(1, 3, 5, 7), (0, 2, 4, 6)]):
                m.write(obj + 0x302c, mode)
                for index, slot in enumerate(expected):
                    m.write(roll, index, master)
                    calls.clear()
                    m.call(0x820660, obj)
                    self.assertEqual(len(calls), 1 + finished * master)
                    if finished and master:
                        _, state, vector, *rest = calls[-1]
                        self.assertEqual((state, m.read(m.read(vector+4)), rest), (8, slot, [0, 0, 0]))

    def test_mind_gate_and_warning(self):
        """在 +238 直接执行冷却边界，核对事件 18 不切换主体，19 对活动对象请求三种异常。"""
        m = OriginalGameWindows()
        obj, vt, data = m.manager, 0xe37f94, 0x2020000
        m.write(obj, vt)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        sound = m.read(vt + 0x118)
        stub(sound, 4)
        m.call(m.read(vt + 0x238), obj, 18, 0, 0, 0)
        self.assertEqual(calls, [(sound, 0xe77d54, 0xffffffff, 0, 0)])
        self.assertEqual(m.cpu.mem_read(0xe77d54, 38), 'TRAP_OCTOPUS_READY\0'.encode('utf-16le'))
        m.write(data, 0, data+8, 16)
        m.cpu.mem_write(0xbc3b90, b'\x8b\x01\xc3')
        branches = []
        def stop(cpu, address, size, user):
            """记录接受和拒绝分支的落点，不继续触发基类攻击。"""
            branches.append(address)
            cpu.emu_stop()

        for address in (0x81fff0, 0x82013d):
            m.cpu.hook_add(UC_HOOK_CODE, stop, begin=address, end=address)
        for elapsed in [0, 4999, 5000, 5001, 6000]:
            m.write(obj+0x3030, elapsed)
            m.call(0x81ffb0, obj, 8, data, 0, 0)
            self.assertEqual(branches.pop(), 0x81fff0 if elapsed > 5000 else 0x82013d)
        self.assertEqual([m.read(0xe77be4 + 4*i) for i in range(3)], [15, 8, 3])
        target, methods = 0x2030000, 0x2040000
        m.write(target, methods)
        m.write(methods+0x434, 0x2050000)
        m.write(methods+0x428, 0x2050010)
        stub(m.read(vt+0x60), 0, 0x2060000)
        stub(0x51cc50, 2, target)
        stub(0xc5ba03, 0, target)
        stub(0x2050000, 1)
        stub(0x2050010, 7)
        stub(0x4a8e70, 0, 1)
        stub(0x9388c0, 5)
        for status in (15, 8, 3):
            calls.clear()
            m.write(data+8, 0x211, 123, status, 0xffff)
            m.call(0x81fd00, obj, 19, data)
            self.assertIn((0x51cc50, 0x211, 123), calls)
            self.assertEqual([args[1] for args in calls if args[0] == 0x2050000], [15, 8, 3])
            self.assertEqual([args[1:4] for args in calls if args[0] == 0x9388c0], [(status, 8, target)])
            self.assertEqual([args[1:5] for args in calls if args[0] == 0x2050010], [(status, 8, obj, 0)])

    def test_last_request(self):
        """在 +238 逐次送入 8。第七次请求进入 50EF20 时已变为 0，并仅撤销一次加速。"""
        m = OriginalGameWindows()
        obj, vt, data = m.manager, 0xe37f94, 0x2020000
        m.write(obj, vt)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        stub(m.read(vt+0x368), 1, 0x2030000)
        stub(m.read(vt+0x36c), 1)
        stub(0x46f410, 1)
        stub(0x402180, 0)
        stub(0x50ef20, 4)
        stub(0x81ea40, 1)
        for mode in [0, 1]:
            m.write(obj+0x3028, 6, mode)
            m.write(data, 0, data+8, 1-mode)
            for remaining in range(6, -1, -1):
                calls.clear()
                m.call(0x81ffb0, obj, 8, data, 0, 0)
                self.assertEqual([c[1] for c in calls if c[0] == 0x50ef20], [8 if remaining else 0])
                self.assertEqual(sum(c[0] == 0x46f410 for c in calls), int(remaining == 0))
                self.assertEqual(m.read(obj+0x302c), mode if remaining else 0xffffffff)

    def test_state_17(self):
        """独立核对状态 17 的分支，强制送入这一状态不能证明本图有请求者。"""
        m = OriginalGameWindows()
        obj, vt = m.manager, 0xe37f94
        m.write(obj, vt)
        m.write(obj+0x302c, -1)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        sound, hurt = (m.read(vt+off) for off in (0x118, 0x2f4))
        self.assertEqual(hurt, 0x7a7030)
        stub(sound, 4)
        stub(hurt, 1)
        stub(0x50ef20, 4)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for previous, new, enable in [(0, 17, 0), (17, 0, 1)]:
            calls.clear()
            m.write(obj+0x1e20, previous)
            m.call(0x81ffb0, obj, new, 0, 0, 0)
            self.assertEqual([c[1] for c in calls if c[0] == hurt], [enable])
            self.assertEqual([c[1] for c in calls if c[0] == sound], [] if enable else [0xe77c90])
        tag = 'LOTUS_LAUGH\0'.encode('utf-16le')
        self.assertEqual(m.cpu.mem_read(0xe77c90, len(tag)), tag)

    def test_death_and_loot(self):
        """81E720 的死亡和领主类型双门，81E9A0 临时改变掉落起点并还原。"""
        m = OriginalGameWindows()
        obj, vt, world = m.manager, 0xe37f94, 0x2020000
        m.write(obj, vt)
        m.write(world+0x114, 0x2060000)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        stub(0x507180, 3)
        stub(m.read(vt+0x60), 0, world)
        stub(0x548e20, 2)
        m.cpu.mem_write(m.read(vt+0x400), bytes.fromhex('8b8100100000 c3'))
        for kind in [0, 1, 2, 3, 8]:
            for dead in [0, 1]:
                calls.clear()
                m.write(obj+0x1000, dead)
                m.write(obj+0x2268, kind)
                m.call(m.read(vt+0x410), obj, 0, 0, 0)
                self.assertEqual(calls[0], (0x507180, 0, 0, 0))
                self.assertEqual((0x548e20, 4, 1000) in calls, bool(dead and kind in (3, 8)))
        stub(m.read(vt+0x9c), 0, 120)
        stub(m.read(vt+0xa0), 0, 30)
        m.cpu.mem_write(m.read(vt+0x98), bytes.fromhex('8b8100100000 c3'))
        stub(m.read(vt+0x8c), 3)
        # 记录 +8C 的同时仅替换物理写入，回读仍由原 +674 调用。
        m.cpu.mem_write(m.read(vt+0x8c), bytes.fromhex('8b442404 898100100000 c20c00'))
        stub(0x511230, 8)
        m.write(obj+0x1000, 500)
        calls.clear()
        m.call(m.read(vt+0x674), obj, *range(8))
        self.assertEqual([c[1:] for c in calls if c[0] == m.read(vt+0x8c)], [(270, 120, 30), (500, 120, 30)])
        self.assertEqual(m.read(obj+0x1000), 500)

    def test_original_resources(self):
        """逐项核对客户端两份 PVF 的罗特斯资源，重新计算增量音效包。"""
        source = Archive.open(load_sources()['client'] / 'Script.pvf')
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')
        contents = [{p for p in pvf.by_path if p.startswith('monster/lotus/')} for pvf in (source, local)]
        self.assertTrue(contents[0])
        self.assertEqual(*contents)
        for path in contents[0]:
            self.assertEqual(source.read(path), local.read(path), path)
        prepare(check=True)

    def test_runtime(self):
        """真实房间的十七槽、两端状态、精神攻击、触手和落石增援。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', '--',
                        'spine_lotus', 'monster_salvo_mind', 'monster_salvo_lotus_grab',
                        'monster_salvo_starfish', 'monster_salvo_leg_peer', 'monster_salvo_peer'],
                       check=True, cwd=ROOT)

    def test_pixels(self):
        """核对三图踩触、雷沃斯双向收包，以及罗特斯起手、命中与收尾的镜像、裁剪、缩放及局部刷新。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package."*".opt-level=0',
                        '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        '--config', 'profile.dev.package.dnf-client.opt-level=0',
                        '--config', 'profile.dev.package.dnf-pvf.opt-level=0',
                        'test', '--locked', '--offline', '-p', 'dnf-client', '--lib', '--',
                        'spine_lotus_pixels', 'spine_trigger_rooms', 'spine_wisp_scene'], check=True, cwd=ROOT)


if __name__ == '__main__':
    unittest.main()
