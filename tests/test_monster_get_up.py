"""原版起身、落地、属性选表、资源和 NUDP 双席回放。"""
import json
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from monster_getup_evidence import collect, source
from reference_ani import parse
from reference_pvf import Archive
from test_combat_resources import contents
from verify_client_resources import DUNGEON_IMAGES


class MonsterGetUp(unittest.TestCase):
    """分开检查原指令、模板身份、地图摆放和实际战斗消费者。"""

    def test_original(self):
        """每个登记恰好对应一个 +5F4，另查派生状态、落地和表键。"""
        result = collect()
        self.assertEqual(result, json.loads((ROOT / 'docs/pvf-script/evidence/monster-get-up.json').read_bytes()))
        self.assertEqual(source(result), (ROOT / 'crates/game/src/dungeon/battle/get_up/factory.rs').read_text())
        ids = sum(result['callbacks'].values(), [])
        self.assertEqual((len(ids), len(set(ids)), len(result['callbacks'])), (656, 656, 13))
        self.assertEqual(len(result['callbacks']['500A60']), 619)
        self.assertEqual(len(result['original']), 112)
        self.assertEqual(len(result['base_tables']), 8)
        cases = result['transitions']
        self.assertEqual([len(r['events']) for r in cases if r['entry'] == '843800'], [3, 2])
        remote, = [r for r in cases if r.get('controls') is False]
        self.assertEqual(remote['events'], [['shake', 3, 100], ['notify', 8, 0], ['notify', 9, 400]])

    def test_catalog(self):
        """全任务和四种队伍人数使用同一只投掷哥布林的两种出场身份。"""
        raw = subprocess.check_output(['cargo', 'run', '--offline', '--locked', '-q', '-p', 'dnf-game',
                                       '--example', 'dungeon_catalog', '--', 'dnf-client/Script.pvf',
                                       '--battle', '--all-quests'], cwd=ROOT)
        report = json.loads(raw)
        self.assertEqual(report['errors'], {})
        self.assertEqual(report['rooms'], 974)
        for key, dungeon, role in [('14', 1, 3), ('101', 2, 0)]:
            owner, groups = report['spawns'][key]
            self.assertEqual(owner, dungeon)
            self.assertEqual(len(groups), 4)
            for group in groups:
                self.assertIn((2, 2, role), [(line, index, kind) for line, index, _, kind in group])

    def test_resources(self):
        """从原 ANI 反查地下城挂载的 IMG，并检查 HUNT_JUMP 的实际 NPK 条目。"""
        data = ROOT / 'dnf-client'
        pvf = Archive.open(data / 'Script.pvf')
        required = set()
        for name in ('monster/hunter/alexani/jumpattack', 'monster/hunter/masterani/jumpattack',
                     'passiveobject/monster/hunter/ani/bombsub', 'passiveobject/monster/goblin/animation/flybombsub',
                     'passiveobject/common/animation/earthquake', 'passiveobject/common/animation/earthquakering',
                     'passiveobject/throwitem/animation/flybombflash', 'passiveobject/monster/goblin/animation/flybombflash',
                     'common/commoneffect/animation/blast1', 'common/commoneffect/animation/blast2'):
            for image in parse(pvf.read(name + '.ani'), image_table_only=True)['image_paths']:
                required.add('sprite/' + image['text'].lower().replace('\\', '/'))
        for group in DUNGEON_IMAGES:
            manifest = json.loads((data / (group + '-resources.json')).read_bytes())
            for pkg in manifest.get('packages', []):
                required.difference_update(e['path'].lower() for e in pkg['entries'])
        self.assertFalse(required)
        manifest = json.loads((data / 'monster-hit-audio.json').read_bytes())
        self.assertIn('HUNT_JUMP', manifest['tags'])
        wav = 'sounds/mon/act2/hunt_jump.wav'
        package, = [p for p in manifest['packages'] if wav in p['entries']]
        self.assertIn(wav, contents(data / package['path']))

    def test_battle(self):
        """覆盖自然倒地恢复、回调边界、被击中断、命中框、回收与两端回放。"""
        for crate, tests in [('dnf-protocol', ['monster_message_words']),
                             ('dnf-game', ['get_up', 'breakable_war_rooms', 'native_hp', 'vilmark_',
                                           'champion_combat_resurrection_peer', 'monster_salvo_bomb_sub'])]:
            subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', crate, '--lib', '--', *tests],
                           cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
