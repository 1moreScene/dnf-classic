"""独立核对装备条件、光环、OBJ、召唤和资源正文，使用无窗口的运行时探针。"""
import io
import json
import subprocess
import sys
import unittest
from hashlib import sha256
from pathlib import Path

from reference_npk import filename_key, read_index, parse_img
from reference_pvf import Archive
from version_manifest import load_sources

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / 'dnf-client'


def draw(seed):
    """按原 93F9D0 和 92B830 独立推进三次，不引用游戏随机数代码。"""
    state = (seed + 0x14A6C9A * 10) & 0xffffffff
    value = 0
    for width in (11, 10, 10):
        state = (state * 0x41C64E6D + 0x3039) & 0xffffffff
        value = (value << width) | ((state >> 16) & ((1 << width) - 1))
    return value % 10000


class SharedPackages(unittest.TestCase):
    """对照实际 NPK 目录，检查两个功能共用的素材在同一进程内只有一个来源。"""

    def test_mounted_entries(self):
        """逐包解码条目名，避免只在独立探针中装载部分清单时漏掉冲突。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        owners = {}
        groups = ('dungeon-maps', 'dungeon-monsters', 'dungeon-deaths', 'dungeon-summons',
                  'equipment-effect', 'equipment-warning', 'equipment-buff', 'equipment-object',
                  'passive-special', 'equipment-apc')
        manifests = [f'{group}-resources.json' for group in groups]
        for name in manifests + ['channel-audio.json', 'emblem-window-audio.json']:
            for package in json.loads((DEST / name).read_bytes())['packages']:
                path = DEST / (package.get('output') or package['path'])
                with path.open('rb') as stream:
                    for entry in read_index(stream, path.stat().st_size, key):
                        item = entry['path'].lower()
                        self.assertNotIn(item, owners, (item, owners.get(item), name))
                        owners[item] = name
        self.assertEqual(owners['sprite/monster/goblin/event/goblin.img'], 'dungeon-monsters-resources.json')
        self.assertEqual(owners['sprite/monster/common/monsterdieflash.img'], 'dungeon-deaths-resources.json')
        self.assertEqual(owners['sprite/common/commoneffect/firelight.img'], 'dungeon-maps-resources.json')
        self.assertEqual(owners['sounds/ui/click1.wav'], 'channel-audio.json')
        self.assertEqual(owners['sounds/ui/navata_emblem_move.wav'], 'emblem-window-audio.json')


class EquipmentEffects(unittest.TestCase):
    """实际注册装备与独立脚本清点相互核对。"""

    @classmethod
    def setUpClass(cls):
        """构建当前工作区并运行装备事件。"""
        cls.report = json.loads(subprocess.check_output([
            'cargo', 'run', '--offline', '--locked', '-p', 'dnf-client',
            '--example', 'equipment_effect_probe'], cwd=ROOT))

    def test_registry(self):
        """每个作用域的 if 与 then 必须成对，常驻名称表的原始无效拼写不应用。"""
        subprocess.run([sys.executable, '-X', 'utf8', 'tools/equipment_effect_evidence.py', '--check'],
                       cwd=ROOT, check=True)
        evidence = json.loads((ROOT/'docs/pvf-script/evidence/equipment-effects-exe.json').read_bytes())
        for tag in ('[if]', '[then]'):
            self.assertEqual(self.report['counts'], [evidence['counts'][scope + ' ' + tag]
                             for scope in ('root', '[set ability]', '[piece set ability]')])
        self.assertEqual(self.report['counts'], [1132, 93, 80])
        self.assertEqual(self.report['permanent'], 52)
        self.assertEqual(self.report['invalid'], [35336])
        self.assertEqual(self.report['temporary'], 7)

    def test_aura(self):
        """35032 进入、离场、重入、卸下，10914 纵轴换算、边界、去重及到期。"""
        self.assertEqual(self.report['distribution'], [[15, 15, 0], [15, 0, 0], [15, 0, 0],
                                                        [15, 15, 0], [0, 0, 0]])
        self.assertEqual(self.report['applied'], [20, 20, 0, 20, 0, 20, 0])

    def test_refresh_limits(self):
        """替换裸属性的瞬间也不能向角色暴露过低的 HP、MP 上限。"""
        trace = self.report['refreshed']
        hp, mp = trace[0]
        self.assertEqual(trace[1:], [[hp+50, mp+20], [hp+50, mp+20], [hp+60, mp+30],
                                    [hp+60, mp+30], [hp+10, mp+10]])

    def test_event(self):
        """消息只带来源、序号和事件参数，抽取成功才消费，耗尽后下轮重试。"""
        r = self.report
        self.assertEqual((r['kind'], r['opcode'], r['event']), (2, 0x2d, 0))
        self.assertEqual(r['args'], [0, 218, 2, 1, 3, 0])
        self.assertEqual(r['seed'], next(s for s in range(10000) if draw(s) < 500))
        self.assertEqual(r['draw'], draw(r['seed']))
        self.assertEqual(r['ticks'], [[0, 1], [1, 0], [0, 0], [0, 0], [0, 1], [1, 0]])

    def test_objects(self):
        """逐项推进到真实子对象、召唤阵待机和到期，48076 的束缚来自 ATK，普通 OBJ 没有额外的 AI 目标。"""
        r = self.report
        self.assertEqual((r['registered'], r['created'], r['summons']), (48, 48, 25))
        self.assertEqual(r['failures'], {})
        self.assertEqual(r['missing_effects'], {
            '48073': ['passiveobject/common/animation/gorecross2.ani']})
        self.assertEqual(r['hit'], [50, 60, 3000])
        self.assertEqual(r['missing'], [])

    def test_buffs(self):
        """同队透明度下限、攻击动作解除、重新站立以及独立保护位到期。"""
        self.assertEqual(self.report['visibility'], [
            [255, 255, True, True], [128, 127, True, False], [128, 0, True, False],
            [100, 100, True, True], [255, 255, False, True], [None, None, False, True]])

    def test_assets(self):
        """重读原包和新包的目录和正文，逐 IMG 比较并验证脚本摘要。"""
        client = load_sources()['client']
        archive = Archive.open(DEST/'Script.pvf')
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        for group in ('effect', 'warning', 'buff', 'object', 'apc'):
            manifest = json.loads((DEST/f'equipment-{group}-resources.json').read_bytes())
            names = set()
            for package in manifest['packages']:
                old = (client/package['source']).read_bytes()
                new = (DEST/package['output']).read_bytes()
                self.assertEqual(sha256(old).hexdigest(), package['source_sha256'])
                self.assertEqual(sha256(new).hexdigest(), package['sha256'])
                original = {v['path'].lower(): v for v in read_index(io.BytesIO(old), len(old), key)}
                for entry in read_index(io.BytesIO(new), len(new), key):
                    name = entry['path'].lower()
                    src = original[name]
                    data = new[entry['offset']:entry['offset'] + entry['bytes']]
                    self.assertEqual(data, old[src['offset']:src['offset'] + src['bytes']])
                    parse_img(data)
                    names.add(name)
            self.assertEqual(names, set(manifest['image_candidates']))
            for path, digest in manifest['scripts'].items():
                self.assertEqual(sha256(archive.read(path)).hexdigest(), digest)


if __name__ == '__main__':
    unittest.main()
