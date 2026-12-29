"""直接核验 Citris-60 的激光炮、蓄电、强制和 X-1，执行原 x86 分支与 PTL 尺寸消费者。"""
from pathlib import Path
import hashlib
import json
import os
import re
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
from reference_ani import parse


ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path(os.environ.get('CITRIS60', Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60'))


def section(text, tag):
    """保留 SKL 与 OBJ 的原列序。"""
    return text.split(f'[{tag}]', 1)[1].split(f'[/{tag}]', 1)[0].split()


def listed(a, lst, index):
    """从 LST 的编号解析相对路径。"""
    rows = a.read(lst).decode('cp949').lower().split()
    return lst.split('/')[0] + '/' + dict(zip(rows[::2], rows[1::2]))[str(index)].strip('`')


class LauncherLaser(unittest.TestCase):
    """脚本来源、分派和原始运算边界。"""

    @classmethod
    def setUpClass(cls):
        """加载项目所用脚本及核对过 SHA256 的本地原指令。"""
        cls.a = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.m = OriginalGameWindows()

    def run_code(self, start, end, arg):
        """从函数内部执行到下一个真实消费者，避免启动客户端和访问外设。"""
        m = self.m
        for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100),
                           (UC_X86_REG_ESI, m.manager), (UC_X86_REG_EDI, arg)]:
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=200)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_dispatch(self):
        """70F415 按技能选取读取列的分支，两件物体具有独立的更新、状态和接收入口。"""
        m = self.m
        i = m.cpu.mem_read(0x71A36C + 39 - 12, 1)[0]
        self.assertEqual(m.read(0x71A354 + 4 * i), 0x70F441)
        self.assertEqual(m.read(0xD60B14 + 0x194), 0x67A280)
        for offset, function in [(0x194, 0x666F00), (0x238, 0x666100), (0x268, 0x666C00),
                                 (0x2B0, 0x667C20), (0x374, 0x665FB0), (0x14, 0x667640)]:
            self.assertEqual(m.read(0xD7D114 + offset), function)

    def test_laser(self):
        """执行 67A33E 的满蓄分支、67A438 的平铺整数除法和 67AA59 的单精度增幅。"""
        m = self.m
        for limit, elapsed, full in [(0, 0, False), (800, 799, False), (800, 800, True), (137, 179, True)]:
            m.write(m.manager + 0x880, limit, elapsed)
            self.run_code(0x67A33E, 0x67A35C if full else 0x67A3D7, 0)
            if limit:
                m.cpu.reg_write(UC_X86_REG_EAX, 61)
                self.run_code(0x67AA59, 0x67AA99, m.manager + 0x1000)
                value, = struct.unpack('<f', m.cpu.mem_read(m.stack - 0x1c, 4))
                self.assertAlmostEqual(value, 0.61 * elapsed / limit, places=6)
        for width in (210, 302, 599, 720, 900, 1100, 1234):
            self.run_code(0x67A438, 0x67A452, width)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), (width - 100) // 100)

    def test_extruder(self):
        """667640 分段缩放，保持原始 x87 运算、索引和边界。"""
        m = self.m
        m.write(m.manager + 0x884, 1000)
        m.cpu.mem_write(m.manager + 0x888, struct.pack('<ff', 0.7, 1.1))
        m.cpu.mem_write(m.manager + 0x8d8, struct.pack('<f', 1.17))
        for start, end, cases in [
                (0x667694, 0x66770b, [(0, 0.3), (25, 0.5), (50, 0.72 * 1.05), (500, 0.9 * 0.95)]),
                (0x66773b, 0x667787, [(1000, 1.2), (1100, 1.2), (1101, 0.99), (1150, 1.1)]),
                (0x6677c0, 0x6677fa, [(0, 1.17), (49, 1.17), (50, 1.17 * 0.9), (100, 1.17)]),
                (0x66784c, 0x6678b3, [(0, 1.17), (330, 1.17 * 0.3), (420, 1.17 * 0.3 * 1.1), (460, 1.17 * 0.3 * 0.9), (480, 1.17 * 0.3)])]:
            for elapsed, expected in cases:
                self.run_code(start, end, elapsed)
                value, = struct.unpack('<f', m.cpu.mem_read(m.stack - 0x10, 4))
                self.assertAlmostEqual(value, expected, places=6, msg=(hex(start), elapsed))

    def test_extruder_control_and_follow(self):
        """667AE5 查询受体的 +16C。667BD0 的消息和 5D48CF 的偏移比较都在原 CPU 上核对。"""
        m = self.m
        node, target, vtable, owner = (m.manager + n for n in [0x2000, 0x2200, 0x2300, 0x2500])
        # 只提供测试对象的控制者读取接口，保留 4A8E70 的原空值与所有权检查。
        m.cpu.mem_write(owner, b'\x8b\x41\x04\xc3')
        m.write(vtable + 0x16C, owner)
        m.write(node + 8, target)
        for local, actual, entered in [(11, 22, False), (11, 11, True), (0, 0, False)]:
            m.write(0x10DC134, local)
            m.write(target, vtable, actual)
            m.cpu.reg_write(UC_X86_REG_EBX, node)
            self.run_code(0x667AE0, 0x667AF2 if entered else 0x667BF4, 0)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), target)
        self.run_code(0x667BD0, 0x667BDA, target)
        top = m.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual([m.read(top + i * 4) for i in range(5)],
                         [m.manager, target, m.stack - 0x50, 1, 0])
        # 5D48CF 按来源到可达位置的间距收拢。相等时仍保留原相对位置。
        for pos, reached, before, update in [(430, 400, 40, True), (370, 400, -30, False),
                                             (400, 400, -1, True), (400, 421, 11, False)]:
            m.write(m.stack - 8, reached, node)
            m.write(node, before)
            m.cpu.reg_write(UC_X86_REG_EAX, pos)
            self.run_code(0x5D48CF, 0x5D48E7 if update else 0x5D491E, 0)

    def test_recoil(self):
        """71DB75 的 +E8 直接使用 4A69C0；停止区间包括单精度积分后的小数余量和两个端点。"""
        m = self.m
        self.assertEqual(m.read(0xDF2844 + 0xE8), 0x4A69C0)
        self.assertEqual(struct.unpack('<ff', m.cpu.mem_read(0xD23814, 8)), (-5., 5.))
        motion, vtable, velocity = (m.manager + n for n in [0x3000, 0x3200, 0x3300])
        # 水平速度仅从测试轴读取。cmp 与返回方向都由原函数决定。
        m.write(m.manager + 0xC8, motion)
        m.write(motion, motion + 8)
        m.write(motion + 8, vtable)
        m.write(vtable + 8, velocity)
        m.cpu.mem_write(velocity, b'\xd9\x41\x04\xc2\x04\x00')
        for v, direction in [(-6., 0), (-5., 4), (-1e-7, 4), (0., 4), (5., 4), (6., 1)]:
            m.cpu.mem_write(motion + 12, struct.pack('<f', v))
            self.assertEqual(m.call(0x4A69C0, m.manager), direction)

    def test_effect_images(self):
        """核对 39、71 共用的鬼斩和怪物图集，逐份验证已装入 NPK 的 IMG 原始内容。"""
        root = ROOT / 'dnf-client'
        wanted = set()
        for row in json.loads((root / 'gunner-launcher-resources.json').read_text())['scripts']:
            path = row['path']
            if not path.endswith('.ani') or not any(name in path for name in ('laserrifle', 'extruder')):
                continue
            for texture in parse(self.a.read(path))['image_paths']:
                name = texture['text'].lower().replace(chr(92), '/')
                if name and '%' not in name:
                    wanted.add(name if name.startswith('sprite/') else 'sprite/' + name)
        self.assertTrue(wanted)
        for label in ('gunner-launcher', 'dungeon-monster-objects', 'ghost'):
            manifest = json.loads((root / f'{label}-resources.json').read_text())
            for pack in manifest['packages']:
                seen = [image for image in pack['entries'] if image['path'] in wanted]
                if not seen:
                    continue
                with (root / pack['output']).open('rb') as f:
                    for image in seen:
                        f.seek(image['offset'])
                        data = f.read(image['bytes'])
                        self.assertEqual(hashlib.sha256(data).hexdigest(), image['sha256'], image['path'])
                        wanted.remove(image['path'])
        self.assertFalse(wanted)

    def test_source(self):
        """核对同版 SKL 两种模式、空主体 OBJ、ETC 原顺序、ATK、PTL、CHR 与 ANI。"""
        if not (SOURCE / 'Script.pvf').exists():
            self.skipTest('请设置 CITRIS60 指向原版 Citris-60')
        original = Archive.open(SOURCE / 'Script.pvf')
        paths = {'data/skill/gunner.sd', 'character/gunner/gunner.chr'}
        for i, cap in [(39, 20), (41, 1), (71, 20), (89, 1)]:
            path = listed(self.a, 'skill/gunnerskill.lst', i)
            paths.add(path)
            text = self.a.read(path).decode('cp949').lower()
            self.assertEqual(int(text.split('[growtype maximum level]')[1].split()[2]), cap)
            self.assertEqual(section(text, 'skill fitness growtype'), ['2'])
            if i in (39, 71):
                for mode in ['dungeon', 'pvp']:
                    data = section(text.split(f'[{mode}]')[1], 'level info')
                    self.assertEqual((data[0], (len(data) - 1) % 2), ('2', 0))
        for index, count, piercing in [(22017, 12, '5000'), (22237, 19, '1000')]:
            path = listed(self.a, 'passiveobject/passiveobject.lst', index)
            paths.add(path)
            obj = self.a.read(path).decode('cp949').lower()
            self.assertEqual(len(section(obj, 'etc motion')), count)
            self.assertEqual(obj.split('[piercing power]')[1].split()[0], piercing)
            self.assertEqual(obj.split('[basic motion]')[1].split()[0], '``')
            for rel in re.findall(r'`([^`]+\.(?:atk|ani))`', obj):
                paths.add(path.rsplit('/', 1)[0] + '/' + rel)
        motions = section(self.a.read('character/gunner/gunner.chr').decode('cp949').lower(), 'etc motion')
        paths.update('character/gunner/' + motions[i].strip('`') for i in [18, 19, 20, 37, 38, 39])
        paths.update(k for k in self.a.by_path if k.startswith((
            'character/gunner/effect/animation/extruder/',
            'character/gunner/effect/animation/subweapon/laserrifleeffect/',
            'passiveobject/character/gunner/animation/extruder/',
            'passiveobject/character/gunner/particle/extruder')))
        for path in sorted(paths):
            self.assertEqual(self.a.read(path), original.read(path), path)


if __name__ == '__main__':
    unittest.main()
