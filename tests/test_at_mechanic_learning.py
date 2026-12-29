"""对照女枪 120 条 SKL、CHR、导师和 96 锁定的实际 x86 收发与 Rust 消费者。"""
from functools import cache
import hashlib
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from item_script_research import decode, registry
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive, CITRIS_SHA256
from version_manifest import load_sources


def numbers(text, tag):
    """只取指定标签紧随的数字，不跨越未声明的块。"""
    matched = re.search(re.escape('[' + tag + ']') + r'[` ]*([\d -]*)', text)
    return list(map(int, matched[1].split())) if matched else []


def names(path):
    """原始汉化表用 GBK 保存，按第一处分隔符查找名称。"""
    return dict(line.split('>', 1) for line in path.read_bytes().decode('gbk').splitlines() if '>' in line)


@cache
def originals():
    """比较原始归档与项目使用的相应条目，单次读取后只缓存文本。"""
    root = load_sources()['client']
    original = Archive.open(root / 'Script.pvf')
    assert hashlib.sha256(original.data).hexdigest() == CITRIS_SHA256
    game = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def same(path):
        """注册表指向的源脚本必须与运行时读取的条目逐字节一致。"""
        raw = original.read(path)
        assert raw == game.read(path), path
        return raw

    def read(path):
        """规格测试只合并脚本空白，不修改声明顺序或行内符号。"""
        return ' '.join(decode(same(path))[1].split())

    for part in ('skill', 'character'):
        path = f'Strings/{part}.txt'
        assert (root / path).read_bytes() == (ROOT / 'dnf-client' / path).read_bytes()
    labels = names(root / 'Strings/skill.txt')
    chars = names(root / 'Strings/character.txt')
    assert [chars['growtype_name_' + str(i)] for i in (40, 43)] == ['机械师', '机械之心']
    assert '5 `ATGunnerSkill.lst`' in read('skill/skilllist.lst')
    lst = 'skill/atgunnerskill.lst'
    same(lst)
    rows = {}
    for row in registry(original, lst):
        text = read(row['path'])
        key = re.search(r'\[name\] <12::([^>]+)>', text)[1]
        assert row['id'] not in rows
        rows[row['id']] = (labels[key], text)
    assert len(rows) == 120
    for group in ('appear', '', 'full'):
        for i in range(1, 4):
            same(f'character/gunner/effect/animation/g0/lockonmark{group}{i}.ani')
    assert '`g0 lock on lock on term` 180' in read('data/skill/gunner.sd')
    teachers = {k: read(f'npc/{k}.npc') for k in ('albert', 'kiri', 'seria', 'seria_tutorial')}
    return rows, read('character/gunner/atgunner.chr'), teachers


def purchases(rows):
    """独立计算角色等级 60、无达人之契约且每项从零起算的上限、可购级数、累计 SP。"""
    expected = {}
    for index, (_, text) in rows.items():
        normal = numbers(text, 'growtype maximum level')
        second = numbers(text, 'second growtype maximum level')
        if index >= 169 or not normal:
            continue
        limit = max(normal[3], second[6] if second else 0)
        if limit <= 0:
            continue
        steal = numbers(text, 'steel learning skill')
        foreign = 3 not in numbers(text, 'skill fitness growtype') and bool(steal and steal[0])
        price = numbers(text, 'purchase cost')
        fitness = numbers(text, 'growtype fitness')
        start, = numbers(text, 'required level')
        step, = numbers(text, 'required level range') or [0]
        if foreign:
            start += steal[3]
        cost = total = 0
        for level in range(limit):
            if start + step * level > 60:
                break
            charge = price[min(level, len(price) - 1)]
            if fitness:
                charge = charge * (100 - fitness[3]) // 100
            if foreign:
                # 91D180 乘原单精度百分数后再截断到整数。
                charge = max(1, int(struct.unpack('<f', struct.pack('<f', 0.01))[0] * steal[2] * charge))
            cost += charge
            total += 1
        expected[index] = (limit, total, cost)
    return expected


class AtMechanicLearning(unittest.TestCase):
    """从原数据独立求适用列，并与实际加载和交易结果交叉核对。"""

    def test_original(self):
        """转职与觉醒入口、同指令、导师范围、专精与原名。"""
        rows, chr_text, teachers = originals()
        grow = chr_text.split('[growtype 4]', 1)[1].split('[growtype 5]', 1)[0]
        self.assertEqual(numbers(grow, 'skill'), [187, 1, 183, 5, 46, 1, 7, 1, 12, 1, 27, 1, 56, 1, 91, 1])
        self.assertEqual(numbers(grow, 'awakening skill'), [95, 1])
        self.assertEqual(numbers(teachers['albert'], 'at gunner'), [2, 11, 40, 42])
        for teacher in ('seria', 'seria_tutorial'):
            self.assertIn(183, numbers(teachers[teacher], 'common'))
            self.assertNotIn(187, numbers(teachers[teacher], 'common'))
        buy = purchases(rows)
        self.assertEqual(len(buy), 39)
        self.assertTrue(set(buy) - {2, 11, 40} <= set(numbers(teachers['kiri'], 'at gunner')))
        for index, cap in ((95, 10), (96, 20)):
            t = rows[index][1]
            self.assertEqual(numbers(t, 'growtype maximum level'), [0] * 5)
            self.assertEqual(numbers(t, 'second growtype maximum level'), [0] * 6 + [cap, 0, 0, 0])
            self.assertEqual(numbers(t, 'skill fitness growtype'), [])
            self.assertEqual(numbers(t, 'skill fitness second growtype'), [1])
        self.assertEqual(buy[95], (10, 6, 180))
        self.assertEqual(buy[96], (20, 7, 350))
        self.assertEqual(numbers(rows[96][1], 'pre required skill'), [81, 7])
        self.assertEqual(numbers(rows[96][1], 'consume item'), [3037, 5, 5])
        for index in 40, 79:
            self.assertIn('[command] (LEFT) , (RIGHT) , (SKILL) [/command]', rows[index][1])
        self.assertEqual(numbers(rows[91][1], 'static data'), [100, 500, 20, 0, 24, 12, 10, 5])
        self.assertEqual(numbers(rows[187][1], 'static data'), [100, 500, 20, 0, 20, 10, 0, 0])
        self.assertEqual(numbers(rows[183][1], 'growtype maximum level')[3], 5)
        doc = (ROOT / 'docs/pvf-script/at_mechanic_learning.md').read_text()
        for index in set(buy) | {183, 187}:
            self.assertIn(f'{index} {rows[index][0]}', doc)

    def test_rust(self):
        """实际交易和装备重算，逐个技能比对学习结果，并执行本地、接收端的 1Ah 时钟。"""
        args = ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game']
        binary = os.environ.get('DNF_AT_MECHANIC_LEARNING_BINARY')
        cmd = [binary] if binary else args + ['--test', 'at_mechanic_learning', '--']
        output = subprocess.check_output(cmd + ['--nocapture', '--test-threads=1'], cwd=ROOT, text=True)
        found = re.findall(r'at_mechanic_row (\d+) (\d+) (\d+) (\d+)', output)
        rows = {int(i): tuple(map(int, fields)) for i, *fields in found}
        self.assertEqual(len(found), len(rows))
        self.assertEqual(rows, purchases(originals()[0]))
        self.assertIn('at_mechanic_recipes 5690 2452 2553 {140: 30, 191: 5, 192: 29, 193: 37}', output)
        self.assertIn('4 passed', output)
        binary = os.environ.get('DNF_GAME_TEST_BINARY')
        cmd = [binary, 'at_mechanic_mark'] if binary else args + ['--lib', 'at_mechanic_mark', '--']
        results = subprocess.check_output(cmd + ['--test-threads=1'], cwd=ROOT, text=True)
        self.assertIn('2 passed', results)

    def test_lock_packet(self):
        """隔离执行锁定目标打包和接收构造实参。类别、对象列表、分配器由夹具提供。"""
        m = OriginalGameWindows()
        cursor, victim, owner, buf = (m.manager + i * 0x1000 for i in range(4))
        self.assertEqual(bytes(m.cpu.mem_read(0xD48764, 46)).decode('utf-16le'), 'g0 lock on lock on term')
        m.write(victim, 0xDF2844)
        m.write(victim + 0xB8, 0x211, 0x3456)
        m.write(owner, 0xDF2844)
        m.write(owner + 0xB8, 0x111, 22)
        m.write(cursor + 0x1E8, 2, 8)
        m.write(cursor + 0x1F8, owner)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.write(0xFC5CAC, 1024, buf, 0)
        for category, count, limit in ((0, 2, 2), (1, 3, 8)):
            m.cpu.mem_write(0x66A0A0, b'\xb8' + struct.pack('<I', category) + b'\xc2\x04\x00')
            m.cpu.ctl_remove_cache(0x66A0A0, 0x66A0A8)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 256)
            m.cpu.reg_write(UC_X86_REG_EBX, victim)
            m.cpu.reg_write(UC_X86_REG_EDI, cursor)
            m.cpu.reg_write(UC_X86_REG_EAX, count)
            m.cpu.emu_start(0x66BAD7, 0x66BB5E, count=300)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x66BB5E)
            self.assertEqual(struct.unpack('<7I', m.cpu.mem_read(m.stack - 28, 28)),
                             (owner, 0x111, 22, 96, buf, 7, 1))
            self.assertEqual(m.cpu.mem_read(buf, 7), bytes([0x56, 0x34, 17, 2, category, count, limit]))
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, owner)
            m.cpu.reg_write(UC_X86_REG_EAX, 96)
            m.write(m.stack + 264, 96, buf)
            m.cpu.emu_start(0x708CAE, 0x708D17, count=80)
            self.assertEqual(m.read(m.stack - 20), 0x2113456)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 16)
            m.cpu.reg_write(UC_X86_REG_EAX, victim)
            m.cpu.mem_write(0xC5BA03, bytes.fromhex('c3'))
            m.cpu.mem_write(0x401E80, b'\xb8' + struct.pack('<I', buf + 512) + b'\xc3')
            m.cpu.emu_start(0x708D1C, 0x708D59, count=80)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x708D59)
            self.assertEqual(struct.unpack('<3I', m.cpu.mem_read(m.stack - 12, 12)),
                             (category, count, limit))


if __name__ == '__main__':
    unittest.main()
