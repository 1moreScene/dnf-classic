"""从 Citris-60 的分部 MAP、MOB 和派生虚表核对两位伊沙杜拉、巨像及其余摆放角色。"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from audit_death_actions import placements, registry, relative
from monster_act_objects import script_dependencies
from noirpera_apc_audit import collect_apcs
from reference_pvf import Archive
from test_monster_slot_evidence import Constructors, dispatch
from version_manifest import load_sources

OUT = ROOT / 'artifacts' / 'gbl-branch'
ROOMS = [*range(13000, 13014), 13058, 13059, 13060, 60040]
SLOTS = {61101: 4, 61105: 1, 61496: 1, 56102: 6, 56406: 4, 61103: 13, 61114: 1, 61115: 12}
APC_ROOMS = [13005, 13010, 13012, 13058]
# 两类事件均验证收到通知 29 后的模板装载。这里注入第二类记录，不改变频道的活动分配。
EVENTS = [[dungeon, room, 0, index, level, 0] for index in (61728, 61459)
          for dungeon, room, level in ((110, 13001, 48), (111, 13015, 49), (112, 13026, 50))]
# 同一系列的两份 MOB 分别按各自声明检查。任务、封印图用指定摆放行，不等同于普通入场。
CASES = [
    [110, room, row, index, level, role]
    for room, row, index, level, role in (
        (13001, 0, 61101, 48, 0), (13002, 6, 61105, 48, 0), (13003, 0, 61496, 48, 0),
        (13005, 0, 56102, 48, 0), (13008, 4, 56406, 48, 0), (13013, 1, 61103, 50, 3),
        (13000, 0, 61114, 48, 0), (13059, 0, 61114, 48, 0), (13058, 1, 61115, 50, 3),
        (60040, 0, 61101, 48, 0), (60040, 1, 61496, 48, 0), (13060, 4, 61105, 48, 0),
        *((room, 0, 15403, 48, 5) for room in APC_ROOMS),
    )
]


class Branch(unittest.TestCase):
    @staticmethod
    def rust_command():
        """同一构建供自然战斗和动作级单元测试独立调用。"""
        binary = os.environ.get('DNF_GAME_TEST_BINARY')
        return [binary] if binary else [
            'cargo', 'test', '--locked', '--offline', '--config', 'profile.dev.package.dnf-game.opt-level=0',
            '-p', 'dnf-game', '--lib', '--',
        ]

    def test_natural(self):
        """只走战斗更新、真实角色动作、碰撞和消耗通知，供单独复查自然攻击。"""
        result = subprocess.run([*self.rust_command(), '--show-output', 'gbl_branch::natural_'],
                                cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                env=dict(os.environ, CARGO_PROFILE_TEST_DEBUG='0'))
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / 'natural-validation.log').write_text(result.stdout, encoding='utf-8')
        print(result.stdout)
        self.assertEqual(result.returncode, 0)
        for name in ('golden_goblin_entrance', 'isadora_events', 'isadora_dash', 'decoy_meal',
                     'spirit_bomb', 'chief_books', 'colossus', 'web_cannon', 'dropping_rocks', 'basic_strikes', 'marome', 'wisp_light'):
            self.assertIn(f'gbl_branch::natural_{name} ... ok', result.stdout)

    def test_source(self):
        """比较原盘与运行档的实际入口、攻击资源、按键和三种召唤怪，原始归档整体摘要可不同。"""
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        runtime = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')
        maps, mobs, objects, actors = (registry(original, k) for k in ('map', 'monster', 'passiveobject', 'aicharacter'))
        dungeons = registry(original, 'dungeon')
        for dungeon in (110, 111, 112):
            text = original.read(dungeons[dungeon])
            event = re.search(rb'\[event monster2\](.*?)\[/event monster2\]', text, re.S)
            self.assertIn(b'61459', event[1].split()[2::5])
        self.assertEqual(original.read(mobs[61459]), runtime.read(mobs[61459]))
        self.assertRegex(original.read(mobs[61459]), rb'\[attack action\]\s*\[/attack action\]')
        positions, apcs = {}, []
        for room in ROOMS:
            text = original.read(maps[room]).decode('cp949')
            # 工作档有独立的 TIL 和边界维护。本组检查直接影响怪物的原始记录。
            current = runtime.read(maps[room]).decode('cp949')
            for tag in ('monster', 'monster team', 'monster specific AI', 'ai character'):
                pattern = r'\[' + tag + r'\](.*?)\[/' + tag + r'\]'
                self.assertEqual(re.findall(pattern, current, re.S), re.findall(pattern, text, re.S), (room, tag))
            positions[room] = [n for k, n in placements(text) if k == 'monster']
            for block in re.findall(r'\[ai character\](.*?)\[/ai character\]', text, re.S):
                self.assertEqual(block.split()[::8], ['15403'])
                apcs.append(room)
        self.assertEqual(apcs, APC_ROOMS)
        self.assertEqual(set(sum(positions.values(), [])), set(SLOTS))
        for _, room, row, index, _, role in CASES:
            if role != 5:
                self.assertEqual(positions[room][row], index)
        roots = {mobs[i] for i in SLOTS}
        roots.update([mobs[61728], 'equipment/monster/spirit/magewaterglow.equ',
                      'equipment/monster/spirit/magelightglow.equ', 'monster/spirit/wateranimation/die.ani'])
        roots.update(objects[i] for i in (1029, 23014, 48012, 30094, 48023))
        roots.add('skill/mage/warpondamage.skl')
        levels = re.findall(r'\[level info\](.*?)\[/level info\]',
                            original.read('skill/mage/warpondamage.skl').decode('cp949'), re.S)
        self.assertEqual([(int(t.split()[0]), len(t.split()) - 1) for t in levels], [(10, 200), (10, 200)])
        roots.update('passiveobject/common/particle/' + p + '.ptl' for p in (
            'shootingstarfire', 'shootingstarexpsmoke', 'shootingstarexp', 'shootingstarexpetc'))
        roots.update('passiveobject/monster/spirit/' + p for p in (
            'animation/magelighthigherspiritthundersplash.ani', 'particle/water_spirit_higher_ice_move.ptl',
            'animation/element_water_ice_break_ldodge.ani', 'animation/element_water_ice_break_none.ani'))
        _, deps, missing = script_dependencies(original, roots, objects, mobs)
        self.assertFalse(missing)
        self.assertTrue({mobs[i] for i in (60100, 60103, 60115)} <= set(deps))
        self.assertTrue({objects[i] for i in (1028, 8414, 8415, 8503, 8508, 30560, 30561)} <= set(deps))
        apc = collect_apcs(original, {15403: actors[15403]}, [], [])
        actor = apc['apcs'][15403]
        self.assertEqual(actor['quick_skills'], [[12, 5]])
        self.assertEqual({q['key'] for q in actor['inputs'] if q['key'].startswith('skill:')}, {'skill:12'})
        self.assertEqual(len(actor['key_files']), 6)
        self.assertEqual(len(actor['ai_files']), 4)
        # 通用资源收集器取四棵树的所有返回值。只有事件树和攻击树的数值才是 KEY 序号。
        event, destination, action, movement = actor['ai_roots']
        returns = {p: {int(n) for n in re.findall(rb'\[return\]\s*(-?\d+)', original.read(p))}
                   for p in (event, destination, action, movement)}
        self.assertEqual(returns[event], {-1})
        self.assertEqual(returns[destination], {0, 2, 10})
        self.assertEqual(returns[movement], {1})
        self.assertEqual(returns[action], {-1, 0, 3, 5, 6})
        streams = actor['key_stream']
        self.assertEqual([k['name'] for k in streams], [
            'combo', 'jump', 'under_attack', 'jump_attack', 'jump_dash', 'x', 'shot_jump_attack'])
        self.assertEqual({q['file'] for q in actor['inputs'] if q['key'].startswith('skill:')},
                         {streams[2]['file']})
        paths = set(deps) | set(apc['scripts'])
        for path in deps:
            if path.endswith('.mob'):
                paths.update(relative(path, ai) for ai in re.findall(
                    r'`([^`]+\.ai)`', original.read(path).decode('cp949'), re.I))
        for path in sorted(paths):
            self.assertEqual(hashlib.sha256(runtime.read(path)).digest(), hashlib.sha256(original.read(path)).digest(), path)
        print(f'分部共核对 {len(paths)} 个原始文件')

    def test_factories(self):
        """隔离执行原 7C22C0 和 610710，复查对象创建点、更新虚表、资源引用和读条分支。"""
        from unicorn import UC_HOOK_CODE
        image = Constructors()
        for i in (*SLOTS, 61728):
            self.assertEqual(dispatch(image, i), ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'])
        for index, expected in ((60100, 'CNStarFishDevourer'), (60103, 'CNNaias'), (60115, 'CNWisp')):
            self.assertEqual(dispatch(image, index)[0], expected)
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61A03C)
        for index, site, ctor in ((30560, 0x6182EB, 0x608A30), (30561, 0x618325, 0x608950),
                                  (1028, 0x61175A, 0x60B960), (1029, 0x611794, 0x60BA00),
                                  *((i, 0x610BD3, 0x439EA0) for i in (8414, 8415, 8503))):
            image.selected = None
            image.call(0x610710, 0, index, 0)
            self.assertEqual(image.selected, (site, ctor))
        for vt in (0xE31D34, 0xE3405C):
            self.assertEqual(image.read(vt + 0x594), 0x501790)
            self.assertEqual(image.read(vt + 0x60C), 0x824F40)
            self.assertEqual(image.read(vt + 0x6EC), 0x82A200)
        self.assertEqual(image.read(0xE31D34 + 0x164), 0x82C170)
        self.assertEqual(image.read(0xD9A45C + 0x194), 0x6D0970)
        self.assertEqual(image.read(0xD9A0C4 + 0x194), 0x6D06D0)
        for site, op, arg in (
            (0x82C284, 'push', '0xe78c08'), (0x82B456, 'push', '0xe78870'),
            (0x68C85F, 'call', '0x5658e0'), (0x68C89F, 'call', '0x562690'),
            (0x5626E5, 'jb', '0x5626f0'), (0x5626E9, 'xor', 'eax, eax'),
            (0x6D09BD, 'push', '0xdce178'), (0x6D0797, 'push', '0xdce120'), (0x6D079F, 'call', '0x64c710'),
            (0x6268BD, 'push', '0x9350'), (0x6268C2, 'call', '0x93f9d0'), (0x6268F5, 'call', '0x548e20'),
            (0x7ACFED, 'mov', 'ecx, dword ptr [esi + 0x2d40]'), (0x7ACFF5, 'je', '0x7ad046'),
            (0x6952E5, 'mov', 'ecx, dword ptr [esi + 0x820]'), (0x6952EB, 'mov', 'edx, dword ptr [esi + 0x81c]'),
            (0x695310, 'push', '0x59e6'), (0x695317, 'call', 'dword ptr [edi + 0x2cc]'),
            (0xAE7AB8, 'cmp', 'esi, eax'), (0xAE7ABA, 'je', '0xae7add'),
        ):
            self.assertEqual(image.code(site)[0], (site, op, arg))

    def test_decoy_level(self):
        """保留 68C830 和 562690 的等级边界分支，仅隔离表地址、分配和属性安装。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_EIP
        m = PassiveActionMachine()
        skill, columns, values = m.obj + 0x11000, m.obj + 0x12000, m.obj + 0x13000
        appendage, table = m.obj + 0x14000, m.obj + 0x15000
        m.write(m.obj + 0x880, 32)
        m.write(skill + 0x240, columns, columns + 10 * 16)
        for c in range(10):
            m.write(columns + c * 16 + 4, values, values + 20 * 8)
        m.write(appendage, table)
        m.write(table + 0x98, m.stop + 0x910)
        m.write(table + 0x50, m.stop + 0x920)
        m.stub(0x5658E0, 0, 2, result=skill)
        m.stub(0x401E80, 0, result=appendage)
        m.stub(0x4F5920, 2, 2, receiver=True)
        m.stub(m.stop + 0x910, 3, 3)
        m.stub(m.stop + 0x920, 7, 7)
        m.call(0x68C830, m.obj, m.action)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        self.assertEqual([args for _, _, args in m.log], [
            [3, 3], [], [0, 1], [11, 0, 0], [10, 0, 0], [0, 0, 0], [1, 0, 0],
            [m.action, 0, 1, 0, 10, 0xFFFFFFFF, 0],
        ])

    def test_spirit_motion(self):
        """隔离图形分配与基础更新，执行精灵雷击和冰柱的真实换段及回收判断。"""
        from reference_passive_action import PassiveActionMachine
        for controlling in (False, True):
            m = PassiveActionMachine()
            vt = 0xD9A45C
            m.write(m.obj, vt)
            m.write(m.obj + 0xD8, m.action)
            m.write(m.obj + 0xF4, m.slots)
            m.write(m.slots, 1, 2, 3)
            m.write(m.obj + 0x87C, 1, 0)
            m.stub(0x4AAE90, 0)
            m.stub(0x4A8E70, 0, result=int(controlling))
            m.stub(m.read(vt + 0x68), 0, result=1)
            change, destroy = m.read(vt + 0xFC), m.read(vt + 0x170)
            m.stub(change, 1, 1)
            m.stub(destroy, 1, 1)
            for finished, phase in [(0, 0), (1, 1), (0, 1), (1, 2), (1, 3)]:
                m.write(m.action + 0x168, finished * 0x20)
                m.call(0x6D0970, m.obj)
                self.assertEqual(m.read(m.obj + 0x880), phase)
            self.assertEqual([args for pc, _, args in m.log if pc == change], [[1], [2], [3]])
            self.assertFalse(any(pc == destroy for pc, _, _ in m.log))
            m.write(m.action + 0x168, 0)
            m.call(0x6D0970, m.obj)
            self.assertEqual([args for pc, _, args in m.log if pc == destroy], [[0]] if controlling else [])

        m = PassiveActionMachine()
        vt = 0xD9A0C4
        m.write(m.obj, vt)
        m.write(m.obj + 0xD8, m.action)
        m.write(m.obj + 0xF4, m.slots)
        m.write(m.slots, 1, 2, 3)
        m.write(m.obj + 0x87C, -1)
        m.stub(0x4AAE90, 0)
        remove, body, layer = (m.read(vt + field) for field in (0x108, 0xFC, 0x104))
        for method, args in ((remove, 1), (body, 1), (layer, 10)):
            m.stub(method, args, args)
        m.call(0x6D06D0, m.obj)
        self.assertEqual(m.read(m.obj + 0x87C), 0xFFFFFFFF)
        m.write(m.action + 0x168, 0x20)
        motion, pose = m.obj + 0x11000, m.obj + 0x12000
        m.write(motion, motion + 0x100)
        m.write(motion + 0x110, m.stop + 0x900)
        m.stub(0x401E80, 0, result=motion)
        m.stub(0x64C710, 2, 2, receiver=True)
        m.stub(m.stop + 0x900, 0, result=pose)
        m.stub(0x521F20, 1, 1)
        for axis, value in enumerate((321, 230, 150)):
            m.stub(m.read(vt + 0x98 + axis * 4), 0, result=value)
        m.call(0x6D06D0, m.obj)
        self.assertEqual(m.read(m.obj + 0x87C), 1)
        self.assertEqual([(pc, args) for pc, _, args in m.log if args], [
            (remove, [1]), (body, [2]), (layer, [1, 3, 0, 0, 0, 0, 0, 0, 0, 1]),
            (0x64C710, [m.obj + 0x21C, 0xDCE120]), (0x521F20, [motion]),
        ])
        self.assertEqual([m.read(pose + axis * 4) for axis in range(3)], [321, 230, 150])

    def test_runtime(self):
        """指定槽保留两个朝向，另外执行无强制切招的 20 秒观测。"""
        unit = ('attack_ranges', 'buster_explosion', 'chief_book', 'colossus_waves', 'dropping_rock_trigger',
                'higher_spirit', 'isadora_decoy', 'summoned_monsters')
        with tempfile.TemporaryDirectory() as folder:
            run_dir = Path(folder)
            (run_dir / 'cases.json').write_text(json.dumps(CASES + EVENTS), encoding='utf-8')
            result = subprocess.run([*self.rust_command(), '--include-ignored',
                                     *(f'gbl_branch::{name}' for name in unit), 'monster_action_audit',
                                     'monster_salvo_conditionals', 'halloween', 'purgatory_trigger', 'purgatory_creation',
                                     'noirpera_naias', 'temple_spirit_', 'odesa_rocket_peer', 'noirpera_mage_decoy'],
                                    cwd=ROOT, text=True, stdout=subprocess.PIPE,
                                    env=dict(os.environ, MONSTER_AUDIT=folder, CARGO_PROFILE_TEST_DEBUG='0'))
            print(result.stdout)
            self.assertEqual(result.returncode, 0)
            for name in unit:
                self.assertIn(f'gbl_branch::{name} ... ok', result.stdout)
            raw = (run_dir / 'combat.jsonl').read_text(encoding='utf-8')
        reports = [json.loads(line) for line in raw.splitlines()]
        self.assertEqual([r['case'] for r in reports], CASES + EVENTS)
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / 'combat.jsonl').write_text(raw, encoding='utf-8')
        for report in reports:
            _, room, _, index, _, role = report['case']
            with self.subTest(room=room, index=index):
                if role == 5:
                    self.assertTrue(any(report['natural']['delta']))
                    continue
                if index == 61459:
                    self.assertNotIn('error', report)
                    self.assertEqual(report['slots'], [])
                    self.assertFalse(report['natural']['attack_boxes'])
                    continue
                if index == 61728:
                    self.assertEqual(report['natural']['states'], [0])
                    self.assertTrue(report['natural']['attack_boxes'])
                    self.assertTrue(all(p['attack_boxes'] for p in report['slots'][0]['plays']))
                    continue
                self.assertEqual([r['slot'] for r in report['slots']], list(range(SLOTS[index])))
                if index == 61114:
                    self.assertFalse(report['natural']['attack_boxes'])
                    # 无敌对目标时仍可能执行友方数量判断。实际整房判定另见 test_gbl_natural.py。
                    self.assertLessEqual(set(report['natural']['states']), {0})
                else:
                    self.assertTrue(report['natural']['states'])
                for slot in report['slots']:
                    self.assertEqual(len(slot['plays']), 2)
                    for play in slot['plays']:
                        ids = [o[0] for o in play['objects']]
                        pair = index, slot['slot']
                        if pair == (61105, 0):
                            self.assertEqual(ids, [8503])
                        if pair == (56102, 3):
                            self.assertEqual(ids, [30022] * 3)
                        if pair == (56102, 5):
                            self.assertEqual(play['summoned'], [60100])
                        if index == 56406 and slot['slot']:
                            self.assertEqual(ids.count(8415), 12 if slot['slot'] == 3 else 5)
                        if index in (61103, 61115):
                            if slot['slot'] == 4:
                                self.assertIn(1028, ids)
                            if slot['slot'] in (5, 10):
                                self.assertEqual(play['summoned'], [60103 if slot['slot'] == 5 else 60115])
                            if slot['slot'] == 7:
                                self.assertEqual(ids, [8554, 23001, 8554])
                                self.assertTrue(play['objects'][1][2])
                            if slot['slot'] == 12:
                                self.assertIn(23013, ids)
                                self.assertIn(23014, ids)
                                self.assertGreater(play['graphics'], 0)


if __name__ == '__main__':
    unittest.main()
