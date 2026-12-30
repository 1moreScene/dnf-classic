"""执行 Citris-60 的枪械拔枪帧、收枪条件、武器选择和声音标签查表。"""
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                              UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows


class GunnerSwitchAudio(unittest.TestCase):
    """角色和动画由夹具提供，在 +118 收集实际送给对象的声音。"""

    def setUp(self):
        """沿用固定哈希映像与 CRT 分配器，数值读取和 +644 返回输入，省略技能编号清空。"""
        self.machine = m = OriginalGameWindows()
        self.actor = actor = m.manager + 0x1000
        self.body = m.manager + 0x6000
        m.write(actor, m.manager)
        m.write(actor + 0xD8, self.body)
        m.cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        m.cpu.mem_write(0x404540, b'\xc2\x04\x00')
        m.write(m.manager + 0x644, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, b'\x8b\x41\x20\xc3')
        m.write(m.manager + 0x118, m.stop + 0x200)
        m.cpu.mem_write(m.stop + 0x200, b'\xc2\x10\x00')
        self.tags = []
        m.cpu.hook_add(UC_HOOK_CODE, self.sound, begin=m.stop + 0x200, end=m.stop + 0x200)

    def sound(self, cpu, address, size, data):
        """只记录原 +118 的宽字符串入参，不在夹具中代选声音。"""
        ptr = self.machine.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
        self.tags.append(bytes(cpu.mem_read(ptr, 48)).decode('utf-16le', 'replace').split('\0')[0])

    def execute(self, entry, end, kind, *, frame=0, phase=0, before=0, after=0, female=False):
        """只更改输入和寄存器。+3444 一次性标志由原指令自行更新。"""
        m = self.machine
        m.write(self.actor + 0x20, kind)
        m.write(self.actor + 0x2414, int(female))
        m.write(self.actor + 0x3448, phase)
        m.write(self.body + 0xF8, frame)
        m.write(m.stack - 0x2C, before)
        m.write(m.stack + 8, after)
        m.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        m.cpu.reg_write(UC_X86_REG_EDI, before if entry == 0x70BA1E else self.actor + 0x3448)
        m.cpu.reg_write(UC_X86_REG_EBX, after)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x1000)
        self.tags.clear()
        m.cpu.emu_start(entry, end, count=10000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
        return self.tags.copy()

    def test_draw(self):
        """末发和男踏射在指定帧前不播，跨过该帧才按当前武器播放，换回去也不重播。"""
        for entry, end, phase, first in [(0x71BE0E, 0x71BEA5, 0, 0),
                                         (0x71BE0E, 0x71BEA5, 2, 2),
                                         (0x71CD83, 0x720F07, 0, 6)]:
            self.machine.write(self.actor + 0x3444, 0)
            if first:
                self.assertEqual(self.execute(entry, end, 0, phase=phase, frame=first-1), [])
            self.assertEqual(self.execute(entry, end, 4, phase=phase, frame=first), ['BOWGUN_DRAW1'])
            self.assertEqual(self.execute(entry, end, 0, phase=phase, frame=first+1), [])
            self.machine.write(self.actor + 0x3444, 0)
            self.assertEqual(self.execute(entry, end, 0, phase=phase, frame=first), ['GUN_DRAW1'])

    def test_holster(self):
        """核对 8 回站立、7 转跳跃和男踏射回站立，排除重入、打断和女钉刺射重复收枪。"""
        for kind in range(5):
            expected = ['BOWGUN_IN' if kind == 4 else 'GUN_IN']
            self.assertEqual(self.execute(0x70BA1E, 0x70BBF8, kind, before=8), expected)
            self.assertEqual(self.execute(0x7160EB, 0x717334, kind, before=7, after=6), expected)
            self.assertEqual(self.execute(0x70BD63, 0x70BDCE, kind), expected)
        for after in (2, 8):
            self.assertEqual(self.execute(0x70BA1E, 0x70CE6D, 4, before=8, after=after), [])
        self.assertEqual(self.execute(0x70BA1E, 0x70CE6D, 4, before=7, after=0), [])
        self.assertEqual(self.execute(0x7160EB, 0x71A1B4, 4, before=0x33, after=6), [])
        self.assertEqual(self.execute(0x70BD63, 0x70BDCE, 4, female=True), [])
        self.assertEqual(self.execute(0x70BD63, 0x70BDCE, 4, after=2), [])


if __name__ == '__main__':
    unittest.main()
