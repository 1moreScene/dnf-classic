"""核对 60 版 76、77、78 使用的原始技能表、工厂入口、类分派和中继源码。"""
from hashlib import sha256
from pathlib import Path
from struct import unpack_from
import re
import sys
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tests'), str(ROOT / 'tools')]

from exe_disasm import load_pe
from item_script_research import registry, decode
from passive_lifecycle_evidence import registered_constructors
from reference_ani import parse
from reference_pvf import Archive

DOWNLOADS = Path.home() / 'Downloads'
SOURCE = DOWNLOADS / 'Citris60-1.1.0-full' / 'Citris-60' / 'Script.pvf'
EXE = ROOT / 'raw-exe' / 'DNF.exe'
SCRIPTS = {76: ('flashmine', 5, 5), 77: ('c4remote', 8, 4), 78: ('nielsniping', 9, 4)}
FACTORIES = {22242: 0x600910, 22243: 0x5EEDC0, 22244: 0x600A10, 22245: 0x600AF0, 22246: 0x600C10}


class TacticalEvidence(unittest.TestCase):
    """原版证据对照与 Rust 的实际消费测试分开，避免将实现表反当成证据。"""

    @classmethod
    def setUpClass(cls):
        """仅打开本地原始归档与游戏实际安装的归档。"""
        cls.source = Archive.open(SOURCE)
        cls.game = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')

    def test_skill_tables(self):
        """分别检查地下城、决斗场和每个等级的列数以及当前安装版本。"""
        files = {e['id']: e['path'] for e in registry(self.source, 'skill/gunnerskill.lst')}
        for number, (stem, width, columns) in SCRIPTS.items():
            with self.subTest(skill=number):
                path = files[number]
                self.assertEqual(path, 'skill/gunner/' + stem + '.skl')
                self.assertEqual(self.game.read(path), self.source.read(path))
                text = decode(self.source.read(path))[1]
                tables = text.split('[pvp]')
                self.assertEqual(len(tables), 2)
                values = []
                for table in tables:
                    static = table.split('[static data]')[1].split('[/static data]')[0]
                    levels = table.split('[level info]')[1].split('[/level info]')[0]
                    line = [int(s) for s in re.findall(r'-?\d+', static)]
                    self.assertEqual(len(line), width)
                    data = [int(s) for s in re.findall(r'-?\d+', levels)]
                    self.assertEqual(data[0], columns)
                    self.assertEqual(len(data), 1 + columns * 30)
                    self.assertNotEqual(data[1], data[1 + columns])
                    values.append((line, data[1]))
                self.assertNotEqual(*values)

    def test_factory(self):
        """从入口运行 610710，不把固定地址表当作工厂注册。"""
        constructors = registered_constructors(self.source)
        files = {e['id']: e['path'] for e in registry(self.source, 'passiveobject/passiveobject.lst')}
        for number, ctor in FACTORIES.items():
            with self.subTest(obj=number):
                self.assertIn(number, constructors[hex(ctor)])
                self.assertEqual(self.source.read(files[number]), self.game.read(files[number]))

    def test_binary(self):
        """按 PE 各节的实际地址检查 vtable 与发起技能、物件通知的直调。"""
        raw, _, _, off = load_pe(EXE)
        self.assertEqual(sha256(raw).hexdigest(), '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        for table, tick, reader, state, hit in [
            (0xD7DF74, 0x6685C0, 0x6681C0, 0x667F70, 0x668870),
            (0xD7E30C, 0x662120, 0x661DE0, 0x661F70, None),
            (0xD7E6A4, 0x67EDC0, 0x67E4C0, 0x67F200, None),
            (0xD7EA3C, 0x600E10, 0x600CC0, None, 0x600C80),
        ]:
            for slot, target in [(0x194, tick), (0x374, reader), (0x238, state), (0x268, hit)]:
                if target:
                    self.assertEqual(unpack_from('<I', raw, off(table + slot))[0], target)
        self.assertEqual(raw[off(0x71844A):off(0x718450)], bytes.fromhex("ff93cc020000"))
        # 角色附层按从右到左的压栈顺序传入 Y=0、X=83，出现和消失共用 +104。
        self.assertEqual(unpack_from('<I', raw, off(0xDF2844 + 0x104))[0], 0x4BBD80)
        for args, call in [(0x7186ED, 0x7186F8), (0x71F9E4, 0x71F9EF)]:
            self.assertEqual(raw[off(args):off(args)+4], bytes.fromhex("6a006a53"))
            self.assertEqual(raw[off(call):off(call)+6], bytes.fromhex("ff9204010000"))
        for call, target in [
            (0x6FFCC9, 0x4FA3A0), (0x66881D, 0x4FA3A0), (0x70AAC4, 0x4FA3A0),
            (0x70AB3C, 0x4BA680), (0x70AB62, 0x51F090), (0x70AB87, 0x4FF0B0), (0x70AB9B, 0x4FF050),
            (0x718851, 0x4FA3A0), (0x725591, 0x4F8E50), (0x66246B, 0x4FAF50),
            (0x67F2A7, 0x6FFB30), (0x600E2A, 0x67F4F0),
        ]:
            with self.subTest(call=hex(call)):
                self.assertEqual(raw[off(call)], 0xE8)
                self.assertEqual(call + 5 + unpack_from('<i', raw, off(call) + 1)[0], target)

    def test_c4_hit(self):
        """命中图形按三帧原延迟结束，附着的循环动画保留给炸弹。"""
        path = 'character/gunner/effect/animation/c4remote/hit.ani'
        raw = self.source.read(path)
        self.assertEqual(self.game.read(path), raw)
        hit = parse(raw)
        self.assertFalse(any(p['tag'] == '[LOOP]' and p['value']['value']
                             for p in hit['global_parameters']))
        self.assertEqual([p['value']['value'] for frame in hit['frames'] for p in frame['parameters']
                          if p['tag'] == '[DELAY]'], [70, 70, 70])
        self.assertFalse(any(frame['boxes'] for frame in hit['frames']))
        path = 'passiveobject/character/gunner/animation/c4remote/attacheffect.ani'
        raw = self.source.read(path)
        self.assertEqual(self.game.read(path), raw)
        attached = parse(raw)
        self.assertTrue(any(p['tag'] == '[LOOP]' and p['value']['value']
                            for p in attached['global_parameters']))

    def test_scope_alpha(self):
        """执行 67E481…67E4A2 验证保留底色，并核对准星三个 IMG 的原始四角像素。"""
        import json
        from reference_ani import parse
        from reference_game_windows_exe import OriginalGameWindows
        from reference_npk import parse_img, decode_pixels
        from npk_img_probe import filename_key, read_index
        from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_ESP

        m = OriginalGameWindows()
        obj, ani = m.manager, m.manager + 0x2000
        m.write(obj + 0xD8, ani)
        for rgb, alpha in [(0, 255), (0x345678, 91), (0x123456, 0)]:
            m.write(obj + 0x8BC, alpha)
            m.write(ani + 0x88, 0x4C000000 | rgb)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EDI, obj)
            m.cpu.emu_start(0x67E481, 0x67E4A2, count=100)
            self.assertEqual(m.read(ani + 0x88), alpha << 24 | rgb)

        for name, offset in [('scope', [-203, -201]), ('scopeother', [-106, -105])]:
            script = 'passiveobject/character/gunner/animation/nielsniping/' + name + '.ani'
            raw = self.source.read(script)
            self.assertEqual(self.game.read(script), raw)
            frame, = parse(raw)['frames']
            self.assertEqual(frame['image_position'], offset)
            self.assertEqual([p['tag'] for p in frame['parameters']], ['[DELAY]'])

        key = filename_key(EXE)
        packs = json.loads((ROOT / 'dnf-client/gunner-spitfire-resources.json').read_bytes())
        for stem, dimensions, edges in [('scope', (405, 404), (0xFF000000, 0xFF000000)),
                                        ('scope_frame', (118, 102), (0xFF000000, 0x01000000)),
                                        ('scope_other', (213, 211), (0x00FFFFFF, 0x00FFFFFF))]:
            path = 'sprite/character/gunner/effect/nielsniping/' + stem + '.img'
            pack = next(p for p in packs['packages'] if any(e['path'] == path for e in p['entries']))
            records = []
            for file in [SOURCE.parent / pack['source'], ROOT / 'dnf-client' / pack['output']]:
                with file.open('rb') as stream:
                    index = read_index(stream, file.stat().st_size, key)
                    item = next(i for i in index if i['path'].lower() == path)
                    stream.seek(item['offset'])
                    records.append(stream.read(item['bytes']))
            self.assertEqual(records[0], records[1])
            img = parse_img(records[0])
            frame = img['frames'][0]
            self.assertEqual((frame['width'], frame['height']), dimensions)
            pixels = decode_pixels(records[0], img, 0)[1]
            w, h = dimensions
            for n in [0, w - 1, w * (h - 1), w * h - 1]:
                self.assertEqual(unpack_from('<I', pixels, 4 * n)[0], edges[int(n % w != 0)], (stem, n))
            # 同次 854×480 触控回放提供帧目录时，两个朝向都检查当地准星边角及透景。
            import os
            replay = os.environ.get('DNF_SPITFIRE_FRAMES')
            if replay and stem == 'scope':
                from test_ui_runtime import png
                for right in [0, 1]:
                    width, height, rows = png(Path(replay) / f'78-{right}-1520.png')
                    self.assertEqual((width, height), (854, 480))
                    # 固定城镇投影 477,350，加 Scope.ani 左上偏移，避开两侧 MonoLayer 的一列搭接。
                    for x in [276, 676]:
                        self.assertEqual(rows[150][3*x:3*x+3], bytes(3), (right, x))
                    self.assertTrue(any(rows[320][3*415:3*545]))
                    self.assertFalse(any(bytes([255]) * (3 * (w - 2)) in row for row in rows))


    def test_creation_values(self):
        """运行四条创建链，用实际等级和改变后的数据复核原程序读列、量化和写入顺序。"""
        from struct import pack
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (
            UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
            UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
        )
        m = OriginalGameWindows()
        actor, target, buffer = [m.manager + n for n in (0x1000, 0x7000, 0x9000)]
        bp = m.stack + 0x100
        m.write(0xFC5CAC, 256, buffer, 0)
        m.write(actor, m.manager)
        m.write(target, m.manager)
        m.write(actor + 0xD4, m.manager)
        m.write(m.manager + 0x114, m.manager)
        m.write(0x10DD648, 29, 1)
        for n, (slot, result) in enumerate([(0x1DC, 0), (0x48, 0x2220011),
                                           (0x98, 377), (0x9C, 300), (0xA0, 0), (0xF0, 120)]):
            stub = m.stop + 0x100 + 16 * n
            m.write(m.manager + slot, stub)
            m.cpu.mem_write(stub, b'\xb8' + pack('<I', result) + b'\xc3')
        for address, value in [(0x48F660, 11), (0x48F6C0, 101)]:
            m.cpu.mem_write(address, b'\xb8' + pack('<I', value) + b'\xc2\x04\0')
        m.cpu.mem_write(0x92B830, b'\xb8\x01\0\0\0\xc3')

        # 目标接口只返回类别和已有枚数。倍率选择、静态列读取以及截断仍由原片段处理。
        fields = m.manager + 0xA000
        m.write(m.manager + 0x2C, m.stop + 0x200)
        m.write(m.manager + 0x630, m.stop + 0x210)
        for i, (stub, cleanup) in enumerate([(m.stop + 0x200, 4), (m.stop + 0x210, 0),
                                             (0x422DC0, 0), (0x470BD0, 4), (0x7038D0, 4)]):
            m.cpu.mem_write(stub, b'\xa1' + pack('<I', fields + 4*i) + bytes((0xC2, cleanup, 0)))

        def lookup(cpu, address, size, user):
            """只在公共取值边界提供测试列，容量和位宽仍取自原指令。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            i = m.read(sp + 4)
            trace.append((address, i))
            cpu.reg_write(UC_X86_REG_EAX, (static if address == 0x562570 else level)[i])

        for address, pop in [(0x562570, 8), (0x562690, 32), (0x4D9B00, 16), (0x562760, 24)]:
            m.cpu.mem_write(address, bytes((0xC2, pop, 0)))
            m.cpu.hook_add(UC_HOOK_CODE, lookup, begin=address, end=address)
        trace = []

        def run(start, end):
            """严格停在 4FA3A0 或 +2CC 调用前，取栈上提交的参数和实际写入区。"""
            trace.clear()
            m.write(bp - 0x18, (rank - 1) % 4, 0, rank)
            m.cpu.mem_write(bp + 8, pack('<iii', 331, 251, 0))
            for reg, val in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, target),
                             (UC_X86_REG_EBX, rank), (UC_X86_REG_EAX, rank),
                             (UC_X86_REG_EBP, bp), (UC_X86_REG_ESP, m.stack)]:
                m.cpu.reg_write(reg, val)
            m.cpu.emu_start(start, end, count=3000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            return ([m.read(sp + 4 * i) for i in range(12)], bytes(m.cpu.mem_read(buffer, m.read(0xFC5CB4))))

        tenth = unpack_from('<f', pack('<f', 0.1))[0]
        for number, (stem, width, columns) in SCRIPTS.items():
            path = f'skill/gunner/{stem}.skl'
            for table in decode(self.source.read(path))[1].split('[pvp]'):
                data = table.split('[static data]')[1].split('[/static data]')[0]
                levels = table.split('[level info]')[1].split('[/level info]')[0]
                for rank in (1, 6, 20):
                    static = list(map(int, data.split()))
                    values = list(map(int, levels.split()))[1:]
                    level = values[columns * (rank - 1):columns * rank]
                    if rank == 6:
                        static = [n + i + 1 for i, n in enumerate(static)]
                        level = [n + i + 2 for i, n in enumerate(level)]
                    s, l = static, level
                    if number == 76:
                        args, body = run(0x7182F2, 0x71844A)
                        self.assertEqual(args, [22242, s[1], 0, 0, 29, 0, 0, 4, 0, 18, buffer, 0])
                        self.assertEqual(body, pack('<HHHHfHI', s[2], s[3], l[0] - 100, l[1] // 2, l[2] * tenth, *l[3:]))
                        self.assertEqual([i for a, i in trace if a == 0x562570], [2, 3, 1])
                    elif number == 77:
                        # 地狱、绿名、领主、重甲、普通。重叠分类同时核对优先级。
                        for slot, (hell, named, boss, armor, column) in enumerate([
                            (1, 1, 1, 1, 5), (0, 1, 1, 1, 4), (0, 0, 1, 1, 5),
                            (0, 0, 0, 1, 6), (0, 0, 0, 0, None),
                        ]):
                            m.write(fields, 1, named, boss, armor, slot)
                            m.write(target + 0x26BC, hell)
                            args, body = run(0x70A898, 0x70AAC4)
                            dx, dz = [(0, -8), (10, 4), (-3, -2), (1, 3)][slot % 4]
                            self.assertEqual(args[:10], [actor, 22244, l[0], 377 + dx, 301, 60 - dz, 1, target, 10, buffer])
                            factor = unpack_from('<f', pack('<f', 0.01))[0]
                            rate = unpack_from('<f', pack('<f', s[column] * factor))[0] if column else 1.
                            self.assertEqual(body, pack('<IHHH', 0x2220011, l[1], int(l[2] * rate), int(l[3] * rate)))
                            self.assertEqual([i for a, i in trace if a == 0x562570], [column] if column else [])
                            self.assertEqual(trace[-1], (0x4D9B00, 0))
                    else:
                        args, body = run(0x718770, 0x718851)
                        self.assertEqual(args[:10], [actor, 22245, s[1], 331, 251, 0, 1, 0, 10, buffer])
                        self.assertEqual(body, pack('<HHHHH', s[2], s[4], s[5], s[6] // 2, s[7] // 2))
                        self.assertEqual([i for a, i in trace if a == 0x562570], [2, 4, 5, 6, 7, 1])
                        args, body = run(0x6FFB62, 0x6FFCC9)
                        self.assertEqual(args[:10], [actor, 22246, l[0], 331, 251, 0, 1, 0, 10, buffer])
                        self.assertEqual(body, pack('<fHI', l[1] * tenth, *l[2:]))
                        self.assertEqual(trace[-1], (0x562760, 0))

    def test_relay(self):
        """逐字节对照用户源码包与工程的中继文件。"""
        path = 'Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs'
        with zipfile.ZipFile(DOWNLOADS / '源码' / 'Citris60-Server-src-20261206.zip') as archive:
            relay = archive.read(path)
        self.assertEqual(sha256(relay).hexdigest(), 'd280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13')
        self.assertEqual(relay, (ROOT / 'references' / path).read_bytes())


if __name__ == '__main__':
    unittest.main()
