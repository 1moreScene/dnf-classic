"""验证 C4 的八项绘制参数、狙击准星本地判定、半透明和装填条。"""
from pathlib import Path
import json
import hashlib
import struct
import zlib
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from at_spitfire_hud import REPORT, ROOT, collect
from npk_img_probe import filename_key, read_index
from passive_lifecycle_evidence import load_sources


class AtSpitfireHud(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """重新在固定 PE32 映像执行所有测试输入。"""
        cls.report = collect()

    def test_reference(self):
        """Rust 测试使用相同的输入与原程序调用，核对文档没有漂移。"""
        self.assertEqual(self.report, json.loads(REPORT.read_bytes()))

    def test_c4(self):
        """库存零时 +6AC 仍有数字框。"""
        self.assertEqual(self.report['c4'], [[slot, 12, 654, 4521, stock, 10000, 1, 0]
                                              for slot, stock in ((0, 5), (1, 2), (3, 0))])

    def test_scope(self):
        """观察席不显示本地界面。两个半透明分支各自使用对应投影轴。"""
        peer, first, mid, late, ready, fired, end = self.report['scope']
        self.assertNotIn('gauge', peer)
        self.assertFalse(peer['mask'])
        self.assertEqual([v['bullet'][3] for v in (first, mid, late, ready)], [0, 1, 4, 5])
        self.assertEqual([v['gauge'][1] for v in (first, mid, late, ready)], [615, 395, 396, 415])
        self.assertEqual(fired['gauge'], [166, 415, 300, 600, 106])
        self.assertEqual(end['gauge'], [166, 415, 0, 600, 213])
        self.assertEqual(end['bullet'], [560, 200, 5, 5, 106])

    def test_original_hud_window(self):
        """原版技能条所在区间精确透明，触屏用物品栏上缘作为参照。"""
        root = load_sources()['client']
        key = filename_key(ROOT/'raw-exe/DNF.exe')

        def image(package, name):
            """用原版 NPK 目录回查同名 IMG，重包和原版的字节必须一致。"""
            manifest = json.loads((ROOT/f'dnf-client/{package}-resources.json').read_bytes())
            pack, entry = next((pkg, entry) for pkg in manifest['packages']
                               for entry in pkg['entries'] if entry['path'] == name)
            data = []
            for file in [root/pack['source'], ROOT/'dnf-client'/pack['output']]:
                with file.open('rb') as stream:
                    index = read_index(stream, file.stat().st_size, key)
                    item = next(it for it in index if it['path'].lower() == name)
                    stream.seek(item['offset'])
                    data.append(stream.read(item['bytes']))
            self.assertEqual(hashlib.sha256(data[0]).hexdigest(), entry['sha256'])
            self.assertEqual(data[0], data[1])
            return data[0]

        main = image('game-ui', 'sprite/interface/mainhud.img')
        bar = image('gunner-spitfire', 'sprite/character/gunner/effect/nielsniping/gauge_bar.img')
        bullet = image('gunner-spitfire', 'sprite/character/gunner/effect/nielsniping/bullet.img')
        self.assertEqual(struct.unpack_from('<2i', bar, 60), (154, 14))
        self.assertEqual(struct.unpack_from('<2i', bullet, 60), (48, 16))
        self.assertEqual(struct.unpack_from('<4i', main, 32), (16, 6, 640, 88))
        pixels = zlib.decompress(main[32 + struct.unpack_from('<I', main, 16)[0]:])
        self.assertEqual(len(pixels), 640 * 88 * 4)
        x, y = self.report['scope'][4]['gauge'][:2]
        for row in range(y - 392, y - 392 + 14):
            first = (row * 640 + x) * 4
            self.assertFalse(any(pixels[first + 3:first + 4 * 308:4]))

    def test_clip_and_bullets(self):
        """裁剪宽度由原样本取整，锚点和镜像参数沿用 BCBD10。"""
        for sample, width, spent in zip(self.report['widgets'], [0, 149, 299], [0, 1, 5]):
            self.assertEqual(sample['frames'], [[166, 415, i, 213, 154, 1] for i in range(2)])
            self.assertEqual(sample['width'], width)
            self.assertEqual(sample['tiles'], list(range(171, 172 + width, 4)))
            self.assertEqual(sample['bullets'], [[560, 200 + i * 20, 2 if i < spent else 0]
                                                 for i in range(5)])


if __name__ == '__main__':
    unittest.main()
