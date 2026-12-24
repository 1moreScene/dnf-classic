"""核对 Citris60 原图、命中回调与客户端实际接收。"""
from pathlib import Path
import hashlib
import json
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from naias_evidence import collect
from reference_underfoot_contact import contact_trace, skull_trace
from reference_ani import parse
from reference_pvf import Archive
from version_manifest import load_sources


class MonsterContact(unittest.TestCase):
    """分开验证原程序分支、脚本和生产战斗绘制。"""

    def test_naias_original(self):
        """重跑施法和反击指令，防止把登记分布误读为行为占比。"""
        report = collect()
        self.assertEqual(json.loads(json.dumps(report)),
                         json.loads((ROOT / 'docs/pvf-script/evidence/naias.json').read_text()))
        self.assertEqual((len(report['execution']['casts']), len(report['execution']['hits'])), (72, 64))
        self.assertEqual(len(report['resident_derived']), 15)
        self.assertEqual(report['distribution'], {'AI/ACT': 270, 'attack motion': 377, 'other': 9})
        audio = json.loads((ROOT/'dnf-client/naias-audio.json').read_text())
        self.assertLessEqual(set(report['sounds']), set(audio['tags']))
        for pack in audio['packages']:
            self.assertEqual(hashlib.sha256((ROOT/'dnf-client'/pack['path']).read_bytes()).hexdigest(),pack['sha256'])
            self.assertEqual(hashlib.sha256((load_sources()['client']/pack['source']).read_bytes()).hexdigest(),
                             pack['source_sha256'])

    def test_underfoot_original(self):
        """同横坐标保留中性方向，接触允许 STUCK，空中与状态九不能再次附着。"""
        piles, spiders = contact_trace()
        self.assertEqual((len(piles),len(spiders)),(36,128))
        for control, x, n, remaining, events in piles:
            direction = {250:1,300:4,350:0}[x]
            expected = [['create',direction]] if n <= 5 else [['end']]
            if n == 5:
                expected.append(['remove'])
            self.assertEqual(events, expected if control else [])
            self.assertEqual(remaining,max(5-n,0) if control else 5)
        for control, char, z, grab, state, current, stuck, events in spiders:
            eligible = control and char and not z and grab and state != 9 and current != 17
            self.assertEqual(events,[['append',273],['append',37],['request',17]] if eligible else [])
        self.assertEqual(skull_trace(),[[318,204,1,300,300,s,s,600] for s in (139,97,67)]+['break'])
        a = Archive.open(ROOT/'dnf-client/Script.pvf')
        for file, expected in [('stay',True),('approach',False)]:
            frames = parse(a.read(f'monster/spider/youngspiderani/{file}.ani'))['frames']
            for frame in frames:
                self.assertEqual(any(b['tag']=='[ATTACK BOX]' for b in frame['boxes']),expected)

    def test_runtime(self):
        """覆盖原 MAP、接触、两端回放和实际渲染器。"""
        for package, selectors in [('dnf-game',['noirpera_naias','underfoot_young_spider','underfoot_skeleton_pile','monster_attack_sync','monster_salvo_lotus_grab']),
                                   ('dnf-client',['noirpera_naias','underfoot_skeleton_pile_contact','underfoot_young_spider_canvas'])]:
            subprocess.run(['cargo','test','--locked','--offline','-p',package,'--lib','--',*selectors],
                           cwd=ROOT,check=True)


if __name__ == '__main__':
    unittest.main()
