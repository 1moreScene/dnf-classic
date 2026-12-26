"""神殿外围龙头炮。隔离执行 Citris-60 的模式、开火、运动和退场回调，并回放项目房间。"""
import struct
import subprocess
import unittest

from test_monster_slot_evidence import Constructors, ROOT, dispatch
from test_sky_dragon import scene
from reference_movement_control_exe import OriginalMovementControl
from test_character_movement_control import source

TABLE = 0xE25994


class TempleCatapult(unittest.TestCase):
    """保留各分派指令，场景、时钟和外部对象由独立输入提供。"""

    def test_mode(self):
        """先经工厂取派生表，再检查 8311B0 进入与离开 4、5 的两条随机门。"""
        self.assertEqual(dispatch(Constructors(), 270),
                         ['CNCatapult', '7b9e40', 'e25994', '832860', '831900', '831540'])
        p, obj, _, calls, stub = scene()
        p.write(obj, TABLE)
        stub(0x50B180)
        stub(p.read(TABLE + 0x618), 1)
        stub(p.read(TABLE + 0x6DC))
        # 原 92B830 为 cdecl，从测试对象读本次指定的样本。
        p.cpu.mem_write(0x92B830, b'\xa1' + struct.pack('<I', obj + 0x4800) + b'\xc3')
        for mode, target, sample, expected in [
            (0, 0, 0, 'init'), (13, 1, 0, 4), (15, 0, 0, None),
            (4, 1, 9, 5), (4, 1, 10, None), (4, 0, 0, 13),
            (5, 1, 1, 4), (5, 1, 2, None), (5, 0, 0, 13),
        ]:
            calls.clear()
            p.write(obj + 0x22DC, mode)
            p.write(obj + 0x2430, target)
            p.write(obj + 0x4800, sample)
            p.call(0x8311B0, obj)
            self.assertEqual(calls[0], (0x50B180,))
            if expected == 'init':
                self.assertEqual(calls[1:], [(0x500D20,)])
            else:
                self.assertEqual(calls[1:], [] if expected is None else [(0x5009D0, expected)])

    def test_entry_and_launch(self):
        """831900 把偏移只给第二层，两个原槽选不同 PTL，发射点相同。"""
        p, obj, _, calls, stub = scene()
        p.write(obj, TABLE)
        p.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        p.cpu.mem_write(0xC5ABCD, bytes.fromhex('31c0 c3'))
        stub(0x403410, 2)
        stub(0x50EF20, 4)
        for slot, count in [(0x104, 10), (0x118, 4), (0x3B0, 1), (0x2CC, 13)]:
            stub(p.read(TABLE + slot), count)
        stub(p.read(TABLE + 0x2D4), 1, 0x2040000)
        p.call(0x832260, obj)
        p.write(obj + 0x3028, 30034)
        for slot, path in enumerate(['Particle/CannonBallAngle.ptl', 'Particle/CannonBallDirect.ptl']):
            calls.clear()
            p.write(obj + 0x20DC, slot)
            p.call(0x831900, obj, 8, 0, 0, 0)
            p.call(0x8315F0, obj)
            self.assertEqual([row[1:5] for row in calls if row[0] == 0x4BBD80],
                             [(100, 0, 0, 0), (200, 0, 33, 0xFFFFFFC2)])
            for site, label in [(0x4A5F60, 'DRGCANNON_SHOOT'), (0x4F9180, path)]:
                pointer = next(row[1] for row in calls if row[0] == site)
                raw = (label + '\0').encode('utf-16le')
                self.assertEqual(p.cpu.mem_read(pointer, len(raw)), raw)
            self.assertEqual(calls[-1], (0x4FA8F0, 30034, 0, 0x2040000, 0, 70, 0, 50, 4, 0, 0, 0, 0, 0))

    def test_frame_and_recoil(self):
        """保留原虚表的 4C9040、5004F0、4C8C80 和物理写入，记录两次外部创建的调用次数。"""
        p = OriginalMovementControl()
        for slot in (0x4BC, 0x4C4):
            p.write_i(p.actor_table + slot, p.read_i(TABLE + slot))
        for slot, value, pop in [(0x100, p.actor + 0x4100, 0), (0x98, 0, 0), (0x9C, 0, 0),
                                 (0xB8, 0, 12), (0xCC, 0, 0), (0x23C, 8, 0)]:
            pc = p.code + 0x9000 + slot * 4
            p.write_i(p.actor_table + slot, pc)
            p.cpu.mem_write(pc, bytes.fromhex('8b8100420000 c3') if slot == 0xCC else
                            b'\xb8' + struct.pack('<I', value) + bytes([0xC2, pop, 0]))
        p.cpu.mem_write(0x831E00, b'\xc3')
        p.cpu.mem_write(0x832690, bytes.fromhex('ff8104430000 c3'))
        p.cpu.mem_write(0x8315F0, bytes.fromhex('ff8100430000 c3'))
        for controller in (True, False):
            for slot, rate, velocity in [(0, 500, 35.), (1, 500, -35.), (1, 1000, -70.)]:
                case = source()
                case['physics']['locally_controlled'] = controller
                case['movement']['movement_rate'] = rate
                p.configure_movement(case)
                p.protect(p.actor + 0x20DC, slot)
                p.write_i(p.actor + 0x28F0, -1)
                p.write_i(p.actor + 0x4200, slot)
                for frame in (10, 11, 11, 12):
                    p.write_i(p.actor + 0x41F8, frame)
                    p.call(0x832860, [], receiver=p.actor)
                    axis = p.snapshot_control(case['physics'])['state']['axes'][0]
                    firing = frame >= 11 and controller
                    self.assertEqual((axis['velocity'], axis['acceleration']), (velocity if firing else 0., 0))
                    self.assertEqual(p.read_i(p.actor + 0x4300), int(firing))
                    self.assertEqual(p.read_i(p.actor + 0x4304), int(frame >= 11))

    def test_muzzle_and_removal(self):
        """独立验证炮口两批粒子、烟雾的朝向和碎片的自身移除门。"""
        p, obj, _, calls, stub = scene()
        p.write(obj, TABLE)
        particle, table, animation, visual = 0x2020000, 0x2030000, 0x2040000, 0xD248F4
        p.write(obj + 0x3008, particle)
        p.write(obj + 0x301C, particle, particle)
        p.write(particle, table)
        for offset, count in [(0xC, 1), (0x28, 3), (0x5C, 1)]:
            p.write(table + offset, 0x2050000 + offset)
            stub(0x2050000 + offset, count)
        for offset, count, value in [(0x98, 0, 793), (0x9C, 0, 302), (0xA0, 0, 10), (0x11C, 1, 0)]:
            stub(p.read(TABLE + offset), count, value)
        p.cpu.mem_write(p.read(TABLE + 0xCC), bytes.fromhex('8b8100480000 c3'))
        for pc, count, value in [(0x401E80, 0, animation), (0xADE260, 3, animation),
                                 (0x4A1690, 3, animation), (0x51F090, 7, 0), (0x520160, 5, 0),
                                 (0x505D10, 1, 0), (p.read(visual + 0xC8), 1, 0),
                                 (p.read(visual + 0x8C), 3, 0)]:
            stub(pc, count, value)
        for direction, sign in [(0, -1), (1, 1)]:
            p.write(obj + 0x4800, direction)
            calls.clear()
            p.call(0x832690, obj)
            self.assertEqual(calls.count((0x2050028, 793 + sign * 85, 302, 70)), 2)
            self.assertIn((p.read(visual + 0xC8), direction), calls)
            self.assertIn((p.read(visual + 0x8C), 793 + sign * 75, 302, 65), calls)
            self.assertIn((0xADE260, 0xE79358, 1, 0), calls)
            raw = 'Monster/Vehicle/Particle/ani/FireSmoke.ani\0'.encode('utf-16le')
            self.assertEqual(p.cpu.mem_read(0xE79358, len(raw)), raw)
            for removed in (obj + 1, obj):
                calls.clear()
                p.call(p.read(TABLE + 0x168), obj, removed)
                self.assertEqual(calls.count((0x2050028, 793, 302, 60)), int(removed == obj))

    def test_runtime(self):
        """实际 MAP 3003，复用既有信徒维修、条件变化、攻击槽概率和方向时钟回放。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', '--',
                        'temple_catapult', 'breakable_vehicle_zealot', 'monster_walk_direction_clock',
                        'breakable_attack_', 'monster_salvo_bomb_sub'], cwd=ROOT, check=True)
