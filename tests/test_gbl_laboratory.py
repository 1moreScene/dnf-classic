"""在 Citris-60 本地映像与 Rust 原图场景中核对 GBL教研究所。"""
from collections import Counter
import json
import os
import re
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path

from reference_passive_action import PassiveActionMachine
from test_monster_slot_evidence import Archive, Constructors, dispatch, registry
from audit_death_actions import placements

ROOT = Path(__file__).resolve().parents[1]
CASES = [
    [111, 13014, 0, 61104, 49, 0],
    [111, 13015, 0, 61102, 49, 0],
    [111, 13018, 0, 61106, 49, 0],
    [111, 13018, 2, 56103, 49, 0],
    [111, 13019, 3, 56101, 49, 0],
    [111, 13025, 3, 61108, 51, 3],
    [111, 60041, 0, 61102, 49, 0],
    [111, 60041, 1, 61104, 49, 0],
    [111, 13015, 0, 20407, 49, 5],
]


class GblLaboratory(unittest.TestCase):
    def test_natural_branches(self):
        """四个难度逐一核对 MOB 绑定、主动和事件返回值以及 ACT 中的后继，分开记录外部指令。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        mobs = registry(archive, 'monster')

        def normalized(path):
            """保留完整字词与编号，只消除脚本换行和缩进差异。"""
            return ' '.join(archive.read(str(path).lower()).decode('cp949').lower().split())

        def section(text, tag):
            """截取原始标签内容，未闭合时不接受空结果。"""
            content, closing, _ = text.partition('[' + tag + ']')[2].partition('[/' + tag + ']')
            self.assertTrue(closing, tag)
            return content

        for index, action, event, successor in [
            (56101, {0, 1, 2}, set(), set()),
            (56103, {0, 1, 2}, set(), set()),
            (61102, {0}, set(), set()),
            (61104, {0, 1, 2}, {1}, set()),
            (61106, {0}, set(), {1, 2}),
            (61108, {0, 1, 2, 3, 4, 7}, {5}, set()),
        ]:
            with self.subTest(index=index):
                path = Path(mobs[index])
                mob = normalized(path)
                for difficulty in ('normal', 'expert', 'master', 'king'):
                    scripts = re.findall(r'`([^`]+)`', section(section(mob, 'ai pattern'), difficulty))
                    self.assertEqual(scripts, ['ai/event.ai', 'ai/destinationselect.ai',
                                               'ai/action.ai', 'ai/movemethod.ai'])
                    for file, expected in [(scripts[0], event), (scripts[2], action)]:
                        tree = normalized(path.parent / file)
                        self.assertEqual(set(map(int, re.findall(r'\[return\] (\d+)', tree))), expected)
                slots = re.findall(r'`([^`]+)`', section(mob, 'attack action'))
                scripts = [normalized(path.parent / s) for s in slots]
                changes = re.findall(r'\[set action\] \[attack\] (\d+)', ' '.join(scripts))
                self.assertEqual(set(map(int, changes)), successor)
                if index == 61108:
                    custom = re.findall(r'`([^`]+)`', section(mob, 'etc action'))
                    self.assertEqual(slots[6], custom[2])
                    self.assertIn('[+] 25000 [<=] [get time]', scripts[4])
                    self.assertIn('[set action] [custom] 2 [now]', scripts[4])
                    self.assertIn('[change size start] 40 [change size end] 120', scripts[6])
                if index == 61104:
                    self.assertIn('[is index] 61109 [/is index]', scripts[3])
                    source = normalized(Path(mobs[61109]).parent / 'action/summon.act')
                    self.assertIn('[is index] 61100 61101 61104 [/is index]', source)
                    self.assertIn('[send message] [attack_command] 3 1 2000', source)

    def test_placements(self):
        """核对 12 张候选图及深渊图全部原始行，防止测试样本遗漏一个模板。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        maps = registry(archive, 'map')
        monsters, hunters = Counter(), Counter()
        for number in [*range(13014, 13026), 60041]:
            text = archive.read(maps[number]).decode('cp949')
            rows = [i for kind, i in placements(text) if kind == 'monster']
            if number == 60041:
                self.assertEqual(Counter(rows), {61102: 3, 61104: 5})
            else:
                monsters.update(rows)
            for group in re.findall(r'\[ai character\](.*?)\[/ai character\]', text, re.S):
                tokens = iter(group.split())
                for actor in zip(*([tokens] * 8), strict=True):
                    self.assertEqual(int(actor[0]), 20407)
                    hunters[number] += 1
            for _, room, offset, index, _, kind in CASES:
                if room == number and kind != 5:
                    self.assertEqual(rows[offset], index)
        self.assertEqual(monsters, {61104: 33, 61106: 31, 61102: 25, 56103: 3, 56101: 1, 61108: 1})
        self.assertEqual(hunters, {13015: 2, 13018: 1, 13019: 1, 13022: 2, 13024: 1})

    def test_factory(self):
        """从原工厂运行到构造，再核对更新、换动作与 AI 的实际虚表。"""
        image = Constructors()
        for slot, entry in [(0xB8, 0x7AC040), (0x8C, 0x4A5D00), (0x30C, 0x4BC280),
                            (0x2A0, 0x4FC5B0), (0x2A4, 0x4FD040)]:
            self.assertEqual(image.read(0xDF48A4 + slot), entry)
        for index in sorted({row[3] for row in CASES if row[5] != 5}):
            with self.subTest(index=index):
                self.assertEqual(dispatch(image, index), [
                    'CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'
                ])

    def test_jile_element(self):
        """将扎尔的落冰 ATK 原文交给原映像，核对其与正确水属性名称的分流。"""
        from reference_equipment_attack_exe import OriginalEquipmentAttack
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        raw = archive.read('passiveobject/actionobject/spc/attackinfo/icedrop.atk')
        token = re.search(rb'\[elemental property\]\s+`([^`]+)`', raw)[1].decode('ascii')
        self.assertEqual(token, '[warter element]')
        exe = OriginalEquipmentAttack()
        self.assertEqual((exe.element(token), exe.element('[water element]')), (4, 1))

    def test_jile_direction(self):
        """原 ACT 未指定朝向时查询对象，指定时取常量。无 PTL 的 15h 直接使用收到的方向。"""
        from unicorn.x86_const import (
            UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
            UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
        )
        for facing in (0, 1):
            m = PassiveActionMachine()
            frame = m.slots + 0x300
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EBP, frame)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.reg_write(UC_X86_REG_EDI, m.obj)
            m.stub(m.read(0xD4CB04 + 0xCC), 0, result=facing)
            for explicit in (0, 1):
                m.write(frame - 0x51, explicit)
                m.write(frame - 0x4C, 1 - facing)
                m.write(frame - 0x3D, 0)
                m.run(0xAEB98A, 0xAEB9B3)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), 1 - facing if explicit else facing)
            # 模拟收包流的一个方向字节。三个坐标按零读入，+C8 与 +8C 只记录实际调用。
            source, table, entry = m.slots + 0x700, m.slots + 0x800, m.stop + 0x300
            m.write(source, table)
            m.cpu.reg_write(UC_X86_REG_ESI, source)
            m.write(table + 0x50, entry, entry + 16)
            m.cpu.mem_write(entry, bytes.fromhex('8b442404 c600') + bytes([facing]) + bytes.fromhex('c20400'))
            m.stub(entry + 16, 1)
            direction = m.read(0xD4CB04 + 0xC8)
            m.stub(direction, 1, 1)
            m.stub(m.read(0xD4CB04 + 0x8C), 3, 3)
            m.run(0x944F66, 0x944FC6)
            self.assertEqual([args for pc, _, args in m.log if pc == direction], [[facing]])

    def test_move_me(self):
        """AE3FC0 使用空 HOLD 表和 In、Bite 的位置参数，仅隔离坐标访问、通行判断与最终写入。"""
        for height in (70, 100):
            for permit in (0, 1):
                with self.subTest(height=height, permit=permit):
                    m = PassiveActionMachine()
                    target, table = m.obj + 0xB000, m.obj + 0xC000
                    m.write(m.obj, table, 300, 200, 0, 1)
                    m.write(target, table, 550, 230, 8, 0)
                    for offset, field in [(0x98, 4), (0x9C, 8), (0xA0, 12), (0xCC, 16)]:
                        entry = m.stop + 0x1000 + offset
                        m.write(table + offset, entry)
                        m.cpu.mem_write(entry, bytes([0x8B, 0x41, field, 0xC3]))
                    check, move = m.stop + 0x10B8, m.stop + 0x108C
                    m.write(table + 0xB8, check)
                    m.write(table + 0x8C, move)
                    m.stub(check, 3, 3, result=permit)
                    m.stub(move, 3, 3)
                    head = m.slots + 0x100
                    m.write(head, head)
                    m.write(m.action + 0x2B0, head)
                    m.write(m.action + 0x2BC, m.slots, m.slots + 0x38)
                    m.write(m.slots, target, 0, 0, 1, 0, height, 0, 2, 1, 1, 2, 0, 0, 1)
                    ani = m.read(m.action + 0x20)
                    m.write(ani + 0x54, 20)
                    m.write(ani + 0xFC, 0, 70)
                    m.call(0xAE3FC0, m.action)
                    self.assertEqual(m.log, [
                        (check, m.obj, [550, 231, 0]),
                        (move, m.obj, [550 if permit else 300, 231 if permit else 200, 8 + height]),
                    ])

    def test_release(self):
        """原 AEB670 逐条运行 Bite 的第 2 组，记录换状态和两个物理轴写入的顺序。"""
        for facing in (0, 1):
            with self.subTest(facing=facing):
                m = PassiveActionMachine()
                table, physics, axis = m.obj + 0xC000, m.obj + 0xD000, m.obj + 0xD100
                m.write(m.obj, table)
                m.write(physics, axis)
                m.write(axis, table)
                head = m.slots + 0x100
                m.write(head, head)
                m.write(m.action + 0x2B0, head)
                # 隔离类型转换、控制权和对象虚调用，保留原状态表、行为循环、参数读取与朝向计算。
                m.stub(0x4A8E70, 0, result=1)
                m.stub(0xC5BA03, 0, result=m.obj)
                entry = m.stop + 0x1000
                for offset, argc, result in [
                    (0x2C, 1, 1), (0x484, 0, 17), (0x2A0, 5, 1), (0x2A4, 0, 1),
                    (0xCC, 0, facing), (0x4C, 0, physics), (0x0C, 2, 1),
                ]:
                    m.write(table + offset, entry + offset)
                    m.stub(entry + offset, argc, argc, result=result)
                targets, group, body = m.slots + 0x500, m.slots + 0x600, m.slots + 0x700
                m.write(targets + 4, targets + 20, targets + 24)
                m.write(targets + 20, m.obj)
                m.write(m.action + 0xA0, group, group + 0x1C)
                m.write(group + 4, body, body + 0x68)
                m.write(group + 0x18, 1)
                for op, args in [(0x12, [2, 11]), (7, [0, 0, 100, 2, 0, 300])]:
                    params = body + 0x200
                    m.write(body, op)
                    m.write(body + 0x28, params, params + 4 * len(args))
                    m.write(params, *args)
                    body += 0x34
                m.call(0xAEB670, m.action, 0, targets)
                self.assertEqual(m.read(m.action + 0x290), 1)
                calls = [(pc - entry, this, args) for pc, this, args in m.log
                         if pc - entry in (0x2A0, 0x2A4, 0x0C)]
                self.assertEqual(calls[:2], [(0x2A0, m.obj, [0] * 5), (0x2A4, m.obj, [])])
                self.assertEqual(
                    [(pc, this, i, struct.unpack('<f', v.to_bytes(4, 'little'))[0])
                     for pc, this, (i, v) in calls[2:]],
                    [(0x0C, axis, 0, 100.0 if facing else -100.0), (0x0C, axis, 2, 300.0)],
                )

    def test_encounters(self):
        """真实 MAP 同时做自然寻敌、受击事件和左右原槽回放，验证每个入口的产物与退出。"""
        binary = os.environ.get('DNF_GAME_TEST_BINARY')
        command = [binary] if binary else [
            'cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', '--'
        ]
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'cases.json').write_text(json.dumps(CASES), encoding='utf-8')
            run = subprocess.run(
                [*command, '--include-ignored', 'gbl_laboratory', 'monster_action_audit'],
                cwd=ROOT, text=True, stdout=subprocess.PIPE, env=dict(os.environ, MONSTER_AUDIT=folder),
            )
            self.assertEqual(run.returncode, 0, run.stdout)
            for case in ('invader', 'invader_peer', 'size', 'lady', 'hydracle', 'hunter', 'projectiles', 'jile'):
                self.assertIn(f'gbl_laboratory_{case} ... ok', run.stdout)
            reports = [json.loads(line) for line in (root / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([r['case'] for r in reports], CASES)
        # 61104 的 3 和 61108 的 6 保留 MOB 原槽。强制入口不能作为自然出招证据。
        sizes = {56101: 3, 56103: 3, 61102: 1, 61104: 4, 61106: 3, 61108: 8, 20407: 0}
        expected = {
            56101: {0: [8515], 1: [8516], 2: [8512] * 3},
            56103: {0: [48012, 8546]},
            61102: {0: [8511]},
            61108: {0: [8513], 1: [8513], 2: [8513], 3: [8513] * 3, 5: [48012, 8541] * 8},
        }
        for report in reports:
            index = report['case'][3]
            with self.subTest(case=report['case']):
                self.assertNotIn('error', report)
                # MOB 记录攻击槽，APC 记录状态。20407 的近身普攻 8 在 hunter 中固定自身时钟后验证。
                self.assertIn(0, report['natural']['states'])
                self.assertEqual([s['slot'] for s in report['slots']], list(range(sizes[index])))
                for row in report['slots']:
                    slot = row['slot']
                    self.assertEqual(len(row['plays']), 2)
                    for play in row['plays']:
                        self.assertTrue(play['exited'])
                        self.assertFalse(play['summoned'])
                        objects = [entry[0] for entry in play['objects']]
                        self.assertEqual(objects, expected.get(index, {}).get(slot, []))
                        if (index, slot) in ((61106, 0), (61108, 7)):
                            self.assertTrue(play['attack_boxes'])
                        if (index, slot) == (61108, 7):
                            self.assertGreater(play['graphics'], 0)
                            self.assertEqual(play['ms'], 5000)
                        if (index, slot) in ((61106, 2), (61104, 2), (56103, 2)):
                            self.assertFalse(play['attack_boxes'])
                        if objects and objects[0] in (8511, 8512, 8513):
                            self.assertIn(objects[0], play['moving'])
                            self.assertEqual(objects, play['last_actions'])


if __name__ == '__main__':
    unittest.main()
