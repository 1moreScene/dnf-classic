"""用同版本原指令核对怪物 MP 上限、恢复、分时交付以及 ATK 两个 drain 开关的分派范围。"""
from pathlib import Path
import hashlib
import itertools
import json
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE, UC_HOOK_MEM_READ
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_attack_info_exe import OriginalAttackInfo
from reference_mp_exe import OriginalMp
from exe_disasm import ROOT, load_pe
from test_character_mp import fixture
from test_monster_health import OriginalHealth

DATA = Path(__file__).resolve().parents[1] / 'docs/resources/evidence/monster-mp.json'


def native_attributes(level, base, low, high):
    """沿用怪物能力表夹具，继续执行 MP 复制、两个恢复端点插值和属性写回段。"""
    m = OriginalHealth()
    m.base([[level, 1, 2, 3, 4, 5, base, 7, 8, 9, 10]], 0, level, (30, 50))
    m.field(m.attr + 0x20, 1.)
    m.field(m.mob + 0x5b4, low)
    m.field(m.mob + 0x5bc, high)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x800)
    m.cpu.reg_write(UC_X86_REG_ECX, m.module)
    m.cpu.reg_write(UC_X86_REG_EBX, m.attr)
    m.cpu.reg_write(UC_X86_REG_EDI, m.read(m.stack + 0x800 - 0x14))
    m.execute(0x926e61, 0x926eab)
    # 略过独立的 HP 端点插值，后续仍由原指令读取 MP 端点及属性。
    m.cpu.reg_write(UC_X86_REG_EAX, 0)
    m.execute(0x927c8a, 0x927eba)
    rate = m.call(0x402180, m.attr + 0x218)
    return [m.call(0x7a6db0, m.obj), struct.unpack('<i', struct.pack('<I', rate))[0]]


class NativeBurn(OriginalMp):
    """只替换效果时钟，保留 BC7400、累计值、控制请求与写回方法。"""

    def external(self, cpu, address, size, data):
        """区分效果的 +8 计时器和活动对象 +20 时钟。"""
        if address == 0xbc3b90 and cpu.reg_read(UC_X86_REG_ECX) == self.effect + 8:
            cpu.reg_write(UC_X86_REG_EAX, self.elapsed)
            return
        super().external(cpu, address, size, data)

    def trace(self):
        """控制者离开后又重新接管同一实例，检查丢失控制期间的整数差额。"""
        self.effect = 0x2071000
        self.run(fixture())
        self.calls = []
        self.write_i(self.effect + 4, self.actor)
        for offset, value in [(0x70, -20), (0x78, 1000), (0x80, 0)]:
            self.protect(self.effect + offset, value)
        out = []
        for now, controlled in [(250, True), (500, False), (750, True), (1100, True)]:
            self.elapsed = now
            self.environment['actor_elapsed_ms'] = now
            self.write_i(0x10dc134, self.actor if controlled else 0)
            self.cpu.reg_write(UC_X86_REG_ESI, self.effect)
            self.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
            self.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
            self.cpu.emu_start(0x5afbe5, 0x5afc93, count=100000)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x5afc93
            out.append([now, controlled, self.call(0x7a6da0, [], receiver=self.actor)])
        return out


class MonsterMpTests(unittest.TestCase):
    """同一批原始输出也供 Rust 测试读取。"""

    def test_monster_virtual_methods(self):
        """用原型 getter 定位此版怪物表，核对属性、读写、请求和自动恢复入口。"""
        raw, image, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        methods = {0x368: 0x7a6880, 0x414: 0x4bec30, 0x418: 0x4bf320,
                   0x41c: 0x7a6da0, 0x420: 0x7a6db0, 0x59c: 0x4bca10}
        tables = []
        for name, _, rva, size, start in sections:
            if name.rstrip(b'\0') != b'.data':
                continue
            for match in re.finditer(re.escape(struct.pack('<I', 0x7ae9b0)), raw[start:start+size]):
                tables.append(image + rva + match.start() - 0x5d8)
        self.assertEqual(len(tables), 281)
        self.assertIn(0xdf48a4, tables)
        for address in tables:
            for slot, target in methods.items():
                self.assertEqual(struct.unpack_from('<I', raw, offset(address + slot))[0], target)

    def test_original_attributes_and_control(self):
        """检查端点、负数、单精度边界和控制权来回切换。"""
        data = json.loads(DATA.read_text(encoding='utf-8'))
        for row in data['attributes']:
            self.assertEqual(native_attributes(*row[:4]), row[4:])
        self.assertEqual(NativeBurn().trace(), data['control'])

    def test_drain_dispatch(self):
        """监测原版资源分派是否读 +1A4/+1AC，三个出口各自独立。"""
        m = OriginalAttackInfo(typed=True)
        address = m.code + 0x6c00
        m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', m.attack) + b'\xc3')
        m.write_i(m.actor_table + 0x1a8, address)
        reads = []

        def observe(cpu, access, address, size, value, data):
            """只采集资源分派期间的字段访问。"""
            reads.append(address)

        def stop(cpu, address, size, data):
            """到达实例构造或直接扣血之前停止。"""
            cpu.emu_stop()

        for exit_address in (0x4c1cc3, 0x4c1d0e, 0x4c1d60):
            m.cpu.hook_add(UC_HOOK_CODE, stop, begin=exit_address, end=exit_address)
        kinds = {'[blow]': 0x4c1d60, '[cut]': 0x4c1d60, '[etc]': 0x4c1d60,
                 '[burn]': 0x4c1cc3, '[mana burn]': 0x4c1d0e}
        for kind, hp, mp in itertools.product(kinds, (0, 1), (0, 1, 100)):
            m.install([(5, '[HP drain]'), (2, hp), (5, '[MP drain]'), (2, mp),
                       (5, '[hit info]'), (7, kind), (7, '[blood]'), (2, 0), (2, 1)])
            hook = m.cpu.hook_add(UC_HOOK_MEM_READ, observe,
                                  begin=m.attack + 0x1a4, end=m.attack + 0x1b3)
            m.cpu.reg_write(UC_X86_REG_EDI, m.actor)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
            m.cpu.emu_start(0x4c1caa, 0x4c1d61, count=1000)
            m.cpu.hook_del(hook)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), kinds[kind])
            self.assertEqual(reads, [])
