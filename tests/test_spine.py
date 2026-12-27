"""第一、第二脊椎的原版工厂、实际摆放、战车回调及战斗回放。"""
from collections import Counter
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch, registry, Archive
from test_dungeon import EXT, PVF
from test_sky_dragon import scene
from reference_ani import parse as animation
from audit_skycastle_expellers import load_inputs, monster_rows

COUNTS = {
    25: {201: 9, 250: 50, 251: 3, 252: 40, 253: 42, 260: 18, 500: 9, 501: 15},
    26: {201: 32, 253: 37, 260: 88, 261: 20, 262: 21, 263: 25, 270: 2, 271: 4,
         273: 57, 602: 30, 603: 36, 3002: 1},
}
CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
         'test', '--offline', '--locked', '-p']


class SpineExe(unittest.TestCase):
    """保留工厂、参数运算和分支指令，只替换场景和外部时钟。"""

    def test_factory(self):
        """对照旧版证据，重新运行所有 MAP 直接使用的工厂分派，读取实际派生表。"""
        image = Constructors()
        with (ROOT/'docs/pvf-script/evidence/monster-behavior.tsv').open(encoding='utf-8') as stream:
            evidence = {int(row['MOB']): row for row in csv.DictReader(stream, delimiter='\t')}
        for index in sorted(COUNTS[25].keys() | COUNTS[26].keys()):
            row = evidence[index]
            self.assertEqual(dispatch(image, index), [row['RTTI']] + [
                row[k].lower() for k in ('构造', '虚表', '+194', '+238', '+60C')], index)

    def test_laser_creation(self):
        """831430 对左右边界各取整一次，非控制席不发射。原地图一列宽 224。"""
        m, obj, _, calls, stub = scene()
        vt = 0xe2608c
        m.write(obj, vt)
        m.write(obj+0xd4, 0x2020000)
        m.write(0x2020114, 0x2030000)
        m.write(0x2030040, 0x2040000)
        m.write(0x2040218, 0x2050000, 0x2050000+36*8)
        stub(m.read(vt+0x98), 0, 793)
        create = m.read(vt+0x2cc)
        stub(create, 13)
        m.cpu.mem_write(m.read(vt+0xcc), bytes.fromhex('8b8100480000 c3'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b8104480000 c3'))
        for right, count in ((0, 7), (1, 9)):
            for controller in (0, 1):
                for index in (48029, 30036):
                    calls.clear()
                    m.write(obj+0x4800, right, controller)
                    m.call(0x831430, obj, index)
                    expected = (create, index, count, 0, 0, 85, 0, 50, right, 0, 0, 0, 0, 0)
                    self.assertEqual([r for r in calls if r[0] == create], [expected] * controller)

    def test_laser_entry_and_fire(self):
        """运行槽号改写和逐帧回调。两席撤层并播音，只有控制席发射。"""
        m, obj, _, calls, stub = scene()
        vt, motion = 0xe2608c, 0x2020000
        m.write(obj, vt)
        # 以明文单元替代受保护整数的读写。保留槽号比较及原值四的赋值指令。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b8104480000 c3'))
        stub(0x50ef20, 4)
        stub(0x831430, 1)
        stub(0xad9bc0, 1)
        stub(0x831e00)
        for slot, count, value in [(0x104, 10, 0), (0x108, 1, 0), (0x118, 4, 0),
                                   (0x3b0, 1, 0), (0x100, 0, motion), (0x23c, 0, 8)]:
            stub(m.read(vt+slot), count, value)
        attach, detach, sound = (m.read(vt+i) for i in (0x104, 0x108, 0x118))
        for slot in (3, 4):
            for controller in (0, 1):
                calls.clear()
                m.write(obj+0x4804, controller)
                m.write(obj+0x20dc, slot)
                m.call(0x831900, obj, 8, 0, 0, 0)
                self.assertEqual(m.read(obj+0x20dc), 4)
                self.assertIn((0x831430, 48029), calls)
                self.assertEqual(calls.count((0xad9bc0, 1)), 2)
                self.assertEqual([(r[1], r[3], r[4], r[-1]) for r in calls if r[0] == attach],
                                 [(100, 0, 0, 1), (200, 0, 0, 1)])
                self.assertIn((sound, 0xe79170, 0xffffffff, 0, 0), calls)
                calls.clear()
                for frame in (0, 1, 2, 2, 3):
                    m.write(motion+0xf8, frame)
                    m.call(0x832860, obj)
                    self.assertEqual(calls.count((0x831430, 30036)), controller * int(frame >= 2))
                    self.assertEqual(sum(r[0] == detach for r in calls), 2 * int(frame >= 2))
                    self.assertEqual(calls.count((sound, 0xe793b0, 0xffffffff, 0, 0)), int(frame >= 2))

    def test_laser_clock(self):
        """6CBB40 即使 STUCK 也启动计时。6CBB90 首次以创建时钟为准，严格超过间隔才重置。"""
        m, obj, _, calls, stub = scene()
        vt = 0xd89a34
        m.write(obj, vt)
        m.write(obj+0xd8, 0x2020000)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex('a1 00000602 c3'))
        stub(0x4aae90)
        stub(0x4aa6d0, 3)
        reset = m.read(vt+0x1ac)
        stub(reset)
        for stuck in (0, 1):
            calls.clear()
            m.write(obj+0x87c, 0, 500, 0)
            for now, resets in [(501, 0), (503, 1), (1003, 1), (1004, 2)]:
                if now == 503:
                    m.call(m.read(vt+0x268), obj, 1, 2, stuck)
                    self.assertIn((0x4aa6d0, 1, 2, stuck), calls)
                m.write(0x2060000, now)
                m.call(m.read(vt+0x194), obj)
                self.assertEqual(calls.count((reset,)), resets)

    def test_ram_contact(self):
        """8321F0 每次 +274 都先发出碎片再转交公共受击。"""
        m, obj, _, calls, stub = scene()
        vt = 0xe26e7c
        m.write(obj, vt)
        stub(0x831ff0)
        stub(0x50a220, 3)
        for enabled in (0, 1):
            m.write(obj+0x301c, enabled)
            for stuck in (0, 1, 1):
                calls.clear()
                m.call(m.read(vt+0x274), obj, 1, 2, stuck)
                self.assertEqual(calls, [(0x831ff0,)] * enabled + [(0x50a220, 1, 2, stuck)])


class Spine(unittest.TestCase):
    """按普通、指定、任务和封印图合并候选 MAP，保留每个出生位置。"""

    @classmethod
    def setUpClass(cls):
        """从原始 PVF 独立取 MOB 行号、等级、空槽和开关。"""
        tool = ROOT / ('target/debug/examples/dungeon_object_audit' + EXT)
        pvf, census = load_inputs(tool if tool.exists() else None)
        installed = Archive.open(PVF)
        cls.original = pvf
        cls.rooms, cls.cases, cls.slots = {}, [], {}
        dgn, mob = registry(pvf, 'dungeon'), registry(pvf, 'monster')
        for dungeon in COUNTS:
            layout = census['dungeons'][str(dungeon)]
            if layout['errors']:
                raise ValueError(layout['errors'])
            cls.rooms[dungeon] = sorted(set(layout['rooms'] + layout['specified'] + layout['seals']))
            basis = int(re.search(rb'\[basis level\]\s*(\d+)', pvf.read(dgn[dungeon]))[1])
            for room in cls.rooms[dungeon]:
                path = census['maps'][str(room)]['path']
                original, actual = [list(monster_rows(p.read(path).decode('cp949', 'replace')))
                                    for p in (pvf, installed)]
                if original != actual:
                    raise ValueError(f'{path} 怪物行与原版不一致')
                for n, (index, _, scaled, level, _, kind) in enumerate(original):
                    cls.cases.append([dungeon, room, n, index, level + (basis if scaled else 0),
                                      {'[normal]': 0, '[boss]': 3}[kind]])
        for index in COUNTS[25].keys() | COUNTS[26].keys():
            path = mob[index]
            if pvf.read(path) != installed.read(path):
                raise ValueError(path)
            raw = ' '.join(pvf.read(path).decode('cp949', 'replace').split())
            paths = re.findall(r'`([^`]*)`', raw.split('[attack motion]')[1].split('[/attack motion]')[0])
            kinds = raw.split('[attack kind]')[1].split('[/attack kind]')[0].split()
            cls.slots[index] = {i: bool(int(kinds[i*12+3])) for i, path in enumerate(paths) if path}

    def test_population(self):
        """分别检查每图分布、领主与任务位置，禁止把空槽压成新编号。"""
        self.assertEqual(self.rooms[25], [3801, *range(3803, 3822), 60012])
        self.assertEqual(self.rooms[26], [*range(4001, 4036), 4037, 4038, 60013])
        for dungeon, counts in COUNTS.items():
            self.assertEqual(Counter(c[3] for c in self.cases if c[0] == dungeon), counts)
        self.assertEqual([c[1:5] for c in self.cases if c[-1]], [
            [3818, 4, 251, 37], [3819, 5, 251, 37], [3820, 5, 251, 37], [4037, 0, 3002, 37]])
        self.assertEqual(self.slots[273], {3: True, 4: True})
        self.assertEqual(self.slots[251], {0: True, 1: True, 5: True, 6: True, 7: False, 8: False})
        self.assertEqual(len(self.slots[3002]), 17)
        self.assertEqual(sum(map(len, self.slots.values())), 55)
        self.assertEqual(sum(len(self.slots[c[3]]) for c in self.cases), 1027)

    def test_rooms(self):
        """以项目战斗代码运行地图和两席回放，另测服务端封印、任务和敌对 APC。"""
        subprocess.run(CARGO+['dnf-game', '--lib', '--', '::spine', '::backbone::', 'noirpera_ador_decoy', 'temple_', 'jungle_hunter',
                               'jungle_tree_', 'breakable_vehicle_zealot', 'palace_laser'], cwd=ROOT, check=True)
        subprocess.run(CARGO+['dnf-protocol', '--lib', '--', 'peer::master::tests::'], cwd=ROOT, check=True)
        subprocess.run(CARGO+['dnf-server', '--', 'spine_layouts_and_spawns', 'escort_mazes'],
                       cwd=ROOT, check=True)

    def test_vehicle_resources(self):
        """用原 PVF 检查准备、投射物、受击和销毁材料，核对客户端实际包和声音登记。"""
        manifest = json.loads((PVF.parent/'dungeon-vehicle-resources.json').read_bytes())
        for path, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(self.original.read(path)).hexdigest(), digest, path)
        for name in ('batidamage', 'batidestroy', 'cannonballangle', 'cannonballdirect', 'lcatadestroy'):
            self.assertIn(f'monster/vehicle/particle/{name}.ptl', manifest['scripts'])
        for name in ('passiveobject/common/guidelaserfire.obj', 'passiveobject/monster/vehicle/chargedlaser.obj'):
            self.assertIn(name, manifest['scripts'])
        for name in ('guidelaserfire', 'guidelasertile'):
            frames = animation(self.original.read(f'passiveobject/common/animation/{name}.ani'))['frames']
            delays = [[p['value']['value'] for p in f['parameters'] if p['tag'] == '[DELAY]'] for f in frames]
            self.assertEqual(delays, [[100], [100], [100], []])
            rgba = next(p for p in frames[-1]['parameters'] if p['tag'] == '[RGBA]')
            self.assertEqual(rgba['value']['value'][-1], 0)
        for package in manifest['packages']:
            self.assertEqual(hashlib.sha256((PVF.parent/package['output']).read_bytes()).hexdigest(),
                             package['sha256'])
        audio = json.loads((PVF.parent/'vehicle-audio.json').read_bytes())
        for tag in ('LASERCANNON_READY', 'LASERCANNON_SHOOT', 'COWCANNON_READY', 'COWCANNON_SHOOT',
                    'DRGCANNON_SHOOT', 'DRGCANNON_MOVE_LOOP', 'DRGCANNON_BREAK'):
            self.assertIn(tag, audio['tags'])

    def test_runtime(self):
        """所有摆放逐槽双向播放，另走自然 AI。活动模板单独探测，不当成常驻行。"""
        events = [[d, room, 0, index, level, 0] for d, room, level in ((25, 3801, 35), (26, 4001, 37))
                  for index in (61727, 61459)]
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder/'cases.json').write_text(json.dumps(self.cases+events))
            subprocess.run(CARGO+['dnf-game', '--lib', 'monster_action_audit', '--', '--ignored'],
                           cwd=ROOT, env=dict(os.environ, MONSTER_AUDIT=temp, BLOODHELL_PROBES='1'), check=True)
            rows = list(map(json.loads, (folder/'combat.jsonl').read_text(encoding='utf-8').splitlines()))
        self.assertEqual([r['case'] for r in rows], self.cases+events)
        self.assertEqual([len(r['slots']) for r in rows[-4:]], [1, 0, 1, 0])
        self.check_battles(rows[:-4])

    def check_battles(self, rows):
        """校验原槽播放、创建物和自然选招，条件技另由本地行为测试检查。"""
        self.assertEqual([r['case'] for r in rows], self.cases)
        natural = {}
        dormant = {500: {2}, 501: {1, 3, 4}, 602: {1}, 603: {1}}
        for row in rows:
            case = row['case']
            index = case[3]
            self.assertEqual({s['slot']: s['enabled'] for s in row['slots']}, self.slots[index], case)
            states = {i for trial in [row['natural'], *row['probes']] for i in trial['states']}
            self.assertTrue(states, case)
            self.assertTrue(states <= self.slots[index].keys(), (case, states))
            self.assertTrue(states.isdisjoint(dormant.get(index, set())), (case, states))
            natural.setdefault(index, set()).update(states)
            for slot in row['slots']:
                self.assertEqual(len(slot['plays']), 2)
                for play in slot['plays']:
                    self.assertTrue(play['exited'], (case, slot['slot']))
                    objects = [o[0] for o in play['objects']]
                    if index in (270, 263):
                        self.assertIn({270: 30034, 263: 30014}[index], play['throw_slots'], case)
                    elif index == 201 and slot['slot'] == 2:
                        self.assertIn(30003, play['throw_slots'], case)
                    elif index == 273:
                        # 指定槽结束的同一帧，AI 已按固定种子接入槽 3 并立即创建第二条瞄准线。
                        # 巡检器此后只推进在场对象，故最后一条线应在换招后 300 毫秒收掉。
                        self.assertEqual(set(play['states']), {slot['slot'], 3}, case)
                        self.assertEqual(objects, [48029, 30036, 48029], case)
                        self.assertEqual(play['observed_ms'] - play['ms'], 300, case)
                        self.assertTrue(play['attack_boxes'], case)
                    elif index in (500, 501) and slot['slot'] == 4:
                        self.assertEqual(objects, [48012, 30038 if index == 500 else 30039], case)
                    elif index == 3002:
                        # 前十二槽用主体判交，12 至 15 用创建物，16 直接对活动对象请求异常。
                        self.assertEqual(play['attack_boxes'], slot['slot'] != 16, case)
                        self.assertEqual(objects, {
                            12: [48012, 30028],
                            13: [48012] * 4 + [30029] * 4,
                            14: [48012] * 4 + [1029] * 4,
                            15: [1025],
                        }.get(slot['slot'], []), case)
        # 固定路径下已观察到的 29 项都必须保留。下列 20 项分别由 ::spine 的条件回放断言。
        targeted = {201: {1}, 251: {5, 7, 8}, 253: {2}, 270: {0}, 500: {1},
                    3002: {1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 13, 14, 15}}
        self.assertEqual(set(natural), set(self.slots))
        for index, states in natural.items():
            available = self.slots[index].keys() - dormant.get(index, set())
            self.assertTrue(targeted.get(index, set()) <= available, index)
            self.assertEqual(states | targeted.get(index, set()), available, index)


if __name__ == '__main__':
    unittest.main()
