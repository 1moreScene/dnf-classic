"""在 Citris-60 原指令中检查已开始技能接到武器更新后的释放和续射。"""
import re
import struct
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
    UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW,
)

from reference_pvf import Archive
from reference_skill_exe import OriginalSkills


class GunnerWeaponSwitch(unittest.TestCase):
    """保留原 +644 查询、保护字段、技能列修正和 1A 附加数据写入。"""

    @classmethod
    def setUpClass(cls):
        """男女两系分别使用当前同版 PVF 的技能、枪械和女枪延迟系数。"""
        cls.pvf = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf')
        guns = cls.pvf.read('etc/gunnerdefaultguninfo.etc').split(b'[sub type]')[1:]
        cls.guns = [list(map(int, row.split(b'[integer]')[1].split(b'[/integer]')[0].split()))
                    for row in guns]
        sd = cls.pvf.read('data/skill/gunner.sd')
        cls.delay_rate = float(re.search(rb'`at gun shoot delay rate`\s+([.\d]+)', sd)[1])

    def setUp(self):
        """OriginalSkills 基类校验 EXE 哈希。只为外部键组、技能表和未学习的精通准备输入。"""
        m = self.m = OriginalSkills()
        for slot in (0x644, 0x75C):
            m.write_i(m.actor_table + slot, m.read_i(0xDF2844 + slot))
        self.gear, self.motion = m.allocate(0x800), m.allocate(0x200)
        m.write_i(self.gear, 0xD29DFC)
        m.write_i(m.actor + 0x1DD4, self.gear)
        m.write_i(m.actor + 0xD8, self.motion)
        self.keys, table = m.allocate(8), m.allocate(0x40)
        m.write_i(m.actor + 0x2F58, self.keys)
        m.write_i(self.keys, table)
        # 6FDE90 依次轮询左右上下，均未按下，保留原版起手结束后的默认方向。
        m.write_i(table + 0x2C, m.code + 0x2F00)
        m.cpu.mem_write(m.code + 0x2F00, bytes.fromhex('31c0 c20800'))
        m.write_i(table + 0x38, m.code + 0x3000)
        m.cpu.mem_write(m.code + 0x3000, bytes.fromhex('8b4104 c20400'))
        m.write_i(m.actor_table + 0x6A0, m.code + 0x3100)
        m.cpu.mem_write(m.code + 0x3100, b'\xb8' + struct.pack('<I', m.skill) + bytes.fromhex('c20400'))
        m.write_i(m.actor_table + 0x670, m.code + 0x3200)
        m.cpu.mem_write(m.code + 0x3200, bytes.fromhex('31c0 c20400'))
        m.protect(m.attributes + 0x238, 1000)
        m.cpu.mem_write(m.attributes + 0x240, struct.pack('<f', 1.))
        m.write_i(0x10DD630, 1)
        m.cpu.mem_write(0x10DD62C, struct.pack('<f', self.delay_rate))
        self.frame = 0x200F000
        self.payload = m.allocate(4)
        m.write_i(0xFC5CAC, 4)
        m.write_i(0xFC5CB0, self.payload)

    def skill(self, job, skill):
        """用原 562570 可读取的布局安装地城静态列，保留 562450 的槽位遍历。"""
        m = self.m
        name = {53: 'napalmbomb', 72: 'multiheadshot', 73: 'cannonball'}[skill]
        folder = {2: 'gunner', 5: 'atgunner'}[job]
        raw = self.pvf.read(f'skill/{folder}/{name}.skl')
        columns = list(map(int, re.search(rb'\[static data\]\s+([\d\s-]+)\[/', raw)[1].split()))
        m.write_i(m.actor + 0x2414, int(job == 5))
        m.protect(m.skill + 8, skill)
        m.write_vector(m.skill + 0x22C, columns, 8, m.protect)
        slots = [dict(equipment=[], appendage=[]) for _ in range(23)]
        m.configure_owner(dict(chain=dict(job=job, mode=0, slots=slots, ai=None),
                               skill_mp_multiplier=1., weapon_multipliers=[1.] * 4,
                               cool_time_multiplier=1.))
        return columns

    def equip(self, kind):
        """仅更新当前 EQU 子类与本次后摇的两列输入。由 4DCBD0 核实角色实际看到的子类。"""
        m = self.m
        m.protect(self.gear + 0x128, kind)
        m.protect(m.actor + 0x33F4, self.guns[kind][4])
        m.protect(m.actor + 0x3404, self.guns[kind][5])
        self.assertEqual(m.call(m.read_i(m.actor_table + 0x644), [], m.actor), kind)

    def execute(self, start, end, *branches):
        """执行原代码并在不同出口、创建对象或发包调用前暂停。不可用指令预算耗尽冒充到达。"""
        m = self.m
        for register, value in ((UC_X86_REG_ESI, m.actor), (UC_X86_REG_EBX, 0),
                                (UC_X86_REG_EDI, m.skill), (UC_X86_REG_EBP, self.frame),
                                (UC_X86_REG_ESP, self.frame - 0x800), (UC_X86_REG_FPCW, 0x27F)):
            m.cpu.reg_write(register, value)
        hooks = [m.cpu.hook_add(UC_HOOK_CODE, lambda cpu, *_: cpu.emu_stop(), begin=pc, end=pc)
                 for pc in branches]
        try:
            m.cpu.emu_start(start, end, count=50000)
            pc = m.cpu.reg_read(UC_X86_REG_EIP)
            self.assertIn(pc, (end, *branches), hex(pc))
            return pc
        finally:
            for hook in hooks:
                m.cpu.hook_del(hook)

    def field(self, offset):
        """走原 402180 解码并核对角色的保护整数。"""
        return self.m.call(0x402180, [], self.m.actor + offset)

    def test_skill_start_weapon_gate(self):
        """724936、724D04 从已匹配的技能键进入，分别停在消耗调用或武器不符提示前。"""
        m = self.m
        for job in (2, 5):
            for skill, start, allowed, denied in ((72, 0x724936, 0x72496C, 0x7249EA),
                                                  (73, 0x724D04, 0x724D23, 0x724DBB)):
                columns = self.skill(job, skill)
                for kind in range(5):
                    with self.subTest(job=job, skill=skill, kind=kind):
                        self.equip(kind)
                        can_start = columns[4 + kind] > 0 if skill == 72 else kind == 3
                        self.assertEqual(self.execute(start, allowed, denied), allowed if can_start else denied)
                        if can_start:
                            sp = m.cpu.reg_read(UC_X86_REG_ESP)
                            self.assertEqual(struct.unpack('<4I', m.cpu.mem_read(sp, 16)), (skill, 1, 1, 1))

    def test_release_after_weapon_change(self):
        """724DEB 早松钳至拔枪结束，未满保持，恰到时自动释放。708E9F 以当前枪型计算后摇。"""
        m = self.m
        draw = 143
        for job in (2, 5):
            for skill in (53, 73):
                columns = self.skill(job, skill)
                start = 1 if skill == 53 else 0
                duration = sum(columns[start:start + 2])
                m.protect(m.actor + 0x1E20, 8)
                m.protect(m.actor + 0x3414, skill)
                m.protect(m.actor + 0x3448, 3)
                m.write_i(m.actor + 0x3A48, draw)
                m.write_i(m.actor + 0x3A50, duration)
                due = draw + duration
                for kind in range(5):
                    for held, elapsed, release in ((False, 1, draw), (False, draw + 1, draw + 1),
                                                  (True, due - 1, None), (True, due, due)):
                        with self.subTest(job=job, skill=skill, kind=kind, held=held, time=elapsed):
                            self.equip(3 if skill == 73 else 0)
                            for offset in (0x342C, 0x3434, 0x3450):
                                m.protect(m.actor + offset, -1)
                            self.equip(kind)
                            m.write_i(self.keys + 4, held)
                            m.write_i(m.attributes + 0x20, elapsed)
                            m.write_i(0xFC5CB4, 0)
                            pc = self.execute(0x724DEB, 0x724EDC, 0x724ED7)
                            if release is None:
                                self.assertEqual(pc, 0x724EDC)
                                self.assertEqual(m.read_i(0xFC5CB4), 0)
                                continue
                            self.assertEqual(pc, 0x724ED7)
                            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), m.actor)
                            sp = m.cpu.reg_read(UC_X86_REG_ESP)
                            self.assertEqual(struct.unpack('<4I', m.cpu.mem_read(sp, 16)),
                                             (skill, self.payload, 4, 1))
                            self.assertEqual(m.read_i(self.payload), release)
                            m.write_i(self.frame + 12, self.payload)
                            self.execute(0x708E9F, 0x708F27)
                            self.assertEqual(self.field(0x342C), release)
                            delay = m.call(0x702E90, [1], m.actor)
                            reload_rate = m.call(0x702FB0, [], m.actor)
                            self.assertEqual(self.field(0x3434), release + delay)
                            self.assertEqual(self.field(0x3450), release + delay + 100000 // reload_rate)
                            self.assertEqual(self.execute(0x724DEB, 0x724EDC, 0x724ED7), 0x724EDC)

    def test_first_direction_and_limit(self):
        """已提交的首方向即使换到零次列也会开火。续射同时要求未达上限且动作到第 3 帧。"""
        m = self.m
        for job in (2, 5):
            columns = self.skill(job, 72)
            for kind in range(5):
                with self.subTest(job=job, kind=kind):
                    self.equip(0)
                    self.assertEqual(self.execute(0x724936, 0x724962, 0x7249EA), 0x724962)
                    m.protect(m.actor + 0x1E20, 37)
                    m.write_i(m.actor + 0x39FC, 0)
                    for offset in (0x3A00, 0x3A08, 0x3A10):
                        m.protect(m.actor + offset, 0)
                    self.equip(kind)
                    for finished in (False, True):
                        m.write_i(self.motion + 0x168, 0x20 if finished else 0)
                        first = self.execute(0x724A1A, 0x724CB4, 0x724AA5)
                        self.assertEqual(first == 0x724AA5, finished)
                    m.write_i(m.actor + 0x39FC, 1)
                    maximum = columns[4 + kind]
                    for count in range(1, max(1, maximum) + 1):
                        m.write_i(m.actor + 0x3A44, 1)
                        self.execute(0x712872, 0x7128E1)
                        self.assertEqual(self.field(0x3A00), count)
                        self.assertEqual(self.field(0x3A08), maximum)
                        self.assertEqual(self.field(0x3A10), columns[1] // 2)
                        # 之后改成相反的弹数列，71288B 不应再覆盖 +3A08。
                        self.equip(0 if kind == 3 else 3)
                        for frame in (1, 2, 3):
                            m.write_i(self.motion + 0xF8, frame)
                            fire = self.execute(0x71F3EB, 0x720F07, 0x71F419)
                            self.assertEqual(fire == 0x71F419, frame >= 2)
                            other = self.execute(0x724A1A, 0x724C0B, 0x724B75)
                            self.assertEqual(other == 0x724B75, count < maximum and frame >= 3)


if __name__ == '__main__':
    unittest.main()
