"""从本地同版 PVF 取得觉醒数据，执行原版雷达判定和卫星移动速度分支。"""
from pathlib import Path
import hashlib
import json
import re
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


def values(script, tag):
    """仅按标签读取整数序列，保留静态和等级列的不同排列方式。"""
    return list(map(int, script.split(f'[{tag}]')[1].split('[', 1)[0].split()))


def scene():
    """提供 +98、+9C、+CC 的场景坐标和方向，+D0、+D4 保留原 408520 和 408550。"""
    m = OriginalGameWindows()
    table, source, target = (m.manager + offset for offset in (0, 0x1000, 0x4000))
    for i, entry in enumerate((0x98, 0x9C, 0xCC), 1):
        addr = m.stop + i * 16
        m.write(table + entry, addr)
        m.cpu.mem_write(addr, bytes([0x8B, 0x41, 4 * i, 0xC3]))
    for entry in (0xD0, 0xD4):
        m.write(table + entry, m.read(0xD6A69C + entry))
    m.write(source, table)
    m.write(target, table)
    return m, source, target


class LauncherSatellite(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """以男枪实际清单为准，禁止借用女性枪炮师同名项。"""
        cls.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        lst = cls.pvf.read('skill/gunnerskill.lst').decode('cp949').lower().split()
        cls.skills = {int(k): 'skill/' + v.strip('`') for k, v in zip(lst[::2], lst[1::2])}

    def test_awakening_tables(self):
        """普通上限为零的两项能力分别检查第二组上限、职业、前置和决斗场列。"""
        for index, path, maximum in ((54, 'satellitelaser.skl', 20), (65, 'radarstuckdown.skl', 10)):
            self.assertEqual(self.skills[index], 'skill/gunner/' + path)
            raw = self.pvf.read(self.skills[index]).decode('cp949')
            self.assertEqual(values(raw, 'growtype maximum level'), [0] * 5)
            self.assertEqual(values(raw, 'second growtype maximum level'), [0] * 4 + [maximum] + [0] * 5)
            self.assertEqual(values(raw, 'skill fitness second growtype'), [1])
        raw = self.pvf.read(self.skills[54]).decode('cp949')
        self.assertEqual(values(raw, 'pre required skill'), [39, 5, 45, 5])
        self.assertEqual(values(raw, 'consume item'), [3037, 5, 5])
        dungeon = values(raw.split('[dungeon]')[1], 'level info')
        arena = values(raw.split('[pvp]')[1], 'level info')
        self.assertEqual(dungeon[:4], [3, 2071, 828, 6000])
        self.assertEqual(arena[:4], [3, 1188, 238, 6000])
        self.assertEqual(len(dungeon), len(arena))
        self.assertEqual(len(values(raw, 'static data')), 9)
        obj = self.pvf.read('passiveobject/character/gunner/satelasermanager.obj').decode('cp949')
        self.assertEqual(re.findall(r'`([^`]+\.(?:atk|ani))`', obj.lower()), [
            'animation/satelaserwarningfloor.ani', 'animation/satelasercrashfloor.ani',
            'animation/satelasermove.ani', 'attackinfo/satelaser.atk',
        ])

    def test_apc_access(self):
        """按 Profile 的同一列宽读取全部 AIC，单独统计 job 2 的三种技能入口。"""
        total = gunner = 0
        for path in self.pvf.by_path:
            if not path.endswith('.aic'):
                continue
            total += 1
            raw = self.pvf.read(path).decode('cp949', 'replace').lower()
            job = re.search(r'\[minimum info\]\s*[^\n]*\n\s*(\d+)', raw)
            self.assertIsNotNone(job, path)
            if int(job.group(1)) != 2:
                continue
            gunner += 1
            for tag, width in (('skill', 2), ('quick skill', 2), ('custom skill level', 4)):
                if f'[{tag}]' in raw:
                    skills = values(raw, tag)
                    self.assertEqual(len(skills) % width, 0, path)
                    self.assertFalse({54, 65}.intersection(skills[::width]), path)
        self.assertEqual((total, gunner), (214, 42))

    def test_assets(self):
        """核验角色包实际脚本与 IMG 条目的哈希，并查房间已挂载的共用准星图。"""
        from common_skill_resources import parse
        root = ROOT / 'dnf-client'
        manifest = json.loads((root / 'gunner-launcher-resources.json').read_text())
        common = json.loads((root / 'dungeon-monster-objects-resources.json').read_text())
        images = set()
        for pack in manifest['packages'] + common['packages']:
            if not any('satelaser' in e['path'] or 'radarstuckdown' in e['path']
                       or 'cursor' in e['path'] for e in pack['entries']):
                continue
            raw = (root / pack['output']).read_bytes()
            for e in pack['entries']:
                name = e['path'].lower()
                if any(n in name for n in ('satelaser', 'radarstuckdown', 'cursor')):
                    off = e['offset']
                    digest = hashlib.sha256(raw[off:off + e['bytes']]).hexdigest()
                    self.assertEqual(digest, e['sha256'], name)
                    images.add(name)
        scripts = [e for e in manifest['scripts'] if any(n in e['path'] for n in
                   ('satelaser', 'radarstuckdown', 'gunneraimpoint'))]
        self.assertEqual(len(scripts), 20)
        for e in scripts:
            self.assertEqual(hashlib.sha256(self.pvf.read(e['path'])).hexdigest(), e['sha256'])
        paths = [e['path'] for e in scripts if e['path'].endswith('.ani')]
        paths.append('common/commoneffect/animation/aimpointmarkvanish.ani')
        for path in paths:
            for entry in parse(self.pvf.read(path))['image_paths']:
                if entry['text']:
                    self.assertIn('sprite/' + entry['text'].lower().replace(chr(92), '/'), images, path)

    def test_original_radar(self):
        """执行 5D3E40；二十行和两种朝向均覆盖矩形内外、奇数宽度及边界。"""
        raw = self.pvf.read(self.skills[65]).decode('cp949')
        size, *data = values(raw, 'level info')
        self.assertEqual(size, 4)
        m, source, target = scene()
        area = m.manager + 0x8000
        m.write(area - 0x6C, source)
        for offset in range(0, len(data), size):
            _, near, far, width = data[offset:offset + size]
            m.write(area + 12, near, far, width)
            for right in (0, 1):
                m.write(source + 4, 1300, 220, right)
                for x in (near - 1, near, far, far + 1):
                    for y in (0, width // 2, width // 2 + 1, -(width // 2), -(width // 2) - 1):
                        m.write(target + 4, 1300 + (x if right else -x), 220 + y)
                        result = m.call(0x5D3E40, area, target)
                        self.assertEqual(result & 255, near <= x <= far and abs(y) <= width // 2)

    def test_radar_compare(self):
        """5D4030 比较已写入受体的值与来源的未放大值。仅用浮点字段取值代替 438B60。"""
        m, source, target = scene()
        m.cpu.mem_write(0x438B60, bytes.fromhex('d901 c3'))
        data = m.manager + 0x8000
        m.write(target + 0x74, data, data + 24)
        for installed in (-1., -5., -10., -15.):
            m.cpu.mem_write(data + 16, struct.pack('<f', installed))
            for incoming in (-.5, -1., -2.5, -5., -7.5):
                m.cpu.mem_write(source + 24, struct.pack('<f', incoming))
                self.assertEqual(m.call(0x5D4030, source, target, 0) & 255, installed <= incoming)

    def test_radar_stuck_points(self):
        """执行原 5B0470 的属性分派及 4BD0F4 的回避率计算，替换字段读写及 +A0 状态接口。"""
        size, *data = values(self.pvf.read(self.skills[65]).decode('cp949'), 'level info')
        m, aura, target = scene()
        change = m.manager + 0x8000
        m.write(aura + 0x74, change, change + 24)
        m.write(m.manager + 0xA0, m.stop + 0x90)
        m.cpu.mem_write(m.stop + 0x90, bytes.fromhex('31c0 c3'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x438B60, bytes.fromhex('d901 c3'))
        m.cpu.mem_write(0x40FF90, bytes.fromhex('8b442404 8b00 0101 c20400'))
        for rate in data[::size]:
            m.write(change, 27, 0, 0, 0)
            m.cpu.mem_write(change + 16, struct.pack('<f', -rate))
            for multiplier in (1., 1.25):
                m.write(target + 0x150, 19)
                m.cpu.mem_write(target + 0x1D8, struct.pack('<f', multiplier))
                m.call(0x5B0470, aura, target)
                self.assertEqual(m.read(target + 0x150), (19 - rate) & 0xFFFFFFFF)
                for reg, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 256),
                                   (UC_X86_REG_EDI, target)):
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x4BD0F4, 0x4BD139, count=400)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4BD139)
                chance, = struct.unpack('<f', m.cpu.mem_read(m.stack - 4, 4))
                self.assertAlmostEqual(chance, int((19 - rate) * multiplier) * .1, places=5)

    def test_original_velocity(self):
        """执行 6802E6…680415 的速度计算，边界止于两次 522130 设置速度之前。"""
        _, _, static = skill_data(self.pvf, self.skills[54])
        m, source, target = scene()
        m.write(source + 4, 400, 320)
        m.write(source + 0x8EC, target)
        for sx, sy in (static[5:7], (80, 50), (77, 30), (0, 50), (100, 0)):
            m.write(source + 0x8A4, sx, sy)
            for x, y in ((0, 0), (-200, 0), (100, 0), (180, -57), (-144, 102)):
                m.write(target + 4, 400 + x, 320 + y)
                for reg, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 256),
                                   (UC_X86_REG_ESI, source)):
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x6802E6, 0x680415, count=400)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x680415)
                vy, vx = struct.unpack('<ff', m.cpu.mem_read(m.stack - 12, 8))
                ms = max(abs(v) * 1000 // s if s else 0 for v, s in ((x, sx), (y, sy)))
                for speed, delta, limit in ((vx, x, sx), (vy, y, sy)):
                    self.assertAlmostEqual(speed, delta * 1000 / ms if limit and ms else 0, places=5)


if __name__ == '__main__':
    unittest.main()
