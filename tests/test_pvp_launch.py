"""普通决斗场的实际入场属性、攻击资料、05h 和双方竖直运动。"""
import struct
import time
import unittest

from reference_attributes_exe import OriginalAttributes
from reference_movement_exe import OriginalMovement
from reference_skill_exe import OriginalSkills
from test_hit_reaction import OriginalHitReaction, bits, source
from test_launch import LaunchData, NativeLaunch, Z, launch, run
from test_pvp_balance import install_table
from test_pvp_combat import DuelNetwork, approach
import test_pvp


def fall_arguments(packet):
    """独立读取 4FC870 高位在前的七位组，只取受击者发送的原始状态正文。"""
    _, actor, state, size = struct.unpack_from('<HHBH', packet)
    assert state == 4 and len(packet) == 7 + size
    values = []
    current = 0
    for byte in packet[7:]:
        current = (current << 7) | (byte & 127)
        if not byte & 128:
            values.append(current if current < 2**31 else current - 2**32)
            current = 0
    assert not packet[-1] & 128 and len(values) == 5
    return str(actor), values


def speed_bounds(weight, args, gravity):
    """固定 4CAB97 抽样的两个端点，计算本次 05h 在原受击入口允许的初速范围。"""
    original = OriginalHitReaction()
    limits = []
    for value in (0, 999):
        original.cpu.mem_write(0x92b830, b'\xb8' + struct.pack('<I', value) + b'\xc3')
        original.cpu.ctl_remove_cache(0x92b830, 0x92b836)
        ctx = source()
        ctx['actor'].update(state=0, gravity_damage_tracking=False, damage_state_tracking=False,
                            damage_recovery_effect_enabled=False)
        ctx['environment'].update(weight=weight, fixed_gravity=gravity, event_slots=[])
        ctx['requests'] = [dict(state=4, arguments=args, reset_state_timer=True, reset_body_motion=True)]
        limits.append(original.run_entry(ctx)[-1]['physics']['state']['axes'][2]['velocity'])
    return limits


class NativeDuel(OriginalAttributes):
    """保留 4BDF40、三次 4C4AA0 复制及 7A6880 的实际属性选择。"""

    def __init__(self, rows):
        """复用普通频道和保护值夹具，获取 7A3330 的缺省重量倍率。"""
        super().__init__()
        self.rows = rows
        self.mode_entry = bytes(OriginalSkills().cpu.mem_read(0x441a70, 6))
        self.reset_values()
        self.multiplier = self.call(0x402180, [], self.actor + 0x524 + 0x2a0)
        self.recalculate = self.read_i(self.actor_table + 0x36c)

    def weights(self, job, level, weight):
        """4DD440 先读取职业重量，随后以决斗场 4 重算。空装备、无附加状态，外部提供登记等级。"""
        self.write_i(self.actor_table + 0x36c, self.recalculate)
        self.initial({'[weight]': weight}, job)
        self.protect(0x20b6018, 4)
        self.protect(self.attributes, level)
        self.cpu.mem_write(0x441a70, self.mode_entry)
        self.cpu.ctl_remove_cache(0x441a70, 0x441aa0)
        install_table(self, self.rows)
        for i in range(1, 4):
            base = self.actor + 0x524 + i * 0x570
            for offset in range(0, 0x570, 8):
                self.protect(base + offset, 0)
        self.protect(self.actor + 0x524 + 0x2a0, self.multiplier)
        self.write_i(0x20b6030, 0x20b9000)
        self.write_i(0x20ba00c, level)
        self.cpu.mem_write(0x578520, bytes.fromhex('8b442404 c70000a00b02 c20800'))
        self.write_i(self.actor_table + 0x368, 0x7a6880)
        self.write_i(self.actor_table + 0x36c, 0x4cf6d0)
        # 只隔离 HP/MP 上限、当前值、装备安装和从属对象判定。
        for pop, slots in [(0, [0x240, 0x244, 0x41c, 0x420]), (4, [0x374, 0x2c])]:
            addr = self.code + 0x7720 + pop * 4
            self.cpu.mem_write(addr, bytes.fromhex('31c0 c2') + struct.pack('<H', pop))
            for slot in slots:
                self.write_i(self.actor_table + slot, addr)
        self.call(0x4de3c0, [0], self.actor)
        fields = [self.call(0x7a6880, [i], self.actor) for i in range(4)]
        values = [self.call(0x402180, [], addr + 0x298) for addr in fields]
        # 与 OriginalSkills 约定一致，浮点读取器由外部传入原复制出的单精度值。
        self.write_i(fields[3] + 0x2a0, self.call(0x402180, [], fields[3] + 0x2a0))
        return values + [self.call(0x4cd380, [], fields[3])]


class PvPValues(LaunchData, unittest.TestCase):
    """将真实脚本、决斗角色和独立原指令的结果逐项对照。"""

    def test_weight_layers(self):
        """六职业各六个等级，包含两种入场资料来源和普通模式四的四组重量。"""
        raw = self.read('etc/etcparameter.etc').split('[PVP equalization]')[1].split('[/PVP equalization]')[0]
        values = list(map(float, raw.split()))
        native = NativeDuel([values[i:i+13] for i in range(0, len(values), 13)])
        cases = [launch(j, 1, level=level) for j in range(6) for level in (1, 17, 18, 19, 59, 60)]
        for case, result in zip(cases, run(cases), strict=True):
            job = case['job']
            weights = native.weights(job, case['level'], self.weights[job])
            self.assertEqual(weights, [self.weights[job]] * 5, case)
            self.assertEqual(result['weight'], weights[-1], case)
            self.assertEqual(result['lift'], self.lifts(job, *Z[job][2:], True)[0], case)

    def test_second_launch(self):
        """同一上挑在各职业浮空中追击。原 14h、4C93E0、4C9260 与 4CA0D0 分段执行。"""
        native = NativeLaunch()
        movement = OriginalMovement()
        original = OriginalHitReaction()
        cases = [launch(0, 10, target=t, prior_percent=p)
                 for t in range(6) for p in (0, 19, 20, 21, 25, 30, 40)]
        for case, result in zip(cases, run(cases), strict=True):
            before, target = result['prior'], result['target']
            damage = before['maximum'] * case['prior_percent'] // 100
            native.start(before['maximum'], False)
            native.hit(damage, 0)
            total, adjustment, _, _ = native.frame()
            self.assertEqual([before['damage'], before['adjustment']], [total, adjustment], case)
            gravity = movement.gravity(dict(base_gravity=-1500, actor_adjustment=adjustment,
                                          map_adjustment=0, jump_speed=100, jump_speed_multiplier=1), True)
            self.assertEqual(before['axis']['acceleration'], gravity, case)
            self.assertGreater(before['axis']['position'], 0, case)
            self.assertEqual(target['peer'], before['axis'], case)
            self.assertEqual(target['weight'], self.weights[case['target']], case)
            self.assertEqual(target['args'][1:], [0, 1, result['push'], result['lift']], case)
            ctx = source()
            ctx['actor'].update(state=4, damage_phase=0, gravity_damage_tracking=False,
                                damage_state_tracking=False, damage_recovery_effect_enabled=False)
            ctx['environment'].update(weight=target['weight'], fixed_gravity=gravity, event_slots=[])
            ctx['physics']['axes'][2]['position'] = before['axis']['position']
            ctx['hit_entry'] = dict(seed=target['seed'], old_kind=1)
            ctx['requests'] = [dict(state=4, arguments=target['args'], reset_state_timer=True, reset_body_motion=True)]
            axis = original.run_entry(ctx)[-1]['physics']['state']['axes'][2]
            self.assertEqual(bits(target['axis']['velocity']), bits(axis['velocity']), case)
            self.assertEqual(target['axis']['acceleration'], axis['acceleration'], case)


class DuelLaunch(LaunchData, unittest.TestCase):
    """只改临时账号的学习等级。真实房间、地图、天平、空栏装备、技能键和回环通知均保留。"""
    setUp = test_pvp.Pvp.setUp
    start = test_pvp.Pvp.start
    stop = test_pvp.Pvp.stop
    tearDown = test_pvp.Pvp.tearDown
    peer = test_pvp.Pvp.peer
    play_clients = test_pvp.Pvp.play_clients
    close_clients = test_pvp.Pvp.close_clients

    def duel(self, job, target, level):
        """双方分别检查同一角色的重量、技能等级、出手参数和首次上升。"""
        net = DuelNetwork()
        _, _, skill, column = Z[job]
        rank = 10
        lift = self.lifts(job, skill, column, True)[rank-1]

        def replay(tick, first, second):
            """控制端发起技能，读取受击控制者的 05h 和真实运动。STUCK 时等待冷却后再试。"""
            owner = str(second['others'][0]['actor'])
            victim = str(first['others'][0]['actor'])
            self.assertEqual((first['level'], second['level']), (60, level))
            for view in (first, second):
                actors = view['pvp']['launch']
                self.assertEqual(actors[owner]['weight'], self.weights[job])
                self.assertEqual(actors[victim]['weight'], self.weights[target])
                self.assertEqual(actors[owner]['z_rank'], rank)
            for _ in range(4):
                first, second = approach(tick, first, second, 86 if job == 3 else 60)
                start = len(net.hits)
                seen = [set(), set()]
                axes = [[], []]
                motion = [set(), set()]
                for n in range(65):
                    first = tick(0, ms=25, keys={'KeyA': n == 0})
                    second = tick(1, ms=25)
                    for i, view in enumerate((first, second)):
                        actors = view['pvp']['launch']
                        seen[i].add(actors[owner]['lift'])
                        axes[i].append(actors[victim]['z'])
                        packet = actors[victim]['motion_z']
                        if packet and packet[1] > 0:
                            motion[i].add(tuple(packet))
                    time.sleep(.026)
                self.assertGreater(len(net.hits), start)
                if not net.hits[start][-1]:
                    break
                for _ in range(20):
                    first, second = tick(0, ms=200), tick(1, ms=200)
                # 前冲技能即使 STUCK 也会越过目标。退回出招距离外，再由 approach 转身靠近。
                for _ in range(45):
                    dx = first['position'][0] - second['position'][0]
                    if abs(dx) > 110:
                        break
                    first = tick(0, keys={'ArrowLeft': dx < 0, 'ArrowRight': dx >= 0})
                    second = tick(1)
                    time.sleep(.025)
            else:
                self.fail(net.hits)
            self.assertIn(lift, seen[0] & seen[1])
            self.assertTrue(net.falls, net.hits)
            seat, body = net.falls[0]
            actor, args = fall_arguments(body)
            self.assertEqual((seat, actor, args[1:3], args[4]), (1, victim, [0, 1], lift))
            lo, hi = speed_bounds(self.weights[target], args, -1500)
            self.assertLess(lo, hi)
            for side in axes:
                self.assertGreater(max(z['position'] for z in side), 0)
                up = next(z for z in side if z['velocity'] > 0)
                self.assertEqual(up['acceleration'], -1500)
            speed = max(z['velocity'] for z in axes[1])
            self.assertTrue(lo <= speed <= hi, (lo, speed, hi, args))
            # 05h 只装受击动作。用同一份 04h 核实两端实际传送的高度、上升速度和加速度。
            shared = motion[0] & motion[1]
            self.assertTrue(shared, (job, motion))
            self.assertTrue(any(a == -1500 and lo <= v <= hi for _, v, a in shared),
                            (job, lo, hi, shared))

        self.play_clients(False, job, target, skills=(skill,), skill_rank=rank, levels=(60, level),
                          exercise=replay, network=net)

    def test_jobs(self):
        """每个职业各施放和承受一次十级浮空技，目标覆盖一级、转职边界和天平基准等级。"""
        for job, level in enumerate((1, 17, 18, 19, 59, 60)):
            if job:
                self.tearDown()
                self.setUp()
            with self.subTest(job=job, level=level):
                self.duel(job, (job+1) % 6, level)
