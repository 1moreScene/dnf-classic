"""用本地客户端的三条难度路径和两个速度读取函数核对怪物属性。"""
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_EDI
import struct
import subprocess
from test_monster_health import OriginalHealth
from test_dungeon import Archive, PVF, ROOT
import unittest


class MonsterSpeeds(unittest.TestCase):
    """保留原来的运算顺序和属性写回，独立检查 DGN 覆盖与无等级表分支。"""

    def test_approach_axes(self):
        """先捕获 505FE4 的初始方向，再执行完整 505E20 核对寻路后的两轴输出。"""
        from unicorn.x86_const import UC_X86_REG_ECX
        u = OriginalHealth()
        base = u.stack + 0x800
        u.write(u.table + 0x98, u.tmp + 0x200, u.tmp + 0x210)
        u.cpu.mem_write(u.tmp + 0x200, bytes.fromhex('8b4104 c3'))
        u.cpu.mem_write(u.tmp + 0x210, bytes.fromhex('8b4108 c3'))
        u.write(u.obj + 0x2430, u.arr)
        u.write(u.obj + 0x2610, u.rows, u.rows + 96)
        for offset, width in ((0x28, 40), (0x48, 12), (0x58, 16)):
            u.field(u.rows + offset, width)
        u.write(base + 8, u.tmp + 0x80, u.tmp + 0x84)
        for dx, dy, expected in ((-31, -10, (0, 2)), (-30, -9, (4, 4)), (30, 12, (4, 4)),
                                 (31, 13, (1, 3)), (31, 0, (1, 4)), (0, -10, (4, 2))):
            u.write(u.arr, u.table, 500 + dx, 100 + dy)
            u.cpu.reg_write(UC_X86_REG_EBP, base)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.cpu.reg_write(UC_X86_REG_ECX, u.arr)
            u.execute(0x505e67, 0x505fe4)
            self.assertEqual((u.read(u.tmp + 0x80), u.read(u.tmp + 0x84)), expected)

        # 再跑完整 505E20。提供空白地图、地面队伍 100，跳过混乱反向，保留原距离和寻路。
        u.write(0xfb5c18 + 0x10088, 64, 32, u.tmp + 0x1000)
        u.write(u.table + 8, 0x408580)
        u.write(u.table + 0x1d0, u.tmp + 0x300)
        u.write(u.table + 0x214, u.tmp + 0x310)
        u.cpu.mem_write(u.tmp + 0x300, bytes.fromhex('b864000000 c3'))
        u.cpu.mem_write(u.tmp + 0x310, bytes.fromhex('31c0 c3'))
        u.cpu.mem_write(0x4fb700, bytes.fromhex('31c0 c20400'))
        for x, tx, ty, keep, expected in (
                (500, 511, 180, -1, (4, 4)), (500, 512, 180, -1, (1, 4)),
                (527, 512, 180, -1, (4, 4)), (528, 512, 180, -1, (0, 4)),
                (500, 500, 179, -1, (4, 2)), (500, 500, 191, -1, (4, 4)),
                (500, 500, 192, -1, (4, 3)), (500, 512, 180, 40, (0, 4)),
                (500, 556, 180, 40, (0, 4)), (500, 557, 180, 40, (4, 4)),
                (500, 444, 180, 40, (1, 4)), (500, 443, 180, 40, (4, 4))):
            u.write(u.obj + 4, x, 180)
            u.write(u.obj + 0x25fc, keep)
            u.write(u.obj + 0x28fc, *[-1] * 6)
            u.write(u.arr, u.table, tx, ty)
            u.call(0x505e20, u.obj, u.tmp + 0x80, u.tmp + 0x84)
            self.assertEqual((u.read(u.tmp + 0x80), u.read(u.tmp + 0x84)), expected)

        # 5010A0 记录目的地和接令点。仅替换模式提交和两轴皆停后的退出，保留 5010F0 寻路。
        u.write(u.table + 0x618, u.tmp + 0x320)
        u.cpu.mem_write(u.tmp + 0x320, bytes.fromhex('8b442404 8981dc220000 c20400'))
        u.write(u.table + 0x5fc, u.tmp + 0x340)
        u.cpu.mem_write(u.tmp + 0x340, b'\xc3')
        for x, tx, ty, expected in ((500, 523, 179, (1, 4)), (500, 523, 169, (1, 2)),
                                    (517, 523, 179, (4, 4)), (517, 480, 180, (0, 4))):
            u.write(u.obj + 4, x, 180)
            u.write(u.obj + 0x28fc, *[-1] * 6)
            u.call(0x5010a0, u.obj, tx, ty)
            self.assertEqual(u.read(u.obj + 0x22dc), 26)
            self.assertEqual([u.read(u.obj + k) for k in range(0x2658, 0x2668, 4)], [ty, tx, 180, x])
            u.cpu.reg_write(UC_X86_REG_EBP, base)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.execute(0x508f76, 0x508ff6)
            self.assertEqual((u.read(u.tmp + 0x80), u.read(u.tmp + 0x84)), expected)

    def test_battle_actions(self):
        """联查移动、攻击槽、召唤物的阵营、控制权和通关门。"""
        cases = ('equipment_summon_party', 'equipment_summon_confuse', 'monster_attack_catalog', 'ai_map_peer',
                 'last_boss_sweep', 'goblin_same_millisecond_walk', 'monster_approach_path',
                 'monster_walk_wall', 'monster_walk_direction_clock', 'monster_walk_cadence',
                 'monster_walk_tracking', 'monster_walk_script', 'monster_walk_vision',
                 'monster_walk_cooldown', 'goblin_peer_walk_clock')
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--', *cases],
            cwd=ROOT, text=True, stdout=subprocess.PIPE)
        self.assertEqual(result.returncode, 0, result.stdout)
        for name in cases:
            self.assertIn(f'::{name} ... ok', result.stdout)

    def test_walk_render(self):
        """通过正式房间的逐帧绘制检查目标短时同格、跨格后的动作和图像。"""
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib', 'monster_walk_render'],
            cwd=ROOT, text=True, stdout=subprocess.PIPE)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn('::monster_walk_render ... ok', result.stdout)

    def test_goblin_ground_motion(self):
        """使用实际 MOB 和 ANI，执行原速度方向、站立动作切换及动画倍率提交。"""
        from test_character_ground_motion import fixture, OriginalGroundMotion
        from town_area_resources import parse
        pvf = Archive.open(PVF)
        mob = pvf.read('monster/goblin/goblin.mob')
        speed = int(mob.split(b'[move speed]')[1].split()[0])
        clip = parse(pvf.read('monster/goblin/animation_goblin2/move.ani'))
        delays = [p['value']['value'] for frame in clip['frames']
                  for p in frame['parameters'] if p['tag'] == '[DELAY]']
        self.assertEqual(delays, [100] * 6)
        u = OriginalHealth()
        self.assertEqual(u.read(0xdfce74 + 0x4bc), 0x4c8f20)
        self.assertEqual(u.read(0xdfce74 + 0xfc), 0x4bf900)
        # 只提供物理向量的 +8 读速度接口。原版 +E8、+EC 判断轴方向。
        vector = u.arr + 0x20
        u.write(u.obj + 0xc8, u.arr)
        u.write(u.arr, vector)
        u.write(vector, u.arr + 0x80)
        u.write(u.arr + 0x88, u.tmp)
        u.cpu.mem_write(u.tmp, bytes.fromhex('8b442404 d9448104 c20400'))
        case = fixture()
        case['actor']['object_flags'] = 0x211
        case['rates'] = case['environment']['rates']
        case['rates']['1'] = speed
        case['ground_operations'] = []
        from reference_movement_control_exe import DIRECTIONS
        for velocity in ((42.9, 0), (42.9, 0), (-35.7, 28.5), (5, -5), (0, 0)):
            u.cpu.mem_write(vector + 4, struct.pack('<ff', *velocity))
            case['ground_operations'].append([
                DIRECTIONS[u.call(u.read(0xdfce74 + offset), u.obj)] for offset in (0xe8, 0xec)
            ])
        rows = OriginalGroundMotion().run_ground(case)
        self.assertEqual([row['waiting'] for row in rows], [False, False, False, True, True])
        self.assertEqual([row['movement']['animation_rate'] for row in rows],
                         [300, 300, 300, 1000, 1000])
        # 连续走、转向、持续站立不再安装或重置主体。
        for index in (1, 2, 4):
            self.assertEqual(rows[index]['calls'], [])
        for index, percent in ((0, 30.), (3, 100.)):
            bits = struct.unpack('<I', struct.pack('<f', percent))[0]
            self.assertIn(['speed', bits], rows[index]['calls'])

    def test_throw_frame_boundary(self):
        """直接衔接原动画选帧与 509BAE 的投掷判断，覆盖后摆、出手和跳帧。"""
        from reference_animation_exe import OriginalAnimation
        from town_area_resources import parse
        from unicorn.x86_const import UC_X86_REG_EIP
        pvf = Archive.open(PVF)
        mob = pvf.read('monster/goblin/goblinthrower.mob')
        speed = int(mob.split(b'[attack speed]')[1].split()[0])
        threshold = int(mob.split(b'[throw frame]`')[1].split()[0])
        path = mob.split(b'[attack motion]')[1].split(b'`')[1].decode().lower()
        ani = parse(pvf.read('monster/goblin/' + path))
        frames = [dict(delay_ms=p['value']['value'], loop_target=None, loop_repetitions=0)
                  for frame in ani['frames'] for p in frame['parameters'] if p['tag'] == '[DELAY]']
        self.assertEqual((speed, threshold), (300, 2))
        self.assertEqual([f['delay_ms'] for f in frames], [80, 80, 80, 80, 200])
        u = OriginalAnimation()
        obj, row = 0x2010000, 0x2051000
        u.write_i(obj + 0xd8, u.animation)
        u.write_i(obj + 0x2a88, row)
        for boundary, expected in [(threshold, [False, False, False, True, True]),
                                   (0, [False, True, True, True, True])]:
            u.write_i(row + 0x18, boundary)
            results = []
            # 每次让原时间轴从零推进到采样点，保留 +F8 给原投掷指令直接读取。
            for now in [0, 266, 797, 798, 1100]:
                u.replay(dict(clip=dict(frames=frames, looping=False), speed=speed / 10,
                              times=[0, now]))
                u.cpu.reg_write(UC_X86_REG_ESI, obj)
                u.cpu.reg_write(UC_X86_REG_EDI, 0)
                u.cpu.emu_start(0x509bae, 0x509bca, count=5)
                pc = u.cpu.reg_read(UC_X86_REG_EIP)
                self.assertIn(pc, (0x509f7d, 0x509bca))
                results.append(pc == 0x509bca)
            self.assertEqual(results, expected)

    def test_direction_clock(self):
        """隔离模式 4、5、7、26 已选方向后的原指令，检查独立的移动时间和分轴舍弃条件。"""
        for mode, x, y, draw, deadline, final_y in (
                (4, 4, 4, 0, 3300, 4), (4, 4, 4, 2999, 6299, 4),
                (4, 1, 3, 29, 4029, 4), (4, 1, 3, 30, 4030, 3), (4, 1, 3, 999, 4999, 3),
                (5, 4, 4, 0, 4000, 4), (5, 4, 4, 999, 4999, 4),
                (5, 1, 3, 0, 3400, 3), (5, 1, 3, 199, 3599, 3), (5, 1, 3, 200, 3400, 3),
                (7, 1, 3, 199, 3599, 3), (7, 4, 4, 999, 4999, 4),
                (26, 1, 3, 0, 3300, 3), (26, 1, 3, 299, 3599, 3),
                (26, 4, 4, 299, 3599, 4), (26, 4, 4, 300, 3300, 4)):
            u = OriginalHealth()
            self.assertEqual(u.read(0xdfce74 + 0x6b8), 0x501c80)
            self.assertEqual(u.read(0xdfce74 + 0x658), 0x5086c0)
            self.assertEqual(u.read(0x509714 + 3 * 4), 0x508eb8)
            base = u.stack + 0x800
            u.write(u.obj + 0x22dc, mode)
            u.write(u.obj + 0x2624, 3000)
            u.write(u.obj + 0x2934 + mode * 4, u.read(0xd2a948 + mode * 4))
            u.write(base - 8, x, y)
            u.cpu.mem_write(0x92b830, b'\xb8' + struct.pack('<I', draw) + b'\xc3')
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.cpu.reg_write(UC_X86_REG_EBP, base)
            u.cpu.reg_write(UC_X86_REG_EDI, 4)
            u.execute(0x501d15, 0x501dd4)
            self.assertEqual(u.read(u.obj + 0x2440), deadline)
            self.assertEqual((u.read(base - 8), u.read(base - 4)), (x, final_y))

    def test_walk_dispatch(self):
        """保留 501948 的时钟比较，记录是否真正调用选方向虚函数，包含截止时刻。"""
        u = OriginalHealth()
        for table in (0xdfce74, 0xdf48a4):
            for slot, fn in ((0x64c, 0x5010a0), (0x658, 0x5086c0), (0x6b8, 0x501c80),
                             (0x4c4, 0x5004f0), (0x4c0, 0x4c8c80)):
                self.assertEqual(u.read(table + slot), fn)
        for mode, fn in ((5, 0x5090cd), (7, 0x5090cd), (26, 0x508f76)):
            self.assertEqual(u.read(0x509714 + (mode - 1) * 4), fn)
        u.write(u.table + 0x6b8, u.tmp + 0x100)
        # 测试替身仅递增调用次数，观察原比较指令的结果。
        u.cpu.mem_write(u.tmp + 0x100, bytes.fromhex('ff4118 c3'))
        u.write(u.obj + 0x18, 0)
        u.write(u.obj + 0x2440, 3400)
        for now in (3000, 3399, 3400, 3400, 3401):
            u.write(u.obj + 0x2624, now)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.cpu.reg_write(UC_X86_REG_EBX, u.obj + 0x2624)
            u.execute(0x501948, 0x501963)
            self.assertEqual(u.read(u.obj + 0x18), int(now > 3400))

    def test_first_target_time(self):
        """504AE0 的 +1D0 取原队伍号，接着执行 501820 的无目标重选门。"""
        u = OriginalHealth()
        self.assertEqual(u.read(0xdfce74 + 0x1d0), 0x43e3f0)
        u.write(u.table + 0x1d0, 0x43e3f0)
        # 到达 +6B4 时仅记录次数，保留真实的 +2438、+2560 和毫秒边界比较。
        u.write(u.table + 0x6b4, u.tmp + 0x100)
        u.cpu.mem_write(u.tmp + 0x100, bytes.fromhex('ff4118 c3'))
        u.field(u.obj + 0x2560, 1000)
        for team, initial in [(0, -1000), (1, -1000), (11, -1000), (12, 0), (100, 0), (101, 0)]:
            u.write(u.obj + 0x47c, team)
            u.write(u.obj + 0x2430, 123, 456, 789)
            u.cpu.reg_write(UC_X86_REG_EDI, 0)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.execute(0x504b3f, 0x504b7a)
            self.assertEqual(u.read(u.obj + 0x2430), 0)
            self.assertEqual(u.read(u.obj + 0x2438), initial & 0xffffffff)
            for now in (0, 999, 1000):
                u.write(u.obj + 0x18, 0)
                u.write(u.obj + 0x2624, now)
                u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
                u.execute(0x501842, 0x5018d5)
                self.assertEqual(u.read(u.obj + 0x18), int(now >= initial + 1000), (team, now))

    def test_attack_check(self):
        """替换时钟和随机输入，执行原版的队伍、时间门、浮点换算和有符号取余。"""
        for team, now, before, draw, expected in (
                (100, 2999, 0, 0, None), (100, 3000, 0, 0, 4350),
                (100, 4349, 4350, 0, None), (100, 4350, 4350, 599, 5999),
                (0, 0, 0, 150, 1500)):
            u = OriginalHealth()
            self.assertEqual(u.read(0xdfce74 + 0x6ac), 0x50b660)
            self.assertEqual(u.read(0xdfce74 + 0x1d0), 0x43e3f0)
            u.write(u.table + 0x1d0, 0x43e3f0)
            u.write(u.obj + 0x25b8, 1500)
            u.write(u.obj + 0x47c, team)
            u.write(u.obj + 0x243c, before)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            for address, value in ((0x92b830, draw), (0xbc3b90, now)):
                u.cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc3')
            u.execute(0x50b6d8, 0x50b857 if expected is None else 0x50b76c)
            self.assertEqual(u.read(u.obj + 0x243c), before if expected is None else expected)

    def sample(self, mode, common, extra, move=300, attack=400, override=False):
        """按 9289E0 的参数布局准备本次样本，执行至两项速度均已写回。"""
        u = OriginalHealth()
        u.field(u.attr + 0x228, move)
        u.field(u.attr + 0x230, 1.)
        u.field(u.attr + 0x238, attack)
        u.field(u.attr + 0x240, 1.)
        frame = u.stack + 0x800
        u.cpu.reg_write(UC_X86_REG_EBP, frame)
        u.write(frame + 8, mode, u.attr)
        for i, value in enumerate(common):
            u.field(0x114ebb0 + 32*i + mode*8, value)
        u.cpu.reg_write(UC_X86_REG_ESI, mode)
        u.cpu.reg_write(UC_X86_REG_EBX, u.attr)
        u.cpu.reg_write(UC_X86_REG_EDI, u.rows)
        if extra is None:
            u.cpu.reg_write(UC_X86_REG_EDI, u.attr)
            u.execute(0x92876f, 0x928846)
        elif override:
            u.cpu.reg_write(UC_X86_REG_ESI, mode * 8)
            u.write(u.rows + 4, u.tmp, u.tmp + 13*16)
            for i, value in enumerate(extra, 5):
                row = u.tmp + 0x100 + 32*i
                u.write(u.tmp + 16*i + 4, row, row + 32)
                u.field(row + mode*8, value)
            u.execute(0x928c6b, 0x928db4)
        else:
            u.write(u.rows + 4, u.tmp, u.tmp + 13*8)
            for i, value in enumerate(extra, 5):
                u.field(u.tmp + 8*i, value)
            u.execute(0x9282c9, 0x928407)
        raw = [u.call(0x402180, u.attr + offset) for offset in (0x228, 0x238)]
        final = [u.call(fn, u.attr) for fn in (0x4c94b0, 0x4c4570)]
        self.assertEqual(final, [max(1, v) for v in raw])
        return raw

    def test_goblin(self):
        """直接取洛兰普通哥布林等级下界和四档难度表，覆盖单精度舍入边界。"""
        pvf = Archive.open(PVF)
        mob = pvf.read('monster/goblin/goblin.mob')
        self.assertNotIn(b'[ai pattern]', mob)
        self.assertNotIn(b'[attack action]', mob)
        move, attack = [int(mob.split(tag)[1].split()[0]) for tag in (b'[move speed]', b'[attack speed]')]
        table = pvf.read('monster/monsterapcdifficultybonus.tbl')
        header = table.split(b'[normal]')[0].split()
        for mode, name in enumerate((b'normal', b'expert', b'master', b'king')):
            row = table.split(b'[' + name + b']')[1].split()
            self.assertEqual(int(row[0]), 1)
            common = [float(header[i*4 + mode]) for i in (5, 6)]
            extra = [float(row[i]) for i in (6, 7)]
            self.assertEqual(self.sample(mode, common, extra, move, attack),
                             [[300, 400], [330, 419], [350, 440], [400, 480]][mode])

    def test_override(self):
        """两张附表不叠乘，基础移速为零时不添加难度偏移。"""
        self.assertEqual(self.sample(1, [1.05, 30.], [.5, .75], override=True), [322, 209])
        self.assertEqual(self.sample(1, [1.05, 30.], None), [330, 419])
        self.assertEqual(self.sample(1, [1.05, 30.], [.5, .75], move=0), [0, 209])
