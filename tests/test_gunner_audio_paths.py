"""原枪手 +118 事件，逐层验证 XML 精确登记、NPK 文件查找和播放结果。"""
import hashlib
import io
import json
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory

from reference_gunner_audio_exe import OriginalSound
from test_nen_audio import EXE, PACKED, filename_key, load_sources, normalized, read_index, scan
from audio_resources import build

WEAPON = 'sounds/char/gunner/weapon/'
CHARGE = WEAPON + 'diffugun_charge.wav'
EXPLOSION = WEAPON + 'diffugun_ex.wav'
NEAR = WEAPON + 'diffuguna_ex.wav'
POWER = 'sounds/effect/power_up.wav'
LOOKUP = ['4A5F60', 'BEA100', 'BEA420']
FILE = LOOKUP + ['BEA000', 'BEBE50', 'BEAD70', 'BEB050', 'B82A20', 'B82210', 'B83190']


class GunnerAudioPaths(unittest.TestCase):
    """将完整目录检查与原 PE32 的单项查询组合，区分失败所在层次。"""

    @classmethod
    def setUpClass(cls):
        """核对同版 XML 和所有原包，避免漏掉其他目录、不同大小写或散装文件。"""
        cls.client = load_sources()['client']
        cls.key = filename_key(EXE)
        cls.xml = (cls.client / 'audio.xml').read_bytes()
        cls.files = list(cls.client.rglob('*'))
        cls.names = {Path(x).name for x in (CHARGE, EXPLOSION, NEAR, POWER)}
        cls.index = scan(cls.client, (p for p in cls.files if p.suffix.lower() == '.npk'),
                         cls.key, cls.names)

    def original(self, label, xml_name, indexed_name):
        """装载真实 XML 行和扫描出的同版索引项，原函数自行计算路径并比较。"""
        machine = OriginalSound()
        line, = [s for s in self.xml.splitlines() if b'ID="' + label.encode() + b'"' in s]
        self.assertEqual(machine.register(line), (label, xml_name.replace('/', '\\')))
        record, = self.index['same_basename'][Path(indexed_name).name]
        self.assertEqual(record['path'], indexed_name)
        package = self.client / record['package']
        total = package.stat().st_size
        with package.open('rb') as stream:
            entry, = [e for e in read_index(stream, total, self.key) if normalized(e['path']) == indexed_name]
        machine.mount(indexed_name, record['package'], entry['offset'], entry['bytes'], total)
        return machine

    def test_power_up(self):
        """施放者和目标的原始参数都不带空格，ID 未命中时连 WAV 目录都不访问。"""
        self.assertNotIn(b'ID="POWER_UP"', self.xml)
        for start, end, table, indirect in [(0x7288BE, 0x7288D3, 0xDF2844, False),
                                            (0x5B3F04, 0x5B3F1A, 0xDF41B4, True)]:
            with self.subTest(site=hex(start)):
                machine = self.original('POWER_UP ', POWER, POWER)
                self.assertEqual(machine.trigger(start, end, table, indirect=indirect),
                                 dict(key='POWER_UP', path=LOOKUP, result=0))

    def test_explosion_and_charge(self):
        """近似名称无法打开，空样本被回收。同对象的蓄能声按原偏移和长度申请播放。"""
        machine = self.original('DIFFUSION_GUN_EX', EXPLOSION, NEAR)
        self.assertEqual(machine.trigger(0x67B03C, 0x67B051, 0xD603CC),
                         dict(key='DIFFUSION_GUN_EX', file=EXPLOSION, path=FILE + ['BE81B0'], result=4))
        machine = self.original('DIFFUSION_GUN_CHARGE', CHARGE, CHARGE)
        self.assertEqual(machine.trigger(0x67C111, 0x67C126, 0xD603CC),
                         dict(key='DIFFUSION_GUN_CHARGE', file=CHARGE,
                              path=FILE + ['B83090', 'CA2F3C', 'BE8A90'], result=0))

    def test_sources_and_manifests(self):
        """完整扫描缺件并核对已发布的两组清单和可播放的蓄能声正文。"""
        self.assertEqual(self.xml, (PACKED / 'audio.xml').read_bytes())
        self.assertEqual(hashlib.sha256(self.xml).hexdigest(),
                         'bbdb4aa8f37593ed597f2752840f2a298dcbb0309852abec98fc2f08b2e202fb')
        self.assertEqual((self.index['archives'], self.index['entries']), (749, 99382))
        sounds = self.index['audio_archives']
        self.assertEqual((len(sounds), sum(p['entries'] for p in sounds)), (46, 5634))
        self.assertFalse([p for p in self.files if p.name.lower() in self.names])
        self.assertEqual(self.index['same_basename'][Path(EXPLOSION).name], [])
        launcher = json.loads((PACKED / 'gunner-launcher-audio.json').read_bytes())
        mechanic = json.loads((PACKED / 'gunner-mechanic-audio.json').read_bytes())
        for data, key in [(mechanic, 'POWER_UP'), (launcher, 'DIFFUSION_GUN_EX')]:
            self.assertEqual(data['missing_roots'], [key])
            self.assertNotIn(key, data['tags'])
            self.assertFalse(data['sample_overrides'])
        self.assertIn('DIFFUSION_GUN_CHARGE', launcher['tags'])
        copy = scan(PACKED, (PACKED / p['path'] for p in launcher['packages']), self.key, self.names)
        src, = self.index['same_basename'][Path(CHARGE).name]
        dst, = copy['same_basename'][Path(CHARGE).name]
        self.assertEqual((src['sha256'], src['path']), (dst['sha256'], dst['path']))

    def test_diagnostics(self):
        """同一轮打包区分 XML 未登记和原样本缺失，正例照常写入临时增量包。"""
        with TemporaryDirectory() as directory, redirect_stdout(io.StringIO()) as output:
            root = Path(directory)
            (root / 'audio-resources.json').write_bytes((PACKED / 'audio-resources.json').read_bytes())
            result = build(self.client, root, False, breakable_group='test',
                           breakables={'POWER_UP', 'DIFFUSION_GUN_EX', 'DIFFUSION_GUN_CHARGE'})
            self.assertEqual(result['missing_roots'], ['DIFFUSION_GUN_EX', 'POWER_UP'])
            self.assertEqual(result['tags'], ['DIFFUSION_GUN_CHARGE'])
            self.assertFalse(result['sample_overrides'])
            package, = result['packages']
            self.assertEqual(package['entries'], [CHARGE])
            self.assertIn("原始 audio.xml 未登记的 ID ['POWER_UP']", output.getvalue())
            self.assertIn("原包缺少所声明的样本 'DIFFUSION_GUN_EX' " + EXPLOSION.replace('/', '\\'),
                          output.getvalue())


if __name__ == '__main__':
    unittest.main()
