"""斯顿雪域的原档、选图、战斗及离屏绘制回归。"""
import csv
import json
import os
import subprocess
import unittest
from collections import Counter
from hashlib import sha256
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / 'dnf-client'
OUT = ROOT / 'artifacts/charnak'


def cargo_test(package, *filters, **environment):
    """由同一工作区运行实际的 Rust 入口，不连接登录服或启动桌面窗口。"""
    subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package, '--lib',
                    '--', '--include-ignored', '--test-threads=2', *filters], check=True,
                   cwd=ROOT, env={**os.environ, **environment})


def check_plays(rows):
    """逐次核对独立回放，保留自然选招和直接进入攻击的区别。"""
    # 投掷表、WebAttack2、WebLanding、JumpAndCrash 和各领主的 ACT。只按真实场景登记计数。
    objects = {
        (3, 0): {30057: 1}, (8, 0): {30058: 1}, (1021, 0): {30058: 1},
        (604, 0): {48012: 1, 30561: 1}, (60020, 0): {48012: 1, 30561: 1},
        (607, 0): {48012: 1, 30560: 1}, (607, 1): {48012: 2, 30562: 2},
        (61456, 2): {8148: 21}, (61456, 9): {8142: 1},
        (61456, 11): {8147: 1, 8700: 1}, (61456, 20): {8147: 3, 8700: 3},
        (50078, 1): {30094: 1}, (50078, 2): {30415: 8, 30416: 8},
        (56035, 0): {8037: 1}, (56035, 1): {8037: 11}, (56035, 2): {8040: 11},
        (56035, 3): {8039: 3}, (56035, 4): {8039: 1}, (56035, 5): {8040: 11},
        (56036, 7): {8061: 1}, (56037, 0): {8038: 1},
        (56038, 3): {8043: 12}, (56038, 4): {8043: 6},
        (56452, 4): {8621: 10, 8619: 10}, (56452, 5): {8622: 1, 48053: 10},
        (56709, 7): {8616: 2}, (61706, 2): {30015: 1, 48029: 1},
        (61806, 5): {8207: 1}, (61806, 6): {8207: 2, 8208: 1},
    }
    children = {(56036, 0): [61330], (61451, 1): [61452], (61705, 8): [56711]}
    # 原表依照实际放置核对。仅自然选招和受击样本能推翻未使用结论，指定动作回放单独检查。
    with (ROOT / 'docs/pvf-script/evidence/charnak-slots.tsv').open(encoding='utf8') as f:
        unused = {(int(r['编号']), int(r['类型']), int(r['原槽']))
                  for r in csv.DictReader(f, delimiter='\t') if r['结论'] == '原版未使用'}
    tested = set()
    seen = set()
    for row in rows:
        dungeon, room, line, index, level, kind = row['case']
        if 'error' in row:
            raise AssertionError(row)
        key = index, kind
        if key in seen:
            raise AssertionError(('duplicate', key))
        seen.add(key)
        if not row['natural']['observed_ms']:
            raise AssertionError((key, room, line, 'no update'))
        actions = set().union(*(p['states'] for p in [row['natural'], *row['probes']]))
        if bool(actions) != (index != 1034):
            raise AssertionError((key, room, line, actions))
        observed = actions.union(*(p['states'] for p in row['reactions']))
        unexpected = {s for s in observed if (index, kind, s) in unused}
        if unexpected:
            raise AssertionError((key, room, line, '发现未计入的原始攻击入口', unexpected))
        for slot in row['slots']:
            if len(slot['plays']) != 2:
                raise AssertionError((key, room, line, slot))
            skill = index, slot['slot']
            tested.add(skill)
            for right, play in enumerate(slot['plays']):
                if not play['exited']:
                    raise AssertionError((skill, right, 'attack did not exit'))
                actual = Counter(o[0] for o in play['objects'])
                # 9103 的 607 向左时从第三个落点开始越界，向右时五处均在地图内。
                expect = {48012: 5, 30562: 5} if skill == (607, 1) and right else objects.get(skill)
                if expect is not None and actual != expect:
                    raise AssertionError((skill, right, actual, expect))
                if skill in {(3, 0), (8, 0), (1021, 0)} and play['graphics'] == 0:
                    raise AssertionError((skill, right, 'CNIceMissile 未产生图形粒子'))
                if skill in children and play['summoned'] != children[skill]:
                    raise AssertionError((skill, right, play['summoned']))
                if skill == (61806, 9) and (play['delta'][0] == 0 or 10 not in play['states']):
                    raise AssertionError((skill, right, play))
    missing = (objects.keys() | children.keys()) - tested
    if missing:
        raise AssertionError(missing)
    return seen


class Charnak(unittest.TestCase):
    """测试以项目的 PVF 和指定版本本地源资产为输入。"""

    def test_eraser_hit(self):
        """逐帧核对双框，执行 5EFBE0、4700D0 以及 D969CC、DAD09C 的三个停用回调。"""
        from reference_ani import parse
        from reference_passive_action import PassiveActionMachine
        from reference_pvf import Archive
        pvf = Archive.open(DATA / 'Script.pvf')
        frames = parse(pvf.read('passiveobject/monster/toy/animation/rollingeraser.ani'))['frames']
        self.assertEqual([[b['tag'] for b in f['boxes']] for f in frames],
                         [['[ATTACK BOX]', '[DAMAGE BOX]']] * 3)
        for vt in (0xD969CC, 0xDAD09C):
            m = PassiveActionMachine()
            m.write(m.obj, vt)
            m.write(m.custom, m.slots)
            m.write(m.slots + 0x1A8, m.stop + 0x520)
            m.stub(m.stop + 0x520, 0, result=m.last)
            m.stub(0x4AC520, 3, 3, result=37)
            # 只以普通数值替换属性读取，保留三次比较、虚表分派和全部实例写入。
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
            m.cpu.mem_write(0x438B60, bytes.fromhex('d901 c3'))
            self.assertEqual(m.read(vt + 0x274), 0x5EFBE0)
            for power, fixed, weapon, enabled in ((0, 0, 0, 1), (0, -1, 0, 1), (0, 0, 1, 0),
                                                  (0, 1, 0, 0), (0x3f800000, 0, 0, 0)):
                m.write(m.last, power, 0, fixed)
                m.write(m.last + 0x1c, weapon)
                for stuck in (0, 1):
                    m.write(m.obj + 0x49c, 0x101)
                    m.write(m.obj + 0x158, 1)
                    self.assertEqual(m.call(0x5EFBE0, m.obj, m.custom, 0, stuck), 37)
                    self.assertEqual(m.read(m.obj + 0x49c), enabled * 0x101)
                    self.assertEqual(m.read(m.obj + 0x158), enabled)
                    self.assertFalse(m.packet)

    def test_eraser_contacts(self):
        """6D1340 对 21h 请求强制注销，6D13A0 仅在自身受控且活动时进入移动碰撞。"""
        from reference_passive_action import PassiveActionMachine
        for controls in (0, 1):
            m = PassiveActionMachine()
            vt = 0xD969CC
            m.write(m.obj, vt)
            m.write(m.custom, m.slots)
            m.write(m.slots + 0x170, m.read(vt + 0x170))
            m.write(m.slots + 0x2c, m.read(vt + 0x2c))
            m.stub(m.read(vt + 0x11c), 1, 1)
            m.stub(m.read(vt + 0x170), 1, 1)
            m.stub(0x4A8E70, 0, result=controls)
            m.stub(0x4AA6D0, 3, 3)
            m.stub(0x4AB330, 3, 3)
            for flags in (0x11, 0x21):
                m.log.clear()
                m.write(m.custom + 0xb4, flags)
                m.call(m.read(vt + 0x268), m.obj, m.custom, 0, 0)
                self.assertEqual([(who, args) for pc, who, args in m.log if pc == m.read(vt + 0x170)],
                                 [(m.custom, [1])] if flags == 0x21 else [])
                self.assertEqual(m.log[-1][0], 0x4AA6D0)
            for active in (0, 1):
                m.log.clear()
                m.write(m.obj + 0x158, active)
                m.call(m.read(vt + 0x288), m.obj, m.custom, 0, 0)
                self.assertEqual([(who, args) for pc, who, args in m.log if pc == m.read(vt + 0x170)],
                                 [(m.obj, [0])] if controls and active else [])
                self.assertEqual(any(pc == 0x4AB330 for pc, _, _ in m.log), bool(controls and active))

    def test_zone_defence(self):
        """直接执行 495806 写入和 5016A0 读回，零坐标和单轴到达都由原比较指令判断。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)

        m = PassiveActionMachine()
        self.assertEqual(m.read(0xE426D4 + 0x5E0), 0x7AE9C0)
        obj, row = m.obj, m.custom
        m.write(obj, m.slots)
        m.write(m.slots + 0x5E0, 0x7AE9C0)
        m.write(m.slots + 0x98, m.stop + 0x520, m.stop + 0x540)
        m.stub(m.stop + 0x520, 0, result=0)
        m.stub(m.stop + 0x540, 0, result=0)
        for x, y in [(0, 0), (0, 60), (25, 0), (25, 60)]:
            m.write(row + 0x38, 1, x, y)
            m.write(m.stack - 0x28, row)
            for reg, value in [(UC_X86_REG_ESI, obj), (UC_X86_REG_EAX, obj + 0x2558),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100)]:
                m.cpu.reg_write(reg, value)
            m.run(0x495806, 0x495837)
            self.assertEqual([m.read(obj + i) for i in (0x25C4, 0x25C8, 0x25CC)], [1, x, y])
            m.call(0x5016A0, obj)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX) & 0xff, int(x == y == 0))

    def test_sound_calls(self):
        """执行原状态声音分派到调用端，检查对象、全局两路音效、清空和组 16 的一次性启停。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)
        m = PassiveActionMachine()
        obj, sink, stop = m.obj, m.stop + 0x520, m.stop + 0x540
        m.write(obj, m.slots)
        m.write(m.slots + 0x118, sink, stop)
        m.stub(sink, 4, 4)
        m.stub(stop, 1, 1)
        m.stub(0x4498C0, 0, 4)
        m.stub(0x7AB3F0, 0, result=m.last)
        m.stub(0x7ADE40, 1, result=obj + 0x2FDC)
        m.stub(0x402980, 3, 3)

        def run(start, end):
            """还原片段的入口寄存器，声音后端和目标查询由测试桩记录。"""
            m.log.clear()
            for reg, value in [(UC_X86_REG_ESI, obj), (UC_X86_REG_ECX, obj),
                               (UC_X86_REG_EBX, 8), (UC_X86_REG_EBP, m.stack),
                               (UC_X86_REG_ESP, m.stack - 0x100)]:
                m.cpu.reg_write(reg, value)
            m.run(start, end)
            return [(pc, args) for pc, _, args in m.log if pc in (sink, stop, 0x4498C0)]

        m.write(obj + 0x30DC, 0)
        m.write(obj + 0x2FDC + 0x18, 7)
        self.assertEqual(run(0x7AD9B1, 0x7ADA0F), [(sink, [obj + 0x2FE0, 16, 0, 0])])
        self.assertEqual(run(0x7AD9B1, 0x7ADA0F), [])
        for kind in (0, 1, 2, 3, 8):
            m.write(obj + 0x2268, kind)
            m.write(obj + 0x26AC, 4, 7)
            self.assertEqual(run(0x7ADA55, 0x7ADB0C),
                             [(0x4498C0 if kind in (3, 8) else sink, [obj + 0x269C, 0xffffffff, 0, 0])])
            self.assertEqual(m.log[-1][0], 0x402980)
        for start, end, slot in [(0x4CB7EE, 0x4CB816, 0x20E4), (0x4CAE0F, 0x4CAE37, 0x1FF4)]:
            m.write(obj + slot + 0x18, 7)
            self.assertEqual(run(start, end), [(sink, [obj + slot + 4, 0xffffffff, 0, 0])])
        for removed in (obj, m.last):
            m.write(m.stack - 0x100 + 4, removed)
            self.assertEqual(run(0x7AB440, 0x7AB458), [(stop, [16])] if removed == obj else [])

    def test_island_modes(self):
        """直接执行 84B310、84FF90 的分支与随机数消费，核对退避边界和发令优先级。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
        m = PassiveActionMachine()
        obj, target, table = m.obj, m.custom, m.slots
        m.write(obj, table)
        m.write(target, table + 0x800)
        m.write(table + 0x98, m.stop + 0x520)
        m.write(table + 0x618, m.stop + 0x540)
        m.write(table + 0x898, m.stop + 0x560)
        m.write(obj + 0xd4, m.last)
        m.write(m.last + 0x114, m.action)
        m.stub(0x50B180, 0)
        m.stub(0x4A8E70, 0, result=1)
        m.stub(0x438B20, 0, result=840)
        m.stub(0x84F890, 0)
        m.stub(m.stop + 0x540, 1, 1)
        values = []
        coords = {}

        def next_value(cpu, pc, size, data):
            """返回预先指定的时钟随机数或 X，不改变 模式表、余数和原判断。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            cpu.reg_write(UC_X86_REG_EAX, coords[pc] if pc in coords else values.pop(0))
            cpu.reg_write(UC_X86_REG_ESP, sp + 4)
            cpu.reg_write(UC_X86_REG_EIP, m.read(sp))

        for pc in (0x92B830, m.stop + 0x520, m.stop + 0x560):
            m.cpu.hook_add(UC_HOOK_CODE, next_value, begin=pc, end=pc)
        for vt, entry, chance in [(0xE03744, 0x84B310, 3), (0xE05334, 0x84FF90, 5)]:
            self.assertEqual(m.read(vt + 0x60c), entry)
            for mode, allies, x, tx, rolls, want in (
                (0, 1, 0, 500, [], 15), (15, 1, 0, 500, [], 1),
                (1, 1, 400, 460, [chance-1], 2), (1, 0, 400, 460, [chance*2-1], 2),
                (1, 1, 400, 460, [chance, 9], 3), (1, 0, 400, 460, [chance*2, 10], None),
                (1, 1, 400, 461, [chance, 9], None), (1, 1, 40, 60, [chance, 9], None),
                (1, 1, 800, 760, [chance, 9], None)):
                m.log.clear()
                m.write(obj + 0x22dc, mode)
                m.write(obj + 0x2620, allies)
                m.write(obj + 0x2430, target)
                coords.update({m.stop+0x520: x, m.stop+0x560: tx})
                values[:] = ([3] if rolls and entry == 0x84FF90 else []) + rolls
                m.call(entry, obj)
                self.assertEqual(values, [])
                self.assertEqual([args[0] for pc, _, args in m.log if pc == m.stop + 0x540],
                                 [want] if want else [], (hex(entry), x, tx, rolls))
        values[:] = [2]
        m.log.clear()
        m.call(0x84FF90, obj)
        self.assertEqual([pc for pc, _, _ in m.log], [0x50B180, 0x4A8E70, 0x84F890])

    def test_sharedo(self):
        """84EE10 的帧界线、重入锁和 84E770 全部实参，另验冰盾开关。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)

        m = PassiveActionMachine()
        obj, table = m.obj, m.slots
        for slot, entry in ((0x194, 0x84EED0), (0x238, 0x84F4E0), (0x6E4, 0x84FA50), (0x6F0, 0x84E770)):
            self.assertEqual(m.read(0xE05334 + slot), entry)
        m.write(obj, table)
        m.write(obj + 0xd8, m.action)
        m.write(table + 0x6f0, 0x84e770)
        m.write(table + 0x2cc, m.stop + 0x520)
        m.stub(m.stop + 0x520, 13, 13)
        m.stub(0x4A8E70, 0, result=1)
        m.stub(0xBD7B40, 2, 2, result=m.custom)
        m.stub(0x50D200, 0)
        m.write(obj + 0x3014, 0, 0, 16)
        for frame in (2, 3, 3, 4):
            m.write(m.action + 0xf8, frame)
            # 84EE3B 之前已由本机控制、状态 8、槽 0 三道门确认。
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.run(0x84EE3B, 0x84EE65)
            self.assertEqual(m.read(obj + 0x3014), int(frame > 2))
        self.assertEqual([args for pc, _, args in m.log if pc == 0xBD7B40], [[0, 0xE7B6F0]])
        self.assertEqual([args for pc, _, args in m.log if pc == m.stop + 0x520],
                         [[30058, 16, m.custom, 0, 20, 0, 60, 4, 0, 0, 0, 0, 0]])

        # 84FBA7 从 1092204 取得当前怪物数。84EED0 的两处 BC3B90 使用独立时钟。
        for start, low, end, limit in ((0x84FBA7, 0x84FBB0, 0x84FCD7, 2),
                                       (0x84EF09, 0x84EFFF, 0x84EF14, 15000),
                                       (0x84F00C, 0x84F037, 0x84F013, 5000)):
            for value, expected in ((limit, low), (limit + 1, end)):
                m.cpu.reg_write(UC_X86_REG_EAX, value)
                m.run(start, expected)
        # 84FBB0 已开启时不重置 +3020。
        m.stub(0xBC3C70, 0)
        m.stub(0xBC3BF0, 2)
        m.write(obj + 0x3050, 0)
        for _ in range(2):
            for reg, value in ((UC_X86_REG_ESI, obj), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100)):
                m.cpu.reg_write(reg, value)
            m.run(0x84FBB0, 0x84FBD5)
            self.assertEqual(m.read(obj + 0x3050), 1)
        self.assertEqual([owner for pc, owner, _ in m.log if pc == 0xBC3BF0], [obj + 0x3020])

    def test_shavante_dash_sound(self):
        """86B780 清零，86CD40 由状态和 +3030 一起开门，86D28E 再次清零。只观察已知门限。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI
        m = PassiveActionMachine()
        obj, table = m.obj, m.slots
        for offset, pc in [(0x268, 0x86CD40), (0x238, 0x86D260), (0x688, 0x86B780)]:
            self.assertEqual(m.read(0xE426D4 + offset), pc)
        m.write(obj, table)
        m.write(table + 0x118, m.stop + 0x520)
        m.stub(m.stop + 0x520, 4, 4)
        m.stub(0x402180, 0, result=8)
        m.stub(0x86C750, 3, 3)
        m.write(obj + 0x3030, 1)
        m.cpu.reg_write(UC_X86_REG_ECX, obj)
        m.run(0x86B780, 0x86B7C4)
        self.assertEqual(m.read(obj + 0x3030), 0)
        m.call(0x86CD40, obj, 1, 2, 3)
        self.assertFalse(any(pc == m.stop + 0x520 for pc, _, _ in m.log))
        # 单独注入开关，不能据此推断每次冲刺命中都会发声。
        m.write(obj + 0x3030, 1)
        m.call(0x86CD40, obj, 1, 2, 3)
        m.cpu.reg_write(UC_X86_REG_ESI, obj)
        m.cpu.reg_write(UC_X86_REG_EDI, 8)
        m.run(0x86D282, 0x86D295)
        self.assertEqual(m.read(obj + 0x3030), 0)
        self.assertEqual([args for pc, _, args in m.log if pc == m.stop + 0x520],
                         [[0xE7D774, 0xffffffff, 0, 0]])
        self.assertEqual([args for pc, _, args in m.log if pc == 0x86C750], [[1, 2, 3]] * 2)

    def test_shisuke(self):
        """执行史苏克对冰奈斯的两个回调，检查缺省概率、耗用随机数、音效参数和移除对象。"""
        from reference_passive_action import PassiveActionMachine
        m = PassiveActionMachine()
        obj, table, other = m.obj, m.slots, m.last
        sink, active = m.stop + 0x520, m.stop + 0x540
        for offset, pc in [(0x164, 0x82C170), (0x168, 0x824B90), (0x1D8, 0x43E640),
                           (0x238, 0x82BD20), (0x274, 0x824B50), (0x6F0, 0x82A5F0)]:
            self.assertEqual(m.read(0xE34764 + offset), pc)
        m.write(obj, table)
        m.write(other, table)
        m.write(table + 0x118, sink)
        m.write(table + 0x2C, active)
        m.write(table + 0x1D8, 0x43E640)
        m.write(table + 0x6F0, m.stop + 0x560)
        m.stub(m.stop + 0x560, 0)
        m.stub(sink, 4, 4)
        m.stub(active, 1, 1, result=1)
        m.stub(0x92B830, 0, 1, result=0)
        m.stub(0x50A220, 3, 3)
        m.stub(0x8241A0, 1, 1)
        m.write(obj + 0x208, 0, 0)
        m.write(obj + 0x30AC, 123)
        m.call(0x8242E0, obj)
        self.assertEqual(m.read(obj + 0x30AC), 0)
        m.log.clear()
        m.call(0x824B50, obj, other, 0, 1)
        self.assertEqual([pc for pc, _, _ in m.log], [sink, active, 0x92B830, 0x50A220])
        self.assertEqual(m.log[0][2], [0xE78080, 0xffffffff, 0, 0])
        for removed in (other, obj):
            m.log.clear()
            m.call(0x824B90, obj, removed)
            self.assertEqual([pc for pc, _, _ in m.log], ([sink] if obj == removed else []) + [0x8241A0])
            if obj == removed:
                self.assertEqual(m.log[0][2], [0xE7809C, 0xffffffff, 0, 0])

    def test_assets(self):
        """从独立 NPK 读取器检查图集和效果音，保留源文件无定义的声音记录。"""
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        from reference_pvf import Archive
        from version_manifest import load_sources
        from verify_client_resources import DUNGEON_AUDIO, DUNGEON_IMAGES

        source = load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')

        def entries(path, selected=None):
            """根据包内路径读取实际正文，忽略目录和压缩包的排序差异。"""
            result = {}
            with path.open('rb') as f:
                for row in read_index(f, path.stat().st_size, key):
                    name = row['path'].lower().replace(chr(92), '/')
                    if selected is None or name in selected:
                        f.seek(row['offset'])
                        result[name] = f.read(row['bytes'])
            return result

        self.assertIn('dungeon-charnak', DUNGEON_IMAGES)
        self.assertIn('charnak-audio', DUNGEON_AUDIO)
        m = json.loads((DATA / 'dungeon-charnak-resources.json').read_bytes())
        pvf = Archive.open(DATA / 'Script.pvf')
        for path, digest in m['scripts'].items():
            self.assertEqual(sha256(pvf.read(path)).hexdigest(), digest, path)
        self.assertEqual(sum(p.endswith('.map') for p in m['scripts']), 79)
        self.assertEqual(sum(p.endswith('.dgn') for p in m['scripts']), 7)
        images = m['image_candidates']
        mounted = {}
        for pack in m['packages']:
            mounted.update(entries(DATA / pack['output']))
        self.assertEqual(mounted.keys(), images.keys())
        for name in {r[0]['source'] for r in images.values()}:
            selected = {k: mounted[k] for k, v in images.items() if v[0]['source'] == name}
            self.assertEqual(entries(source / name, selected), selected)
        frames = 0
        for raw in mounted.values():
            image = parse_img(raw)
            for i in range(len(image['frames'])):
                decode_pixels(raw, image, i)
                frames += 1
        sounds = json.loads((DATA / 'charnak-audio.json').read_bytes())
        self.assertFalse(sounds['music'])
        self.assertLessEqual({'WINDSHIELD', 'TREBUCHET', 'R_BOMB_HITT', 'R_STICK_HIT',
                              'R_RIKU_ATK', 'ESIL_DIE', 'SKASA_MEET'}, set(sounds['missing_roots']))
        self.assertIn('SLOTUR_DIE_03', sounds['missing_children'])
        samples = 0
        for pack in sounds['packages']:
            original = Path(pack['path']).stem.removeprefix('charnak_').rsplit('_', 1)[0] + '.npk'
            path = source / 'SoundPacks' / original
            self.assertEqual(sha256(path.read_bytes()).hexdigest(), pack['source_sha256'])
            data = entries(DATA / pack['path'])
            self.assertEqual(entries(path, data), data)
            samples += len(data)
        print(f'雪域与公共声音资源共核对 {len(mounted)} IMG、{frames} 帧、{samples} 个声音样本')

    def test_rooms_and_actions(self):
        """四档难度与各人数实际行。按怪物编号和类型分开复测任务领主。"""
        OUT.mkdir(exist_ok=True, parents=True)
        cases = OUT / 'cases.json'
        cargo_test('dnf-game', 'charnak_', 'cold_boy::eraser', 'breakable_pressure', 'breakable_totem_particle_lookup',
                   'monster_salvo_current_cast', 'monster_salvo_peer', 'temple_chilling', 'scasa', CHARNAK_CASES=str(cases))
        cargo_test('dnf-game', 'monster_action_audit',
                   MONSTER_AUDIT=str(OUT), UNDERFOOT_PROBES='1', MONSTER_ROOM_REPLAY='1', CHARNAK_REACTIONS='1')
        rows = [json.loads(s) for s in (OUT / 'combat.jsonl').read_text().splitlines()]
        seen = check_plays(rows)
        self.assertEqual(sum(len(row['slots']) for row in rows), 295)
        self.assertEqual(sum(len(row['probes']) for row in rows),
                         3721 if 'PALACE_PROBES' in os.environ else 366)
        self.assertEqual(sum(len(row['reactions']) for row in rows), 366)
        for row in rows:
            self.assertEqual(len(row['reactions']), 6 if row['slots'] else 0)
            for play, base in zip(row['reactions'], row['probes']):
                for key in ('seed', 'distance', 'dy'):
                    self.assertEqual(play[key], base[key])
                self.assertTrue(play['observed_ms'])
        # 目标实际受击时的命中派生与 HP 条件由控制席自行发动，直接回放的攻击槽不能代替。
        for index, expected in {61704: {2, 3}, 61705: {2, 5}, 61707: {3, 4},
                                61456: {20}, 61806: {1, 3, 7}}.items():
            trials = next(row['reactions'] for row in rows if row['case'][3] == index)
            self.assertLessEqual(expected, set().union(*(p['states'] for p in trials)), index)
            self.assertTrue(any(p['player_hp_loss'] > 0 for p in trials), index)
        from audit_charnak import verify_combat_scripts
        verify_combat_scripts(rows, json.loads((DATA / 'dungeon-charnak-resources.json').read_bytes())['scripts'])
        self.assertEqual(seen, {(c[3], c[5]) for c in json.loads(cases.read_bytes())})
        # 607 在 monster.lst 和 aicharacter.lst 各占一个不同模板。
        self.assertEqual(len({(n, kind >= 5) for n, kind in seen}), 62)
        self.assertEqual(len(seen), 67)
        self.assertLessEqual({(56035, 3), (56036, 3), (56037, 3), (56038, 3),
                              (20607, 5), (20607, 8), (61806, 3), (61456, 3)}, seen)

    def test_client(self):
        """包括地图行、图腾子物件、冰龙领主与龙蛋的窗口外绘制。"""
        cargo_test('dnf-client', 'charnak_', 'scasa')


if __name__ == '__main__':
    unittest.main()
