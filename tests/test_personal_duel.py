"""从临时存档进普通频道，核对 M 窗口的战绩、胜率与换角清理。"""
from contextlib import closing
import mysql_database
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_physics_exe import OriginalPhysics
import test_characters as chars
from test_options import ENTER, RETURN, save, tap
from test_town import TownReference


def native_rate(wins, losses):
    """隔离执行 A06780，包括按 EB4384 格式写入测宽缓冲区的原版 CRT。"""
    machine = OriginalPhysics()
    cpu = machine.cpu
    stack = 0x20F0000
    cpu.mem_write(stack, struct.pack('<III', machine.stop, wins, losses))
    machine.write_i(machine.obj + 8, machine.owner)
    machine.write_i(0x116A524, machine.table)
    # 不调用图形设备。保留随后写入同一百分数的 401CD0 → 401080 → C5ABE8。
    machine.write_i(machine.table, machine.owner_table)
    machine.write_i(machine.owner_table + 0x58, machine.stop + 0x200)
    cpu.mem_write(machine.stop + 0x200, b'\xc3')
    # 仅为 C70F78 提供当前线程默认 locale，C5AC58 初始化原浮点格式化函数表。
    thread = machine.obj + 0x1000
    machine.write_i(thread + 0x64, machine.read_i(0x10827FC))
    cpu.mem_write(0xC65751, b'\xb8' + struct.pack('<I', thread) + b'\xc3')
    cpu.reg_write(UC_X86_REG_ESP, stack)
    cpu.emu_start(0xC5AC58, 0xC5AC8F, count=16)
    cpu.reg_write(UC_X86_REG_ECX, machine.obj)
    cpu.reg_write(UC_X86_REG_FPCW, 0x27F)
    cpu.emu_start(0xA06780, 0xA0680D, count=100000)
    if cpu.reg_read(UC_X86_REG_EIP) == machine.stop + 1:
        return None
    assert cpu.reg_read(UC_X86_REG_EIP) == 0xA0680D
    return cpu.mem_read(stack - 4 - 0x200, 0x200).decode('utf-16le').split('\0', 1)[0]


class PersonalDuel(unittest.TestCase):
    """同一连接依次登录不同角色，第一次进城就打开个人信息。"""
    setUp = chars.CharacterTests.setUp
    start = chars.CharacterTests.start
    stop = chars.CharacterTests.stop
    tearDown = chars.CharacterTests.tearDown
    peer = chars.CharacterTests.peer
    ui = chars.CharacterTests.ui

    def test_record_and_switch(self):
        """覆盖除法精度、宽段位、长战绩、全败、全胜及零场不显示。"""
        # 56D590 的普通段位取 0～29，右边缘取两张 IMG 对应帧的 trim_x + width 最大值。
        # 甲的商若提前写回 f32 会少 0.01，乙的 3.125% 可区分原 CRT 和向偶数舍入。
        rows = [('甲', 47, 113, 0, 35), ('乙', 12345, 12345 * 31, 21, 39),
                ('丙', 0, 1, 29, 36), ('丁', 1, 0, 0, 35), ('戊', 0, 0, 0, 35)]
        owner = self.peer()
        owner.roster()
        actions = ENTER.copy()
        for index, (suffix, *_) in enumerate(rows):
            self.assertEqual(owner.create('战绩' + suffix)[0], bytes([1]))
            if index:
                actions += [tap('M')] + RETURN + [tap('ArrowRight'), tap('Enter'), dict(type='wait_server')]
            actions += [tap('M'), save(suffix)]
        owner.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            for suffix, wins, losses, grade, _ in rows:
                db.execute('UPDATE characters SET pvp_grade=? WHERE name=?', (grade, '战绩'+suffix))
                if wins or losses:
                    db.execute('INSERT INTO pvp_record SELECT character_id,?,? FROM characters WHERE name=?',
                               (wins, losses, '战绩'+suffix))
        points = self.ui(actions)[0]['checkpoints']
        reference = TownReference()
        for suffix, wins, losses, grade, edge in rows:
            with self.subTest(suffix=suffix):
                point = points[suffix]
                self.assertEqual(point['flow']['characters'][point['flow']['selected']]['pvp_grade'], grade)
                states = dict(zip(point['control_names'], point['ui']['states']))
                self.assertIn('战绩'+suffix, states['personal:name']['text'])
                rank_x = states['personal:rank']['position'][0]
                expected = native_rate(wins, losses)
                if expected is None:
                    self.assertNotIn('personal:duel-counts', states)
                    self.assertNotIn('personal:duel-rate', states)
                    continue
                counts, rate = states['personal:duel-counts'], states['personal:duel-rate']
                self.assertEqual(counts['text'], f'{wins}胜 {losses}败')
                self.assertEqual(rate['text'], expected)
                self.assertGreater(counts['position'][0], rank_x + edge)
                self.assertGreater(rate['position'][0], counts['position'][0] + reference.text_width(counts['text']))
                self.assertLessEqual(rate['position'][0] + reference.text_width(expected), rank_x - 45 + 262)
