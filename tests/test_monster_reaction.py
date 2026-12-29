"""核对怪物受击、硬直、动作速度以及原版派生构造器的倒地阶段。"""
import posixpath
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from test_dungeon import Archive, PVF
from test_hit_reaction import OriginalHitReaction
from town_area_resources import parse
from test_monster_control import OriginalMaster


class NativeMonsterReaction(unittest.TestCase):
    """对象、字段包装和外部请求接口由夹具提供，执行映像中原有的算术和分支。"""

    def test_all_constructor_frames(self):
        """按整份 monster.lst 重放工厂和双写指令，核对 Rust 实际使用的完整分派表。"""
        from monster_reaction_evidence import OUTPUT, generate
        self.assertEqual(OUTPUT.read_text('utf8'), generate())

    def test_down_animation_catalog(self):
        """独立展开全部 MOB 的 ANI 和 ACT，保证恢复段无需再播放浮空的长帧。"""
        from monster_reaction_evidence import Constructors
        pvf = Archive.open(PVF)
        registry = pvf.read('monster/monster.lst').decode('cp949')
        paths = {int(i): 'monster/' + name.lower()
                 for i, name in re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', registry)}
        machine = Constructors()
        frames = {i: machine.frames(entry)[2] for entry, ids in machine.collect(paths).items() for i in ids}
        motions = actions = long_clips = 0
        for index, path in paths.items():
            mob = pvf.read(path)
            match = re.search(rb'\[down (motion|action)\]\s+\x60([^\x60]+)\x60', mob)
            if not match:
                continue
            name = match[2].decode('cp949').lower().replace('\\', '/')
            ani = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
            if match[1] == b'action':
                actions += 1
                body = re.search(rb'\[BASE ANI\]\s+\x60([^\x60]+)\x60', pvf.read(ani))[1]
                ani = posixpath.normpath(posixpath.join(posixpath.dirname(ani), body.decode('cp949').lower()))
            else:
                motions += 1
            declared = re.findall(rb'\[lie frame\]((?:\s+-?\d+){5})', mob)
            fallback = tuple(map(int, declared[-1].split())) if declared else (0,) * 5
            first = frames.get(index, fallback)[4]
            delays = [next((p['value']['value'] for p in f['parameters'] if p['tag'] == '[DELAY]'), 0)
                      for f in parse(pvf.read(ani))['frames']]
            long_clips += max(delays) >= 10000
            self.assertFalse(any(ms >= 10000 for ms in delays[first:]), (index, ani, first, delays))
        self.assertEqual((len(paths), len(frames), motions, actions, long_clips), (656, 260, 336, 184, 306))

    def setUp(self):
        """核对怪物虚表中的受击和攻速入口，另记录状态请求。"""
        self.u = u = OriginalMaster()
        for offset, entry in ((0x274, 0x848530), (0x404, 0x4be410), (0x540, 0x4c9960),
                              (0x398, 0x4bb3e0), (0x4bc, 0x4c8f20), (0x5b4, 0x4c9170)):
            self.assertEqual(u.read(0xdfce74 + offset), entry)
        for offset, address, code in ((0x434, 0x1300, '31c0 c20400'),
                                      (0x2a0, 0x1320, '8b442404 894104 c21400')):
            u.write(u.table + offset, u.table + address)
            u.cpu.mem_write(u.table + address, bytes.fromhex(code))

    def execute(self, start, end, esi=None):
        """保留原局部变量寻址，限制执行步数并检查停点。"""
        u = self.u
        for register, value in ((UC_X86_REG_EBP, u.stack), (UC_X86_REG_ESP, u.stack - 0x500),
                                (UC_X86_REG_ESI, u.obj if esi is None else esi)):
            u.cpu.reg_write(register, value)
        u.cpu.emu_start(start, end, count=5000)
        self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_stun_reaction(self):
        """执行原硬直结束和倒地恢复分支，核对状态九请求、水平速度与方向参数。"""
        u = self.u
        self.assertEqual(u.read(u.table + 0x5b8), 0x7a6b50)
        # 控制端、存活、仅有槽 3。保留 7A6B50 的实际状态查询和起身判定。
        u.cpu.mem_write(0x4a8e70, bytes.fromhex('b801000000 c3'))
        u.write(u.table + 0x400, u.table + 0x1400)
        u.cpu.mem_write(u.table + 0x1400, bytes.fromhex('31c0 c3'))
        u.cpu.mem_write(u.table + 0x1300, bytes.fromhex('837c240403 0f94c0 c20400'))
        u.write(u.obj + 0x1f74, 375)
        u.write(u.obj + 0x1e28, 374)
        self.execute(0x4cc623, 0x4cd007)
        u.write(u.obj + 0x1e28, 375)
        for start, stop, args in (
            (0x4cc623, 0x4cc665, [9, 0, 3, 0, 0]),
            (0x4c9660, 0x4c96d7, [9, 0, 3, 0, 0]),
            (0x4cba6e, 0x4cba7e, [0, 0, 0, 0, 0, 0]),
            (0x4cba84, 0x4cba94, [1, 0, 0, 0, 0, 0]),
            (0x4cbabc, 0x4cbac6, [4, 4, 0]),
        ):
            with self.subTest(branch=hex(start)):
                u.cpu.reg_write(UC_X86_REG_ECX, u.obj)
                self.execute(start, stop)
                sp = u.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual([u.read(sp + i * 4) for i in range(len(args))], args)

    def status_timer(self):
        """给异常槽绑定怪物与一条实例，仅替换计时器读写与挣脱开关。"""
        u = self.u
        slot = u.arr + 0x100
        u.write(slot + 0x30, u.obj)
        u.write(slot + 0x38, u.arr, u.arr + 0xec)
        u.cpu.mem_write(0xbc3b80, bytes.fromhex('8b01 c3'))
        u.cpu.mem_write(0xbc3dc0, bytes.fromhex('c70101000000 c3'))
        u.cpu.mem_write(0xbc3e40, bytes.fromhex('c70100000000 c3'))
        u.write(u.table + 0x494, u.table + 0x1400)
        u.cpu.mem_write(u.table + 0x1400, bytes.fromhex('c20400'))
        return slot

    def test_frozen_pose(self):
        """冰冻和石化直接请求固定动作，已有或待收状态九则不重复请求。"""
        u = self.u
        slot = self.status_timer()
        u.cpu.mem_write(u.table + 0x1300, bytes.fromhex('8b442404 8b448110 c20400'))
        for kind, entry, call, skip, release, stand in (
            (1, 0x525cd3, 0x525d09, 0x525d0f, 0x529431, 0x529467),
            (7, 0x5271af, 0x5271e5, 0x5271eb, 0x527c3d, 0x527c6c),
        ):
            u.write(u.obj + 0x10 + 4 * kind, 1)
            self.execute(0x4be65b, 0x4be709)
            for current, pending in ((0, 0), (3, 0), (4, 0), (0, 3), (0, 4), (4, 9), (9, 0)):
                u.write(u.obj + 0x1e20, current)
                u.write(u.obj + 0x484, pending)
                if 9 in (current, pending):
                    self.execute(entry, skip, slot)
                    u.cpu.reg_write(UC_X86_REG_EDI, 0)
                    self.execute(release, stand, slot)
                    expected = 0
                else:
                    self.execute(entry, call, slot)
                    expected = 9
                sp = u.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual([u.read(sp + i * 4) for i in range(5)], [expected, 0, 0, 0, 0])
            u.write(u.obj + 0x10 + 4 * kind, 0)
        self.execute(0x4be65b, 0x4be683)

    def test_sleep_wait(self):
        """睡眠在受击期间不覆盖当前或待收动作，只有进入倒地后才恢复计时。"""
        u = self.u
        slot = self.status_timer()
        for current, pending, stop, paused in (
            (3, 0, 0x528c16, 1), (0, 3, 0x528c16, 1), (0, 4, 0x528c16, 1),
            (0, 0, 0x528b9a, 1), (4, 0, 0x528b21, 0), (4, 0, 0x528c18, 0),
        ):
            u.write(u.obj + 0x1e20, current)
            u.write(u.obj + 0x484, pending)
            self.execute(0x528aee, stop, slot)
            self.assertEqual(u.read(u.arr), paused, (current, pending))

    def test_stun_timer(self):
        """观察当前和待收动作、首次恢复以及再受击。"""
        u = self.u
        slot = self.status_timer()
        for current, pending, request, paused, resumed in (
            (4, 0, 0, 1, 0), (3, 0, 0, 1, 0), (5, 0, 0, 1, 0),
            (0, 3, 0, 1, 0), (0, 4, 0, 1, 0), (0, 5, 0, 1, 0),
            (0, 9, 0, 1, 0), (0, 0, 9, 1, 0), (9, 0, 0, 0, 1),
            (4, 0, 0, 0, 1), (3, 0, 0, 0, 1), (9, 0, 0, 0, 1),
        ):
            u.write(u.obj + 4, 0)
            u.write(u.obj + 0x1e20, current)
            u.write(u.obj + 0x484, pending)
            self.execute(0x52988c, 0x529b5d, slot)
            self.assertEqual((u.read(u.obj + 4), u.read(u.arr), u.read(slot + 0xa8) & 255),
                             (request, paused, resumed), (current, pending))
        u.cpu.reg_write(UC_X86_REG_EDI, 0)
        self.execute(0x5294c6, 0x529500, slot)
        self.assertEqual(u.cpu.mem_read(u.cpu.reg_read(UC_X86_REG_ESP), 20), bytes(20))

    def test_bounce_descent(self):
        """人偶师的两项反弹帧为 3、2，下降分支按前一项加一定位，同值则不定位。"""
        u = self.u
        u.write(u.table + 0x110, u.table + 0x1400)
        u.cpu.mem_write(u.table + 0x1400, bytes.fromhex('31c0 c3'))
        for start, end in ((3, 2), (2, 3), (2, 2)):
            u.write(u.obj + 0x1fa8, start)
            u.write(u.obj + 0x1fb0, end)
            u.cpu.reg_write(UC_X86_REG_EBX, start)
            self.execute(0x4cca05, 0x4cca6e if start == end else 0x4cca65)
            if start != end:
                self.assertEqual(u.read(u.cpu.reg_read(UC_X86_REG_ESP)), start + 1)

    def test_down_constructor_frames(self):
        """执行 7C22C0 的编号分派和派生构造，逐一核对两份阶段帧，停在后续字符串调用前。"""
        u = self.u
        # 只替换分配、已完成的基类构造、随机数和各自的非动作初始化。
        u.cpu.mem_write(0x401e80, b'\xb8' + struct.pack('<I', u.obj) + b'\xc3')
        u.cpu.mem_write(0x7ae530, bytes.fromhex('c20800'))
        u.cpu.mem_write(0x92b830, bytes.fromhex('31c0 c3'))
        for entry in (0x837920, 0x8473c0, 0x83ea00, 0x85b4c0, 0x853330, 0x85ca50):
            u.cpu.mem_write(entry, b'\xc3')
        u.write(0x1298bc8, u.world, 0)
        copies = (u.arr, u.arr + 0x100)
        u.write(u.world + 0x44, *copies)
        for i in range(5):
            u.write(u.obj + 0x1f9c + i * 8, i)
        for end, indices in (
            (0x838bb2, (210, 211, 212, 50001, 50033, 50501, 55003, 55011, 60114)),
            (0x848106, (6, 40003, 41003, 50004)),
            (0x83f166, (12, 908)),
            (0x85c59d, (5001, 50000)),
            (0x854392, (5002,)),
            (0x85e2b6, (5004,)),
        ):
            for index in indices:
                with self.subTest(index=index):
                    for base in copies:
                        u.cpu.mem_write(base, bytes(20))
                    u.write(u.stack, u.stop, index, 18, 0, 0)
                    u.cpu.reg_write(UC_X86_REG_ESP, u.stack)
                    u.cpu.emu_start(0x7c22c0, end, count=1000)
                    self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), end)
                    for base in copies:
                        frames = [u.read(addr) ^ addr for addr in range(base, base + 20, 4)]
                        self.assertEqual(frames, [2, 2, 2, 3, 4])

    def test_immediate_damage_reaction(self):
        """执行 6BE920 的标志写入、6BE9D0 的实例覆盖、ATK 复制和怪物受击分支。"""
        u = self.u
        for offset, entry in ((0x374, 0x6be9d0), (0x1a4, 0x4fd250), (0x1a8, 0x43e3b0)):
            self.assertEqual(u.read(0xd56f7c + offset), entry)
        # 追加伤害、感电、灼伤、石化破碎、反伤，分别核对传参及调用目标。
        for push, call, flag in ((0x46d469, 0x46d484, 0), (0x5270f2, 0x527104, 0),
                                 (0x52773f, 0x527751, 0), (0x527dd4, 0x527de4, 1),
                                 (0x46e52b, 0x46e53d, 1)):
            self.assertEqual(u.cpu.mem_read(push, 2), bytes([0x6a, flag]))
            self.assertEqual(u.cpu.mem_read(call, 5), struct.pack('<Bi', 0xe8, 0x6be920 - call - 5))
        for flag in (1, 0):
            u.write(u.stack + 8, u.arr)
            u.write(u.stack + 0x14, flag)
            self.execute(0x6be9af, 0x6be9c6)
            self.assertEqual(u.read(u.arr), 18)
            self.assertEqual(u.cpu.mem_read(0x10dd490 + 16, 1), bytes([flag]))
            u.cpu.reg_write(UC_X86_REG_EBX, 0x10dd490)
            u.cpu.reg_write(UC_X86_REG_EDI, 18)
            u.write(u.obj + 0x5d8 + 0xec, 3)
            self.execute(0x6be9fd, 0x6bea45)
            u.cpu.reg_write(UC_X86_REG_EDI, u.obj + 0x5d8)
            self.execute(0x4b00d3, 0x4b00ed)
            self.assertEqual(u.read(u.obj + 0xec), 3 if flag else 0)
            u.cpu.reg_write(UC_X86_REG_EAX, u.obj)
            self.execute(0x4be45b, 0x4be4a3 if flag else 0x4be758)

    def test_monster_position_search(self):
        """核对怪物控制端的解困参数，并执行方向 5 落入失败返回的原分支。"""
        u = self.u
        self.assertEqual(u.read(0xdfce74 + 0x17c), 0x506f50)
        self.assertEqual(u.read(0xdfce74 + 0xbc), 0x4a61a0)
        self.assertEqual(u.cpu.mem_read(0x506fbb, 9), struct.pack('<BBBBBi', 0x6a, 3, 0x6a, 5, 0x68, 300))
        self.assertEqual(u.cpu.mem_read(0x506fe4, 6), bytes.fromhex('ff97bc000000'))
        u.cpu.reg_write(UC_X86_REG_EAX, 5)
        self.execute(0x4a646a, 0x4a6386)

    def test_stuck_layers(self):
        """核对 STUCK 虚表入口、两个资源、文字的高度偏移和 PVF 时长。"""
        u = self.u
        pvf = Archive.open(PVF)
        self.assertEqual(u.read(0xdfce74 + 0x328), 0x4fe900)
        for push, name, duration in (
            (0x4fe9a1, 'Character/Swordman/Effect/Animation/Guard/Spark.ani', 250),
            (0x4fea4f, 'Common/HitEffect/Animation/Stuck.ani', 600),
        ):
            self.assertEqual(u.cpu.mem_read(push, 1), b'\x68')
            string = (name + '\0').encode('utf-16le')
            self.assertEqual(u.cpu.mem_read(u.read(push + 1), len(string)), string)
            clip = parse(pvf.read(name.lower()))
            self.assertEqual(sum(p['value']['value'] for f in clip['frames']
                                 for p in f['parameters'] if p['tag'] == '[DELAY]'), duration)
        self.assertEqual(u.cpu.mem_read(0x4feac9, 3), bytes.fromhex('83c11e'))

    def test_goblin_hit_frames(self):
        """核对两套受击动作的保留帧和受击框，防止把 10000 毫秒作为硬直时间。"""
        pvf = Archive.open(PVF)
        for name in ('damage1', 'damage2'):
            clip = parse(pvf.read(f'monster/goblin/animation_goblin2/{name}.ani'))
            frame, = clip['frames']
            self.assertIn('[DAMAGE BOX]', {box['tag'] for box in frame['boxes']})
            self.assertEqual([p['value']['value'] for p in frame['parameters'] if p['tag'] == '[DELAY]'], [10000])

    def test_knockback_clock(self):
        """用实际恢复值 500 及普通 100% 受击生成原硬直时长，并作为退出条件的输入。"""
        u = self.u
        result = OriginalHitReaction().knockback(
            dict(kind=0, no_push=False, push_enabled=True, hit_scale=1, recovery=500,
                 recovery_multiplier=1, damage_motion_bonus=0, attacker_recovery_reduction=0),
            dict(recovery_max=2000, delay_max_ms=500, delay_min_ms=0))
        self.assertEqual(result, dict(speed=400, acceleration=-2666, duration_ms=375))
        u.write(u.obj + 0x1f74, result['duration_ms'])
        for elapsed in (0, 374, 375, 376):
            u.write(u.obj + 0x1e28, elapsed)
            u.write(u.obj + 4, 3)
            self.execute(0x4cc623, 0x4cd007)
            self.assertEqual(u.read(u.obj + 4), 3 if elapsed < result['duration_ms'] else 0)

    def test_second_hit(self):
        """仍在硬直中再次受击，原版切换另一受击主体。"""
        u = self.u
        u.write(u.obj + 0x1e20, 3)
        for previous in (0, 1):
            u.write(u.obj + 0x1f70, previous)
            self.execute(0x4c1edb, 0x4c1f16)
            self.assertEqual(u.read(u.stack - 0x20), 1 - previous)

    def test_walking_parameters(self):
        """执行 4CA1AF 取轴参数直至 4BC 调用前，保留原 450、浮点常量和整数截断。"""
        u = self.u
        calls = []

        def record(cpu, address, size, data):
            """保存设置轴参数的六个栈实参。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            calls.append(struct.unpack('<6i', cpu.mem_read(stack + 4, 24)))

        self.assertEqual(u.read(0xdfce74 + 0x450), 0x7a69d0)
        u.write(u.table + 0x450, 0x7a69d0)
        setter = u.table + 0x1380
        u.write(u.table + 0x4b0, setter)
        u.cpu.mem_write(setter, bytes.fromhex('c21800'))
        u.cpu.hook_add(UC_HOOK_CODE, record, begin=setter, end=setter)
        self.execute(0x4ca1af, 0x4ca249)
        self.assertEqual(calls, [(0, 143, 119, 1, 0, 0), (1, 114, 95, 1, 0, 0)])
        stack = u.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<4i2f', u.cpu.mem_read(stack, 24)), (1, 0, 1000, 1000, 1., 1.))

    def test_attack_rate_sources(self):
        """在 4BC 调用前读取两个来源、两个固定值和两个单精度倍率。"""
        u = self.u
        self.execute(0x4cb87c, 0x4cb898)
        stack = u.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<4i2f', u.cpu.mem_read(stack, 24)), (2, 2, 1000, 1000, 1., 1.))
