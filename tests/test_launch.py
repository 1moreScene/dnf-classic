"""核对六职业浮空技能的实际 ATK、原受击参数生成及落地前的初速度。"""
import itertools
import json
import os
from pathlib import Path
import re
import subprocess
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_pvf import Archive
from test_hit_reaction import OriginalHitReaction, ROOT, bits, source
from test_pvp_protection import OriginalProtection

PROBE = Path(os.environ.get('GAME_LAUNCH_PROBE', ROOT / 'target/debug/examples/launch_probe.exe'))
# 状态号、参数、技能号、浮空力列。职业入口证据见 docs/resources/hit-feedback.md。
Z = [(28, [2, 46], 46, 1), (30, [], 5, 2), (20, [4], 4, 2),
     (23, [12], 12, 2), (20, [], 1, 1), (20, [4], 4, 2)]


def launch(job, rank, pvp=True, **extra):
    """向职业接收入口提供状态和学习等级。"""
    state, args, skill, _ = Z[job]
    return dict(job=job, state=state, args=args, skill=[skill, rank], pvp=pvp, **extra)


def run(cases):
    """批量运行独立角色，禁止用虚构属性覆盖真实 CHR。"""
    result = subprocess.run([PROBE], cwd=ROOT, input=json.dumps(cases).encode(),
                            capture_output=True, timeout=180)
    if result.returncode:
        raise AssertionError(result.stderr.decode())
    return json.loads(result.stdout)


class NativeLaunch(OriginalProtection):
    """使用实际 4F98F0、4DD2D0 和 4C1660 的状态四参数生成片段。"""

    def weight(self, base):
        """执行 4CD380。夹具的浮点 getter 直接返回写入的无加成倍率，整数仍走原读取。"""
        self.protect(self.attributes + 0x298, base)
        self.write_i(self.attributes + 0x2a0, bits(1.))
        return self.call(0x4cd380, [], receiver=self.attributes)

    def arguments(self, old_state, attack):
        """外部提供目标状态和本次攻击字段，跳过向量的存储分配。"""
        self.prepare_hold()
        self.transition(old_state)
        self.write_i(self.actor_table + 0x480, 0x4dd2d0)
        if self.normal_reaction(0, 0, attack['reaction']) != 4:
            raise AssertionError('原受击入口没有选择状态四')
        for field, value in [(0x1c, 1), (0xf8, attack['lift']), (0x130, attack['bounce']),
                             (0x19c, attack['ignore'])]:
            self.protect(self.owner + field, value)
        frame = 0x200f000
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x200)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_EDI, self.owner)
        self.cpu.emu_start(0x4c1a37, 0x4c1a48, count=10000)
        self.cpu.reg_write(UC_X86_REG_EBX, 4)
        self.write_i(frame - 0x18, self.owner)
        self.write_i(frame - 0x24, 0)
        self.cpu.emu_start(0x4c20a6, 0x4c20fc, count=10000)
        self.cpu.emu_start(0x4c221c, 0x4c2246, count=10000)
        return (bool(self.cpu.mem_read(frame - 0xd, 1)[0]), self.read_i(frame - 0x20),
                self.cpu.reg_read(UC_X86_REG_EAX))


class LaunchData:
    """动作探针和双客户端共用的独立脚本读取。"""

    @classmethod
    def setUpClass(cls):
        """从职业列表解析六份 CHR 和技能索引，保留女枪的独立路径。"""
        cls.archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.chr = cls.paths('character/character.lst')
        cls.skills = cls.paths('skill/skilllist.lst')
        cls.weights = [int(re.search(r'\[weight\]\s*(\d+)', cls.read(cls.chr[j]), re.I)[1])
                       for j in range(6)]

    @classmethod
    def read(cls, path):
        """按原归档编码读取本次涉及的角色、技能和攻击脚本。"""
        return cls.archive.read(path).decode('cp949')

    @classmethod
    def paths(cls, path):
        """按 LST 的编号与相对路径取最后一次登记。"""
        return {int(k): path.split('/')[0] + '/' + v for k, v in
                re.findall(r'(\d+)\s*`([^`]+)`', cls.read(path))}

    @classmethod
    def lifts(cls, job, skill, column, pvp):
        """取本组技能的普通等级列，按场景读取独立覆盖，空段保留原值。"""
        raw = cls.read(cls.paths(cls.skills[job])[skill]).lower()
        blocks = dict(re.findall(r'\[(dungeon|pvp)\](.*?)\[/\1\]', raw, re.S))
        table = re.compile(r'\[level info\]\s*(\d+)\s+([\d\s-]+)')
        selected = table.search(blocks.get('pvp', '')) if pvp else None
        width, rows = (selected or table.search(blocks.get('dungeon', raw))).groups()
        return [int(n) for n in rows.split()[column::int(width)]]


class LaunchTests(LaunchData, unittest.TestCase):
    """脚本预期由 Python 读本版本归档，浮空运动预期来自原映像。"""

    def test_normal_attacks(self):
        """对照全部职业的普攻各段、跳攻和冲刺本体。枪弹等另有独立攻击对象。"""
        cases, expected = [], []
        for j in range(6):
            chr_path = self.chr[j]
            for tag, state in [('attack info', 8), ('jumpattack info', 7), ('dashattack info', 12)]:
                block = re.search(r'\[' + tag + r'\]\s*((?:`[^`]+`\s*)+)', self.read(chr_path), re.I)[1]
                for index, path in enumerate(re.findall(r'`([^`]+)`', block)):
                    atk = self.read(chr_path.rsplit('/', 1)[0] + '/' + path)
                    values = [int(re.search(r'\[' + key + r'\]\s*(-?\d+)', atk, re.I)[1])
                              for key in ['lift up', 'push aside']]
                    for pvp in (False, True):
                        cases.append(dict(job=j, state=state, args=[index] if state == 8 else [], pvp=pvp))
                        expected.append(values)
        self.assertEqual(len(cases), 60)
        for case, pair, actual in zip(cases, expected, run(cases), strict=True):
            self.assertEqual([actual['lift'], actual['push']], pair, case)

    def test_skill_levels(self):
        """核对 Z 技能、前踢、男女浮空弹每个等级，取实际出手或子弹的浮空力。"""
        cases, expected = [], []
        shots = [(j, (28, [1, 47], 47, 0)) for j in (2, 5)]
        for j, (state, args, skill, col) in [*enumerate(Z), (1, (48, [], 46, 1)), *shots]:
            for pvp in (False, True):
                for rank, value in enumerate(self.lifts(j, skill, col, pvp), 1):
                    cases.append(dict(job=j, skill=[skill, rank], state=state, args=args, pvp=pvp,
                                      projectile=skill == 47))
                    expected.append((rank, value))
        self.assertEqual(len(cases), 420)
        for case, pair, actual in zip(cases, expected, run(cases), strict=True):
            self.assertEqual((actual['rank'], actual['lift']), pair, case)
            self.assertEqual(actual['weight'], self.weights[case['job']])

    def test_counter_and_weight(self):
        """六职业轮流命中六职业，另验证四种受击类型在普通与破招时的差异。"""
        cases = [launch(j, 10, target=t, counter=c)
                 for j, t, c in itertools.product(range(6), range(6), [False, True])]
        cases.extend(launch(0, 10, target=0, counter=c, flags=[ignore, bounce])
                     for ignore, bounce, c in itertools.product([0, 1], [0, 1], [False, True]))
        native = NativeLaunch()
        original = OriginalHitReaction()
        for case, row in zip(cases, run(cases), strict=True):
            target = row['target']
            self.assertEqual(target['state'], 4, case)
            weight = native.weight(self.weights[case['target']])
            self.assertEqual(target['weight'], weight, case)
            old = 8 if case['counter'] else 0
            counter, kind, lift = native.arguments(old, row)
            self.assertEqual(counter, case['counter'])
            self.assertEqual(target['counter'], counter)
            args = target['args']
            self.assertEqual(args[1:], [0, kind, row['push'], lift], case)
            ctx = source()
            ctx['actor'].update(state=old, gravity_damage_tracking=False,
                                damage_state_tracking=False, damage_recovery_effect_enabled=False)
            ctx['environment'].update(weight=weight, fixed_gravity=-1500, event_slots=[])
            ctx['requests'] = [dict(state=4, arguments=args, reset_state_timer=True, reset_body_motion=True)]
            ctx['hit_entry'] = dict(seed=target['seed'])
            axis = original.run_entry(ctx)[-1]['physics']['state']['axes'][2]
            self.assertEqual(bits(target['axis']['velocity']), bits(axis['velocity']), case)
            self.assertEqual(target['axis']['acceleration'], axis['acceleration'], case)
            self.assertEqual(target['saved'], original.call(0x402180, [], receiver=original.actor + 0x1fe4), case)
            self.assertEqual(target['saved'], target['peer_saved'], case)
            # 05h 只装动作。无控制权时独立的运动通知到达前不能自行设置初速。
            self.assertEqual(target['peer']['velocity'], 0)
