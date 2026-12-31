"""Citris-60 枪舞和乱射的原指令、脚本、增量包、双席与宽屏回放。"""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                              UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from at_ranger_dance_resources import collect
from character_resources import filename_key, read_index, sha
from gunner_common_evidence import original_pvf


def motion_evidence():
    """DD4AB8 和 DD47B0 以原始整型位保存枪口弧度，供 Rust 逐位比较。"""
    m = OriginalGameWindows()
    result = {}
    for job, base in [(2, 0xDD47B0), (5, 0xDD4AB8)]:
        data = struct.unpack('<24i8B8I8B8i', m.cpu.mem_read(base, 176))
        result[str(job)] = dict(address=f'0x{base:x}', first=list(data[48:52]), last=list(data[52:56]),
                                fire=[dict(offset=list(data[i * 3:i * 3 + 3]), reverse=bool(data[24 + i]),
                                           angle_bits=data[32 + i], before=bool(data[40 + i])) for i in range(8)])
    return result


class RandomShoot(unittest.TestCase):
    """执行 71CE0C 从 728F50 和 B2FAA0 到坐标、角度取样与控制门的原指令。"""

    def test_native(self):
        """保留定时、整数乘除、取余和方向比较，只替换属性、输入、坐标与随机数接口。"""
        m = OriginalGameWindows()
        pvf = original_pvf()
        table, actor, skill = m.manager, m.manager + 0x1000, m.manager + 0x6000
        bp = m.stack + 0x1000
        for addr, code in ((0x402180, '8b01c3'), (0xBC3B90, '8b01c3'),
                           (0x562570, '8b4424048b0481c20800'), (0x92B830, 'c3'),
                           (0x4A8E70, '31c0c3')):
            m.cpu.mem_write(addr, bytes.fromhex(code))
        m.write(actor, table)
        for slot, val, ret in [(0x6A0, skill, 'c20400'), (0x98, 420, 'c3'), (0x9C, 330, 'c3')]:
            code = m.stop + slot * 8
            m.write(table + slot, code)
            m.cpu.mem_write(code, b'\xb8' + struct.pack('<I', val) + bytes.fromhex(ret))

        def draw(cpu, _address, _size, _user):
            """只提供三次无偏输入，保留 71CE63、71CE87、71CEAD 的有符号除法。"""
            cpu.reg_write(UC_X86_REG_EAX, next(draws))

        m.cpu.hook_add(UC_HOOK_CODE, draw, begin=0x92B830, end=0x92B830)
        for gender in ['at', '']:
            width, rows, static = skill_data(pvf, f'skill/{gender}gunner/randomshoot.skl')
            self.assertEqual(width, 8 if gender else 3)
            period, cap, top, _, dx, dy, dz = static
            for f, pct, extra in [(100, 102, 0), (5000, 200, 4), (15000, 300, 8)]:
                self.assertEqual(m.call(0x43F720, 0, 100, top, f, cap * 1000), pct)
                self.assertEqual(m.call(0x43F720, 0, rows[1], rows[2], f, cap * 1000), rows[1] + extra)
            for index, limits in enumerate([(dx, dy, dz), (38, 11, 24)]):
                m.write(skill, *static[:4], *limits)
                m.write(actor + 0x1ED4, 1475)
                m.write(actor + 0x1E28, 71)
                m.write(actor + 0x3584, 135)
                age = m.call(0x728F50, actor)
                self.assertEqual(age, 239)
                timer = actor + 0x3588
                m.call(0xB2FA40, timer, period, -1, 0, 1)
                m.call(0xB2FA60, timer)
                values = [0 if index == 0 else 37, 116, 118]
                draws = iter(values)
                for reg, value in [(UC_X86_REG_ESI, actor), (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, bp)]:
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x71CE0C, 0x71CF4F, count=4000)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x71CF4F)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), 420 + values[0] % limits[0] - limits[0] // 2)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EBX), 330 + values[1] % limits[1] - limits[1] // 2)
                self.assertEqual(m.read(bp - 0x10), values[2] % limits[2])
                self.assertEqual(m.read(bp - 0x18), index)
                self.assertEqual(m.read(timer + 0x10), 1)
                for now, expected in [(age + period - 1, 0), (age + period, 1), (age + period, 0),
                                      (age + period * 3, 1), (age + period * 3, 1)]:
                    self.assertEqual(m.call(0xB2FAA0, timer, now) & 255, expected)
                self.assertEqual(m.read(timer + 0x10), 4)

    def test_attack(self):
        """原 70EFA8、67790B 与 676170 以调用者输入测试女枪异常槽、倍率、浮空和贯穿。"""
        m = OriginalGameWindows()
        actor, table, skill, bullet = (m.manager + k for k in (0, 0x4000, 0x5000, 0x6000))
        bp = m.stack + 0x1000
        m.write(actor, table)
        m.write(skill + 8, 9)
        for offset, val, ret in [(0x6A0, skill, 'c20400'), (0x1DC, 0, 'c3'), (0x1A8, actor + 0x234, 'c3')]:
            addr = m.stop + offset * 8
            m.write(table + offset, addr)
            m.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', val) + bytes.fromhex(ret))
        # SKL 读取器按调用列返回非等差的测试数据。保护字段的读写按原地址裸存测试值。
        for address, code in [(0x402180, '8b01c3'), (0x404540, '8b4424048b008901c20400'),
                              (0x404590, '8b4424048b008901c20400'), (0x40FF90, '8b4424048b000101c20400'),
                              (0x562570, '8b4424048b448140c20800'), (0x562760, '8b4424048b448160c21800'),
                              (0x562690, '8b4424048b448160c22000')]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.write(skill + 0x40, 150, 7, 300, 88)
        m.write(skill + 0x60, 67, 14, 18, 91, 217, 52, 3311, 407)
        m.write(bp - 0x1C, skill)
        m.write(actor + 0x27C, 5, 18, 18)
        for reg, val in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, 3),
                         (UC_X86_REG_EBP, bp), (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(0x70EFA8, 0x70F085, count=500)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x70F085)
        self.assertEqual(m.read(actor + 0x244), (-9) & 0xffffffff)
        self.assertEqual([m.read(actor + i) for i in (0x27C, 0x280, 0x284)], [5, 11, 18])
        self.assertAlmostEqual(struct.unpack('<f', m.cpu.mem_read(actor + 0x290, 4))[0], 21.7, places=4)
        self.assertEqual(m.read(actor + 0x2A8), 52)
        self.assertEqual(m.read(actor + 0x2D8), 3311)
        m.write(actor + 0x324, -25)
        m.write(actor + 0x32C, 211)
        for female in [0, 1]:
            m.write(actor + 0x2414, female)
            m.write(bullet + 0x530, 137)
            m.write(bullet + 0x538, 1)
            m.call(0x676170, bullet, skill, 3)
            self.assertEqual([m.read(bullet + k) for k in (0x888, 0x88C, 0x530, 0x538)], [9, 3, 1000, 0])
            m.write(bullet + 0x244, 53)
            m.write(bullet + 0x324, 11)
            m.write(bullet + 0x32C, 23)
            for reg, val in [(UC_X86_REG_ESI, bullet), (UC_X86_REG_EDI, actor), (UC_X86_REG_EAX, 9),
                             (UC_X86_REG_EBP, bp), (UC_X86_REG_ESP, m.stack)]:
                m.cpu.reg_write(reg, val)
            m.cpu.emu_start(0x67790B, 0x677A6A, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x677A6A)
            self.assertEqual(m.read(bullet + 0x244), 20)
            self.assertEqual(m.read(bullet + 0x324), (-25) & 0xffffffff if female else 11)
            self.assertEqual(m.read(bullet + 0x32C), 105 if female else 23)
            self.assertEqual(struct.unpack('<f', m.cpu.mem_read(bullet + 0x374, 4))[0], 88.)

    def test_flash(self):
        """执行 71CFB8 对两性两方向全部姿势的时点、旋转、注册顺序、朝向与物件坐标。"""
        m = OriginalGameWindows()
        expected = motion_evidence()
        actor, vtab, obj, clip = (m.manager + i for i in (0, 0x4000, 0x5000, 0x6000))
        m.write(actor, vtab)
        m.write(actor + 0xd8, clip)
        m.write(obj, vtab)
        for slot, value in [(0x98, 401), (0x9c, 281), (0xa0, 7)]:
            addr = m.stop + 4 * slot
            m.write(vtab + slot, addr)
            m.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', value) + b'\xc3')
        # 外围构造器返回同一图形槽，逐次记录其完成时收到的参数。
        for address, code in [(0x401e80, b'\xb8' + struct.pack('<I', obj) + b'\xc3'),
                              (0x40e890, b'\xc2\x0c\0'), (0xade330, b'\x89\xc8\xc2\x04\0'),
                              (0x4ba680, b'\x89\xc8\xc2\x08\0'), (0xad8eb0, b'\xc2\x04\0'),
                              (0x51f090, b'\xc2\x1c\0')]:
            m.cpu.mem_write(address, code)
        for slot, n in [(0xc8, 4), (0x8c, 12)]:
            m.write(vtab + slot, m.stop + slot)
            m.cpu.mem_write(m.stop + slot, bytes([0xc2, n, 0]))

        def capture(cpu, address, _size, _context):
            """只读取原调用栈，保留坐标和方向的计算指令。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == 0xad8eb0:
                shots.append(dict(angle=m.read(args)))
            elif address == 0x51f090:
                shots[-1]['before'] = bool(m.read(args + 20) & 255)
            elif address == m.stop + 0xc8:
                shots[-1]['right'] = m.read(args)
            else:
                shots[-1]['point'] = [m.read(args + k) for k in (0, 4, 8)]

        for address in (0xad8eb0, 0x51f090, m.stop + 0xc8, m.stop + 0x8c):
            m.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
        for job in [2, 5]:
            data = expected[str(job)]
            m.write(actor + 0x2414, int(job == 5))
            for pose, first in enumerate(data['first']):
                m.write(actor + 0x3580, pose)
                for right in [0, 1]:
                    shots = []
                    m.write(actor + 0x35ac, 0)
                    addr = m.stop + 0x1000 + right * 16
                    m.write(vtab + 0xcc, addr)
                    m.cpu.mem_write(addr, bytes([0xb8, right, 0, 0, 0, 0xc3]))
                    for frame, count in [(1, 0), (2, 2), (3, 2)]:
                        m.write(clip + 0xf8, first + frame)
                        m.cpu.reg_write(UC_X86_REG_ESI, actor)
                        m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x1000)
                        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                        m.cpu.emu_start(0x71cfb8, 0x720f07, count=2000)
                        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x720f07)
                        self.assertEqual(len(shots), count)
                    for i, shot in enumerate(shots):
                        entry = data['fire'][pose * 2 + i]
                        x, y, z = entry['offset']
                        self.assertEqual(shot, dict(angle=entry['angle_bits'], before=entry['before'],
                                                   right=right ^ entry['reverse'],
                                                   point=[401 + (x if right else -x), 281 + y, 7 + z]))

    def test_motion(self):
        """核对原生姿势与枪口顺序表的每个字段。"""
        recorded = json.loads((ROOT / 'docs/pvf-script/evidence/at_ranger_dance.json').read_bytes())
        self.assertEqual(recorded, motion_evidence())

    def test_resources(self):
        """核对原脚本、增量 IMG 的实际内容与声音根标签。"""
        source = Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60'
        output = ROOT / 'dnf-client'
        images, scripts, tags = collect(source, output)
        data = json.loads((output / 'at_ranger_dance-resources.json').read_bytes())
        self.assertEqual(data['scripts'], scripts)
        seen = set()
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for part in data['packages']:
            final, original = output / part['output'], source / part['source']
            self.assertEqual(sha(final.read_bytes()), part['sha256'])
            with final.open('rb') as f, original.open('rb') as g:
                names = {v['path'].lower(): v for v in read_index(g, original.stat().st_size, key)}
                for entry in read_index(f, final.stat().st_size, key):
                    name = entry['path'].lower()
                    self.assertNotIn(name, seen)
                    seen.add(name)
                    old = names[name]
                    f.seek(entry['offset'])
                    g.seek(old['offset'])
                    self.assertEqual(sha(f.read(entry['bytes'])), sha(g.read(old['bytes'])), name)
        self.assertEqual(seen, images)
        audio = json.loads((output / 'at_ranger_dance-audio.json').read_bytes())
        self.assertEqual(set(audio['roots']), tags)
        for part in audio['packages']:
            self.assertEqual(sha((output / part['path']).read_bytes()), part['sha256'])

    def test_rust(self):
        """实际运行所有对应测试，空匹配视为失败，宽屏帧和分段记录在独立目录。"""
        # Canvas::save 拒绝覆盖旧图。每次复跑保留各自的宽屏帧，避免读到上次的报告。
        output = ROOT / 'artifacts/at_ranger_dance'
        output.mkdir(parents=True, exist_ok=True)
        base = Path(tempfile.mkdtemp(prefix='replay-', dir=output))
        print(base)
        env = dict(os.environ, RUST_MIN_STACK='16777216', DNF_AT_GUNNER_FRAMES=str(base / 'job5'),
                   DNF_GUNNER_FRAMES=str(base / 'job2'))
        paths = os.environ.get('DNF_AT_RANGER_DANCE_TEST_BINS', '')
        for i, (package, minimum) in enumerate([('dnf-game', 5), ('dnf-client', 2)]):
            args = [paths.split(os.pathsep)[i], 'at_ranger_dance'] if paths else [
                'cargo', 'test', '--locked', '--offline', '-p', package, '--lib', 'at_ranger_dance', '--']
            result = subprocess.run([*args, '--test-threads=1'], cwd=ROOT, env=env,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            print(result.stdout)
            result.check_returncode()
            self.assertGreaterEqual(sum(s.endswith(' ... ok') for s in result.stdout.splitlines()), minimum)
        for job in [2, 5]:
            self.check_frames(base / f'job{job}', job)

    def check_frames(self, root, job):
        """逐一检查两性各五种武器、双朝向起手和双枪口帧、结束态、纹理大小及弹体数量。"""
        for kind in range(5):
            for right in [0, 1]:
                prefix = f'9-{kind}-0-{right}'
                report = json.loads((root / f'{prefix}.json').read_bytes())
                self.assertEqual([report[k] for k in ['job', 'skill', 'kind', 'right']], [job, 9, kind, right])
                self.assertEqual(report['end'], [0] * 4)
                self.assertEqual(report['generators_end'], 0)
                self.assertEqual(report['layers_end'], 0)
                self.assertEqual(report['layers'], 4 if job == 5 else 2)
                self.assertEqual(len(report['objects'][str(22001 + 3 * kind)]), 12)
                frames = report['frames']
                self.assertEqual(frames[0]['state'], 24)
                self.assertEqual(frames[-1]['state'], 0)
                smoke = {v.rsplit('/', 1)[-1] for r in frames for v in r['effects'] if '/musketdust/' in v}
                self.assertEqual(smoke, {'musketdustsmall5.ani', 'musketdustlarge.ani'} if kind == 2 else set())
                self.assertEqual(frames[-1]['counts'], [0] * 4)
                keys = [r for r in frames if r['t'] == report['focus']]
                self.assertEqual(len(keys), 1)
                self.assertGreaterEqual(sum(v.endswith('randomshootfire.ani') for v in keys[0]['effects']), 2)
                for frame in frames:
                    p = root / f"{prefix}-{frame['t']}.png"
                    with p.open('rb') as stream:
                        self.assertEqual(struct.unpack('>II', stream.read(24)[16:]), (854, 480))


if __name__ == '__main__':
    unittest.main()
