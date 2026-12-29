"""核对魔法师的原始指令、附加虚函数、死亡注销条件和粉末附加参数。"""
import hashlib
import re
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from mage_evidence import Archive, decode, registry


# 各职业技能未修正的地下城一级行。对照完整列，持续时间列的位置因技能而异。
BUFF_ROWS = {
    2: ('魔法秀', (20000, 30, 50, 50)),
    28: ('驱散魔法', (400, 1, 11, 11, 20000, 20, 20, 20, 10000)),
    29: ('元素点燃', (60000, 8000, 15, 30, 45, 75)),
    30: ('召唤兽跟随', (20000, 12000, 100, 100, 10, 30, 100, 160, 160, 3, 120, 120, 3)),
    37: ('魔法护盾', (20, 250)),
    40: ('自动炫纹', (30000, 10, 10, 20, 20, 12000)),
    41: ('远古魔法书', (10000, 98, 60000, 14)),
    43: ('挑衅人偶 : 舒露露', (10000, 400, 384, 13)),
    44: ('契约召唤 : 桑德尔', (25, 1, 1, 200000, 1500, 2000, 60000, 60000, 60000, 90000, 60000, 5)),
    45: ('契约召唤 : 袄索', (30, 1, 2, 60000, 1500, 4500, 30000)),
    46: ('契约召唤 : 路易丝', (35, 1, 1, 200000, 1500, 6000, 7500, 7500, 90000, 90000, 876)),
    47: ('精灵召唤 : 伊伽贝拉', (40, 1, 1, 200000, 1200, 10000, 10000, 60000, 60000, 20000, 90, 130, 190)),
    81: ('召唤兽狂化', (30000, 100, 100, 120, 120)),
    89: ('寒冰粉', (22500, 1, 1, 2, 1, 1, 2, 2, 2, 2, 50, 22, 1500)),
    90: ('猛毒粉', (22500, 1, 2, 2, 2, 2, 2, 2, 3, 10, 150, 22, 2000, 16)),
    97: ('幸运棒棒糖', (20000, 1, 20, 10)),
}


class MageStatusTests(unittest.TestCase):
    """由原脚本取得覆盖范围，在隔离 x86 中验证决定图标和寿命的分支。"""

    def test_skill_commands_and_levels(self):
        """用职业表及 [command] 独立识别技能，单列所有职业公用的三项。"""
        path = ROOT / 'dnf-client/Script.pvf'
        self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),
                         'a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697')
        pvf = Archive.open(path)
        names = dict(line.split('>', 1) for line in
                     (path.parent / 'Strings/skill.txt').read_bytes().decode('gbk').splitlines() if '>' in line)
        found = {}
        for entry in registry(pvf, registry(pvf, 'skill/skilllist.lst')[3]['path']):
            text = ' '.join(decode(pvf.read(entry['path']))[1].split())
            if not re.search(r'\[command\] [^[]*\(BUFF\) [^[]*\[/command\]', text):
                continue
            name = names[re.search(r'\[name\] <12::([^>]+)>', text)[1]]
            fields = re.search(r'\[level info\] ([^\[]+)\[', text)[1].split()
            found[entry['id']] = name, tuple(map(int, fields[1:int(fields[0]) + 1]))
        self.assertEqual([found.pop(i)[0] for i in (175, 176, 180)], ['跃翔', '远古记忆', '不屈意志'])
        self.assertEqual(found, BUFF_ROWS)

    def test_recipient_frames(self):
        """用 5B60C5 的原入口验证不同受体、零值、同帧能力和正负的显示区别。"""
        exe = OriginalGameWindows()
        for inputs, frames in (
            ([(12, 50)], [0x42]),
            ([(10, -20), (11, -20), (12, -20)], [0x3C, 0x3B, 0x43]),
            ([(0, 11), (1, 11)], [1, 2]),
            ([(5, 120), (32, 120), (3, 3)], [3, 4, 3]),
            ([(32, -384), (32, 0)], [8, 4]),
            ([(5, 1), (1, 1), (29, 1)], [3, 2, 0x41]),
        ):
            self.assertEqual([exe.call(0xA42BD0, exe.manager, *row) for row in inputs], frames)

    def test_death_and_registration(self):
        """执行死亡分派原循环。仅调用 +80 标记后才应由 +64 清空有效位。"""
        exe = OriginalGameWindows()
        self.assertEqual(exe.read(0x4E9A74), 0x4E92CC)
        self.assertEqual(exe.read(0x4CBD38 + 5 * 4), 0x4CADCD)
        manager = exe.manager
        vector, instance = manager + 0x100, manager + 0x200
        exe.write(manager + 4, vector, vector + 4)
        exe.write(vector, instance)
        for table in (0xDDC94C, 0xDDCA8C, 0xD1FDAC, 0xDDD05C, 0xDDCDAC, 0xD20144):
            with self.subTest(table=hex(table)):
                self.assertEqual(exe.read(table + 0x50), 0x5B5FC0 if table == 0xD20144 else 0x578F40)
                self.assertEqual(exe.read(table + 0x40), 0x9A00B0)
                self.assertEqual(exe.read(table + 0x84), 0x471310)
                exe.write(instance, table)
                exe.call(0x578D60, instance)
                exe.call(exe.read(table + 0x64), instance, 1)
                for flagged in (False, True):
                    if flagged:
                        exe.call(exe.read(table + 0x80), instance, 1)
                    exe.write(exe.stack - 0x14, 1)
                    exe.cpu.reg_write(UC_X86_REG_EBX, manager)
                    exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
                    exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x80)
                    exe.cpu.emu_start(0x4E9310, 0x4E936F, count=96)
                    self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0x4E936F)
                    self.assertEqual(exe.read(instance + 0x50) & 0xFF, int(not flagged))

    def test_powder_attach(self):
        """复用 +3450 指向的武器着色对象，检查 +50 的受体、来源、驱散位、图像及类别。"""
        exe = OriginalGameWindows()
        actor, instance = exe.manager, exe.manager + 0x5000
        exe.write(actor + 0x3450, instance)
        exe.write(instance, 0xDDD05C)
        exe.cpu.reg_write(UC_X86_REG_ESI, actor)
        exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
        exe.cpu.emu_start(0x737F7E, 0x737F83, count=2)
        self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EBX), 1)
        exe.cpu.emu_start(0x73812D, 0x738140, count=16)
        self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0x738140)
        self.assertEqual(exe.cpu.reg_read(UC_X86_REG_ECX), instance)
        sp = exe.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual([exe.read(sp + i * 4) for i in range(7)], [actor, actor, 1, 0, 0, 0xFFFFFFFF, 0])
        for address, frame in [(0x737570, 34), (0x7377B0, 28), (0x737BEB, 31), (0x737D04, 32), (0x737E6A, 33)]:
            self.assertEqual(exe.cpu.mem_read(address, 2), bytes([0x6A, frame]))

    def test_dispel_reward_and_candy(self):
        """核对驱散的自身奖励不限份数，幸运棒棒糖按 A5h 限一份并且允许驱散。"""
        exe = OriginalGameWindows()
        actor = exe.manager
        for start, call, flag, category, limit in [
            (0x739BCA, 0x739BDA, 0, 0, 0),
            (0x752301, 0x752310, 1, 0xA5, 1),
        ]:
            exe.cpu.reg_write(UC_X86_REG_EBX, 0)
            exe.cpu.reg_write(UC_X86_REG_ESI, actor)
            exe.cpu.reg_write(UC_X86_REG_EDI, actor + 0x4000)
            exe.cpu.reg_write(UC_X86_REG_ECX, actor + 0x5000)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            exe.cpu.emu_start(start, call, count=24)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), call)
            sp = exe.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([exe.read(sp + i * 4) for i in range(7)],
                             [actor, actor, flag, 0, category, 0xFFFFFFFF, 0])
            self.assertEqual(exe.read(0xFD63D8 + category * 4), limit)


if __name__ == '__main__':
    unittest.main()
