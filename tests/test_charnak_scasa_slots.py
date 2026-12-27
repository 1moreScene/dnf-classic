"""冰龙斯卡萨的真实选招、受击和攻击槽引用。"""
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class ScasaSlots(unittest.TestCase):
    """以原领主房和原归档验证命中后换招。"""

    def test_evidence_rows(self):
        """原表第 21 列中的每个原槽都要有唯一结论，不能从同名文件推导可达性。"""
        evidence = ROOT / 'docs/pvf-script/evidence'
        baseline = [s.split('\t') for s in (evidence / 'charnak.tsv').read_text().splitlines()]
        source, = (row for row in baseline if row[3] == '61456')
        expected = source[20].split(',')
        rows = [s.split('\t') for s in (evidence / 'charnak-scasa-slots.tsv').read_text().splitlines()]
        self.assertEqual([r[1] for r in rows], expected)
        self.assertEqual(len(set(expected)), 20)
        for actor, number, trigger, scripts, test, verdict in rows:
            self.assertEqual(actor, '61456')
            self.assertTrue(trigger and scripts and test)
            dormant = int(number) in {7, 12, 16, 17, 18, 19, 21, 22, 23}
            self.assertEqual(verdict, '原版未使用' if dormant else '已验证')
            self.assertIn('test_routes' if dormant else 'charnak_scasa_', test)

    def test_runtime(self):
        """观测真实思考树和 ACT 产生的状态 8 及其对端回放。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
                        '--', 'charnak_scasa_', '--test-threads=1', '--nocapture'],
                       cwd=ROOT, check=True)

    def test_routes(self):
        """核对原始 MOB 的四档入口、递归导入和 ACT 换招，按原槽号而非共用文件名求可达集合。"""
        import json
        import re
        from audit_death_actions import registry, relative
        from reference_pvf import Archive
        from version_manifest import load_sources
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')
        original = Archive.open(load_sources()['client'] / 'Script.pvf')

        def read(path):
            """每份待分析的脚本均先逐字节与原版比对。"""
            data = original.read(path)
            self.assertEqual(local.read(path), data, path)
            return ' '.join(data.decode('cp949', 'replace').split())

        monsters = registry(original, 'monster')
        owner = monsters[61456]
        doc = read(owner)
        path = registry(original, 'map')[9310]
        raw = original.read(path)
        area = ' '.join(raw.decode('cp949', 'replace').split())
        # 仅认可项目既有宽屏修订所列的第 5 块 TIL 和四个门的横坐标。
        edits = json.loads((ROOT / 'tools/wide_audit/scene_changes.json').read_bytes())[path]
        self.assertEqual([pos for pos, _, _ in edits], [28, 47, 49, 51, 53])
        lines = raw.split(b'\r\n')
        for pos, before, after in reversed(edits):
            self.assertEqual(lines[pos:pos + len(before)], [s.encode() for s in before])
            lines[pos:pos + len(before)] = [s.encode() for s in after]
        self.assertEqual(local.read(path), b'\r\n'.join(lines))
        self.assertIn('[monster] 61456 0 60 11 285 0 5 1 `[fixed]` `[boss]` [/monster]', area)
        self.assertIn('[monster specific AI] `[normal]`', area)
        ai = re.findall(r'`([^`]+\.ai)`', doc, re.I)
        self.assertEqual(ai, ['ai/Event.ai', 'ai/DestinationSelect.ai', 'ai/Action.ai',
                              'ai/MoveMethod.ai'] * 4)
        self.assertIn('[return] 100', read(relative(owner, ai[1])))
        self.assertIn('[return] 0', read(relative(owner, ai[3])))

        def roots(path):
            """只把 +274 的事件树、7AC9EE 的动作树和导入子树的非负返回值算作槽号。"""
            body = read(path)
            result = set(map(int, re.findall(r'\[return\] (\d+)', body)))
            for name in re.findall(r'\[import ai\] `([^`]+)`', body):
                result.update(roots(relative(path, name)))
            return result

        event, periodic = (roots(relative(owner, ai[i])) for i in (0, 2))
        self.assertEqual(event, {0, 8})
        self.assertEqual(periodic, {0, 4, 5, 11, 24})
        self.assertEqual(read(relative(owner, 'ai/40_hp.ai')), read(relative(owner, 'ai/80_hp.ai')))
        self.assertIn('[hp] `%<=` 80', read(relative(owner, ai[0])))
        self.assertIn('[hp] `%>=` 80', read(relative(owner, ai[2])))
        slots = re.findall(r'`([^`]+\.act)`',
                           doc.split('[attack action]')[1].split('[/attack action]')[0], re.I)
        self.assertEqual(len(slots), 27)
        self.assertEqual(slots[17:20], slots[8:11])
        self.assertEqual(slots[12], slots[15])
        outside = re.findall(r'\[(?:waiting|move|last|proc) action\] `([^`]+)`', doc)
        self.assertEqual(outside, ['Action/Stay.act', 'Action/Stay.act', 'Action/Die.act'])

        def edges(name):
            """穷举本目录固定和 RANDOM SELECT 两类攻击号，遇到未知表达式即失败。"""
            body = read(relative(owner, name))
            selector = '[SET ACTION] [ATTACK] '
            result = set()
            for part in body.split(selector)[1:]:
                expr = re.split(r' \[(?:NOW|END)\]', part, 1)[0]
                if expr.startswith('[RANDOM SELECT] '):
                    expr = expr.removeprefix('[RANDOM SELECT] ').removesuffix(' [/RANDOM SELECT]')
                result.update(map(int, expr.split()))
            self.assertEqual(body.count('[SET ACTION]'), body.count(selector))
            return result

        graph = {i: edges(name) for i, name in enumerate(slots)}
        self.assertEqual({i: v for i, v in graph.items() if v},
                         {0: {1}, 1: {2}, 2: {3}, 5: {6}, 6: {8, 20}, 8: {9}, 9: {10},
                          16: {22}, 17: {9}, 18: {10}, 21: {23}, 23: {22}, 24: {25}, 25: {26}})
        reactions = set().union(*(edges(name) for name in outside))
        self.assertEqual(reactions, {13, 14, 15})
        reachable = event | periodic | reactions
        while not set().union(*(graph[i] for i in reachable)) <= reachable:
            reachable |= set().union(*(graph[i] for i in reachable))
        self.assertEqual(set(graph) - reachable, {7, 12, 16, 17, 18, 19, 21, 22, 23})
        # 地图独立蛋、液体与孵化幼龙分别确认，不能把召唤循环的空行为换成孵化。
        self.assertIn('[BEHAVIOR] [/BEHAVIOR]', read(relative(owner, slots[25])))
        objects = registry(original, 'passiveobject')
        for path in (monsters[61455], *(objects[n] for n in (51, 8143, 8144, 8146, 8142, 8147, 8148, 8700))):
            for act in re.findall(r'`([^`]+\.act)`', read(path), re.I):
                text = read(relative(path, act))
                self.assertNotIn('[SET ACTION] [ATTACK]', text, act)
                self.assertNotIn('[SEND MESSAGE]', text, act)

    def test_factory_and_selector(self):
        """执行 7C22C0 原工厂、7ABBC0 攻击槽范围和 AE34A0 随机候选选择器。"""
        from monster_reaction_evidence import Constructors
        from test_monster_slot_evidence import dispatch
        from reference_passive_action import PassiveActionMachine
        self.assertEqual(dispatch(Constructors(), 61456),
                         ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'])
        m = PassiveActionMachine()
        self.assertEqual(m.read(0xDF48A4 + 0x274), 0x7ACCE0)
        m.write(m.obj + 0x2610, m.slots, m.slots + 96 * 27)
        self.assertEqual([i for i in range(-1, 28) if m.call(0x7ABBC0, m.obj, i) & 0xff],
                         list(range(27)))
        for seed in range(6):
            m = PassiveActionMachine()
            m.stub(0x92B830, 0, result=seed)
            m.write(m.custom + 0x28, m.slots, m.slots + 20)
            m.write(m.slots, 2, 3, 13, 14, 15)
            cursor = m.custom + 0x100
            m.write(cursor, 0)
            self.assertEqual(m.call(0xAE34A0, m.action, m.custom, cursor), 13 + seed % 3)
            self.assertEqual(m.read(cursor), 5)

    def test_area(self):
        """直接执行 53A6E0，隔离数值表和对象坐标访问，检查 500 与 501、200 与 201。"""
        import struct
        from reference_passive_action import PassiveActionMachine
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX, UC_X86_REG_EIP
        for x, y, expected in ((511, 485, 1), (512, 485, 0), (511, 486, 0), (511, 85, 1)):
            m = PassiveActionMachine()
            source, target = m.obj + 0x10000, m.obj + 0x14000
            m.write(m.obj + 4, m.obj + 0x500)
            m.write(m.obj + 0x500, source)
            for i, (actor, pos) in enumerate(((source, (11, 285)), (target, (x, y)))):
                table = m.slots + 0x200*i
                m.write(actor, table)
                for offset, value in zip((0x98, 0x9C, 0xCC), (*pos, 1)):
                    addr = m.stop + 0x1000 + offset + 0x200*i
                    m.write(table + offset, addr)
                    m.stub(addr, 0, result=value)
            m.cpu.mem_write(m.last, struct.pack('<4f', 500, 500, 200, 200))

            def parameter(cpu, _, size, data):
                """按 53DFC0 的整数键返回相应浮点数地址，四边计算仍由原函数执行。"""
                sp = cpu.reg_read(UC_X86_REG_ESP)
                key = m.read(m.read(sp + 4))
                cpu.reg_write(UC_X86_REG_EAX, m.last + key * 4)
                cpu.reg_write(UC_X86_REG_ESP, sp + 8)
                cpu.reg_write(UC_X86_REG_EIP, m.read(sp))

            m.cpu.hook_add(UC_HOOK_CODE, parameter, begin=0x53DFC0, end=0x53DFC0)
            self.assertEqual(m.call(0x53A6E0, m.obj, target) & 0xff, expected)
