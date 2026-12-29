"""独立检查机械之心增量 NPK、原 PVF 引用、画质和附层实参。"""
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tools'), str(ROOT / 'tests')]
from at_mechanic_resources import Archive, BASE, GROUP, collect, load_pe, load_sources, registry, sha
from reference_npk import decode_pixels, filename_key, parse_img, read_index, scan

CLIENT = ROOT / 'dnf-client'


def reports(name):
    """只打开测试涉及的主清单，避免误选仓库中其它临时图包。"""
    return json.loads((CLIENT / name).read_bytes())


def entries(pack):
    """按实际 NPK 目录读取正文，不依赖抽取时生成的清单偏移。"""
    with pack.open('rb') as stream:
        for entry in read_index(stream, pack.stat().st_size, filename_key(ROOT / 'raw-exe/DNF.exe')):
            stream.seek(entry['offset'])
            yield entry['path'].lower(), stream.read(entry['bytes'])


class MechanicResources(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """同一轮测试共用本地 PVF 和原始客户目录。"""
        cls.source = load_sources()['client']
        cls.pvf = Archive.open(CLIENT / 'Script.pvf')
        cls.images = reports(f'{GROUP}-resources.json')
        cls.audio = reports(f'{GROUP}-audio.json')

    def test_script_references(self):
        """比对原版和工作区脚本，校验 G-0 相关目录、命中与图形 PTL 的边界。"""
        originals = Archive.open(self.source / 'Script.pvf')
        images, sounds, scripts = collect(originals)
        self.assertEqual((images, sounds, scripts), collect(self.pvf))
        self.assertEqual(scripts, self.images['scripts'])
        self.assertEqual(sounds, set(self.audio['roots']))
        provided = set()
        for group in (*BASE, 'gunner-mechanic', GROUP):
            spec = reports(f'{group}-resources.json')
            provided.update(row['path'].lower() for pkg in spec['packages'] for row in pkg['entries'])
        self.assertFalse(images - provided)
        body = {row['id']: row['path'] for row in registry(originals, 'passiveobject/passiveobject.lst')}
        for index, count in ((22269, 69), (22271, 5), (22272, 5)):
            raw = originals.read(body[index])
            block = raw.split(b'[etc motion]')[1].split(b'[/etc motion]')[0]
            self.assertEqual(len(re.findall(rb'`[^`]+\.ani`', block, re.I)), count)
            self.assertIn(b'[attack info]', raw)
            self.assertNotIn(b'.act`', raw.lower())
        for path in (p for p in scripts if p.endswith('.ptl')):
            payload = originals.read(path).split(b'[object type]')[1]
            self.assertTrue(payload.strip().startswith(b'`[animation]`'), path)
            self.assertNotIn(b'.obj`', payload.lower())
        common = {row['path'] for row in reports('gunner-mechanic-resources.json')['scripts']}
        for index in range(22247, 22253):
            self.assertIn(body[index], common)
            self.assertEqual(originals.read(body[index]), self.pvf.read(body[index]))

    def test_runtime_arguments(self):
        """复核指令原表中的导弹口、激光口、动画基址与图形参数。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')

        def values(va, fmt):
            """用虚拟地址定位 PE 的数据区。"""
            return struct.unpack_from('<' + fmt, raw, offset(va))

        self.assertEqual(values(0xDC0274, '6i'), (-27, -172, -22, -166, -17, -160))
        self.assertEqual(values(0xDC028C, '6i'), (51, -172, 56, -167, 61, -162))
        self.assertEqual(values(0xDC02A4, '8i'), (-65, -218, -79, -200, -93, -182, -107, -164))
        self.assertEqual(values(0xDC02E4, '4i'), (50, 54, 57, 61))
        self.assertEqual(values(0xDC0710, 'f'), (170.,))
        # 66C760、66C24C 为同一双精度弧度换算；87F90F 在轨迹的投影角上叠加单精度 3.14。
        from math import radians
        self.assertEqual(values(0xD49950, 'd'), (radians(1.),))
        self.assertEqual(values(0xD48D70, 'I'), (0x4048F5C3,))
        self.assertAlmostEqual(values(0xD2AE74, 'f')[0], 0.6)
        for va in (0x66A41F, 0x66B0A4, 0x66B0C4, 0x66B0DF):
            self.assertEqual(values(va, 'Bi'), (0xe8, 0x4BA080 - va - 5))

    def test_installed_bytes_and_pixels(self):
        """逐文件与来源 NPK 对比，逐帧验证新增 IMG 像素及全部声音正文。"""
        for pkg in self.images['packages']:
            output = CLIENT / pkg['output']
            self.assertEqual(sha(output.read_bytes()), pkg['sha256'])
            expected = {e['path'].lower(): e for e in pkg['entries']}
            installed = dict(entries(output))
            self.assertEqual(set(installed), set(expected))
            for source in {e['source'] for e in expected.values()}:
                selected = {k for k, v in expected.items() if v['source'] == source}
                for path, data in entries(self.source / 'ImagePacks2' / source):
                    if path in selected:
                        self.assertEqual(sha(data), expected[path]['sha256'])
                        self.assertEqual(sha(data), sha(installed[path]))
                        selected.remove(path)
                        image = parse_img(data)
                        for frame in range(len(image['frames'])):
                            decode_pixels(data, image, frame)
                self.assertFalse(selected)
        for pkg in self.audio['packages']:
            output = CLIENT / pkg['path']
            self.assertEqual(sha(output.read_bytes()), pkg['sha256'])
            installed = dict(entries(output))
            self.assertEqual(set(installed), set(pkg['entries']))
            name = output.name.removeprefix(GROUP + '_').lower()
            source = next(p for p in (self.source / 'SoundPacks').iterdir() if p.name.lower() == name)
            self.assertEqual(sha(source.read_bytes()), pkg['source_sha256'])
            samples = {k: sha(v) for k, v in entries(source) if k in installed}
            self.assertEqual(samples, {k: sha(v) for k, v in installed.items()})

    def test_native_visual_calls(self):
        """隔离执行原出场、浮空、翻转和本人镜头分支，记录实际交给外部接口的参数。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX,
                                       UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
                                       UC_X86_REG_EIP)
        m = OriginalGameWindows()
        table, obj, screen, view = [m.manager + n for n in (0, 0x1000, 0x3000, 0x4000)]
        m.write(obj, table)
        m.write(obj + 0xd4, screen)
        m.write(screen + 0x114, view)
        get, attach, master = [m.stop + n for n in (0x100, 0x200, 0x300)]
        for slot, target in ((0x80, get), (0x104, attach), (0x198, master)):
            m.write(table + slot, target)
        for pc, data in ((get, '8b442404c20400'), (attach, 'c22800'), (master, 'c3'),
                         (0x4ba080, 'c20400'), (0x548e20, 'c20800'), (0x600f60, 'c3'),
                         (0x54a540, 'c22400')):
            m.cpu.mem_write(pc, bytes.fromhex(data))
        events = []

        def record(cpu, pc, size, extra):
            """仅隔离外部物件访问和显示设备，保留所有循环、条件分支和参数赋值。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if pc == master:
                cpu.reg_write(UC_X86_REG_EAX, obj)
            if pc == attach:
                events.append((m.read(sp + 8), m.read(sp + 4), m.read(sp + 28)))
            elif pc == 0x4ba080:
                events.append((cpu.reg_read(UC_X86_REG_ECX), m.read(sp + 4)))
            elif pc in (0x548e20, 0x600f60, 0x54a540):
                count = {0x548e20: 2, 0x600f60: 14, 0x54a540: 9}[pc]
                events.append(tuple(m.read(sp + 4 * (n + 1)) for n in range(count)))

        m.cpu.hook_add(UC_HOOK_CODE, record)

        def run(begin, end, owner=True):
            """向同一原始代码输入本机主角或其他角色，执行到消费之后的返回点。"""
            events.clear()
            m.write(view + 0x48, obj if owner else 0)
            for reg, value in ((UC_X86_REG_ESI, obj), (UC_X86_REG_EDI, obj if begin == 0x66A409 else 0),
                               (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_ESP, m.stack)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(begin, end, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            return events.copy()

        self.assertEqual(run(0x669010, 0x6690D4), [(5, 1, 0)] + [(i, 2, 1) for i in range(6, 10)])
        self.assertEqual(run(0x668ED2, 0x668F6E), [(1, 2, 0), (2, 1, 0), (3, 3, 0), (4, 3, 0)])
        self.assertEqual(run(0x66B089, 0x66B0EA), [(i, 3) for i in (52, 56, 59, 63, 66, 13, 14, 15, 16)])
        self.assertEqual(run(0x66A409, 0x66A42A), [(0, 3), (1, 3), (2, 3)])
        white = 0xffffffff
        self.assertEqual(run(0x66C7EA, 0x66C856), [
            (obj,) + (0,) * 8 + (280, 150, white, 2, 6),
            (0x3f8ccccd, 50, 0, white, white, white, 1, 1, 0)])
        self.assertEqual(run(0x66C7EA, 0x66C856, False), [])
        self.assertEqual(run(0x66C0A4, 0x66C0DC), [(obj,) + (0,) * 8 + (80, 40, white, 2, 6)])
        self.assertEqual(run(0x66C0A4, 0x66C0DC, False), [])
        self.assertEqual(run(0x66C376, 0x66C3CC), [(15, 100), (obj,) + (0,) * 8 + (80, 40, white, 2, 6)])
        self.assertEqual(run(0x66C376, 0x66C4A2, False), [])
        self.assertEqual(run(0x669C64, 0x669C9A), [(3, 50)])
        self.assertEqual(run(0x669C64, 0x66A096, False), [])

    def test_native_laser_quality(self):
        """66A2C2 执行三档 CNDrawTail 构造，保留原始循环、取整与 BC7400，核对实际选图序号和间距。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESP)
        m = OriginalGameWindows()
        self.assertEqual([m.read(0xDBA250 + n) for n in (4, 8, 12, 16)],
                         [0x63C930, 0x87E210, 0x87E660, 0x87EDC0])
        # 将格式参数直接穿过格式化和 ANI 加载边界，再从登记调用取回。原控制流不改动。
        for address, body in ((0x401E80, 'b800200102c3'), (0xB305F0, '8b44240cc3'),
                              (0xADE330, '8b442408c21000'), (0x63C930, 'c20800')):
            m.cpu.mem_write(address, bytes.fromhex(body))
        samples = []

        def receive(cpu, address, size, extra):
            """63C930 依次接收动画实例与投影间距。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            samples.append((m.read(sp + 4), m.read(sp + 8)))

        m.cpu.hook_add(UC_HOOK_CODE, receive, begin=0x63C930, end=0x63C930)
        for quality, total in enumerate((20, 30, 40)):
            m.write(0x114F90C, quality)
            samples.clear()
            for register, value in ((UC_X86_REG_ESP, m.stack - 0x100), (UC_X86_REG_EBP, m.stack),
                                    (UC_X86_REG_EDI, m.manager), (UC_X86_REG_EBX, 0),
                                    (UC_X86_REG_EAX, m.manager + 0x1000)):
                m.cpu.reg_write(register, value)
            m.cpu.emu_start(0x66A2C2, 0x66A409, count=20000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x66A409)
            self.assertEqual(m.read(m.manager + 0x1000), 0xDBA250)
            expected = [1] * (total * 6 // 10)
            for slot in range(2, 6):
                expected.extend([slot] * (total // 10))
            self.assertEqual(samples, [(i, 9) for i in expected])

    def test_native_missile_footprint(self):
        """执行 22271 的轨迹构造，比较位移等于 35 和超过 35 时 87F570 的真实分支。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_EIP
        m = OriginalGameWindows()
        obj, node, samples = m.manager, m.manager + 0x1000, m.manager + 0x1800
        m.cpu.reg_write(UC_X86_REG_EAX, obj)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x66B68E, 0x66B6A1, count=1500)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x66B6A1)
        self.assertEqual(m.read(obj), 0xDC0590)
        self.assertEqual([m.read(obj + n) for n in (4, 0x34, 0x78)], [1, 1, 0])
        self.assertEqual([m.read(0xDC0590 + n) for n in (8, 12, 16)], [0x87E3B0, 0x471260, 0x87F570])
        for va in (0x66B700, 0x66B758, 0x66B7B0):
            self.assertEqual(bytes(m.cpu.mem_read(va, 2)), bytes([0x6a, 35]))
        m.write(obj + 0x3c, samples, samples + 24)
        m.write(obj + 0x14, node, node + 28)
        m.write(node + 4, 35, 100, 230, 50)

        def stop(cpu, address, size, user):
            """原版已选择新增或跳过后停止，避免进入后续 ANI 分配。"""
            cpu.emu_stop()

        for address in (0x87F601, 0x87F924):
            m.cpu.hook_add(UC_HOOK_CODE, stop, begin=address, end=address)
        for dz, end in ((64, 0x87F924), (65, 0x87F924), (66, 0x87F601), (100, 0x87F601)):
            m.call(0x87F570, obj, 100, 210, dz, 1)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end, dz)

    def test_native_flash_gate(self):
        """600FC9 关闭位置门时保留屏外闪光，开启时执行同一投影范围检查。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ECX, UC_X86_REG_EIP
        m = OriginalGameWindows()
        for gate, x, y, end in [(0, -800, -700, 0x601004), (1, -800, 20, 0x60107B),
                                (1, 20, -700, 0x60107B), (1, 20, 20, 0x601004)]:
            m.write(m.stack + 12, gate)
            m.write(m.stack + 28, 0, 0)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EDI, x)
            m.cpu.reg_write(UC_X86_REG_ECX, y)
            m.cpu.emu_start(0x600FC9, end, count=40)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_shared_packages(self):
        """验证男女机械增量图集相互独立，女枪语音根组及子组按原声库关联已挂载的唯一正文。"""
        from collections import Counter
        from audio_resources import resolve
        from at_mechanic_resources import resources
        _, _, tag = resources()
        roots = {tag(va) for va in (0x711457, 0x71149F, 0x7114D9, 0x7179B3, 0x71A043, 0x708643,
                                   0x708659, 0x7188AB, 0x7188B6, 0x718A19, 0x718AF9, 0x718BD7, 0x6FE16D)}
        self.assertEqual(roots, {s for s in self.audio['roots'] if s.startswith(('FG_', 'R_FG_'))} - {'FG_G0'})
        database = resolve((CLIENT / 'audio.xml').read_bytes(), self.audio['roots'])
        self.assertEqual(set(database), set(self.audio['tags']))
        mounted = Counter()
        for path in CLIENT.glob('*.json'):
            report = json.loads(path.read_bytes())
            if isinstance(report, dict) and 'database' in report:
                for package in report['packages']:
                    mounted.update(package['entries'])
        for node in database.values():
            if (file := node.get('FILE')):
                self.assertEqual(mounted[file.replace(chr(92), '/').lower()], 1, file)
        images = {row['path'].lower() for p in self.images['packages'] for row in p['entries']}
        for group in (*BASE, 'gunner-mechanic'):
            shared = reports(f'{group}-resources.json')
            self.assertFalse(images & {e['path'].lower() for p in shared['packages'] for e in p['entries']})

    def test_rust_scan(self):
        """项目的只读 Rust 工具与独立 Python 读取器须对三个增量包给出相同目录与帧摘要。"""
        binary = Path(os.environ.get('NPK_TOOL', ROOT / 'target/debug' / ('npk-tool.exe' if os.name == 'nt' else 'npk-tool')))
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            for pkg in self.audio['packages'] + self.images['packages']:
                shutil.copy(CLIENT / (pkg.get('output') or pkg['path']), folder)
            expected = scan(folder)
            self.assertFalse(expected['errors'])
            self.assertEqual(json.loads(subprocess.check_output([binary, 'scan', folder])), expected)


if __name__ == '__main__':
    unittest.main()
