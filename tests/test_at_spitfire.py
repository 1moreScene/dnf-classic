"""从正式 SKL 到 4FA3A0，独立复查 EMP 数据、定点坐标和本地重包。"""
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
from npk_img_probe import filename_key, read_index


class EmpCast(unittest.TestCase):
    """以真实 EXE 读列及序列化代码检验 Rust 入口所用的 23 字节格式。"""

    @classmethod
    def setUpClass(cls):
        """同一份女枪 SKL，在两个场景各自读取等级表，PvP 不重写静态列。"""
        cls.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        body = cls.pvf.read('skill/atgunner/empstorm.skl')
        assert hashlib.sha256(body).hexdigest() == '064409a27099d12d2047bf716a6d0de958a9c9c1c76b27097f5a7b0f6471a160'
        cls.static = list(map(int, body.split(b'[static data]')[1].split(b'[/static data]')[0].split()))
        cls.rows = {}
        for tag in (b'dungeon', b'pvp'):
            raw = body.split(b'[' + tag + b']')[1].split(b'[level info]')[1].split(b'[/level info]')[0]
            cols, *v = map(int, raw.split())
            assert cols == 4
            cls.rows[tag] = [v[i:i+cols] for i in range(0, len(v), cols)]

    def native(self, right, rank, row, static, phase=1, controlling=True):
        """运行 7199D2、4D9B00、四种写入器与 4FA8F0。替代角色、所有者修正、数值查询与最终工厂。"""
        m = OriginalGameWindows()
        table, actor, skill, buf = [m.manager + n for n in (0, 0x2000, 0x9000, 0xb000)]
        m.write(actor, table)
        m.write(actor+0x2cf0, phase)
        m.write(actor+0x2cfc, 98)
        m.write(0xfc5cac, 256, buf, 0)
        for offset, value, pop in ((0x174, 0, 0), (0x68, 1, 0), (0x1dc, 60, 0), (0x6a0, skill, 4),
                                    (0xcc, right, 0), (0x98, 400, 0), (0x9c, 230, 0), (0xa0, 7, 0)):
            stub = m.cursor
            m.cursor += 32
            m.write(table+offset, stub)
            m.cpu.mem_write(stub, struct.pack('<BIBH', 0xb8, value, 0xc2, pop))
        m.write(table+0x2cc, 0x4fa8f0)
        for addr, code in ((0x402180, '8b01c3'), (0x4a8e70, 'b001c3' if controlling else '31c0c3'),
                           (0x562570, 'c20800'), (0x562760, 'c21800'), (0x4fa3a0, 'c3')):
            m.cpu.mem_write(addr, bytes.fromhex(code))
        calls, levels, sent = [], [], []

        def observe(cpu, address, size, user):
            """记录原调用的参数顺序，并在离开受测函数区间时停止。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if address in (0x562570, 0x562760):
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), skill)
                col = m.read(sp+4)
                if address == 0x562570:
                    self.assertEqual(m.read(sp+8), actor)
                    calls.append(col)
                    result = static[col]
                else:
                    args = [m.read(sp+4*i) for i in range(2, 7)]
                    self.assertEqual(args, [rank, actor, 60, 60, 13])
                    levels.append(col)
                    result = row[col]
                cpu.reg_write(UC_X86_REG_EAX, result)
            if address == 0x4fa3a0:
                args = [m.read(sp+4*i) for i in range(1, 13)]
                self.assertEqual(args[0], actor)
                sent.append((args[1:9], bytes(cpu.mem_read(args[9], args[8]))))
                cpu.emu_stop()
            if address in (0x71a1b4, 0x719a04):
                if address == 0x719a04:
                    self.assertEqual(m.read(sp), 0xdd6d54)
                cpu.emu_stop()

        m.cpu.hook_add(UC_HOOK_CODE, observe)
        for reg, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, skill), (UC_X86_REG_EBX, rank),
                           (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-512)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(0x7199d2, 0x719ba7, count=1500)
        self.assertIn(m.cpu.reg_read(UC_X86_REG_EIP), (0x71a1b4, 0x719a04, 0x4fa3a0))
        return levels, calls, sent

    def test_prepare_and_cross_shoot(self):
        """原 728523 的地面状态、技能消费与投掷动作，以及 71EB8E 的男女枪口差。"""
        m = OriginalGameWindows()
        table, actor, skill, state = [m.manager + n for n in (0, 0x2000, 0x9000, 0xb000)]
        m.write(actor, table)
        calls = {}
        for offset, value, pop in ((0x760, 1, 8), (0x78c, 1, 16), (0x6a0, skill, 4),
                                   (0x670, 3, 4), (0xcc, 1, 0), (0x98, 400, 0), (0x9c, 230, 0), (0xa0, 7, 0)):
            calls[offset] = m.cursor
            m.write(table+offset, m.cursor)
            m.cpu.mem_write(m.cursor, struct.pack('<BIBH', 0xb8, value, 0xc2, pop))
            m.cursor += 32
        for addr, code in ((0x402180, '8b01c3'), (0x56b360, '31c0c3'), (0x562520, 'c20800'),
                           (0x562570, 'c20800'), (0x405fb0, 'c20400'), (0x407070, 'c20400')):
            m.cpu.mem_write(addr, bytes.fromhex(code))

        def sample(cpu, address, size, user):
            """测试只替代技能查询与容器写入，在状态请求前截取对应向量。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if address == calls[0x78c]:
                self.assertEqual([m.read(sp+i*4) for i in range(1, 5)], [98, 1, 1, 1])
            if address == 0x562520:
                self.assertEqual((m.read(sp+4), m.read(sp+8)), (actor, 3))
                cpu.reg_write(UC_X86_REG_EAX, cast_ms)
            elif address == 0x562570:
                self.assertEqual((m.read(sp+4), m.read(sp+8)), (0, actor))
                cpu.reg_write(UC_X86_REG_EAX, duration)
            elif address == 0x407070:
                vector.append(m.read(m.read(sp+4)))
            elif address == 0x728662:
                self.assertEqual([m.read(sp+i*4) for i in range(5)], [10, m.stack-0x1c0, 1, 0, 0])
                cpu.emu_stop()

        m.cpu.hook_add(UC_HOOK_CODE, sample)
        for current, cast_ms, duration in ((0, 800, 500), (11, 743, 629), (8, 0, 0), (10, 0, 0)):
            vector = []
            m.write(state, current)
            for reg, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, state), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-2048)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x728523, 0x72867b, count=400)
            self.assertEqual(vector, [0, 0, 98, cast_ms, duration, 1, 4, 4] if current in (0, 11) else [])
        for female in (0, 1):
            m.write(actor+0x2414, female)
            m.write(actor+0x1e20, 31)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-2048)
            m.cpu.emu_start(0x71eb8e, 0x71ebc0, count=400)
            self.assertEqual([m.read(m.stack-v) for v in (0x1c, 0x28, 0x14)], [465, 230, 7+(94 if female else 115)])

    def test_entry(self):
        """真实准备语音、控制门与无效阶段不发射。"""
        for phase, control in ((0, True), (1, False), (2, True)):
            self.assertEqual(self.native(0, 1, [], [], phase, control), ([], [], []))

    def test_release(self):
        """固定实测列序，覆盖等级、竞技场源表和不同静态参数；竞技换算另由 Rust 登记场景验证。"""
        for mode, rank, right in ((b'dungeon', 1, 0), (b'dungeon', 2, 1), (b'pvp', 1, 1), (b'pvp', 20, 0)):
            row = self.rows[mode][rank-1]
            static = self.static if rank != 2 else [500, 2, 101, 97, 553, 193, 2345, 9765]
            levels, calls, sent = self.native(right, rank, row, static)
            self.assertEqual(levels, [0, 1, 2, 3])
            self.assertEqual(calls, [6, 1, 2, 7, 4, 5])
            x = 400 + (1 if right else -1)*static[5]
            self.assertEqual(sent, [([22278, 0, x, 230, 7+static[4], right, 0, 23],
                                     struct.pack('<4fHBHH', *row, static[6], static[1], static[2], static[7]))])

    def test_stationary_arrival(self):
        """944F66 的定点物件直接取 15h 的有符号位置，+374 收完整附加区，与本机 PTL 时间无关。"""
        for direction, point, extra in [(0, (-321, 329, 9), bytes.fromhex('6400')),
                                        (1, (1064, 340, 0), bytes.fromhex('6400c2ff'))]:
            m = OriginalGameWindows()
            reader, item, stream, sprite = [m.manager+n for n in (0, 0x1000, 0x2000, 0x3000)]
            m.write(stream, reader)
            m.write(sprite, item)
            stubs = {}
            for base, offset, pop in [(reader, 0x50, 4), (reader, 0x54, 4), (reader, 0x68, 4),
                                      (item, 0xc8, 4), (item, 0x8c, 12), (item, 0xcc, 0),
                                      (item, 0x4c, 0), (item, 0x374, 8)]:
                m.write(base+offset, m.cursor)
                stubs[m.cursor] = offset
                m.cpu.mem_write(m.cursor, struct.pack('<BH', 0xc2, pop))
                m.cursor += 32
            for addr in [0x522c60, 0x521b70]:
                m.cpu.mem_write(addr, bytes.fromhex('c20400'))
            pending = iter(point)
            seen = []

            def consume(cpu, addr, size, user):
                """替代消息源读取、外部运动实例和物件虚方法，只观察实参。"""
                offset = stubs.get(addr)
                if offset is None:
                    return
                sp = cpu.reg_read(UC_X86_REG_ESP)
                at = m.read(sp+4)
                if offset == 0x50:
                    cpu.mem_write(at, bytes([direction]))
                elif offset == 0x54:
                    cpu.mem_write(at, struct.pack('<h', next(pending)))
                elif offset == 0x68:
                    cpu.mem_write(at, extra)
                    cpu.reg_write(UC_X86_REG_EAX, len(extra))
                elif offset == 0xc8:
                    seen.append(at)
                elif offset == 0x8c:
                    seen.append(struct.unpack('<3i', cpu.mem_read(sp+4, 12)))
                elif offset == 0x374:
                    seen.append(bytes(cpu.mem_read(at, m.read(sp+8))))
                else:
                    cpu.reg_write(UC_X86_REG_EAX, direction if offset == 0xcc else sprite)

            m.cpu.hook_add(UC_HOOK_CODE, consume)
            for reg, value in ((UC_X86_REG_ESI, stream), (UC_X86_REG_EDI, sprite),
                               (UC_X86_REG_EBX, 0), (UC_X86_REG_EBP, m.stack),
                               (UC_X86_REG_ESP, m.stack-512)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x944f66, 0x945011, count=300)
            self.assertEqual(seen, [direction, point, extra])

    def test_appendage_trigger(self):
        """执行 9447B5 所用的 946CF0 → 5D3170，核对附加有效性、时钟、终止和直击参数。"""
        m = OriginalGameWindows()
        table, app, victim, attacker, bolt = [m.manager + n for n in (0, 0x1000, 0x2000, 0x3000, 0x4000)]
        m.write(app, table, victim)
        m.write(app+0x70, bolt, 0, 0, 2, -1, 100)
        # 受体附加表包含一个空槽和本次 4Eh。仅替换有效性开关，保留 +24 的原始函数。
        group, entries = m.manager + 0x5000, m.manager + 0x6000
        m.write(group + 4, entries, entries + 8)
        m.write(entries, 0, app)
        m.write(table + 0x24, m.read(0xDBF860))
        m.write(table + 0x68, m.cursor)
        m.cpu.mem_write(m.cursor, bytes.fromhex('8b4118c3'))
        m.cursor += 32
        m.write(victim, table)
        m.write(attacker, table)
        m.write(table+0x64, m.cursor)
        m.cpu.mem_write(m.cursor, bytes.fromhex('c20400'))
        m.cursor += 32
        for offset, value in ((0xf0, 87), (0x98, 405), (0x9c, 247), (0xa0, 4)):
            m.write(table+offset, m.cursor)
            m.cpu.mem_write(m.cursor, struct.pack('<BIB', 0xb8, value, 0xc3))
            m.cursor += 32
        m.write(table+0x2c, m.cursor)
        for addr, code in ((m.cursor, 'c20400'), (0xc5ba03, 'c3'), (0x4a8e70, 'c3'),
                           (0xbc3b90, '8b01c3'), (0x46ff80, 'c20c00'), (0x470250, 'c3'), (0x4faf50, 'c3')):
            m.cpu.mem_write(addr, bytes.fromhex(code))
        contacts, dispatch, expired = [], [], []

        def observe(cpu, address, size, user):
            """受测状态同时读取 RTTI、对象类别、受体的控制权和时钟。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if address == m.cursor:
                self.assertEqual(m.read(sp+4), 0x21)
                cpu.reg_write(UC_X86_REG_EAX, passive)
            elif address == 0xc5ba03:
                self.assertEqual(m.read(sp+16), 0xfe21d0)
                cpu.reg_write(UC_X86_REG_EAX, int(index == 22279))
            elif address == 0x4a8e70:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), victim)
                cpu.reg_write(UC_X86_REG_EAX, control)
            elif address == 0x46ff80:
                contacts.append([m.read(sp+4*i) for i in (1, 2, 3)])
            elif address == 0x4faf50:
                dispatch.append([m.read(sp+4*i) for i in (1, 2, 4, 5)])
            elif address == m.read(table+0x64):
                expired.append(m.read(sp+4))

        m.cpu.hook_add(UC_HOOK_CODE, observe)
        index, passive, control = 22005, 1, 1
        m.write(attacker+0x1d8, index)
        m.write(app+8, 100)
        m.write(app+0x18, 0)
        m.call(0x946cf0, group, attacker, 0, 0)
        self.assertFalse(dispatch)
        self.assertEqual(m.read(app+0x78), 0)
        m.write(app+0x18, 1)
        for index, passive, stuck, elapsed, control, count in (
                (22280, 1, 0, 98, 1, 0), (22279, 1, 0, 100, 1, 0),
                (46002, 1, 0, 100, 1, 0), (22280, 0, 0, 100, 1, 0),
                (22280, 1, 1, 100, 1, 0), (22005, 1, 0, 100, 1, 1),
                (22280, 1, 0, 199, 1, 1), (22281, 1, 0, 200, 0, 2)):
            m.write(attacker+0x1d8, index)
            m.write(app+8, elapsed)
            m.call(0x946cf0, group, attacker, 0, stuck)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual(m.read(app+0x78), count)
        self.assertEqual(contacts, [[405, 247, 47]])
        self.assertEqual(dispatch, [[bolt, victim, 0, 1]])
        self.assertEqual(expired, [0])
        self.assertEqual(m.read(app+0x80), 200)

    def test_resources(self):
        """检查 PVF 脚本及 IMG、WAV 清单与已挂载 NPK 的目录、文件散列。"""
        path = ROOT / 'dnf-client'
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for suffix in ('resources', 'audio'):
            manifest = json.loads((path / f'at_spitfire-{suffix}.json').read_bytes())
            for row in manifest.get('scripts', []):
                self.assertEqual(hashlib.sha256(self.pvf.read(row['path'])).hexdigest(), row['sha256'])
            for pack in manifest['packages']:
                package = path / (pack.get('output') or pack['path'])
                self.assertEqual(hashlib.sha256(package.read_bytes()).hexdigest(), pack['sha256'])
                with package.open('rb') as stream:
                    actual = read_index(stream, package.stat().st_size, key)
                declared = [v['path'] if isinstance(v, dict) else v for v in pack['entries']]
                self.assertCountEqual([v['path'].lower() for v in actual], [v.lower() for v in declared])


def replay():
    """运行实际 Rust 用例和宽屏回放，拒绝筛选后没有任何用例的成功返回。"""
    output = ROOT / 'artifacts/at_spitfire/frames'
    runner = os.environ.get('DNF_AT_SPITFIRE_CARGO', 'cargo')
    env = dict(os.environ, DNF_AT_SPITFIRE_FRAMES=str(output),
               DNF_SPITFIRE_FRAMES=str(output / 'weapon'), DNF_AT_SPITFIRE_TOUCH=str(output / 'touch'))
    binary = [os.environ.get(f'DNF_AT_SPITFIRE_{key}') for key in ('GAME', 'CLIENT')]
    commands = [[str(Path(exe).resolve()), 'at_spitfire'] for exe in binary] if all(binary) else [
        [runner, 'test', '--offline', '--locked', '-p', 'dnf-game', '-p',
         'dnf-client', '--lib', 'at_spitfire', '--']]
    count = 0
    for command in commands:
        result = subprocess.run([*command, '--nocapture', '--test-threads=2'], cwd=ROOT,
                                env=env, stdout=subprocess.PIPE, text=True)
        print(result.stdout)
        result.check_returncode()
        count += len(re.findall(r'test result: ok\. [1-9]\d* passed', result.stdout))
    assert count == 2
    check_frames(output)


def check_frames(output):
    """检查全部逻辑尺寸与退场，在使用已链接的测试程序时也可单独运行。"""
    for skill, width in ((98, 854), (98, 1067), (78, 1067)):
        for right in (0, 1):
            stats = json.loads((output / f'{skill}-{width}-{right}.json').read_bytes())
            assert len(stats['frames']) >= 4
            assert all(o == 22279 for o in stats['frames'][-1]['objects'])
            assert stats['shots' if skill == 78 else 'peak_particles'] > 0
            for frame in stats['frames']:
                data = (output / (frame['name']+'.png')).read_bytes()
                assert struct.unpack('>II', data[16:24]) == (width, 480)
    for width in (854, 1067):
        for right in (0, 1):
            for stage in ('ready', 'bullet', 'flight', 'appear', 'area', 'sustain', 'disappear', 'fade', 'end'):
                found = list(output.glob(f'53-{width}-{right}-{stage}-*.png'))
                assert found, (width, right, stage)
                for path in found:
                    assert struct.unpack('>II', path.read_bytes()[16:24]) == (width, 480)


if __name__ == '__main__':
    if os.environ.get('DNF_AT_SPITFIRE_REPLAY'):
        replay()
    unittest.main()
