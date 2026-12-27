"""炼狱夜叉族的工厂、霸体、夜叉王爪击和三连吐毒，使用本地原指令及两席回放。"""
from collections import Counter
import os
import struct
import subprocess
import unittest

from test_monster_slot_evidence import Archive, Constructors, ROOT, dispatch, registry
from test_character_movement_control import source, OriginalMovementControl
from reference_physics_exe import OriginalPhysics
from test_sky_dragon import scene
from audit_skycastle_expellers import monster_rows


class PurgatoryHunter(unittest.TestCase):
    """从本版 MAP、MOB 和 x86 虚表建立预期，独立于项目战斗实现。"""

    def test_rooms(self):
        """核对两张领主候选图和封印图的放置，不遗漏同类派生构造器。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        maps = registry(pvf, 'map')
        rows, bosses = Counter(), []
        for room in (*range(3401, 3426), 60010):
            for n, (mob, _, auto, level, _, kind) in enumerate(
                    monster_rows(pvf.read(maps[room]).decode('cp949', 'replace'))):
                if mob in (200, 201, 202, 50095):
                    rows[mob] += 1
                    if kind == '[boss]':
                        bosses.append((room, n, mob, auto, level))
        self.assertEqual(rows, {200: 26, 201: 14, 202: 2, 50095: 2})
        self.assertEqual(bosses, [(3423, 4, 202, 1, 2), (3424, 3, 202, 1, 2)])
        image = Constructors()
        for mob in rows:
            name, constructor, vt, update, switch, mode = dispatch(image, mob)
            self.assertEqual(mode, '81bc00')
            self.assertEqual(image.read(int(vt, 16) + 0x164), 0x81c5a0)
            if mob == 202:
                self.assertEqual((name, constructor, vt, update, switch),
                                 ('CNHunterMaster', '7b8770', 'e16474', '81d3b0', '81d990'))
                self.assertEqual([image.read(int(vt, 16)+i) for i in (0x6e0, 0x6e4, 0x6ec, 0x6f0)],
                                 [0x81c6d0, 0x81c780, 0x81dbe0, 0x81c340])

    def test_claw(self):
        """执行 81D990 到 521A60。隔离父类换态及通行，保留原移动属性取整、朝向和物理控制。"""
        p = OriginalMovementControl()
        for slot in (0x4bc, 0x4c4):
            p.write_i(p.actor_table + slot, p.read_i(0xe16474 + slot))
        for slot in (0x98, 0x9c, 0xb8, 0xcc):
            pc = p.code + 0x9200 + slot
            p.write_i(p.actor_table + slot, pc)
            code = {0xb8: '31c0 c20c00', 0xcc: '8b8100420000 c3'}.get(slot, '31c0 c3')
            p.cpu.mem_write(pc, bytes.fromhex(code))
        p.cpu.mem_write(0x81d610, bytes.fromhex('c21000'))
        physics = OriginalPhysics()
        for right, move, attack, multiplier, velocity, acceleration, residual in (
            (1, 800, 700, 1., 280.0000305175781, -560, -0.00011051073670387268),
            (0, 800, 700, 1.5, -420.0000305175781, 840, -0.00021951831877231598),
            (1, 801, 755, 1., 302.0000305175781, -604, 9.361188858747482e-05),
        ):
            for slot in range(4):
                case = source()
                case['rates']['2'] = case['movement']['movement_rate'] = attack
                p.configure_movement(case)
                p.protect(p.actor+0x20dc, slot)
                p.protect(p.attributes+0x228, move)
                p.protect(p.attributes+0x230, struct.unpack('<I', struct.pack('<f', multiplier))[0])
                p.write_i(p.actor+0x28f0, -1)
                p.write_i(p.actor+0x4200, right)
                p.call(0x81d990, [8, 0, 1, 1], receiver=p.actor)
                data = p.snapshot_movement(case)
                x, y, _ = data['physics']['state']['axes']
                self.assertEqual((x['velocity'], x['acceleration'], x['acceleration_remaining_ms']),
                                 (velocity, acceleration, 500) if slot == 0 else (0., 0, -1))
                self.assertEqual((y['velocity'], y['acceleration']), (0., 0))
                self.assertEqual(data['movement']['rate_sources'], [2, 2] if slot == 0 else [1, 0])
                if slot == 0:
                    # 520B50 停止的是加速度，逐帧单精度积分保留残余速度。
                    for _ in range(51):
                        x = physics.advance(dict(axis=x, elapsed_ms=10))['axis']
                    self.assertEqual((x['velocity'], x['acceleration'], x['acceleration_remaining_ms']),
                                     (residual, 0, 0))

    def test_armor(self):
        """保留 81D610、81D430 的嵌套换态，记录 +303C 缓存实例的挂接和失效次序。"""
        m, obj, _, calls, stub = scene()
        vt, armor, target, attr = 0xe16474, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(obj+0x303c, armor)
        m.write(armor, 0xd1ff8c)
        m.write(obj+0x2430, target)
        m.write(obj+0x301d, 1)
        m.write(target, vt)
        attach = m.read(0xd1ff8c+0x50)
        remove = m.read(0xd1ff8c+0x64)
        self.assertEqual((attach, remove), (0x578f40, 0x4712a0))
        self.assertEqual(m.read(0xd1ff8c+0x1c), 0x5bbba0)
        self.assertEqual(m.read(0xd1ff8c+0x20), 0x5bba50)
        stub(attach, 7)
        stub(remove, 1)
        # 父类仅写回状态，当前攻击槽由用例提供。实际跳跃仍通过原 +238 再次进入。
        m.cpu.mem_write(0x50ef20, bytes.fromhex('8b442404 8981201e0000 c21000'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x438b60, bytes.fromhex('d9e8 c3'))
        for slot, count, result in [(0x118, 4, 0), (0x368, 1, attr), (0x4c4, 3, 0),
                                    (0x98, 0, 10), (0x9c, 0, 11), (0x3b0, 1, 0),
                                    (0x108, 1, 0), (0x2ec, 1, 0), (0x6f0, 0, 0)]:
            stub(m.read(vt+slot), count, result)
        stub(0x407070, 1)
        stub(0x4a8e70)
        for slot in (0, 1, 2, 3, 5):
            m.write(obj+0x1e20, 0)
            m.write(obj+0x20dc, slot)
            calls.clear()
            m.call(0x81d610, obj, 8, 0, 1, 1)
            self.assertEqual(m.read(obj+0x1e20), 6 if slot == 1 else 8)
            m.call(0x81d610, obj, 0, 0, 1, 1)
            start = (attach, obj, obj, 0, 0, 0, 0xffffffff, 0)
            expected = [(remove, 0), start] if slot == 1 else [start, (remove, 0)]
            self.assertEqual([c for c in calls if c[0] in (attach, remove)],
                             [(remove, 0)] if slot == 5 else expected)

    def test_spit(self):
        """按帧执行 81C120，记录发射时 PTL 的 +4C 和朝向，比较越过发射帧和解锁帧。"""
        m, obj, _, calls, stub = scene()
        vt, ani, effect, ptl, target = 0xe16474, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(obj, vt, 500)
        m.write(obj+0x2430, target)
        m.write(target, vt)
        m.cpu.mem_write(m.read(vt+0x98), bytes.fromhex('8b4104 c3'))
        m.cpu.mem_write(m.read(vt+0xcc), bytes.fromhex('8b4108 c3'))
        m.cpu.mem_write(m.read(vt+0xc4), bytes.fromhex('8b442404 894108 c20400'))
        for offset, count, result in [(0x100, 0, ani), (0x3b0, 1, effect), (0x108, 1, 0),
                                      (0x104, 10, 0), (0x2d4, 1, ptl), (0x2cc, 13, 0),
                                      (0xa0, 0, 0), (0x118, 4, 0)]:
            stub(m.read(vt+offset), count, result)
        stub(0xad9bc0, 1)
        for frames, expected in [
            ([8, 8, 9, 10, 11, 12], [(8, 0, 70), (10, 45, 80), (12, 320, 70)]),
            ([9, 10, 11, 12], [(10, 45, 80), (12, 320, 70)]),
            ([8, 10, 11, 12], [(8, 0, 70)]),
            ([8, 9, 11, 12], [(8, 0, 70), (12, 320, 70)]),
        ]:
            m.write(obj+8, 0)
            m.write(obj+0x300c, 0, 0)
            shots, layers = [], 0
            for frame in frames:
                calls.clear()
                m.write(ani+0xf8, frame)
                m.write(target+4, 600 if frame < 10 else 400)
                m.call(0x81c120, obj)
                for c in calls:
                    if c[0] == m.read(vt+0x2cc):
                        self.assertEqual((c[1], c[6], c[7], c[8]), (30003, 0, 50, 4))
                        shots.append((frame, m.read(c[3]+0x4c), c[5]))
                    elif c[0] == m.read(vt+0x104):
                        self.assertEqual(c[1:3], (1000, effect))
                        layers += 1
            self.assertEqual(shots, expected)
            self.assertEqual(layers, int(8 in frames))

    def test_replay(self):
        """从实际两张领主 MAP 建房，验证自然选招、05h、04h 和 1Dh/15h 交付。"""
        program = os.environ.get('DNF_HUNTER_TEST_PROGRAM')
        cmd = [program] if program else [
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0', 'test',
            '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
        ]
        run = subprocess.run([*cmd, 'purgatory_hunter', '--nocapture'], cwd=ROOT,
                             stdout=subprocess.PIPE, encoding='utf-8', errors='replace')
        self.assertEqual(run.returncode, 0, run.stdout)
        for name in ('ai', 'jump', 'armor', 'claw', 'spit'):
            self.assertIn(f'::purgatory_hunter_{name} ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
