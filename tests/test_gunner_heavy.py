"""从本机同版 EXE 重建重火器分派和抓取轨迹，校验 Rust 使用的原始样本。"""
import json
from pathlib import Path
import struct
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from gunner_heavy_evidence import REPORT, ROOT, collect
from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive


class GunnerHeavy(unittest.TestCase):
    def test_gatling_follow_up(self):
        """隔离 402180 的数值读取，执行原 702A7B 对攻击、跳跃和技能 12 的允许判断。"""
        m = OriginalGameWindows()
        owner = m.manager + 0x1000
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        for skill, phase, enabled in [(12, 0, False), (12, 1, True), (12, 2, False), (13, 1, False)]:
            m.write(owner + 0x3414, skill)
            m.write(owner + 0x35B8, phase)
            for offset in [0x2304, 0x2330]:
                m.write(owner + offset, 0)
            m.cpu.reg_write(UC_X86_REG_ESI, owner)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            stop = 0x702AB2 if enabled else 0x702B00
            m.cpu.emu_start(0x702A7B, stop, count=64)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), stop)
            for offset in [0x2304, 0x2330]:
                self.assertEqual(m.read(owner + offset), int(enabled))
            if enabled:
                args = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual((m.read(args), m.read(args + 4)), (12, 1))

    def test_atgunner_scripts(self):
        """女枪从自己的 CHR、学习表和地下城列读取，不能只改枪口层和语音。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        char = pvf.read('character/gunner/atgunner.chr').decode('cp949').lower()
        motions = char.split('[etc motion]')[1].split('[/etc motion]')[0].split()
        for index, name in ((11, 'aerialknee'), (19, 'subweaponfrontrapid1'), (20, 'subweaponfrontrapid2'),
                            (23, 'subweaponuprapid1'), (24, 'subweaponuprapid2')):
            path = motions[index].strip('`')
            self.assertEqual(path, f'atanimation/{name}.ani')
            self.assertTrue(pvf.read('character/gunner/' + path))
        self.assertEqual(char.split('[etc attack info]')[1].split()[1], '`atattackinfo/aerialknee.atk`')
        skills = pvf.read('skill/atgunnerskill.lst').decode('cp949').lower().split()
        table = dict(zip(skills[::2], skills[1::2]))
        for number, name, data, level5 in (
                (4, 'aerialknee', [], [160, 8, 424, 22]),
                (12, 'gatling', [10, 700, 3], [57, 200, 1400, 29]),
                (13, 'flamethrower', [800, 400, 4], [114, 2500, 250, 45, 39]),
                (14, 'aerialgatling', [10, 500, 1], [143, 48])):
            path = table[str(number)].strip('`')
            self.assertEqual(path, f'atgunner/{name}.skl')
            width, rows, static = skill_data(pvf, 'skill/' + path)
            self.assertEqual((static, rows[4 * width:5 * width]), (data, level5))
        for number, cap in ((16, 1), (17, 0), (25, 1), (94, 0)):
            raw = pvf.read('skill/' + table[str(number)].strip('`')).decode('cp949')
            self.assertEqual(int(raw.split('[growtype maximum level]')[1].split()[0]), cap)

    def test_original_subweapon_coordinates(self):
        """执行原分支直到写入 PTL 的 450D40，专门区别女枪手 X、Z 的覆盖和加算。"""
        m = OriginalGameWindows()
        table, owner, emitter = (m.manager + n for n in (0, 0x1000, 0x6000))
        m.write(emitter, 0xD1CC0C)
        m.write(owner + 0x333C, emitter)
        m.write(owner + 0x3784, emitter)
        # 只提供外部角色虚表的 X、Y、Z、朝向。两个 +28 调用都保留实际 SetPosition。
        for n, slot in enumerate((0x98, 0x9C, 0xA0, 0xCC), 1):
            addr = m.stop + slot * 8
            m.write(table + slot, addr)
            m.cpu.mem_write(addr, bytes([0x8B, 0x41, n * 4, 0xC3]))

        def run(start, stop, edi=0):
            """按原枪手更新函数的调用约定设置 ESI、局部变量栈和 EDI。"""
            for reg, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x200),
                               (UC_X86_REG_ESI, owner), (UC_X86_REG_EDI, edi & 0xFFFFFFFF)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(start, stop, count=300)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), stop)

        def signed(value):
            """读取带符号的 PE32 坐标。"""
            return struct.unpack('<i', struct.pack('<I', value))[0]

        def point():
            """450D40 把三个有符号坐标写入 +20、+24、+28。"""
            return struct.unpack('<3i', m.cpu.mem_read(emitter + 0x20, 12))

        for female, job in enumerate((2, 5)):
            # 7AB040 的职业构造表。保留原参数选择、职业计算和 CHR 加载后的两个字段赋值。
            entry = m.read(0x7AB1B4 + job * 4)
            self.assertEqual(entry, (0x7AB0D7, 0x7AB171)[female])
            start, stop = (0x7AB18C, 0x7AB190) if female else (0x7AB0F6, 0x7AB0FA)
            run(start, stop)
            flag = m.read(m.cpu.reg_read(UC_X86_REG_ESP))
            self.assertEqual(flag, female)
            m.write(m.stack + 8, flag)
            run(0x7A9789, 0x7A97A0)
            args = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual((m.read(args), m.read(args + 4)), (job, flag))
            m.write(m.stack + 0xC, flag)
            m.write(m.manager + 0x7000, job)
            m.cpu.reg_write(UC_X86_REG_EBX, m.manager + 0x7000)
            run(0x4F1AAF, 0x4F1AC0)
            self.assertEqual((m.read(owner + 0x2410), m.read(owner + 0x2414) & 0xff), (job, flag))
            for start, stop, tags in ((0x710058, 0x710429, ('GN_GATTLING', 'FG_GATTLING')),
                                      (0x710415, 0x710429, ('GN_FLAMETHROWER', 'FG_FGUN')),
                                      (0x70DB4F, 0x70DB63, ('R_GN_BBQ', 'R_FG_BBQ'))):
                run(start, stop)
                address = m.cpu.reg_read(UC_X86_REG_EAX)
                self.assertEqual(m.cpu.mem_read(address, 40).decode('utf-16le').split(chr(0))[0], tags[female])
            run(0x706365, 0x706391)
            layer_a = m.read(m.cpu.reg_read(UC_X86_REG_ESP))
            run(0x706396, 0x7063B7)
            layer_b = signed(m.read(m.cpu.reg_read(UC_X86_REG_ESP)))
            self.assertEqual((layer_a, layer_b), (3000, -1) if female else (0x867, 0x28B))
            run(0x710678, 0x71069E)
            self.assertEqual((m.read(m.stack - 0x18), m.read(m.stack - 0x20)),
                             (144, 65) if female else (161, 78))
            for slot in (0, 1):
                m.write(m.stack + 0xC, 300, 225)
                run(0x7032EE, 0x703309, slot)
                self.assertEqual((m.cpu.reg_read(UC_X86_REG_EAX), m.cpu.reg_read(UC_X86_REG_ECX)),
                                 (313, 239) if female and slot else (300, 225))
            for up in (0, 1):
                m.write(owner + 0x3780, 1 + up)
                dx, dz = (-22, -18 if up else -13) if female else (0, 0)
                run(0x710091, 0x7100B8)
                self.assertEqual((signed(m.read(m.stack - 0x18)), m.cpu.reg_read(UC_X86_REG_EDI)), (dx, -dz))
                run(0x7083CF, 0x7083F3)
                self.assertEqual((signed(m.cpu.reg_read(UC_X86_REG_EBX)), m.cpu.reg_read(UC_X86_REG_EDI)), (dx, -dz))
                for right in (0, 1):
                    sign = 1 if right else -1
                    m.write(owner, table, 300, 225, 12, right)
                    run(0x71D928, 0x71D9CE)
                    shell = (300 + sign * (79 if up else 77), 225, 12 + (86 if up else 64))
                    self.assertEqual(point(), (dx * sign, 225, dz) if female else shell)
                    for sample in (range(-3, 3) if up else range(-5, 5)):
                        m.write(m.stack - 0x28, sample * sign if up else 0)
                        m.write(m.stack - 0x1C, sample)
                        m.write(m.stack - 0x14, -4)
                        run(0x71D6B8, 0x71D6F4, sample)
                        run(0x71D821, 0x71D8B1)
                        self.assertEqual(point(), (300 + sign * (dx + (148 + sample if up else 175)),
                                                   221, 12 + dz + sample + (155 if up else 57)))

    def test_original_flame_removal(self):
        """执行 67B8A5 的来源检查直到 +170。末段结束后依然等待来源停发和本机控制权。"""
        m = OriginalGameWindows()
        table, owner, bullet, motion, ani = [m.manager + i for i in (0, 0x1000, 0x6000, 0x7000, 0x8000)]
        m.write(table + 0x170, m.stop + 0x100)
        # 只提供整数值读取、控制权和 +170 记录槽，保留原 67C210 对四个状态字段的检查。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x4A8E70, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('c7410801000000c20400'))
        m.write(bullet + 0xC8, motion)
        m.write(bullet + 0xD8, ani)
        for state, skill, phase, end in ((26, 13, 1, 0), (26, 13, 1, 1), (26, 13, 0, 0),
                                         (26, 12, 1, 0), (0, 13, 1, 0)):
            for offset, value in ((0x1E20, state), (0x3414, skill), (0x35B8, phase), (0x3749, end)):
                m.write(owner + offset, value)
            for controlling in (0, 1):
                for stage in (1, 2):
                    for done in (0, 1):
                        m.write(bullet, table, controlling, 0)
                        m.write(bullet + 0x8C0, stage)
                        m.write(bullet + 0x8DC, 1)
                        m.write(ani + 0x168, 0x20 if done else 0)
                        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
                        m.cpu.reg_write(UC_X86_REG_ESI, bullet)
                        m.cpu.reg_write(UC_X86_REG_EAX, owner)
                        m.cpu.emu_start(0x67B8A5, 0x67B92D, count=200)
                        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x67B92D)
                        active = (state, skill, phase, end) == (26, 13, 1, 0)
                        self.assertEqual(m.read(bullet + 8), int(controlling and stage == 2 and done and not active))

    def test_dispatch_and_trajectories(self):
        """原虚表指针、三条状态分派、双向近墙及空旷轨迹均由程序本体给出。"""
        got = collect()
        self.assertEqual(got['order'], [12, 13, 36, 39, 40, 75])
        self.assertEqual(got['dispatch'], ['70F45F', '70F423', '70F4D6'])
        self.assertEqual(got['bullet'], ['67B630', '67B440', '67BB40'])
        self.assertEqual(got['aerial'], ['5D0EB0', '5D11C0'])
        self.assertEqual(len(got['positions']), 120)
        self.assertEqual(len(got['draw_rates']), 30)
        for skill, phase, speed, duration, rate in got['draw_rates']:
            if phase or skill == 14:
                self.assertEqual(rate, 1000)
            else:
                self.assertEqual(rate, duration * speed // {12: 200, 13: 400}[skill])
        self.assertEqual(len(got['contact_offsets']), 72)
        for right, active, flags, stuck, at, t, dx, dz in got['contact_offsets']:
            shift = 3 if active and flags and t - at <= 50 else 0
            self.assertEqual((dx, dz), (shift if right else -shift, shift), (active, flags, stuck, at, t))
        self.assertEqual(got, json.loads(REPORT.read_text(encoding='utf-8')))


if __name__ == '__main__':
    unittest.main()
