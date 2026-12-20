"""隔离运行 Citris-60 的伤害回报和重力函数，对照 Rust 玩家逐帧状态。"""
import json
import os
import struct
import subprocess
import unittest
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI,
                               UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_skill_exe import OriginalSkills
from reference_physics_exe import ROOT

PROBE = Path(os.environ.get('GAME_PVP_PROTECTION_PROBE',
                            ROOT / 'target/debug/examples/pvp_protection_probe.exe'))


class OriginalProtection(OriginalSkills):
    """保留原 944BED、4C95D0、4C8BF0、4C8C10、4C93E0 和原常量。"""

    def __init__(self):
        """提供对象当前 Z、最大 HP、时钟。模式零只检查 +1F14，不分派物理写入。"""
        super().__init__()
        for slot, offset in [(0xa0, 0x40), (0x244, 0x44)]:
            at = self.code + 0x2000 + slot
            self.cpu.mem_write(at, b'\xa1' + struct.pack('<I', self.attributes + offset) + b'\xc3')
            self.write_i(self.actor_table + slot, at)

    def start(self, maximum, marked):
        """设置状态 4 的初始记录，恢复阶段的标记另由原入口测试核对。"""
        self.reset()
        self.protect(self.actor + 0x1e20, 4)
        self.write_i(self.attributes + 0x44, maximum)
        self.write_i(self.actor + 0x1f20, -1)
        self.cpu.mem_write(self.actor + 0x1f0c, bytes([1]))
        self.cpu.mem_write(self.actor + 0x1f19, bytes([1, marked]))

    def hit(self, amount, now):
        """从第二个伤害整数已读入的接收现场运行，保留两个原始加法和状态查询。"""
        self.write_i(self.attributes + 0x20, now)
        self.write_i(0x200f000 - 0x30, amount)
        self.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        self.cpu.reg_write(UC_X86_REG_EDI, self.actor)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x944bed, 0x944c23, count=10000)

    def frame(self):
        """直接读出原更新后的累计量、重力调整和首次保护时刻。"""
        self.call(0x4c93e0, [], receiver=self.actor)
        return [self.read_i(self.actor + offset) for offset in (0x1f10, 0x1f14, 0x1f1c, 0x1f20)]

    def transition(self, state, phase=0):
        """状态入口的最后一段。保护标记、首次时刻、倒地累计均由原指令维护。"""
        self.protect(self.actor + 0x1e20, state)
        self.protect(self.actor + 0x1fd4, phase)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
        self.cpu.emu_start(0x4cbc92, 0x4cbd24, count=10000)

    def prepare_hold(self):
        """提供控制权、动作与普通防御。保留 4FC5B0，用 +2A4 的调用次数观测立即提交。"""
        self.start(10000, False)
        self.transition(4, 2)
        self.cpu.mem_write(0x4a8e70, bytes.fromhex('b001 c3'))
        self.protect(self.actor + 0x1f58, 1)
        self.cpu.mem_write(self.actor + 0x49d, bytes([1, 1]))
        self.cpu.mem_write(self.actor + 0x480, bytes([1]))
        self.write_i(self.actor + 0x484, -1)
        self.write_i(self.actor_table + 0x2a0, 0x4fc5b0)
        self.write_i(self.actor_table + 0x2f8, 0x43e4b0)
        self.write_i(self.owner + 4, self.actor)
        self.protect(self.owner + 0x40, 0)
        self.write_i(self.owner + 0x3b2c, self.actor)
        self.write_i(self.owner + 0x347c, self.actor)
        stubs = {
            0x2c: '31c0 c20400', 0x23c: '8d89201e0000 b880214000 ffe0',
            0x2a4: 'ff8140010000 c3', 0x5b8: 'b801000000 c3', 0x390: 'b801000000 c3',
            0x32c: '31c0 c20800', 0x398: 'b801000000 c20400',
            0x39c: 'b801000000 c3', 0x434: '31c0 c20400',
        }
        for i, (slot, code) in enumerate(stubs.items()):
            address = self.code + 0x3000 + i * 32
            self.cpu.mem_write(address, bytes.fromhex(code))
            self.write_i(self.actor_table + slot, address)

    def hold(self, entry):
        """运行裂波斩附加对象、嗜魂之手或虎袭的持有检查，返回本次发出的原状态请求。"""
        self.write_i(self.actor + 0x140, 0)
        if entry == 0x5c5110:
            self.call(entry, [], self.owner)
        else:
            self.cpu.reg_write(UC_X86_REG_ESI, self.owner)
            self.cpu.reg_write(UC_X86_REG_EDI, 0)
            self.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
            self.cpu.emu_start(entry, {0x78aba1: 0x78abfd, 0x763af0: 0x766f3f}[entry], count=10000)
        return [self.read_i(self.actor + 0x484)] * self.read_i(self.actor + 0x140)

    def end_status(self, kind):
        """从原异常结束表取入口，执行状态查询和 4FC5B0，略过声效及破碎粒子。"""
        entry = self.read_i(0x529778 + (kind - 1) * 4)
        # 石化分支在 529427 调用 527C00，停在随后的颜色恢复之前。
        begin, end = {0x529431: (0x52943d, 0x52946d), 0x5294c6: (0x5294d2, 0x52964c),
                      0x529415: (0x527c31, 0x527c72)}[entry]
        self.write_i(self.owner + 0x30, self.actor)
        self.write_i(self.actor_table + 0x2a8, 0x43e460)
        self.cpu.reg_write(UC_X86_REG_ESI, self.owner)
        self.cpu.reg_write(UC_X86_REG_EDI, 0)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
        self.cpu.emu_start(begin, end, count=10000)
        return self.read_i(self.actor + 0x484), self.read_i(self.actor + 0x498)

    def normal_reaction(self, z, constraint, reaction=1):
        """完整执行 4BE410。夹具提供玩家类型、存活、普通防御、动作资源和攻击资料。"""
        self.write_i(self.actor_table + 0x210, 0x43e430)
        self.write_i(self.actor + 0x1f0, constraint)
        self.write_i(self.attributes + 0x40, z)
        # +400 查询死亡，+1A8 返回本体上的攻击资料，+2C 和 RTTI 返回玩家身份。
        for i, (slot, code) in enumerate([(0x400, '31c0 c3'), (0x1a8, '8bc1 c3'),
                                           (0x2c, 'b001 c20400')]):
            at = self.code + 0x3600 + i * 16
            self.cpu.mem_write(at, bytes.fromhex(code))
            self.write_i(self.actor_table + slot, at)
        self.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 c3'))
        self.write_i(self.owner, self.actor_table)
        self.write_i(self.owner + 0xec, reaction)
        return self.call(0x4be410, [self.attributes + 0x60, self.attributes + 0x64, self.owner],
                         self.actor)

    def end_knockback(self, now, duration):
        """实际运行 4CC623 的状态三到期分支，保留原始 4FC5B0 请求队列。"""
        self.protect(self.actor + 0x1f74, duration)
        self.write_i(self.attributes + 0x20, now)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
        self.cpu.emu_start(0x4cc623, 0x4cd007, count=10000)
        return self.read_i(self.actor + 0x484)


def state(code, *args):
    """生成原状态参数。"""
    return dict(state=[code, args])


AIR = state(4, 1, 0, 0, 0, 80)
GROUND = state(4, 1, 2, 0, 0, 0)
SIT = state(1)


def case(*steps, maximum=10000, remote=False, pvp=True):
    """每组使用独立的角色和动作时钟。"""
    return dict(steps=steps, maximum=maximum, remote=remote, pvp=pvp)


def run(*cases):
    """批量运行带原 PVF 的玩家实例，不连接运行中的服务器。"""
    result = subprocess.run([PROBE], input=json.dumps(cases).encode(),
                            cwd=ROOT, capture_output=True, timeout=90)
    if result.returncode:
        raise AssertionError(result.stderr.decode())
    return json.loads(result.stdout)


class Protection(unittest.TestCase):
    """覆盖接收、物理、起身与过期，保持控制端与非控制端分离。"""

    def test_standing_chain(self):
        """连续地面硬直的伤害合计越过两条保护线，逐击对照原站立反应和 14h 累计。"""
        native = OriginalProtection()
        native.prepare_hold()
        native.transition(0)
        native.write_i(native.attributes + 0x44, 100)
        hits = [dict(hit=False), 'after_collision'] * 11
        trace, = run(case(*hits, dict(frame=3000), 'after_collision', maximum=100))
        hp = 100
        for step in trace[1:len(hits):2]:
            applied = hp - step['hp']
            self.assertGreater(applied, 0)
            hp = step['hp']
            native.hit(applied, 0)
            reaction = native.normal_reaction(0, 0)
            self.assertEqual(reaction, 3)
            self.assertEqual(step['sent'], [reaction])
            native.transition(reaction)
            self.assertEqual(native.frame(), [applied, 0, 0, -1])
            self.assertEqual([step[k] for k in ('gravity', 'adjustment', 'down', 'start')],
                             [applied, 0, 0, -1])
            self.assertEqual(step['progress'], [0, 0])
        self.assertGreater(100 - hp, 50)
        # 同样的累计下，关闭反应与本击自身要求击倒仍分别走原分支。
        self.assertEqual(native.normal_reaction(0, 0, 0), -1)
        self.assertEqual(native.normal_reaction(0, 0, 2), 4)
        self.assertEqual(native.end_knockback(99, 100), -1)
        self.assertEqual(native.end_knockback(100, 100), 0)
        self.assertEqual(trace[-1]['sent'], [0])

    def test_status_exit(self):
        """三种固定状态到期，先留在九参与碰撞。真正站立后才清除倒地，下一帧重算重力。"""
        native = OriginalProtection()
        for kind in (1, 3, 7):
            native.prepare_hold()
            native.hit(1000, 0)
            native.frame()
            native.transition(9)
            native.hit(1600, 1)
            native.frame()
            self.assertEqual(native.end_status(kind), (0, 0))
            native.transition(0)
            expected = native.frame()
            # 眩晕等 4 的恢复请求，冰冻和石化在异常更新时即申请 9。
            steps = (GROUND, dict(report=1000), dict(status=[kind, 1000]), dict(frame=1),
                     'after_collision', dict(report=1600), dict(frame=5), 'after_collision',
                     dict(status=[kind, 0]), 'before_collision')
            trace, = run(case(*steps, 'after_collision', dict(frame=6)))
            self.assertEqual(trace[-3]['state'], 9)
            self.assertEqual(trace[-3]['pending'], 0)
            self.assertEqual(trace[-3]['down'], 2600)
            self.assertEqual(trace[-2]['sent'], [0])
            self.assertTrue(trace[-2]['box'])
            self.assertEqual(trace[-2]['gravity'], 2600)
            self.assertEqual([trace[-1][k] for k in ('gravity', 'adjustment', 'down', 'start')],
                             expected)

    def test_shatter(self):
        """经真实 13h 回调比较解冻后的硬直和再次击飞，未解冻的普攻仍不打断固定动作。"""
        prefix = (GROUND, dict(report=1000), dict(status=[1, 1000]), dict(frame=1),
                  'after_collision', dict(report=1600), dict(frame=5))
        heights = [(0, 0), (40, 0), (40, 1)]
        native = OriginalProtection()
        for (z, constraint), trace in zip(heights, run(*(
                case(*prefix, dict(height=h), 'fire_hit', 'after_collision', dict(frame=6))
                for h in heights)), strict=True):
            native.prepare_hold()
            native.hit(1000, 0)
            native.frame()
            native.transition(9)
            native.hit(1600, 1)
            native.frame()
            self.assertEqual(native.end_status(1), (0, 0))
            native.hit(trace[-4]['hp'] - trace[-3]['hp'], 5)
            reaction = native.normal_reaction(z, constraint)
            self.assertEqual(trace[-3]['statuses'], [])
            self.assertEqual(trace[-2]['sent'], [reaction])
            native.transition(reaction)
            self.assertEqual([trace[-1][k] for k in ('gravity', 'adjustment', 'down', 'start')],
                             native.frame())
        frozen, stunned, sleep, overlap = run(
            case(*prefix, dict(hit=False), 'after_collision'),
            case(GROUND, dict(report=2500), dict(status=[3, 1000]), dict(frame=1),
                 'after_collision', dict(hit=False), 'after_collision', dict(frame=2)),
            case(GROUND, dict(report=2500), dict(status=[8, 1000]), dict(frame=1),
                 dict(status=[8, 0]), 'after_collision'),
            case(*prefix, dict(status=[3, 1000]), dict(status=[1, 0]), 'after_collision',
                 dict(frame=6), 'after_collision'))
        self.assertEqual(frozen[-1]['state'], 9)
        self.assertGreater(frozen[-1]['down'], 2600)
        self.assertEqual(stunned[-2]['sent'], [3])
        self.assertEqual(stunned[-1]['progress'], [0, 0])
        self.assertEqual(sleep[-1]['sent'], [4])
        self.assertEqual(sleep[-1]['down'], 2500)
        self.assertEqual(overlap[-3]['sent'], [0])
        self.assertEqual(overlap[-1]['sent'], [9])
        self.assertEqual(overlap[-1]['down'], 0)

    def test_same_frame_status(self):
        """眩晕已申请九但本帧尚未进入。相同优先级的后来受击按旧动作四决定反应。"""
        steps = (GROUND, dict(report=2500), dict(status=[3, 1000]), dict(frame=1),
                 'before_collision')
        hit, missed = run(*(case(*steps, dict(hit=stuck), 'after_collision')
                            for stuck in (False, True)))
        self.assertEqual(hit[-3]['state'], 4)
        self.assertEqual(hit[-3]['pending'], 9)
        self.assertEqual(hit[-1]['sent'], [4])
        self.assertGreater(hit[-1]['down'], 2500)
        self.assertEqual(missed[-1]['sent'], [9])
        self.assertEqual(missed[-1]['down'], 2500)

    def test_progress(self):
        """恰到阈值留出最后一像素。越线后最大生命变化、受身蹲伏、起跳分别检查。"""
        steps = (GROUND, dict(report=1500), dict(report=500), dict(report=1),
                 dict(maximum=20000), dict(frame=2))
        local, remote, quick, jump, single = run(
            case(*steps), case(*steps, remote=True),
            case(dict(learn=190), GROUND, dict(report=2500), dict(frame=1), state(15, 190),
                 dict(frame=2)),
            case(GROUND, dict(report=2500), dict(frame=1), state(6, 0, 0, 0)),
            case(dict(report=1000), AIR))
        self.assertEqual([s['progress'] for s in local], [s['progress'] for s in remote])
        widths = [[int(69 * p) for p in row['progress']] for row in local]
        self.assertEqual(widths, [[0, 0], [51, 68], [68, 69], [69, 69], [34, 69], [34, 69]])
        self.assertEqual(quick[-2]['down'], 0)
        self.assertFalse(quick[-2]['box'])
        self.assertEqual(quick[-1]['gravity'], 0)
        self.assertEqual(jump[-1]['gravity'], 0)
        self.assertEqual(jump[-1]['down'], 0)
        self.assertEqual([s['progress'] for s in single], [[0, 0], [0.5, 0]])

    def test_grab_order(self):
        """比较起身提交前、提交后、再经过一次贴地更新时的确认，释放后再命中一次。"""
        prefix = (GROUND, dict(report=2500), dict(frame=1), 'before_collision')
        suffix = ('confirm', 'hold', 'hold', dict(frame=4), dict(release=[500, 200]),
                  dict(report=100), dict(frame=5))
        orders = [(), ('after_collision',), ('after_collision', dict(frame=2))]
        traces = run(*(case(*prefix, *extra, *suffix) for extra in orders))
        native = OriginalProtection()
        for entry in (0x5c5110, 0x78aba1, 0x763af0):
            for extra, trace in zip(orders, traces, strict=True):
                with self.subTest(entry=hex(entry), extra=extra):
                    native.prepare_hold()
                    native.hit(2500, 0)
                    native.frame()
                    native.call(0x4c9660, [], native.actor)
                    self.assertEqual(native.read_i(native.actor + 0x484), 1)
                    self.assertEqual(trace[3]['pending'], 1)
                    self.assertEqual(trace[3]['sent'], [])
                    self.assertTrue(trace[3]['box'])
                    if extra:
                        self.assertEqual(trace[4]['sent'], [1])
                        native.transition(1)
                        native.write_i(native.actor + 0x484, -1)
                        # 起身事件关闭 +49D 后，新的碰撞在 4F91C0 提前返回。
                        native.cpu.mem_write(native.actor + 0x49d, bytes([0]))
                        self.assertFalse(native.call(0x4f91c0, [native.owner], native.actor) & 255)
                        if len(extra) == 2:
                            native.frame()
                    confirm, held, repeated, _, released, _, end = trace[-len(suffix):]
                    self.assertTrue(native.call(0x4bc280, [native.owner, 1], native.actor) & 255)
                    self.assertTrue(confirm['confirmed'])
                    self.assertEqual(held['sent'], native.hold(entry))
                    self.assertEqual(held['state'], 9)
                    self.assertEqual(native.read_i(native.actor + 0x498), 3)
                    native.transition(9)
                    native.write_i(native.actor + 0x484, -1)
                    self.assertEqual(repeated['sent'], native.hold(entry))
                    self.assertEqual(repeated['sent'], [])
                    self.assertEqual(held['box'], not extra)
                    self.assertEqual(released['sent'], [4])
                    native.frame()
                    native.transition(4)
                    native.hit(100, 4)
                    self.assertEqual([end[k] for k in ('gravity', 'adjustment', 'down', 'start')],
                                     native.frame())
        self.assertEqual([(r[-1]['gravity'], r[-1]['down']) for r in traces],
                         [(2600, 2600), (2600, 0), (100, 0)])

    def test_delayed_confirmation(self):
        """同一成功接触的 05h 跨过起身。三种职业动作都通过公共同步恢复持有关系。"""
        skills = ([0, 58, 32, [0]], [0, 31, 26, [0, 31]], [4, 8, 25, [0]])
        traces = run(*(case(GROUND, dict(report=2500), dict(frame=1), 'before_collision',
                            dict(contact=skill), 'after_collision', dict(frame=2),
                            'deliver', 'sync', AIR, 'sync', 'sync') for skill in skills))
        for skill, trace in zip(skills, traces, strict=True):
            with self.subTest(skill=skill):
                self.assertTrue(trace[4]['box'])
                self.assertEqual(trace[5]['sent'], [1])
                self.assertEqual(trace[7]['state'], 1)
                self.assertEqual([r['sent'] for r in trace[8:]], [[9], [], [9], []])
                self.assertTrue(all(not r['box'] for r in trace[5:]))
                self.assertTrue(all((r['gravity'], r['down']) == (0, 0) for r in trace[6:]))

    def test_hold_lifetime(self):
        """关系持续时恢复状态九且原点不变。远端、死亡和禁止请求分别检查。"""
        again, peer, dead, disabled = run(
            case(GROUND, 'hold', dict(height=[42, 0]), AIR, 'hold', 'hold'),
            case(GROUND, 'hold', state(9), 'hold', remote=True),
            case(GROUND, dict(hp=0), 'hold'),
            case(GROUND, dict(requests=False), 'confirm'))
        self.assertEqual(again[4]['sent'], [9])
        self.assertEqual(again[1]['origin'], again[4]['origin'])
        self.assertEqual(again[5]['sent'], [])
        self.assertTrue(all(not r['sent'] for r in peer + dead))
        self.assertIsNone(dead[-1]['origin'])
        native = OriginalProtection()
        native.prepare_hold()
        native.cpu.mem_write(native.actor + 0x480, bytes([0]))
        self.assertFalse(native.call(0x4bc280, [native.owner, 1], native.actor) & 255)
        self.assertFalse(disabled[-1]['confirmed'])

    def test_collision_before_recovery(self):
        """不经过抓取，同帧普通受击可覆盖起身。STUCK 不覆盖也不清除起身无敌。"""
        prefix = (GROUND, dict(report=2500), dict(frame=1), 'before_collision')
        hit, stuck = run(*(case(*prefix, dict(hit=miss), 'after_collision',
                                dict(frame=700), dict(frame=701)) for miss in (False, True)))
        self.assertEqual(hit[5]['sent'], [4])
        self.assertTrue(hit[5]['marked'])
        self.assertGreater(hit[5]['down'], 2500)
        self.assertEqual(stuck[5]['sent'], [1])
        self.assertFalse(stuck[5]['marked'])
        self.assertEqual([r['box'] for r in stuck[5:]], [False, False, True])

    def test_controlled_hit(self):
        """从 13h 普攻通知开始。只有控制端实扣一次，STUCK 和旁观端不生成新回报。"""
        local, remote = run(case(GROUND, dict(hit=True), dict(hit=False)),
                            case(GROUND, dict(hit=False), remote=True))
        self.assertEqual(local[1]['reports'], 0)
        self.assertEqual(remote[-1]['reports'], 0)
        self.assertEqual(local[-1]['reports'], 1)
        applied = local[0]['hp'] - local[-1]['hp']
        self.assertGreater(applied, 0)
        self.assertEqual(local[-1]['gravity'], applied)
        self.assertEqual(local[-1]['down'], applied)

    def test_hit_during_recovery(self):
        """恰在阈值时继续普攻，先接收优先级更高的受击动作，再请求起身。"""
        trace, = run(case(GROUND, dict(report=1500), dict(hit=False), dict(frame=1),
                          GROUND, dict(frame=2), SIT, dict(frame=701), dict(frame=702)))
        self.assertEqual(trace[1]['start'], -1)
        self.assertGreater(trace[2]['down'], 1500)
        self.assertEqual(trace[3]['pending'], 4)
        self.assertEqual(trace[4]['start'], 0)
        self.assertEqual(trace[5]['pending'], 1)
        self.assertEqual([r['box'] for r in trace[6:]], [False, False, True])

    def test_native(self):
        """两侧阈值、非整除 HP、大数单精度写回、首次时刻锁存。"""
        native = OriginalProtection()
        queries, expected = [], []
        # 7A6D60 的最大 HP 基值先写单精度，选可精确表示的大数以隔离分子舍入。
        for maximum in (10000, 15937, 1719907, 100000008):
            for marked in (False, True):
                native.start(maximum, marked)
                steps = [GROUND if marked else AIR]
                rows = []
                total = 0
                for now, amount in enumerate([maximum * 15 // 100, maximum * 15 // 100 + 1,
                                              maximum // 5, maximum // 5 + 1, maximum // 4,
                                              maximum * 37 // 100], 1):
                    delta = amount - total
                    steps.extend([dict(frame=now), dict(report=delta), dict(frame=now)])
                    native.hit(delta, now)
                    rows.append(native.frame())
                    total = amount
                queries.append(case(*steps, maximum=maximum))
                expected.append(rows)
        for query, rows, trace in zip(queries, expected, run(*queries)):
            for row, actual in zip(rows, trace[3::3], strict=True):
                self.assertEqual(actual['maximum'], query['maximum'])
                self.assertEqual([actual[k] for k in ('gravity', 'adjustment', 'down', 'start')], row)
                self.assertEqual(actual['acceleration'], -1500 + row[1])

    def test_recovery(self):
        """起身前检查原状态请求，过线后不等待动作结束，远端仅接收。"""
        steps = (GROUND, dict(report=1500), dict(frame=1), dict(report=1), dict(frame=2),
                 SIT, dict(frame=701), dict(frame=702))
        local, peer, dungeon = run(case(*steps), case(*steps, remote=True), case(*steps, pvp=False))
        self.assertIsNone(local[2]['pending'])
        self.assertEqual(local[4]['pending'], 1)
        self.assertIsNone(peer[4]['pending'])
        for trace in (local, peer):
            self.assertEqual(trace[4]['down'], 1501)
            self.assertFalse(trace[5]['marked'])
            self.assertEqual(trace[5]['down'], 0)
            self.assertEqual([r['box'] for r in trace[5:]], [False, False, True])
        self.assertTrue(all(r['box'] and not r['marked'] for r in dungeon))

    def test_gravity_conditions(self):
        """验证 4C95D0 的状态九、对象高度约束和普通离地分支。"""
        native = OriginalProtection()
        queries, expected = [], []
        for code, z, constraint in [(9, 0, 0), (0, 0, 0), (0, 80, 0), (0, 80, 4)]:
            native.start(10000, False)
            native.protect(native.actor + 0x1e20, code)
            native.write_i(native.attributes + 0x40, z)
            native.write_i(native.actor + 0x1f0, constraint)
            native.hit(1500, 0)
            native.hit(1000, 0)
            expected.append(native.frame())
            queries.append(case(state(code), dict(height=[z, constraint]), dict(report=1500),
                                dict(report=1000), dict(frame=0)))
        for row, trace in zip(expected, run(*queries), strict=True):
            self.assertEqual([trace[-1][k] for k in ('gravity', 'adjustment', 'down', 'start')], row)

    def test_landing(self):
        """扫地后再次挑起不能在半空强制站立，着地时跳过反弹，死亡优先。"""
        again, dead, paused = run(
            case(GROUND, dict(report=1501), AIR, dict(frame=50), dict(frame=900)),
            case(GROUND, dict(report=10000), dict(frame=1)),
            case(GROUND, dict(pause=80), dict(report=1501), dict(frame=1)))
        self.assertGreater(again[3]['z'], 0)
        self.assertIsNone(again[3]['pending'])
        self.assertEqual(again[4]['pending'], 1)
        self.assertEqual(dead[-1]['pending'], 5)
        self.assertEqual(paused[-1]['pending'], 1)

    def test_reset(self):
        """站立不累加，首击可带入浮空。HP 同步不计伤，离开或复活撤销修正。"""
        trace, revived, remote = run(
            case(dict(report=2000), dict(report=100), AIR, dict(report=2400), dict(frame=1),
                 dict(hp=3000), dict(maximum=20000), dict(frame=2), SIT, dict(frame=3),
                 dict(height=[0, 0]), dict(frame=4)),
            case(GROUND, dict(report=2500), dict(frame=1), dict(hp=0), 'revive'),
            case(AIR, dict(report=2500), dict(frame=1), remote=True))
        self.assertEqual(trace[1]['gravity'], 100)
        self.assertEqual(trace[4]['acceleration'], -3000)
        self.assertEqual(trace[7]['gravity'], 2500)
        self.assertEqual(trace[7]['adjustment'], 0)
        self.assertGreater(trace[9]['z'], 0)
        self.assertEqual(trace[9]['gravity'], 2500)
        self.assertEqual(trace[-1]['gravity'], 0)
        self.assertEqual(revived[-1]['down'], 0)
        self.assertEqual(revived[-1]['adjustment'], 0)
        self.assertEqual(remote[-1]['adjustment'], -1500)
        self.assertEqual(remote[-1]['acceleration'], remote[0]['acceleration'])
