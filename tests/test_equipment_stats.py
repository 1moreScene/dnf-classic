"""固定版本原指令与生产角色面板、战斗封送交叉验证。"""
import json
import os
import subprocess
import unittest
from pathlib import Path
from reference_equipment_stats_exe import OriginalEquipment, section
from reference_personal_attributes_exe import OriginalPersonalAttributes
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / ('target/game-ui' if os.name == 'nt' else 'target')
PROBE = TARGET / 'debug/examples' / ('personal_attributes.exe' if os.name == 'nt' else 'personal_attributes')


def item(number, slot=9, level=0, option=0, durability=17):
    """构造与 USERINFO1 相同的实例，显示替身不参与任何数值。"""
    return dict(slot=slot, id=number, additional=0, attribute=level, durability=durability,
                look=0, enchant=0, enhance_type=option, enhance_value=17, avatar_sockets=[])


class EquipmentStats(unittest.TestCase):
    """验证空栏、损坏、强化和增幅各自的真实资料来源。"""
    @classmethod
    def setUpClass(cls):
        """只读客户端副本，原函数在独立 x86 映像内执行。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-client',
                        '--example', 'personal_attributes', '--target-dir', TARGET],
                       cwd=ROOT, check=True)
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        cls.native = OriginalEquipment(archive)
        cls.panel = OriginalPersonalAttributes()
        args = section(archive.read('etc/etcparameter.etc').decode('cp949'), 'damage fomula constant')
        cls.divisors = [float(args[i]) for i in (0, 6)]

    def probe(self, cases):
        """在同一进程中切换职业与装备，防止把上一次攻击基础值带入本次。"""
        out = subprocess.run([PROBE],
                             input=''.join(json.dumps(case)+'\n' for case in cases), cwd=ROOT,
                             capture_output=True, encoding='utf8', timeout=90)
        self.assertEqual(out.returncode, 0, out.stderr)
        results = list(map(json.loads, out.stdout.splitlines()))
        self.assertEqual(len(results), len(cases))
        return results

    def check_attacks(self, report, anti_evil_items=None):
        """A07430 与 4BCCC0 直接执行，面板与战斗均取同一基础武器值。"""
        data = report['attributes']
        source = dict(data, anti_evil_items=anti_evil_items or {}, weapon_attack=[v['base'] for v in data['weapon_attack']],
                      multipliers={k: v['multiplier'] for k, v in data['values'].items()})
        expected = self.panel.values(source, self.divisors)
        self.assertEqual(report['values'][2:8], expected[2:8])
        self.assertEqual(report['values'][10:], expected[10:])
        self.assertEqual(report['attacker']['base'], source['weapon_attack'])
        self.assertEqual(report['attacker']['ignore'], source['armor_ignore_attack'])
        self.assertEqual(report['attacker']['stats'], list(map(int, expected[2:4])))
        self.assertEqual(report['defender']['stats'], list(map(int, expected[4:6])))

    def test_default(self):
        """六职业共享默认查询；截图数值和非零命中修正独立检查。"""
        cases = [dict(job=j, level=lv, equipment=[]) for j in range(6) for lv in (1, 30, 60)]
        results = self.probe(cases)
        for case, report in zip(cases, results):
            number = self.native.call(0x4dabf0, [case['job'], 9])
            text = self.native.archive.read(self.native.paths[number]).decode('cp949', 'replace')
            self.assertEqual(report['weapon'], [number, int(section(text, 'sub type')[0])])
            base = [int(section(text, tag)[0]) if '['+tag+']' in text else 0
                    for tag in ['equipment physical attack', 'equipment magical attack']]
            self.assertEqual(report['attacker']['base'], base)
            self.check_attacks(report)
        self.assertEqual(results[1]['values'][:8], ['1485/1485', '865/865', '102', '82', '102', '82', '18', '15'])
        self.assertEqual(results[1]['values'][12:17], ['-3.0%', '+0.0%', '+0.0%', '0', '+1.0%'])

    def test_equipment_consumers(self):
        """真实防具、戒指的四维、恢复、抗性、强化、抗魔及回避进入各自消费者。"""
        ring, coat, dodge = self.probe([dict(level=30, equipment=[item(i,slot)])
                                       for i,slot in [(24136,18),(10016,11),(10024,11)]])
        self.assertEqual(ring['values'][15], '8')
        self.assertEqual(ring['values'][22], '12')
        self.assertEqual(ring['defender']['effective_resistance'], [-12,0,20,-20])
        self.assertEqual(coat['values'][1:6], ['905/905','102','93','102','90'])
        self.assertEqual(coat['values'][19], '87')
        self.assertEqual(dodge['values'][0], '1605/1605')
        self.assertEqual(dodge['values'][17], '+3.0%')
        self.assertEqual(dodge['defender']['resistance'][0], -12)
        self.check_attacks(ring, {18: 8})
        for report in (coat, dodge):
            self.check_attacks(report)

    def test_upgrade(self):
        """跨物防、魔防及单双攻武器，保留无视追加和绝对减伤的不同单位。"""
        cases = [dict(job=job, level=60, equipment=[item(i, slot, level)])
                 for job, i, slot in [(0,27000,9), (0,27040,9), (4,35000,9), (0,10034,11), (0,22000,17)]
                 for level in (1, 7, 12, 15, 31)]
        for case, report in zip(cases, self.probe(cases)):
            instance = case['equipment'][0]
            ignore, flat, _ = self.native.evaluate(instance, case['job'])
            key = 'attacker' if instance['slot'] == 9 else 'defender'
            self.assertEqual(report[key]['ignore'], ignore, case)
            for got, expected in zip(report['defender']['flat'], flat):
                self.assertAlmostEqual(got, expected, places=4)
            self.check_attacks(report)

    def test_defense_upgrade(self):
        """逐件核对五件防具与三件首饰的原始减伤，并验证合穿时每件只累加一次。"""
        worn = [item(number, slot, 31, durability=0 if slot >= 16 else 20)
                for slot, number in enumerate([10917, 14907, 12912, 18910, 16902, 20093, 22065, 24071], 11)]
        reports = self.probe([dict(level=60, equipment=[piece]) for piece in worn]
                             + [dict(level=60, equipment=worn)])
        for piece, report in zip(worn, reports):
            fixed, rates, _ = self.native.evaluate(piece)
            self.assertEqual(report['defender']['ignore'], fixed, piece)
            for actual, expected in zip(report['defender']['flat'], rates):
                self.assertAlmostEqual(actual, expected, places=4, msg=piece)
        for kind in (0, 1):
            for key in ('ignore', 'flat'):
                total = sum(report['defender'][key][kind] for report in reports[:-1])
                self.assertAlmostEqual(reports[-1]['defender'][key][kind], total, places=3)

    def test_amplification(self):
        """增幅增加的智力改变普通魔攻，无视攻击保持相同。未净化和破损另测。"""
        cases = [dict(level=60, equipment=[item(27040, 9, 12, opt)]) for opt in (0,1,2,3,4,128)]
        results = self.probe(cases + [dict(level=60, equipment=[item(27040,9,12,4,0)]),
                                      dict(level=60, equipment=[])])
        before = results[0]
        for case, result in zip(cases, results):
            instance = case['equipment'][0]
            _, _, amount = self.native.evaluate(instance)
            expected = list(before['values'])
            opt = instance['enhance_type']
            if opt in (1,2):
                v = int(expected[opt-1].split('/')[0])+amount
                expected[opt-1] = f'{v}/{v}'
            elif opt in (3,4):
                expected[opt-1] = str(int(expected[opt-1])+amount)
                self.assertGreater(int(result['values'][opt+3]), int(before['values'][opt+3]))
            self.assertEqual(result['values'][:6], expected[:6])
            self.assertEqual(result['attacker']['ignore'], before['attacker']['ignore'])
            self.check_attacks(result)
        # 562450 仍按穿戴槽读取损坏的原件编号，攻防与增幅按空栏回退。
        broken, empty = results[-2:]
        self.assertNotIn('item_index', empty['equipment_modifiers'][9])
        empty['equipment_modifiers'][9]['item_index'] = 27040
        self.assertEqual(broken, empty)
