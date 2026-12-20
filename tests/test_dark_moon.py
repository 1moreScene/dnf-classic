"""核对暗月降临的原始取值、动作附层、音频与多目标通知。"""
import json
from pathlib import Path
import struct
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from swordman_evidence import Archive, EXE_HASH, decode, load_pe, sha
from reference_ani import parse
from reference_npk import parse_img, decode_pixels


def run_rust(package):
    """用独立构建目录运行运行时与客户端的暗月降临回归。"""
    return subprocess.run(
        ['cargo', 'test', '--locked', '--offline', '--target-dir', 'target/ghost-verification',
         '--config', 'profile.test.package.dnf-game.opt-level=0',
         '--config', 'profile.test.package.dnf-client.opt-level=0',
         '-p', package, '--lib', 'dark_moon', '--', '--nocapture'],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding='utf8').stdout


class DarkMoon(unittest.TestCase):
    """只读取本地 Citris-60 文件，控制端和接收端由 Rust 测试驱动。"""

    def test_native(self):
        """核对 +104 各调用的动作槽、层号、地面参数、缩放常量和范围参数。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(sha(raw), EXE_HASH)
        for pc, slot, layer in [(0x79EDC5, 0x3C4C, -3), (0x79EDE8, 0x3C50, -2),
                                (0x79EE0B, 0x3C58, -1), (0x79EE2E, 0x3C54, 1),
                                (0x79EE51, 0x3C5C, 2)]:
            data = raw[offset(pc):offset(pc)+35]
            self.assertEqual(struct.unpack_from('<I', data, 2)[0], slot)
            self.assertEqual(data[17], int(layer == -3))
            self.assertEqual(struct.unpack_from('<b', data, 26)[0], layer)
            self.assertTrue(data.endswith(bytes.fromhex('ff 92 04 01 00 00')))
        self.assertTrue(raw.startswith(struct.pack('<f', 1/181), offset(0xDECF48)))
        self.assertTrue(raw.startswith(bytes.fromhex('6a 00 6a ff 6a 00 6a 01 6a 01 6a 01 53 6a 11'), offset(0x79EECD)))
        self.assertEqual(struct.unpack_from('<I', raw, offset(0xFD63D8)+6*4)[0], 1)
        # 同队、异队分别在 7867BA、7867E8 跳转到同一个图像入口。
        for jump in [0x7867BA, 0x7867E8]:
            self.assertEqual(raw[offset(jump):offset(jump)+2], bytes([0xEB, 0x7867EC-jump-2]))
        self.assertTrue(raw.startswith(bytes.fromhex('6a 00 6a ff 6a 06 6a 01'), offset(0x7867F4)))
        path = struct.unpack_from('<I', raw, offset(0x786801)+1)[0]
        self.assertTrue(raw.startswith('Common/CommonEffect/BuffIcon.img\0'.encode('utf-16le'), offset(path)))
        self.assertTrue(raw.startswith(bytes.fromhex('ff 50 10 8b c8 e8'), offset(0x78680A)))
        self.assertEqual(0x786814 + struct.unpack_from('<i', raw, offset(0x786810))[0], 0xBAC6E0)
        self.assertTrue(raw.startswith(bytes.fromhex('8b 5d 08'), offset(0xBAC6F3)))
        self.assertTrue(raw.startswith(bytes.fromhex('c2 04 00'), offset(0xBAC79C)))
        self.assertTrue(raw.startswith(bytes.fromhex('50 6a 01 56 57 ff 53 50'), offset(0x786817)))
        self.assertEqual(struct.unpack_from('<I', raw, offset(0xD2028C)+0x50)[0], 0x578F40)
        self.assertTrue(raw.startswith(bytes.fromhex('8b 45 14 85 c0 8a 55 10 89 4f 38 8b 4d 18 '
                                                   '88 57 52 89 47 54 89 4f 5c'), offset(0x57908D)))
        self.assertEqual(struct.unpack_from('<II', raw, offset(0xD2028C)+0x8C), (0x579160, 0x579400))
        for call in [0x579249, 0x5794E9]:
            self.assertEqual(call+5+struct.unpack_from('<i', raw, offset(call)+1)[0], 0xAD8030)
            self.assertTrue(raw.startswith(bytes.fromhex('8b 4b 54 89 08'), offset(call)+5))
        sound = struct.unpack_from('<I', raw, offset(0x5793D9)+1)[0]
        self.assertTrue(raw.startswith('BUFF_ICON_SET\0'.encode('utf-16le'), offset(sound)))
        tags = json.loads((ROOT / 'dnf-client/swordman-skill-audio.json').read_bytes())['tags']
        for pc, tag in [(0x79EC49, 'SM_MOON_CURTAIN'), (0x786827, 'BUFF_MOONCURTAIN')]:
            address = struct.unpack_from('<I', raw, offset(pc)+1)[0]
            self.assertTrue(raw.startswith((tag+'\0').encode('utf-16le'), offset(address)))
            self.assertIn(tag, tags)

    def test_pvf(self):
        """从原静态表、三级数据和动画表核对测试使用的角色资料。"""
        a = Archive.open(ROOT / 'dnf-client/Script.pvf')
        data = decode(a.read('skill/swordman/darktoleranceup.skl'))[1].replace('\r','')
        dungeon = data.split('[dungeon]')[1].split('[/dungeon]')[0]
        self.assertIn('[static data]\n500\n500\n', dungeon)
        level = dungeon.split('[level info]\n')[1].split('[/level info]')[0].split()
        self.assertEqual(list(map(int, level[7:10])), [10000, 9, 15])
        for suffix in ['floor', 'eff_under', 'under', 'eff_upper', 'upper']:
            ani = parse(a.read(f'character/swordman/effect/animation/mooncurtain_{suffix}.ani'))
            self.assertEqual(len(ani['frames']), 7 if suffix=='floor' else 9)
        for stage in ['start', 'end']:
            path = f'common/commoneffect/animation/buff{stage}icon'
            icon = parse(a.read(path+'.ani'))
            glow = parse(a.read(path+'glow.ani'))
            self.assertTrue(all(f['image_frame'] is None for f in icon['frames']))
            self.assertTrue(all(f['image_frame'] == 0 for f in glow['frames']))
            self.assertTrue(all(f['image_position'] == [-30, -30] for f in icon['frames'] + glow['frames']))

    def test_image(self):
        """独立核对原包重封装的 1 号图像与误用的 6 号图像像素，索引按零起算。"""
        root = ROOT / 'dnf-client'
        packs = json.loads((root / 'common-skill-resources.json').read_bytes())['packages']
        pack, img = next((p, e) for p in packs for e in p['entries']
                         if e['path'] == 'sprite/common/commoneffect/bufficon.img')
        start = img['offset']
        body = (root / pack['output']).read_bytes()[start:start+img['bytes']]
        self.assertEqual(sha(body), '8cc6ad944c2cebc8c09eff311c53da742669b1e2c1051e48849153020f4fc6c8')
        frames = parse_img(body)
        self.assertEqual(sha(decode_pixels(body, frames, 1)[1]),
                         '45bcc58d9f368026639406ea8d13abea6f502ac951be81749f44a91bcca6bf83')
        self.assertEqual(sha(decode_pixels(body, frames, 6)[1]),
                         '3ce2e034e3d059fb6fac392f292283a220e40974f6aaaaa75fb36928a9b365ee')

    def test_battle(self):
        """快捷键、指令、中断、组队两端及洛兰怪物走同一套运行时。"""
        output = run_rust('dnf-game')
        self.assertIn('dark_moon_command ... ok', output)
        self.assertIn('dark_moon_targets ... ok', output)
        self.assertIn('dark_moon_delayed_targets ... ok', output)

    def test_render(self):
        """在正式场景验证施法者与怪物的主图、光晕和消失动画。"""
        self.assertIn('dark_moon_icons ... ok', run_rust('dnf-client'))


if __name__ == '__main__':
    unittest.main()
