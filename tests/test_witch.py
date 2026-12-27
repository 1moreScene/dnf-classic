"""只用本地原版和当前 Rust 工作树验证魔道学者。"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
import witch_evidence as evidence
import witch_resources as resources
from npk_img_probe import filename_key, read_index
from version_manifest import load_sources


def inventory(path, key, expected):
    """独立读取原目录及实际增量包，校验整包摘要并返回逐条正文。"""
    data = path.read_bytes()
    assert hashlib.sha256(data).hexdigest() == expected, path
    with path.open('rb') as stream:
        rows = read_index(stream, len(data), key)
    return {row['path'].lower().replace('\\', '/'):
            hashlib.sha256(data[row['offset']:row['offset']+row['bytes']]).hexdigest() for row in rows}


def cargo(package, target, *filters):
    """沿用已有构建环境，独立验证默认限制到两路编译和单线程用例。"""
    env = os.environ.copy()
    env.setdefault('CARGO_BUILD_JOBS', '2')
    env.setdefault('CARGO_TARGET_DIR', str(ROOT/'target/witch'))
    env.setdefault('CARGO_PROFILE_TEST_DEBUG', '0')
    env.setdefault('DNF_ENHANCED_RENDER_DIR', str(ROOT/'artifacts/witch/mami'))
    result = subprocess.run(['cargo', 'test', '--locked', '--offline',
                    '--config','profile.test.package.dnf-game.opt-level=0',
                    '-p', package, *target, '--',
                    *filters, '--test-threads=1'], cwd=ROOT, env=env,
                    stdout=subprocess.PIPE, encoding='utf8', errors='replace')
    print(result.stdout, end='', flush=True)
    result.check_returncode()
    if 'running 0 tests' in result.stdout or 'test result: ok.' not in result.stdout:
        raise AssertionError(f'{package} 未执行匹配的 Rust 测试 {filters}')


class WitchTests(unittest.TestCase):
    """按原指令、资源正文、运行时和客户端分别给出结果。"""

    def test_sources(self):
        """核实职业表、实际等级列、通知正文和原指令读取长度。"""
        data = evidence.build()
        self.assertEqual(data, json.loads(evidence.OUT.read_bytes()))
        self.assertEqual(set(map(int,data['skills'])), {*range(85,107),109,110})
        self.assertEqual(data['awakening'], [110,1])
        self.assertEqual(len(data['costs']), 140)
        self.assertEqual(len(data['experiment']), 162)
        self.assertEqual([r['read'] for r in data['missile']], [5,7,7,7])
        self.assertEqual([r['axes'] for r in data['frost_spin']],
                         [[120,80,80],[279,41,179],[279,119,179],[120,80,80]])
        self.assertEqual([r['left'] for r in data['frost_spin']], [0,1,0,1])
        recoil = data['recoil']
        self.assertEqual([r.get('args') for r in recoil], [None,None,[1,0,1,600,400],[0,0,1,600,400]])
        self.assertTrue(all(r['point']==[350,230,0] and r['state']==[4,3,0,0] for r in recoil[2:]))
        fall = data['gravity_landing']
        self.assertTrue(all(r['removed'] for r in fall))
        self.assertEqual([r.get('control') for r in fall],[None,None,0x1110016,0x1110016])
        self.assertEqual([r.get('packet') for r in fall],[None,None,None,[0x111000b,23049,2827,470,230,0,4]])
        self.assertEqual(fall[-1]['data'],'021600110121001101')
        for row in data['experiment']:
            _, stock, _, _, _, grade, draws, _, remainder = row
            self.assertEqual(draws, 1 + int(grade > 0))
            self.assertEqual(remainder, 0 if stock else 255)

    def test_packages(self):
        """核对所有实际输出条目和声音，额外声明缺失的原声音只按原标签登记。"""
        root = ROOT/'dnf-client'
        client = load_sources()['client']
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        report = resources.collect(resources.Archive.open(root/'Script.pvf'))
        self.assertFalse(report['missing'])
        self.assertFalse(report['rejected_animations'])
        self.assertFalse(set(report['images']) - resources.mounted_images(root,''))
        missing = set(report['sound_tags'])
        for path in root.glob('*-audio.json'):
            missing.difference_update(json.loads(path.read_bytes()).get('tags',{}))
        for name in ('witch-resources.json','witch-audio.json'):
            manifest = json.loads((root/name).read_bytes())
            if name.endswith('audio.json'):
                self.assertEqual(missing,set(manifest.get('missing_roots',[])))
            for pack in manifest['packages']:
                src = inventory(client/pack['source'],key,pack['source_sha256'])
                out = inventory(root/pack.get('output',pack.get('path')),key,pack['sha256'])
                names = [e if isinstance(e,str) else e['path'] for e in pack['entries']]
                self.assertEqual({n:src[n] for n in names},out)

    def test_game(self):
        """实际角色技能、双席位、原 APC、魔法书及公共施法回归。"""
        cargo('dnf-game',['--lib'],'::witch','gunner_ordnance_rx78','mage_book','mage_missile','noirpera_mage',
              'mage_elemental_charge_keys','mage_elemental_projectiles_peer','mage_melee_charge_inputs',
              'mage_equipment_levels','mage_powder','mage_magic::','noirpera_enhanced',
              'noirpera_apc_firewitch_objects','mage_summon_doll_player_peer',
              'spirit_wave_saya_battle','ghost_revision_tombstone')

    def test_client(self):
        """使用正式房间、混音器及 Canvas::desktop 双向比较局部重绘。"""
        cargo('dnf-client',['--lib'],'::witch','noirpera_enhanced_actual_peer_canvas')


if __name__ == '__main__':
    unittest.main()
