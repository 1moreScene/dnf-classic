"""核对 GBL 教孵化场实际工厂、MAP 摆放、孵化动画和战斗收发。"""
from collections import Counter
from pathlib import Path
import json
import os
import re
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import Archive, Constructors, registry, relative
from test_monster_control import OriginalMaster
from audit_death_actions import placements
from reference_ani import parse
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]
MONSTERS = {61100, 61110, 61111, 61805, 56105, 56104, 61109}
CASES = [
    [112, 13026, 0, 61100, 50, 0], [112, 13026, 3, 61110, 50, 0],
    [112, 13027, 1, 61111, 50, 0], [112, 13029, 0, 61805, 50, 0],
    [112, 13031, 5, 56105, 50, 0], [112, 13032, 1, 56104, 50, 0],
    [112, 13038, 3, 61109, 53, 3], [112, 13032, 0, 611, 51, 5],
]


class Hatchery(unittest.TestCase):
    """原归档和原版机器码与 Rust 的执行结果分别检查。"""

    def test_classes(self):
        """执行原 7C22C0 和 610710，核对普通 AI、两个专用召唤类和通用 OBJ 分支。"""
        image = Constructors()
        for index in sorted(MONSTERS | {61101, 61104, 61102, 56101, 253, 1038}):
            image.selected = None
            image.call(0x7C22C0, 0, index, 50, 0, 0)
            self.assertEqual(image.selected, {
                253: (0x7C329D, 0x7B9680), 1038: (0x7C45D7, 0x7BF8D0)
            }.get(index, (0x7C898A, 0x7ACF30)), index)
        for index in (8535, 8536, 8537, 8539, 8548, 8549, 8551, 8520, 8027, 8062):
            self.assertEqual(PassiveActionMachine().factory(index), 0x610BEA, index)

    def test_throw_interval(self):
        """按投掷动作的单条 FRAME 指令执行 AE4FA0，首次落在 1 或 2 均只发一次行为。"""
        for start in (1, 2):
            m = PassiveActionMachine()
            m.write(0x10DC134, 1)
            m.write(m.obj + 0x158, 1)
            trigger, behavior, cursor = (m.obj + i for i in (0x11000, 0x12000, 0x13000))
            m.write(m.action + 0x90, trigger, trigger + 0x1C)
            m.write(m.action + 0xA0, behavior, behavior + 0x1C)
            m.write(trigger + 0x14, 0, 1)
            # 保留 FRAME 1 2 和 DO BEHAVIOR ME 0。行为体留空，只观察 33h 和触发次数。
            m.write(trigger + 4, cursor, cursor + 2 * 0x34)
            for code, *values in ((1, 1, 2), (0, 0, 0, 0)):
                params = cursor + 0x2000
                m.write(cursor, code)
                m.write(cursor + 0x28, params, params + 4 * len(values))
                m.write(params, *values)
                cursor += 0x34
            for step, frame in enumerate((0, start, start, 2, 3)):
                m.packet.clear()
                m.write(m.read(m.action + 0x20) + 0xF8, frame)
                m.call(0xAE4FA0, m.action, frame)
                self.assertEqual(m.packet[:1], [0x33] if step == 1 else [])
                self.assertEqual(m.read(trigger + 0x10), int(step > 0))
                self.assertEqual(m.read(trigger + 0x18), 0x101 if step else 1)

    def test_key_state_check(self):
        """543450 检查下一项的类型。普通输入等待允许状态，带相同标记的物件创建可直接通过。"""
        image = OriginalMaster()
        stream, record = 0x2060000, 0x2061000
        image.write(stream + 8, record, record + 0x70)
        image.write(stream + 0x40, image.obj)
        image.write(image.table + 0x23c, 0x2070000)
        image.cpu.mem_write(0x2070000, bytes.fromhex('8b4104c3'))
        # 53FE7A 写入类型 10。543B8A 依该值跳至 543EB1 处理创建。
        kind = image.read(0x53FE7D)
        self.assertEqual((kind, image.read(0x544930 + 4 * kind)), (10, 0x543EB1))
        image.write(record + 0x30, 1)
        for state in (0, 6, 8, 11, 27):
            image.write(image.obj + 4, state)
            for entry, allowed in [(0, state in (0, 6, 11)), (kind, True)]:
                image.write(record + 0x6c, entry)
                self.assertEqual(image.call(0x543450, stream, 0) & 255, int(allowed))

    def test_altar_actors(self):
        """沿三个祭坛的实际 SUMMON APC 查找 AIC、KEY 及 8062 的命中帧。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        actors, objects = registry(pvf, 'aicharacter'), registry(pvf, 'passiveobject')
        for altar, apc, keys in [
                (8533, 409, ['z', 'x', 'jump', 'ghostslash', 'combo3']),
                (8534, 5400, ['x', 'z', 'combo', 'a', 's', 'combo1']),
                (8551, 20606, ['d', 'f', 'g', 's', 'h', 'x'])]:
            obj = pvf.read(objects[altar]).decode('cp949')
            path = relative(objects[altar], re.search(r'\[basic action\]\s+`([^`]+)`', obj)[1])
            act = ' '.join(pvf.read(path).decode('cp949').split())
            self.assertIn(f'[SUMMON APC] [INDEX] {apc} [LEVEL] 51 [POS] 0 0 0 [NO EFFECT]', act)
            aic = pvf.read(actors[apc]).decode('cp949')
            files = re.findall(r'`([^`]+)\.key`', aic, re.I)
            self.assertEqual([v.lower() for v in files], keys)
            for name in keys:
                key = relative(actors[apc], f'key/{name}.key')
                data = ' '.join(pvf.read(key).decode('cp949').split())
                if apc != 20606 or name != 'f':
                    self.assertNotIn('[CREATE PASSIVEOBJECT]', data)
                    continue
                self.assertIn('[CREATE PASSIVEOBJECT] [INDEX] 8062', data)
                self.assertIn('[LEVEL] 0 [POS] 140 0 60 [USE MY BASEPOS] [USE MY DIRECTION] [state check]', data)
                ptl = relative(actors[apc], re.search(r'\[PARTICLE FILENAME\] `([^`]+)`', data)[1])
                self.assertIn('[move variable 1] 0 0', ' '.join(pvf.read(ptl).decode('cp949').split()))
        body = objects[8062]
        obj = ' '.join(pvf.read(body).decode('cp949').split())
        self.assertIn('[piercing power] 1000', obj)
        self.assertIn('`[after object create]` `R_BOMB`', obj)
        self.assertIn('`[on end of animation]`', obj)
        attack = relative(body, re.search(r'\[attack info\] `([^`]+)`', obj)[1])
        info = ' '.join(pvf.read(attack).decode('cp949').split())
        self.assertIn('[damage] 250 [attack type] `[physic]` [attack enemy] 1', info)
        self.assertIn('[damage reaction] `[down]` [push aside] 300 [lift up] 300 [hit wav] `R_ASTORM_HIT`', info)
        act = relative(body, re.search(r'\[basic action\] `([^`]+)`', obj)[1])
        ani = relative(act, re.search(r'\[BASE ANI\]\s+`([^`]+)`', pvf.read(act).decode('cp949'))[1])
        frames = parse(pvf.read(ani))['frames']
        self.assertEqual([p['value']['value'] for f in frames for p in f['parameters'] if p['code'] == 12],
                         [80, 80, 80, 200, 100])
        self.assertEqual([(i, b['value']['value']) for i, f in enumerate(frames)
                          for b in f['boxes'] if b['code'] == 15], [(3, [-20, -60, -60, 158, 121, 135])])

    def test_event_branches(self):
        """从原事件树和动作核对命令对象、阈值顺序以及受击选招的依据。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

        def script(path):
            """保留原始标签和参数，合并分隔空白以便逐项比较。"""
            raw = pvf.read('monster/newmonsters/gbl/' + path)
            return ' '.join(raw.decode('cp949').split())

        event = script('vangelis/ai/event.ai')
        self.assertEqual(re.findall(r'\[hp\] `%<=` (\d+)', event), ['35', '50'])
        self.assertEqual(re.findall(r'\[return\] (\d+)', event), ['3', '2'])
        summon = script('vangelis/action/summon.act')
        self.assertEqual(summon.count('[IS INDEX] 61100 61101 61104 [/IS INDEX]'), 2)
        self.assertLess(summon.index('[FRAME] 17 17'), summon.index('[SET ACTION] [STAND] [NOW]'))
        self.assertLess(summon.index('[SET ACTION] [STAND] [NOW]'), summon.index('[FRAME] 18 18'))
        self.assertIn('[SEND MESSAGE] [ATTACK_COMMAND] 3 1 2000', summon)
        for folder in ('thrower', 'gbltentacle', 'ladyzealot'):
            sacrifice = script(folder + '/action/suicide.act')
            self.assertIn('[FRAME] 9 9 [WHICH] [MONSTER] [CHECKUP] [IS INDEX] 61109', sacrifice)
            self.assertIn('[RESTORE] [HP] 10000 [POINT]', sacrifice)
            self.assertIn('[FRAME] 10 10 [WHICH] [ME]', sacrifice)
            self.assertIn('[BEHAVIOR] [DESTROY]', sacrifice)
        for folder, slots in [('cocoon', ['4', '5']), ('gbltentaclenamed', ['1', '2'])]:
            event = script(folder + '/ai/event.ai')
            self.assertIn('[hit] 1', event)
            self.assertEqual(re.findall(r'\[return\] (\d+)', event), slots)
        self.assertEqual(script('gbltentacle/ai/event.ai'), '[ai pattern] [return] -1 [/ai pattern]')
        self.assertIn('[my state] 1', script('gbltentacle/ai/action.ai'))
        path = registry(pvf, 'aicharacter')[611]
        event = ' '.join(pvf.read(relative(path, 'ai/event.ai')).decode('cp949').split())
        self.assertEqual(re.findall(r'\[my hp down\] `%` (\d+) \[true\] \[return str\] `summon`', event),
                         ['90', '60', '30'])
        key = ' '.join(pvf.read(relative(path, 'key/summon.key')).decode('cp949').split())
        self.assertEqual(re.findall(r'\[SUMMON MONSTER\] \[INDEX\] (\d+) \[LEVEL\] (\d+)', key),
                         [('1038', '48')] * 6)
        self.assertEqual(key.count('[USE MY BASEPOS] [NO EFFECT]'), 6)

    def test_map_and_eggs(self):
        """实读 MAP、OBJ、ACT、ANI，区分未孵化的受击窗口、孵化帧与消失动画。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        maps = registry(pvf, 'map')
        found = set()
        rooms = {}
        for index in (*range(13026, 13039), 60042):
            entries = list(placements(pvf.read(maps[index]).decode('cp949').replace('\r', '')))
            if index == 60042:
                self.assertEqual(Counter(n for kind, n in entries if kind == 'monster'),
                                 Counter({61805: 4, 61111: 6}))
            found.update(n for kind, n in entries if kind == 'monster')
            rooms[index] = Counter(n for kind, n in entries if kind == 'passiveobject')
        self.assertEqual(found, MONSTERS)
        self.assertEqual(rooms[13031][8536], 4)
        self.assertEqual(sum(rooms[13038][n] for n in range(8517, 8533)), 8)
        self.assertEqual(rooms[13038][8551], 1)
        self.assertEqual({room for room, rows in rooms.items() if rows[8517] or rows[8525]},
                         {13026, 13027, 13028, 13034, 13035})
        # 行为 0 的 263 只在非首领房出现。8548 使用行为 1，不会执行召唤。
        objects = registry(pvf, 'passiveobject')
        raised = Counter()
        for obj in [*range(8517, 8533), 8548]:
            raw = ' '.join(pvf.read(objects[obj]).decode('cp949').split())
            basic = relative(objects[obj], re.search(r'\[basic action\] `([^`]+)`', raw)[1])
            act = ' '.join(pvf.read(basic).decode('cp949').split())
            if obj == 8548:
                self.assertIn('[SEND DO BEHAVIOR] [ME] 1', act)
                continue
            first, second = re.findall(r'\[BEHAVIOR\] (.*?) \[/BEHAVIOR\]', act)
            self.assertNotIn('[TRIGGER]', act)
            child = int(re.match(r'\[SUMMON MONSTER\] \[INDEX\] (\d+)', first)[1])
            self.assertEqual(child == 263, obj in (8517, 8525))
            self.assertIn('[CREATE PASSIVEOBJECT] [INDEX] 8549', second)
            if rooms[13038][obj]:
                raised[child] += rooms[13038][obj]
        self.assertEqual(raised, {61100: 3, 61101: 3, 61104: 2})
        for obj in (8609, 8610, 8611):
            raw = ' '.join(pvf.read(objects[obj]).decode('cp949').split())
            attack = relative(objects[obj], re.search(r'\[attack info\] `([^`]+)`', raw)[1])
            self.assertIn('[attack friend] 1 [attack myself] 1',
                          ' '.join(pvf.read(attack).decode('cp949').split()))
        for name, child in (('throw', 8504), ('throw2', 8505), ('throw3', 8506)):
            raw = pvf.read(f'monster/newmonsters/gbl/thrower/action/{name}.act')
            text = ' '.join(raw.decode('cp949').split())
            self.assertEqual(text.count('[TRIGGER]'), 1)
            self.assertIn('[TRIGGER] [FRAME] 1 2 [DO BEHAVIOR] [ME] 0 [/TRIGGER]', text)
            self.assertEqual(text.count('[CREATE PASSIVEOBJECT]'), 1)
            self.assertIn(f'[CREATE PASSIVEOBJECT] [INDEX] {child} ', text)
        suicide = parse(pvf.read('monster/newmonsters/gbl/vangelis/animation/suicide.ani'))
        self.assertEqual([p['value']['value'] for p in suicide['frames'][17]['parameters']
                          if p['code'] == 12], [10])
        for egg, hp, mob in [(8535, 400, 253), (8537, 600, 61102), (8539, 1500, 56101)]:
            path = objects[egg]
            obj = ' '.join(pvf.read(path).decode('cp949').split())
            self.assertIn(f'[hp max] {hp} [hp destroy] 1', obj)
            act = relative(path, re.search(r'\[basic action\] \x60([^\x60]+)\x60', obj)[1])
            text = ' '.join(pvf.read(act).decode('cp949').split())
            self.assertIn('[LIMIT] 1 [FRAME] 19 19', text)
            self.assertIn(f'[SUMMON MONSTER] [INDEX] {mob} [LEVEL] 45 [POS] 20 0 0 [NO EFFECT]', text)
            self.assertIn('[BEHAVIOR] [DESTROY]', text)
            layers = re.findall(r'\[(?:BASE|SUB) ANI\] \x60([^\x60]+)\x60', text)
            main, circle = [parse(pvf.read(relative(act, name))) for name in layers]
            self.assertTrue(circle['frames'])
            frames = main['frames']
            delays = [p['value']['value'] for f in frames for p in f['parameters'] if p['code'] == 12]
            self.assertEqual(delays, [800] + [700] * 19)
            self.assertEqual(sum(delays[:19]), 13400)
            for i, frame in enumerate(frames):
                self.assertEqual([b['value']['value'] for b in frame['boxes'] if b['code'] == 14],
                                 [] if i in (0, 10) else [[-26, -10, 4, 50, 20, 65]], (egg, i))
            last = re.findall(r'\[last action\] \x60([^\x60]+)\x60', obj)
            self.assertIn('summoneggblast', last[-1].lower())
            self.assertIn(relative(path, last[-1]), pvf.by_path)

    @staticmethod
    def rust_command():
        """共享测试程序，也可只用离线依赖编译。"""
        binary = os.environ.get('DNF_GAME_TEST_BINARY')
        return [binary] if binary else [
            'cargo', 'test', '--locked', '--offline', '--config', 'profile.dev.package.dnf-game.opt-level=0',
            '-p', 'dnf-game', '--lib', '--',
        ]

    def test_natural(self):
        """正常推进索敌、角色普攻、受击、出招、物件、召唤和首领发令，与动作级测试分开运行。"""
        result = subprocess.run([*self.rust_command(), 'gbl_hatchery::gbl_hatchery_natural_'],
                                cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                env=dict(os.environ, CARGO_PROFILE_TEST_DEBUG='0'))
        self.assertEqual(result.returncode, 0, result.stdout)
        for case in ('vangelis', 'dark', 'counters', 'eggs', 'necromancer', 'altar_combat'):
            self.assertIn(f'gbl_hatchery_natural_{case} ... ok', result.stdout)

    def test_battle(self):
        """隔离检查单槽的帧、门槛、召唤与两席间的创建。"""
        run = self.rust_command()
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'cases.json').write_text(json.dumps(CASES), encoding='utf-8')
            result = subprocess.run([*run, '--include-ignored', '--skip', 'gbl_hatchery_natural_',
                                     'monster_action_audit', 'gbl_hatchery::'],
                                    cwd=ROOT, text=True, stdout=subprocess.PIPE,
                                    env=dict(os.environ, MONSTER_AUDIT=folder, CARGO_PROFILE_TEST_DEBUG='0'))
            self.assertEqual(result.returncode, 0, result.stdout)
            for case in ('eggs', 'egg_peer', 'corpse', 'decisions', 'altar_keys'):
                self.assertIn(f'gbl_hatchery_{case} ... ok', result.stdout)
            reports = [json.loads(line) for line in (root / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([r['case'] for r in reports], CASES)
        self.check_plays(reports)

    def check_plays(self, reports):
        """隔离目标时不给施法者伪造尸体和出生点，依赖房间的动作另由 Rust 逐行验证。"""
        sizes = {61100: 4, 61110: 2, 61111: 2, 61805: 2, 56105: 6, 56104: 3, 61109: 6}
        projectiles = {
            (61100, 0): [8504], (61100, 1): [8505], (61100, 2): [8506],
            (61110, 1): [8209], (56105, 5): [30022], (61109, 0): [8540],
            (61109, 4): [8609, 8610, 8611] * 3, (61109, 5): [8209] * 3,
        }
        summons = {(56105, 4): [61100], (56104, 1): [253], (56104, 2): [253]}
        for report in reports:
            monster = report['case'][3]
            self.assertNotIn('error', report)
            if monster == 611:
                self.assertTrue(any(report['natural']['delta']))
                continue
            self.assertTrue(report['natural']['states'] or any(p['states'] for p in report['probes']))
            self.assertEqual([s['slot'] for s in report['slots']], list(range(sizes[monster])))
            for slot in report['slots']:
                pair = monster, slot['slot']
                self.assertEqual(len(slot['plays']), 2)
                for play in slot['plays']:
                    if pair in projectiles:
                        self.assertEqual([o[0] for o in play['objects']], projectiles[pair], pair)
                    if pair in summons:
                        self.assertEqual(play['summoned'], summons[pair], pair)


if __name__ == '__main__':
    unittest.main()
