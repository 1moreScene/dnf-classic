"""固定版 84873B 和 848F26 的原生投弹与七槽初始化，保留算术和原参数下标。"""
from pathlib import Path
import hashlib
import json
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns, static_columns
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/pvf-script/evidence/mage-summons.json'


def native_rows():
    """仅替换目标距离、角度和 SKL 查询边界，控制流、飞行时间及截断保留原指令。"""
    m = OriginalGameWindows()
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    skill = 'skill/mage/summonhodor.skl'
    values = list(map(int, re.findall(rb'(?m)^\d+', pvf.read('monster/goblin/particle/aimingbomb.ptl'))))
    _, _, low, high, gravity, _ = values
    actor, table, cooldowns = m.manager + 0x1000, m.manager, m.manager + 0x5000
    m.write(actor, table)
    m.write(table + 8, m.stop + 0x100, m.stop + 0x200)
    m.write(table + 0x1dc, m.stop + 0x300)
    m.write(table + 0x670, m.stop + 0x300)
    m.write(table + 0x1e0, m.stop + 0x400)
    m.write(table + 0x1f0, m.stop + 0x500)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('c20800'))
    m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('d9eec20800'))
    m.cpu.mem_write(m.stop + 0x300, bytes.fromhex('33c0c20400'))
    m.cpu.mem_write(0x562690, bytes.fromhex('c22000'))
    m.cpu.mem_write(m.stop + 0x400, bytes.fromhex('8b4104c3'))
    m.cpu.mem_write(m.stop + 0x500, bytes.fromhex('8b4108c3'))
    data = dict(exe=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf=hashlib.sha256(path.read_bytes()).hexdigest(),
                static=static_columns(pvf, skill), throw=[], cooldowns=[], inherited=[])

    def boundary(cpu, address, size, user):
        """距离直接来自样本，技能数据按调用者送入的列号读取。"""
        if address == m.stop + 0x100:
            cpu.reg_write(UC_X86_REG_EAX, distance)
        elif address == 0x562690:
            column = m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
            cpu.reg_write(UC_X86_REG_EAX, row[column])

    def run(start, end):
        """准备 this、来源和原局部栈，在发射或返回前停止。"""
        for reg, value in ((UC_X86_REG_EBX, actor), (UC_X86_REG_ESI, actor),
                           (UC_X86_REG_EDI, 0), (UC_X86_REG_EBP, m.stack),
                           (UC_X86_REG_ESP, m.stack - 0x1000)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=3000)

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    for distance in (0, 100, 199, 200, 201, 239, 240, 500):
        m.write(m.stack - 0x4e, low, high)
        m.write(m.stack - 0x28, gravity)
        run(0x84873B, 0x8487F5)
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        data['throw'].append(dict(distance=distance, index=m.read(sp),
                                  x=list(struct.unpack('<ii', m.cpu.mem_read(m.stack-0x5e,8))),
                                  z=list(struct.unpack('<ii', m.cpu.mem_read(m.stack-0x4e,8)))))
    for level in (1, 5, 10, 20):
        row = level_columns(pvf, skill, level)
        m.write(actor + 0x2610, actor, actor + 7 * 0x60)
        m.write(actor + 0x2bc8, cooldowns)
        run(0x848F26, 0x848F8E)
        data['cooldowns'].append(dict(level=level, timers=list(struct.unpack('<7i', m.cpu.mem_read(cooldowns,28)))))
    # 7384C2、5F5FEB 分别走阵的继承开关与人偶的强制零。只在此处替换两个属性查询。
    for index, flag in ((25, 0), (43, 1)):
        for strength, intelligence in ((123,321), (321,123), (176,176)):
            m.write(actor + 4, strength, intelligence)
            m.write(m.stack + 0x38, flag)
            run(0x4FAD00, 0x4FAD39)
            data['inherited'].append(dict(skill=index, strength=strength, intelligence=intelligence,
                                          value=m.cpu.reg_read(UC_X86_REG_EAX)))
    return data


class TestMageSummons(unittest.TestCase):
    """离线固定原始指令输出，另由 Rust 的真实 MOB 和 PTL 验证运行时读取。"""

    def test_contract(self):
        """两段隔离执行与已核验记录相同，且覆盖 200 与 201 的高度分支。"""
        rows = native_rows()
        self.assertEqual(rows, json.loads(OUT.read_text(encoding='utf8')))
        self.assertEqual(rows['throw'][3], dict(distance=200, index=30370, x=[150,150], z=[200,200]))
        self.assertEqual(rows['throw'][4]['z'], [400,200])
        self.assertEqual(rows['throw'][-1]['x'], [180,180])
        self.assertEqual([s['value'] for s in rows['inherited']], [321,321,176,0,0,0])

    def test_weapon_costs(self):
        """五种武器分别执行 5631F0、563460，两份 SKL 均未指定武器消耗类型。"""
        exe = OriginalSkills()
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        chr_data = pvf.read('character/mage/mage.chr').decode('cp949')
        rates = list(map(float, re.search(r'\[weapon skill info\]([^\[]*)', chr_data)[1].split()))
        chain = dict(job=3, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)
        for skill, name, mp in ((25,'summonhodor',120), (43,'provocationdoll',40)):
            text = pvf.read(f'skill/mage/{name}.skl').decode('cp949')
            self.assertNotIn('[weapon effect type]',text)
            data = dict(weapon_effect_type='None', command_cool_time_reduction=0, command_mp_reduction=0,
                        consume_mp=[int(re.search(r'\[consume MP\]\s*(\d+)', text)[1])],
                        cool_time=[int(re.search(r'\[cool time\]\s*(\d+)', text)[1])],
                        static_data=[], level_info=[], consume_items=[])
            for weapon in range(5):
                owner = dict(skill_mp_multiplier=1, cool_time_multiplier=1, chain=chain,
                             weapon_multipliers=rates[weapon * 4:weapon * 4 + 4])
                row = exe.skill_case(dict(index=skill, level=1, data=data, command_advantage=False, owner=owner,
                                          reads=[], now_ms=0, duration_ms=0, clocks=[], consume_maximum=2))
                self.assertEqual((row['mp'],row['cool_time']), (mp,20000), (skill,weapon))


if __name__ == '__main__':
    unittest.main()
