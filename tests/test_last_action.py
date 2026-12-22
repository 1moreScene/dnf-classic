"""独立末动作的原版分派、世界登记和项目战斗回放。"""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import unittest

from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP

from monster_reaction_evidence import Constructors
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class LastAction(unittest.TestCase):
    """执行本地固定映像中的条件、实参压栈和虚表取值，隔离资源和世界接口。"""

    def test_dispatch(self):
        """核对派生类、状态入口、池对象与普通 OBJ 的共同召唤入口。"""
        m = Constructors()
        for index in (61000, 56408, 61347, 61348, 61349):
            m.selected = None
            m.call(0x7c22c0, 0, index, 60, 0, 0)
            self.assertEqual(m.selected, (0x7c898a, 0x7acf30))
        self.assertEqual(m.read(0xdf48a4 + 0x238), 0x7ad0c0)
        self.assertEqual(m.read(0x4b0c5b), 0xd23c2c)
        for table in (0xd23c2c, 0xd4cb04):
            self.assertEqual(m.read(table + 0x2dc), 0x4fab70)

    def test_pathgate_attachments(self):
        """执行原版通道更新和附件分派，清房、孵化、再清房时只切换一次开关动画。"""
        m = PassiveActionMachine()
        gate, world, entries = m.obj, m.custom, m.slots
        table = m.read(0x5EEBE1)
        self.assertEqual(table, 0xD4FC14)
        self.assertEqual(m.read(table + 0x194), 0x622390)
        m.write(gate, table)
        m.write(gate + 0xD4, world)
        m.call(0x622230, gate)
        m.write(gate + 0x884, entries, entries + 24)
        m.write(entries, 100, 0, 101, 1, 102, 2)
        # 直接读取世界标志，隔离通用对象更新、动画重置、绘制附件和开门后的界面回调。
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        m.stub(0x4AAE90, 0)
        m.stub(0xAD9BC0, 1)
        attach, detach = m.read(table + 0x104), m.read(table + 0x108)
        m.stub(attach, 10, 2)
        m.stub(detach, 1, 1)
        m.skip(0x622335, 0x622371)
        for busy, changes in [(1, []), (0, [[101], [2, 102]]), (0, []),
                              (1, [[1, 101], [102]]), (1, []), (0, [[101], [2, 102]])]:
            m.write(world + 0x12C, busy)
            m.log.clear()
            m.call(0x622390, gate)
            self.assertEqual(m.read(gate + 0x87D) & 255, 1 - busy)
            self.assertEqual([args for pc, _, args in m.log if pc in (attach, detach)], changes)

    def test_initial_facing(self):
        """执行 522430 里的初值写入和 4A5DB0 的实例朝向读取，隔离外部运动指针。"""
        from unicorn.x86_const import UC_X86_REG_EAX
        m = PassiveActionMachine()
        m.write(m.obj + 0xc8, m.custom)
        m.write(m.custom, 0)
        m.cpu.reg_write(UC_X86_REG_ECX, m.custom)
        m.run(0x522449, 0x52244e)
        m.run(0x522512, 0x522515)
        m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
        self.assertEqual(m.read(0xdf48a4 + 0xcc), 0x4a5db0)
        m.run(0x4a5db0, 0x4a5dc5)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), 1)

    def test_registration(self):
        """从状态比较或物件离场副本确认开始，核对 ACT 构造、21h 来源、位置和朝向。"""
        for mob, category in ((True, 0), (True, 3), (True, 8), (False, 0)):
            m = PassiveActionMachine()
            table = 0xdf48a4 if mob else 0xd4cb04
            m.write(m.obj, table)
            m.write(m.obj + 0x2268, category)
            m.write(m.obj + 0x238c + 0x14, 4, 7)
            m.write(m.custom, 0xd23c2c)
            m.stub(m.read(table + 0x10c), 1)
            m.stub(0x403fd0, 4, result=1)
            m.stub(0x401e80, 0, 1, result=m.custom)
            m.stub(0x4b0d20, 3, 3, result=m.last)
            m.stub(0x4b0c20, 3, 3, result=m.custom)
            m.stub(0x51f090, 7, 7)
            for slot, value in [(0x98, 817), (0x9c, 265), (0xa0, 3), (0xcc, 1)]:
                m.stub(m.read(table + slot), 0, result=value)
            m.stub(m.read(0xd23c2c + 0x8c), 3, 3)
            m.stub(m.read(0xd23c2c + 0xc4), 1, 1)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x40)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EDI, 5 if mob else m.last)
            m.run(*((0x7ad227, 0x7ad423) if mob else (0x4adacb, 0x4adb66)))
            calls = {pc: args for pc, _, args in m.log}
            if mob:
                self.assertEqual(calls[0x4b0d20], [m.obj + 0x21c, m.obj + 0x2390, 0])
            action, flag, reserved = calls[0x4b0c20]
            self.assertEqual((action, flag & 0xff, reserved), (m.last, int(category not in (3, 8)), 0))
            self.assertEqual(calls[0x51f090], [m.obj, 0x21, 7, m.custom, m.obj, 0, 0])
            self.assertEqual(calls[0x4a5d00], [817, 265, 3])
            self.assertEqual(calls[0x4a5d70], [1])

    def test_auto_remove(self):
        """4AA250 只在 +159 开启且主体已结束时通过 +64 清除活动标志。"""
        for auto in (0, 1):
            for finished in (0, 0x20):
                m = PassiveActionMachine()
                m.write(m.obj, 0xd23c2c)
                m.write(m.obj + 0x158, 1 | (auto << 8))
                m.write(m.custom + 0x168, finished)
                m.stub(0xae3200, 0, result=m.custom)
                m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x40)
                m.run(0x4aa250, 0x4aa281)
                self.assertEqual(m.read(m.obj + 0x158) & 255, int(not (auto and finished)))

    def test_assets(self):
        """对照原包逐项检查新增图像和声音，再解码新增图集全部帧。"""
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        from reference_pvf import Archive
        from version_manifest import load_sources

        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        data = ROOT / 'dnf-client'
        original = load_sources()['client']

        def entries(path, selected=None):
            """按包内目录读正文，不依赖打包工具的输出顺序。"""
            result = {}
            with path.open('rb') as file:
                for row in read_index(file, path.stat().st_size, key):
                    name = row['path'].lower().replace(chr(92), '/')
                    if selected is None or name in selected:
                        file.seek(row['offset'])
                        result[name] = file.read(row['bytes'])
            return result

        report = json.loads((data / 'dungeon-death-actions-resources.json').read_bytes())
        pvf = Archive.open(data / 'Script.pvf')
        for path, digest in report['scripts'].items():
            self.assertEqual(sha256(pvf.read(path)).hexdigest(), digest, path)
        images = report['image_candidates']
        package, = report['packages']
        current = entries(data / package['output'])
        self.assertEqual(current.keys(), images.keys())
        for source in {v[0]['source'] for v in images.values()}:
            selected = {k for k, v in images.items() if v[0]['source'] == source}
            self.assertEqual(entries(original / source, selected), {k: current[k] for k in selected})
        for raw in current.values():
            image = parse_img(raw)
            for index in range(len(image['frames'])):
                decode_pixels(raw, image, index)
        audio = json.loads((data / 'death-actions-audio.json').read_bytes())
        for pack in audio['packages']:
            current = entries(data / pack['path'])
            self.assertEqual(current.keys(), set(pack['entries']))
            source = original / pack['path'].replace('death-actions_', '')
            self.assertEqual(current, entries(source, current))
        for track in audio['music']:
            self.assertEqual(sha256((data / track['path']).read_bytes()).hexdigest(), track['sha256'])

    def test_runtime(self):
        """真实 MAP、死亡时钟、召唤登记、跨席控制及离屏像素。"""
        for package in ('dnf-game', 'dnf-client'):
            subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package, '--lib',
                            '--', 'last_actions', 'revival_actors', '--test-threads=2'],
                           cwd=ROOT, check=True)
