"""固定版 CNMage 近战技能。仅替代外部技能取值、保护字段和创建边界。"""
from pathlib import Path
import hashlib
import json
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns, static_columns
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/pvf-script/evidence/mage-melee.json'


def native_rows():
    """执行 747C48、736B6A 和 7395DB 的计算，保留原插值、整数除法和三种字段追加器。"""
    m = OriginalGameWindows()
    table, actor, skill, buff = (m.manager + v for v in (0, 0x1000, 0x6000, 0x8000))
    m.write(actor, table)
    m.write(0xFC5CAC, 1024, buff, 0)
    m.write(table + 0x1DC, m.stop + 0x100)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('33c0c3'))
    for address, code in ((0x402180, '8b01c3'), (0x438B60, 'd901c3'),
                          (0x404540, '8b4424048b108911c20400'), (0x40FF90, '8b4424048b100111c20400'),
                          (0x46F2F0, '8b442404d901d800d919c20400'), (0x562760, 'c21800'),
                          (0x562690, 'c22000'), (0x562570, 'c20800')):
        m.cpu.mem_write(address, bytes.fromhex(code))

    def boundary(cpu, address, size, user):
        """原代码指定索引，按取值函数分别返回静态列和等级列。"""
        if address in (0x562570, 0x562690, 0x562760):
            column = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            cpu.reg_write(UC_X86_REG_EAX, (static if address == 0x562570 else values)[column])

    def run(start, end):
        """将原函数已完成的上游查询结果写入寄存器和局部变量。"""
        m.cpu.mem_write(m.stack-0x2000, bytes(0x2000))
        for reg, val in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, skill), (UC_X86_REG_EBX, level),
                         (UC_X86_REG_EBP, m.stack-0x100), (UC_X86_REG_ESP, m.stack-0x1000)):
            m.cpu.reg_write(reg, val)
        m.write(m.stack-0x11c, level)
        m.write(m.stack-0x114, level)
        m.cpu.emu_start(start, end, count=30000)

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    path = ROOT/'dnf-client/Script.pvf'
    archive = Archive.open(path)
    static = static_columns(archive, 'skill/mage/handstrike.skl')
    raw = archive.read('skill/mage/whip.skl').decode('cp949')
    cols = list(map(float, re.search(r'\[level info\](.*?)\[/level info\]', raw, re.S)[1].split()))
    width = int(cols.pop(0))
    data = dict(exe=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf=hashlib.sha256(path.read_bytes()).hexdigest(), palm=[], whip=[])
    data['weapon_costs'] = weapon_costs(archive)
    for level in (1, 5, 20):
        values = level_columns(archive, 'skill/mage/handstrike.skl', level)
        for ms in (0, 1, 249, 250, 499, 500, 1100):
            m.write(actor+0x38A8, static[2], ms)
            run(0x747C48, 0x747D93)
            run(0x736B6A, 0x736CB0)
            data['palm'].append(dict(level=level, ms=ms, bonus=m.read(actor+0x244),
                damage=struct.unpack('<f', m.cpu.mem_read(actor+0x234, 4))[0],
                push=m.read(actor+0x324), lift=m.read(actor+0x32c),
                data=bytes(m.cpu.mem_read(buff, m.read(0xFC5CB4))).hex()))
        values = list(map(int, cols[(level-1)*width:level*width]))
        m.write(actor+0x234, 0)
        m.write(actor+0x244, 0)
        m.write(actor+0x3B4, 50)
        run(0x7395DB, 0x739690)
        data['whip'].append(dict(level=level, bonus=m.read(actor+0x244),
            damage=struct.unpack('<f', m.cpu.mem_read(actor+0x234, 4))[0], hit=m.read(actor+0x3B4)))
    return data


def weapon_costs(archive):
    """执行 5631F0、563460，物理类别与没有声明类别的技能分别取各武器一级消耗。"""
    m = OriginalSkills()
    mage = archive.read('character/mage/mage.chr').decode('cp949')
    rates = list(map(float, re.search(r'\[weapon skill info\]([^\[]*)', mage)[1].split()))
    chain = dict(job=3, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)
    result = []
    for skill, name in ((14, 'handstrike'), (20, 'whip')):
        text = archive.read(f'skill/mage/{name}.skl').decode('cp949')
        kind = re.search(r'\[weapon effect type\]\s*`\[(\w+)\]`', text)
        data = dict(weapon_effect_type=kind[1].title() if kind else 'None',
                    command_cool_time_reduction=0, command_mp_reduction=0,
                    consume_mp=[int(re.search(r'\[consume MP\]\s*(\d+)', text)[1])],
                    cool_time=[int(re.search(r'\[cool time\]\s*(\d+)', text)[1])],
                    static_data=[], level_info=[], consume_items=[])
        for weapon in range(5):
            owner = dict(skill_mp_multiplier=1, cool_time_multiplier=1, chain=chain,
                         weapon_multipliers=rates[weapon * 4:weapon * 4 + 4])
            row = m.skill_case(dict(index=skill, level=1, data=data, command_advantage=False, owner=owner,
                                    reads=[], now_ms=0, duration_ms=0, clocks=[], consume_maximum=2))
            result.append(dict(skill=skill, weapon=weapon, mp=row['mp'], cool_time=row['cool_time']))
    return result


class MageMelee(unittest.TestCase):
    """同一版原指令计算结果与仓库归档逐项比较。"""

    def test_native(self):
        """原始字节包括满蓄后额外的有符号 WORD。"""
        self.assertEqual(native_rows(), json.loads(OUT.read_text(encoding='utf8')))


if __name__ == '__main__':
    unittest.main()
