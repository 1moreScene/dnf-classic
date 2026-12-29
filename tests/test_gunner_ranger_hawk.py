"""隔离运行原版格挡百分比、反击关窗、双枪创建附加区、反序列化和接枪动作门。"""
import hashlib
import json
import re
import struct
import unittest

from reference_game_windows_exe import ROOT, OriginalGameWindows
from reference_pvf import Archive
from passive_lifecycle_evidence import original_pvf
from item_script_research import registry
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBX,
)


class RangerHawk(unittest.TestCase):
    """只隔离模拟器内的外部技能取值、字符串复制和时钟边界。"""

    @classmethod
    def setUpClass(cls):
        """用同版本原始列表定位脚本，不从已提取的文本建立副本。"""
        cls.pvf = original_pvf()
        cls.paths = {i['id']: i['path'] for i in registry(cls.pvf, 'skill/gunnerskill.lst')}

    def test_source(self):
        """注册工厂和原始输入应与运行中归档一致。"""
        factory = json.loads((ROOT / 'docs/pvf-script/evidence/passive-lifecycle-exe.json').read_text())
        self.assertEqual(hashlib.sha256(self.pvf.data).hexdigest(), factory['pvf_sha256'])
        self.assertEqual(factory['allocated_constructors']['0x601340'], [22254])
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')
        for skill in (10, 26, 51):
            path = self.paths[skill]
            self.assertEqual(self.pvf.read(path), local.read(path))
        manifest = json.loads((ROOT / 'dnf-client/gunner-ranger-hawk-resources.json').read_text())
        for entry in manifest['scripts']:
            src = self.pvf.read(entry['path'])
            self.assertEqual(hashlib.sha256(src).hexdigest(), entry['sha256'])
            self.assertEqual(src, local.read(entry['path']))

    def test_guard(self):
        """用调用方给出的原响应和剩余比例执行 6FD500，覆盖保护、同击多来源和撤销。"""
        m = OriginalGameWindows()
        actor, percent, response = m.manager, m.manager + 0x5000, m.manager + 0x5010
        m.cpu.mem_write(0x4DAB10, b'\xa1' + struct.pack('<I', response) + b'\xc2\x08\x00')
        for base in range(4):
            m.write(response, base)
            for active in (0, 1):
                m.write(actor + 0x35AD, active)
                for before, guard in [(100, 63), (25, 74), (0, 0)]:
                    m.write(actor + 0x35B0, guard)
                    m.write(percent, before)
                    result = m.call(0x6FD500, actor, percent, 0)
                    applied = active and base != 3
                    self.assertEqual(result, 2 if applied else base)
                    self.assertEqual(m.read(percent), min(before, guard) if applied else before)

    def values(self, skill, scene):
        """只读该场景自己的静态列，保留原有列序。"""
        body = self.pvf.read(self.paths[skill]).decode('cp949')
        section = body.split(f'[{scene}]')[1].split(f'[/{scene}]')[0]
        return list(map(int, re.search(r'\[static data\](.*?)\[/static data\]', section, re.S)[1].split()))

    def test_counter_clock(self):
        """保留 7255C7 的状态比较和 7255FF 严格边界，记录原 5619D0 收到的开关。"""
        m = OriginalGameWindows()
        table, actor, skill, clock = (m.manager + i for i in (0, 0x1000, 0x6000, 0x7000))
        m.write(actor, table)
        m.write(table + 0x6A0, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, b'\xb8' + struct.pack('<I', skill) + b'\xc2\x04\x00')
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x562570, bytes.fromhex('8b01c20800'))
        m.cpu.mem_write(0xBC3B90, b'\xa1' + struct.pack('<I', clock) + b'\xc3')
        m.cpu.mem_write(0x5619D0, bytes.fromhex('8b442404894104c20400'))
        for limit in [self.values(26, s)[0] for s in ('dungeon', 'pvp')] + [17]:
            for elapsed in [limit - 1, limit, limit + 1]:
                m.write(actor + 0x1E20, 3)
                m.write(skill, limit, 1)
                m.write(clock, elapsed)
                m.cpu.reg_write(UC_X86_REG_ESI, actor)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(0x7255C7, 0x725615, count=100)
                self.assertEqual(m.read(skill + 4), int(elapsed < limit))

    def test_double_fields(self):
        """原 5E0940、4F2E70 直接写 20 字节，交还原 66282C 字段读取和命中计时器。"""
        m = OriginalGameWindows()
        actor, skill, buffer = m.manager, m.manager + 0x6000, m.manager + 0x7000
        m.cpu.mem_write(0x562570, bytes.fromhex('8b4424048b0481c20800'))
        m.cpu.mem_write(0xC5ABCD, bytes.fromhex('31c0c3'))
        m.cpu.mem_write(0x403410, bytes.fromhex('c20800'))
        m.write(0xFC5CAC, 20, buffer, 0)
        for static in [self.values(51, s) for s in ('dungeon', 'pvp')] + [list(range(121, 141))]:
            m.write(skill, *static)
            for stage in range(3):
                for n in (0, 1):
                    angle = (stage - 1) * static[4]
                    m.write(actor + 0x3AC8, stage, angle)
                    m.write(m.stack - 0x28, n)
                    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
                    m.cpu.reg_write(UC_X86_REG_ESI, actor)
                    m.cpu.reg_write(UC_X86_REG_EDI, skill)
                    m.cpu.emu_start(0x71FCB1, 0x71FDF9, count=1000)
                    self.assertEqual(m.read(0xFC5CB4), 20)
                    yaw = angle + (2*n-1) * (static[5+stage] // 2)
                    values = [n, stage, yaw, static[0], static[14+stage], static[1],
                              static[2] // 2, static[3] // 2, static[8+stage], static[11+stage], static[19]]
                    self.assertEqual(m.cpu.mem_read(buffer, 20), struct.pack('<BBh8H', *values))
                    m.cpu.reg_write(UC_X86_REG_EDI, buffer)
                    m.cpu.emu_start(0x66282C, 0x6629D1, count=1000)
                    self.assertEqual(m.read(0xFC5CBC), 20)
                    offsets = [0x87C, 0x880, 0x88C, 0x890, 0x894, 0x898, 0x89C, 0x8A0, 0x884, 0x8A4]
                    self.assertEqual([m.read(actor+i) for i in offsets], [n & 0xffffffff for n in values[:-1]])
                    self.assertAlmostEqual(struct.unpack('<f', m.cpu.mem_read(m.stack+12, 4))[0], values[-1] * 0.01, places=5)

    def test_catch(self):
        """原 6FFAC0 给出接枪候选动作，普攻时追加检查射击的技能来源。"""
        m = OriginalGameWindows()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for state in range(48):
            for skill in [-1, 5, 11, 20]:
                m.write(m.manager + 0x1E20, state)
                m.write(m.manager + 0x3414, skill)
                allowed = m.call(0x6FFAC0, m.manager) & 0xff
                self.assertEqual(bool(allowed), state in (0, 3, 11) or state == 8 and skill in (-1, 11))


if __name__ == '__main__':
    unittest.main()
