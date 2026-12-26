"""悬空城 DGN 17 的地图清单和同版本 EXE 分支，全部在本地执行。"""
from collections import Counter
from pathlib import Path
import re
import struct
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from audit_skycastle_expellers import load_inputs, monster_rows, registry
from reference_active_status_exe import OriginalActiveStatus
from reference_game_windows_exe import OriginalGameWindows
import test_expeller


class FloatingCastle(unittest.TestCase):
    """对照 MAP 原始放置、对象工厂和实际游戏战斗消费者。"""

    def test_layout(self):
        """用当前迷宫展开器定位封印格，独立读取普通和特殊物件、怪物与事件。"""
        pvf, catalog = load_inputs(None)
        entry = catalog["dungeons"]["17"]
        rooms = list(range(4601, 4610))
        self.assertEqual(entry["rooms"], rooms)
        self.assertEqual(entry["specified"], rooms[1:-1])
        self.assertEqual(entry["seals"], [60007])
        self.assertEqual(entry["gates"], list(range(411, 421)))
        self.assertFalse(entry["errors"])
        script = pvf.read(registry(pvf, "dungeon")[17]).decode("cp949")
        fields = " ".join(script.split())
        self.assertIn("[start map] 0 8 [/start map] [boss map] 0 0 [/boss map]", fields)
        self.assertIn("[seal door pos] 0 5 [hit count] 50 50 50 50 [seal door appear rate] 10", fields)
        self.assertIn("[map specification] 0 5 4604", fields)
        self.assertIn("[event monster] 1 9000 61727", fields)
        self.assertIn("[event monster2] 1 7000 61459", fields)
        expected = [
            {705: 6}, {705: 6}, {705: 9}, {704: 9},
            {704: 2, 705: 4, 50062: 1}, {705: 12, 704: 1}, {704: 9, 50063: 1},
            {600: 4, 601: 4, 50023: 1, 50024: 1}, {704: 4, 705: 4, 751: 1, 752: 1},
            {704: 1, 705: 6},
        ]
        objects = set()
        for index, counts in zip(rooms + entry["seals"], expected, strict=True):
            data = catalog["maps"][str(index)]
            place = pvf.read(data["path"]).decode("cp949")
            self.assertEqual(Counter(row[0] for row in monster_rows(place)), counts, index)
            objects.update(row[0] for row in data["regular"])
            objects.update(row["index"] for row in data["special"])
        self.assertEqual(objects, {19, 20, 235, 238, 240, 268, 1035, 1044, 30507})
        self.assertEqual(len(data["special"][0]["contents"][0]["HellParty"]), 11)

    def test_spell_slots(self):
        """只传入实际 MOB 整数向量，验证 43E640 的缺省分支。"""
        from reference_pvf import Archive
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        m = OriginalGameWindows()
        for index, child in [(50023, 601), (50024, 600)]:
            mob = pvf.read(registry(pvf, "monster")[index]).decode("cp949")
            values = list(map(int, re.search(r"\[int data\](.*?)\[/int data\]", mob, re.S)[1].split()))
            m.write(m.cursor, *values)
            m.write(m.manager + 0x208, m.cursor, m.cursor + len(values)*4)
            self.assertEqual([m.call(0x43e640, m.manager, i) for i in range(2, 7)], [child, 0, 0, 0, 0])

    def test_summon_allies(self):
        """原同队遍历包含自己，严格排除距离上界，移出对象表的怪物不参与后续计数。"""
        m = OriginalGameWindows()
        caster, vt, world, rows, ally = m.manager, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(caster, vt, 100, 0, 1)
        m.write(caster + 0xd4, world)
        m.write(rows, caster, ally)
        # 只替换类型、队伍和距离三个虚接口。队伍与类型从当前对象读取，距离从被比较方读取。
        for slot, code in [(0x2c, "8b410c c20400"), (0x1d0, "8b4104 c3"), (8, "8b442404 8b4008 c20800")]:
            m.write(vt + slot, m.stop + slot * 4)
            m.cpu.mem_write(m.stop + slot * 4, bytes.fromhex(code))
        for address in (0x83a050, 0x83b8b0):
            m.write(world + 0x10, rows, rows + 8)
            for team, distance, active, count in [(100, 899, 1, 2), (100, 900, 1, 1),
                                                  (0, 0, 1, 1), (100, 0, 0, 1), (100, 0, 1, 2)]:
                m.write(ally, vt, team, distance, active)
                self.assertEqual(m.call(address, caster, 900), count)
            m.write(world + 0x14, rows + 4)
            self.assertEqual(m.call(address, caster, 900), 1)

    def test_enchant(self):
        """保留 5B7BC0、BC7400、5B7D80 与 BD3B00 的运算，隔离时钟、抽样和元素容器。"""
        m = OriginalActiveStatus()
        effect = 0x20bc000
        for field in (0x40, 0x84, 0x8c):
            m.protect(effect + field, 0)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("31c0c3"))
        m.cpu.mem_write(0x92b830, bytes.fromhex("b863000000c3"))
        m.cpu.mem_write(0x477040, bytes.fromhex("c20400"))
        for element in (0, 1):
            m.call(0x5b7bc0, [22, element, 0], effect)
            self.assertEqual([m.call(0x402180, [], effect + k) for k in (0x40, 0x84, 0x8c)],
                             [10000, 29, element])
            for active, applies, expected in [(0, 1, 8), (1, 0, 8), (1, 1, 37)]:
                m.protect(m.attack + 0x10, 8)
                m.protect(m.attack + 0x1c, applies)
                m.write_i(effect + 0x98, active)
                m.call(0x5b7d80, [m.attack], effect)
                self.assertEqual(m.call(0x402180, [], m.attack + 0x10), expected)

    def test_formation(self):
        """执行 80FAF0 的计时、最左成员选择、行列过滤与指令，替换 RTTI 和通行查询。"""
        m = OriginalGameWindows()
        leader, first, second = m.manager, 0x2020000, 0x2030000
        vt, room, items = 0x2040000, 0x2050000, 0x2060000
        m.write(room + 0x10, items, items + 12)
        m.write(room + 0x114, room)
        m.write(items, first, leader, second)
        for obj, x in [(first, 120), (leader, 97), (second, 150)]:
            m.write(obj, vt, x)
            m.write(obj + 0xd4, room)
            m.write(obj + 0x3104, 10000, 10000)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, count, result in [(0x2c, 1, 1), (0xb8, 3, 1), (0x618, 1, 0), (0x648, 2, 0)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, count, result)
        m.write(vt + 0x98, m.stop + 0x98 * 4)
        m.cpu.mem_write(m.stop + 0x98 * 4, bytes.fromhex("8b4104 c3"))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex("8b442404 c3"))
        stub(0x438b20, 0, 192)
        stub(0x402180, 0, 10000)
        stub(0xbc3c70)
        stub(0xbc3bf0, 2)
        m.cpu.mem_write(0xbc3b90, b"\xa1" + struct.pack("<I", room + 4) + b"\xc3")
        m.write(room + 4, 9999)
        m.call(0x80faf0, leader)
        self.assertNotIn((0xbc3bf0, 10000, 0), calls)
        m.write(room + 4, 10000)
        for actor in [first, leader, leader]:
            m.call(0x80faf0, actor)
        self.assertEqual([a[1:] for a in calls if a[0] == m.stop + 0x648 * 4],
                         [(96, 0), (96, 48), (144, 0), (144, 48)])

    def test_commander(self):
        """812850 按实际帧号通知军团，待处理的 23 阻止重复发令。"""
        m = OriginalGameWindows()
        obj, vt, ani = m.manager, 0x2020000, 0x2030000
        m.write(obj, vt)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, value in [(0x23c, 8), (0x100, ani)]:
            m.write(vt + slot, m.stop + slot)
            stub(m.stop + slot, 0, value)
        m.write(vt + 0x2a8, m.stop + 0x2a8)
        m.cpu.mem_write(m.stop + 0x2a8, b"\xa1" + struct.pack("<I", ani + 4) + b"\xc3")
        stub(0x402180, 0, 2)
        stub(0x8120a0)
        stub(0x809eb0)
        for frame, pending, expected in [(3, 0, False), (4, 0, True), (5, 23, False), (5, 0, True)]:
            m.write(ani + 0xf8, frame)
            m.write(ani + 4, pending)
            calls.clear()
            m.call(0x812850, obj)
            self.assertEqual((0x8120a0,) in calls, expected)

    def test_eye_walk_and_loot(self):
        """7FF130 保留预选方向的时长。7FF330 对每件领主掉落仅在调用期间改变横坐标。"""
        from unicorn import UC_HOOK_CODE
        m = OriginalGameWindows()
        obj, vt = m.manager, 0x2020000
        m.write(obj, vt, 410)
        calls, positions = [], []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, argc, result in [(0x23c, 0, 0), (0xe8, 0, 0), (0xec, 0, 0), (0x600, 0, 0),
                                   (0x4c4, 3, 0), (0x9c, 0, 240), (0xa0, 0, 0)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, argc, result)
        for slot, code in [(0x8c, "8b442404 894104 c20c00"), (0x98, "8b4104 c3"), (0xcc, "8b4108 c3")]:
            m.write(vt + slot, m.stop + slot * 4)
            m.cpu.mem_write(m.stop + slot * 4, bytes.fromhex(code))
        stub(0x4a8e70, 0, 1)
        stub(0xbc3b90, 0, 700)
        stub(0x92b830, 0, 99)
        stub(0x5b9d00)
        stub(0x511230, 8)
        m.cpu.mem_write(0x505e20, bytes.fromhex("8b442404 c70001000000 8b442408 c70002000000 c20800"))
        m.write(obj + 0x22dc, 5)
        m.call(0x7ff130, obj)
        self.assertEqual(m.read(obj + 0x2440), 1700)
        self.assertIn((m.stop + 0x4c4 * 4, 4, 2, 0), calls)

        def record_position(cpu, address, size, user):
            """在通用掉落入口观察实际坐标。"""
            positions.append(m.read(obj + 4))
        m.cpu.hook_add(UC_HOOK_CODE, record_position, begin=0x511230, end=0x511230)
        for kind in [0, 3, 8]:
            for facing in [0, 1]:
                m.write(obj + 8, facing)
                m.write(obj + 0x2268, kind)
                m.call(0x7ff330, obj, *range(8))
                self.assertEqual(m.read(obj + 4), 410)
        self.assertEqual(positions, [410, 410, 295, 525, 295, 525])

    def test_eye_facing(self):
        """实际虚表 +6C8 的 5017A0 同时写 +C8 与 +C4，运动停止时仍朝目标。"""
        m = OriginalGameWindows()
        obj, vt, target = m.manager, 0x2020000, 0x2030000
        self.assertEqual(m.read(0xe6ac94 + 0x6c8), 0x5017a0)
        self.assertEqual(m.read(0xe6ac94 + 0x6ac), 0x50b660)
        self.assertEqual(m.read(0xe6ac94 + 0x62c), 0x505800)
        m.write(obj, vt)
        m.write(target, vt, 448)
        m.write(obj + 0x2430, target)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for offset in (0xc4, 0xc8):
            m.write(vt + offset, m.stop + offset * 4)
            stub(m.stop + offset * 4, 1)
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        for slot, code in [(0x98, "8b4104 c3"), (0xe8, "8b4108 c3")]:
            m.write(vt + slot, m.stop + slot * 4)
            m.cpu.mem_write(m.stop + slot * 4, bytes.fromhex(code))
        for x, move, fix, state, result in [(888, 4, 0, 0, [0, 0]), (11, 4, 0, 0, [1, 1]),
                                            (448, 1, 0, 0, [0, 0]), (888, 4, 1, 0, []),
                                            (888, 1, 1, 0, [1, 1]), (11, 0, 0, 8, [])]:
            calls.clear()
            m.write(obj + 4, x, move)
            m.write(obj + 0x1e20, state)
            m.write(obj + 0x2d4c, fix)
            m.call(0x5017a0, obj)
            self.assertEqual([a[1] for a in calls], result)

    def test_eye_laser_frames(self):
        """显式给定槽 1，对照 7FF7C0 的引导、状态 17、发射、霸体与重复更新。"""
        m = OriginalGameWindows()
        obj, vt, ani = m.manager, 0x2020000, 0x2030000
        m.write(obj, vt, 8)
        m.write(obj + 0x3008, 1)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, argc, value in [(0x100, 0, ani), (0x108, 1, 0), (0x3b0, 1, 0),
                                  (0x4dc, 0, 1), (0x98, 0, 888), (0xcc, 0, 0),
                                  (0x2a8, 0, -1), (0x2a0, 5, 0), (0x2cc, 13, 0), (0x118, 4, 0)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, argc, value & 0xffffffff)
        m.write(vt + 0x23c, m.stop + 0x23c * 4)
        m.cpu.mem_write(m.stop + 0x23c * 4, bytes.fromhex("8b4104 c3"))
        for pc in [0x4498c0, 0x501fa0, 0x502010, 0x50d200]:
            stub(pc)
        for state, frame, expected in [(8, 2, []), (8, 3, [48029]), (8, 7, []),
                                       (8, 8, [17]), (17, 0, [30301]), (17, 1, [])]:
            if state == 17 and frame == 0:
                m.write(obj + 0x3008, 1)
            calls.clear()
            m.write(obj + 4, state)
            m.write(ani + 0xf8, frame)
            m.call(0x7ff7c0, obj)
            self.assertEqual([a[1] for a in calls if a[0] in (m.stop + 0x2cc * 4, m.stop + 0x2a0 * 4)], expected)
            self.assertIn((0x501fa0,), calls)
            for a in calls:
                if a[0] == m.stop + 0x2cc * 4:
                    self.assertEqual(a[2:9], (8, 0, 0, 85, 0, 107, 0))

    def test_eye_selection(self):
        """按 MOB 安装四个开关。保留停止时钟、冷却恢复、选招、取余和待执行状态队列。"""
        from reference_pvf import Archive
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        mobs = registry(pvf, "monster")
        for monster in (751, 752):
            text = pvf.read(mobs[monster]).decode("cp949")
            kinds = list(map(int, text.split("[attack kind]")[1].split("[/attack kind]")[0].split()))
            self.assertEqual(kinds[3::12], [1, 0, 1, 1])
            self.assertNotIn("[cooltime]", text)
            m = OriginalGameWindows()
            obj, vt, rows, timers, draw = m.manager, 0x2020000, 0x2030000, 0x2040000, 0x2050000
            calls = []
            stub = test_expeller.Expeller.record_stubs(m, calls)
            m.write(obj, vt)
            m.write(obj + 0x480, 1, -1)
            m.write(obj + 0x1b1c, rows, rows + 16)
            m.write(obj + 0x25b8, int(text.split("[attack delay]")[1].split()[0]))
            m.write(obj + 0x2610, rows, rows + 4 * 96)
            m.write(obj + 0x2bc8, timers + 0x200)
            m.write(obj + 0x2c3c, timers, timers + 4 * 48)
            for i, enabled in enumerate(kinds[3::12]):
                m.write(rows + i * 96, enabled)
                m.write(timers + i * 48 + 0x10, 1)
            # 仅简化保护整数的存储方式。四槽的范围与概率查询一律允许，观察原循环实际询问的槽。
            m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
            for slot, argc, result in [(0x2c, 1, 0), (0x1d0, 0, 100), (0x62c, 1, 1)]:
                m.write(vt + slot, m.stop + slot * 4)
                stub(m.stop + slot * 4, argc, result)
            m.write(vt + 0x2a0, 0x4fc5b0)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.emu_start(0x50d818, 0x50d911, count=1000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x50d911)
            stub(0x4a8e70, 0, 1)
            m.write(obj + 0x2624 + 0x10, 7)
            m.write(obj + 0x2624 + 0x20, 60000)
            m.cpu.mem_write(0x92b830, b"\xa1" + struct.pack("<I", draw) + b"\xc3")
            for r, expected in enumerate((0, 2, 3)):
                m.write(obj + 0x243c, 0)
                calls.clear()
                m.write(draw, r)
                m.call(0x50b660, obj)
                self.assertEqual([a[1] for a in calls if a[0] == m.stop + 0x62c * 4], [0, 2, 3])
                self.assertEqual(m.read(obj + 0x484), 8)
                self.assertEqual(m.read(m.read(obj + 0x48c)), expected)

    def test_eye_queue(self):
        """8000A0 在换入 8 时排入 20，保留 4FC5B0 的控制端校验和优先级。"""
        m = OriginalGameWindows()
        obj, vt, args, clock = m.manager, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(args + 4, args + 16)
        m.write(args + 16, 3)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, argc, result in [(0x23c, 0, 0), (0x3b0, 1, 0), (0x104, 10, 0),
                                   (0x2c, 1, 0), (0x16c, 0, 11)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, argc, result)
        m.write(vt + 0x2a0, 0x4fc5b0)
        stub(0x50ef20, 4)
        stub(0xbc3c70)
        stub(0xbc3bf0, 2)
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        m.cpu.mem_write(0xbc3b90, b"\xa1" + struct.pack("<I", clock) + b"\xc3")
        for local, due, elapsed, queued in [(11, 0, 0, 20), (11, 30000, 29999, 8),
                                             (11, 30000, 30000, 20), (22, 0, 0, 8)]:
            m.write(obj + 0x480, 1, 8)
            m.write(0x10dc134, local)
            m.write(obj + 0x3034 + 0x28, due)
            m.write(clock, elapsed)
            m.call(0x8000a0, obj, 8, args, 1, 1)
            self.assertEqual(calls[-1], (0x50ef20, 8, args, 1, 1))
            self.assertEqual(m.read(obj + 0x484), queued)

    def test_eye_death_request(self):
        """原 8000A0 区分控制席的死亡和观察席的本地状态 9，4000 毫秒后仍查控制权。"""
        m = OriginalGameWindows()
        obj, vt, args, clock = m.manager, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt, 8)
        m.write(args + 4, args + 16, args + 20, args + 20)
        m.write(args + 16, 2)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, argc, result in [(0x16c, 0, 11), (0x3b0, 1, 0), (0x100, 0, 0),
                                   (0x108, 1, 0), (0x2a0, 5, 0)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, argc, result)
        m.write(vt + 0x23c, m.stop + 0x23c * 4)
        m.cpu.mem_write(m.stop + 0x23c * 4, bytes.fromhex("8b4104 c3"))
        m.cpu.mem_write(0xbc3b90, b"\xa1" + struct.pack("<I", clock) + b"\xc3")
        stub(0x50ef20, 4)
        stub(0x502010)
        stub(0x50d200)
        for local, expected, phase in [(11, 5, 2), (22, 9, 1)]:
            m.write(obj + 0x300c, 0)
            m.write(0x10dc134, local)
            m.call(0x8000a0, obj, 5, args, 1, 1)
            self.assertEqual(calls[-1], (0x50ef20, expected, args, 1, 1))
            self.assertEqual(m.read(obj + 0x300c), phase)
        self.assertEqual(m.read(m.read(obj + 0x3014)), 2)
        m.write(obj + 4, 9)
        for local, now, send in [(22, 4001, False), (11, 4000, False), (11, 4001, True)]:
            calls.clear()
            m.write(0x10dc134, local)
            m.write(clock, now)
            m.call(0x7ff7c0, obj)
            self.assertEqual((m.stop + 0x2a0 * 4, 5, obj + 0x3010, 0, 0, 0) in calls, send)

    def test_eye_overlay(self):
        """保留 AD5DA0 到 BA9E40 的两次分派，在 54A6C0 检查当前绘制状态与颜色。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = OriginalGameWindows()
        frame, renderer = 0x2020000, 0x2030000
        m.write(frame, 0x2040000)
        m.write(0x116b2a0, renderer)
        samples = []

        def submit(cpu, address, size, user):
            """记录原混合模式、单色开关、填充颜色及绘制时的顶点颜色。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            samples.append(struct.unpack("<HHI", cpu.mem_read(renderer+0x40948, 8)) + (m.read(sp+28),))

        m.cpu.mem_write(0x54a6c0, b"\xc3")
        m.cpu.hook_add(UC_HOOK_CODE, submit, begin=0x54a6c0, end=0x54a6c0)
        for alpha in (255, 127, 0):
            color = (alpha << 24) | 0xffffff
            m.call(0xad5da0, m.manager, 0, 0, 0, 0, frame, 5, 1, -1, color, 0, 2, 32)
            self.assertEqual(samples[-1], (0, 1, 0xffffffff, color))
            self.assertEqual(m.read(renderer+0x40948), 0)

    def test_eye_death_display(self):
        """执行 7FFDB0、7FF0D0 和 6BE920，隔离动画、加密浮点存储、对象发送和时钟。"""
        m = OriginalGameWindows()
        obj, vt, clock = m.manager, 0x2020000, 0x2040000
        m.write(obj, vt)
        m.write(obj + 0xd8, 0x2030000)
        m.write(obj + 0x3020, 0, 5, 0)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, result in [(0x23c, 9), (0x16c, 11), (0x40, 100), (0x44, 10000),
                             (0x98, 300), (0x9c, 230), (0xa0, 15), (0xcc, 0)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, 0, result)
        m.write(0x10dc134, 22)
        m.cpu.mem_write(0xbc3b90, b"\xa1" + struct.pack("<I", clock) + b"\xc3")
        m.cpu.mem_write(0x404540, bytes.fromhex("8b442404 8b00 8901 c20400"))
        m.cpu.mem_write(0x438b60, bytes.fromhex("d901 c3"))
        m.cpu.mem_write(0x46ff00, bytes.fromhex("31c0 894118 894120 894128 c3"))
        stub(0xad7f30, 7)
        stub(0x4fa3a0, 12)
        m.cpu.mem_write(0x4fa3a0, b"\xc3")  # cdecl 由原调用者清栈
        stub(0x470250)
        stub(0x5052d0, 4)
        for now, count in [(0, 0), (300, 0), (301, 1), (500, 1), (601, 1),
                           (602, 2), (903, 3), (1000, 3), (1204, 4), (1505, 5)]:
            m.write(clock, now)
            m.call(0x7ffdb0, obj, 0, 0, 0, 0)
            self.assertEqual(m.read(obj + 0x3024), 5-count)
            mode = [c for c in calls if c[0] == 0xad7f30][-1]
            self.assertEqual(mode[1:3], (1, 5))
            if now in (0, 500, 1000):
                self.assertEqual(mode[5] >> 24, {0: 255, 500: 127, 1000: 0}[now])
            sent = [c for c in calls if c[0] == 0x4fa3a0]
            self.assertEqual(len(sent), count)
            if sent:
                self.assertEqual(sent[-1][1:10], (obj, 42005, 1, 0, 0, 0, 0, 0, 18))
                self.assertEqual(struct.unpack("<8hB", m.cpu.mem_read(sent[-1][10], 17)),
                                 (100, 10000, 300, 230, 65, 0, 0, 0, 1))

    def test_seal_parameters(self):
        """保留原 899580 的成功位和 8ACC39 的写入顺序，隔离标签匹配和底层词元类型。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESP
        m = OriginalGameWindows()
        stub = test_expeller.Expeller.record_stubs(m, [])
        stub(0x4048d0, 0, 1)
        for pc in (0xbc78a0, 0xbc78e0, 0x9301a0, 0x930220):
            stub(pc)
        values = []

        def token(cpu, address, size, user):
            """模拟下一标签或整数，不替换 899580 本体。"""
            result = (2 if values else 1) if address == 0x9301a0 else values.pop(0)
            cpu.reg_write(UC_X86_REG_EAX, result)

        for pc in (0x9301a0, 0x930220):
            m.cpu.mem_write(pc, b"\xc3")
            m.cpu.hook_add(UC_HOOK_CODE, token, begin=pc, end=pc)
        for entry, fields, expected in [
                (0x8acc0e, [50]*4, [50]*4 + [0]),
                (0x8acc57, [10], [50]*4 + [10]),
                (0x8acc0e, [3, 7], [3, 7, 0, 50, 10]),
                (0x8acc57, [], [3, 7, 0, 50, 0])]:
            values[:] = fields
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-256),
                               (UC_X86_REG_EBX, m.manager), (UC_X86_REG_EDI, 0)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(entry, 0x8adac9, count=1000)
            self.assertEqual([m.read(m.manager+0x160+4*i) for i in range(5)], expected)

    def test_close_eye(self):
        """控制端执行 7FF620 阶段一，核对完整预警实参和跨帧边界。"""
        m = OriginalGameWindows()
        obj, vt, target = m.manager, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(target, vt)
        m.write(obj + 0x2430, target)
        m.write(obj + 0x3094, 1, 0)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for slot, argc, result in [(0x98, 0, 213), (0x9c, 0, 405), (0xa0, 0, 30),
                                   (0x2d0, 14, 0), (0x118, 4, 0)]:
            m.write(vt + slot, m.stop + slot * 4)
            stub(m.stop + slot * 4, argc, result)
        stub(0x4a8e70, 0, 1)
        stub(0x402180, 0, 5000)
        m.cpu.mem_write(0xbc3b90, b"\xa1" + struct.pack("<I", target + 4) + b"\xc3")
        for now, expected in [(500, 0), (501, 1), (1001, 1), (1002, 2), (3000, 3), (5000, 4)]:
            m.write(target + 4, now)
            m.call(0x7ff620, obj)
            self.assertEqual([a[1:] for a in calls if a[0] == m.stop + 0x2d0 * 4],
                             [(213, 405, 0, 213, 405, 30303, 10, 0, 4, 100, 1, 0, 0, 0)] * expected)
        self.assertEqual(m.read(obj + 0x3094), 2)

    def test_channel(self):
        """通知 28、29 分别验证普通、付票、随机深渊，第二类只在通知明确指定时加载。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "test",
                        "--locked", "--offline", "-p", "dnf-server", "--", "floating_castle_event_and_seal"],
                       cwd=ROOT, check=True)

    def test_eye_pixels(self):
        """离屏逐像素检查两眼主体和单色重画的不同结束时间。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "test",
                        "--locked", "--offline", "-p", "dnf-client", "--lib", "--", "floating_castle_eye_pixels"],
                       cwd=ROOT, check=True)

    def test_runtime(self):
        """真实房间的发令、双眼、冰火法术、元素精灵、吊灯与深渊封印回放。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "test",
                        "--locked", "--offline", "-p", "dnf-game", "--lib", "--", "floating_castle",
                        "expeller_", "monster_salvo_peer", "chandelier_", "native_behavior_chandelier",
                        "underfoot_knights_awake", "underfoot_hit_feedback", "underfoot_knight_defense",
                        "monster_salvo_weapon_contact", "monster_salvo_aura", "equipment_enchant_",
                        "noirpera_naias", "noirpera_ador", "hell_party_seal_peer", "breakable_mechanisms"],
                       cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
