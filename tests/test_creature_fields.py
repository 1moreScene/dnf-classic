"""在本地 60 客户端复核受击反制、拾取、演奏、光环及落地冲击。"""
import hashlib
from pathlib import Path
import struct
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
)


class CreatureFields(unittest.TestCase):
    """使用原客户端的同一组寄存器和 32 位指令，外部调用的返回值由用例给定。"""

    @classmethod
    def setUpClass(cls):
        """限制客户端版本，避免其他版本按旧虚拟地址得到错误结论。"""
        cls.image = (Path(__file__).resolve().parents[1] / "raw-exe/DNF.exe").read_bytes()
        assert hashlib.sha256(cls.image).hexdigest() == "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"

    def setUp(self):
        """只载入回调所在的代码段和临时栈。"""
        self.cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        self.cpu.mem_map(0x880000, 0x20000)
        self.cpu.mem_write(0x880000, self.image[0x480000:0x4A0000])
        self.cpu.mem_map(0x10000, 0x10000)
        self.cpu.reg_write(UC_X86_REG_EBP, 0x1E000)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x1D000)

    def test_vtables_and_calls(self):
        """固定每类宠物进入状态、更新、伤害、挑衅及附层的实际消费者。"""
        for table, update, change in (
            (0xE839E4, 0x893DE0, 0x893B30), (0xE853DC, 0x885780, 0x885860),
            (0xE871D4, 0x884F10, 0x884860), (0xE883F4, 0x8921D0, 0x8922C0),
            (0xE88824, 0x889340, 0x889FB0), (0xE88C4C, 0x88CA30, 0x88CBA0),
        ):
            for offset, expected in ((0x194, update), (0x238, change)):
                self.assertEqual(struct.unpack_from("<I", self.image, table - 0x400000 + offset)[0], expected)
        for address, target in (
            (0x893D92, 0x535080), (0x893DBC, 0x534F30), (0x88499D, 0x488210),
            (0x88500D, 0x51C9F0), (0x8850AF, 0x532C30), (0x891989, 0x5C3480),
            (0x892254, 0x891FC0), (0x892101, 0x4BA080), (0x892193, 0x5E41C0),
            (0x8921AC, 0x578200), (0x889E57, 0x4BA080), (0x889F13, 0x4BA080),
            (0x889F7B, 0x5E41C0), (0x889F94, 0x578200), (0x88CB31, 0x88C870),
            (0x88C99A, 0x4FAF50), (0x88C9F7, 0x4FA3A0), (0x88CA18, 0x548E20),
            (0x88CF34, 0x5AC9A0),
        ):
            self.assertTrue(self.image.startswith(b"\xe8" + struct.pack("<i", target-address-5),
                                                 address - 0x400000), hex(address))

    def test_pull(self):
        """复算金毛球的距离上限、百分比整除和近距离零吸力。"""
        for distance in range(251):
            self.cpu.reg_write(UC_X86_REG_EAX, distance)
            self.cpu.emu_start(0x88C765, 0x88C78E, count=40)
            self.assertEqual(self.cpu.reg_read(UC_X86_REG_EDI), 0 if distance < 20 else min(distance, 200)//2)

    def test_pickup(self):
        """在宠物等级刚好跨过需求时检查两档搜索范围，跳过外部等级读取。"""
        self.cpu.reg_write(UC_X86_REG_EDI, 0x10000)
        self.cpu.mem_write(0x107D8, struct.pack("<II", 150, 300))
        for level, value in ((1, 150), (19, 150), (20, 300), (50, 300)):
            self.cpu.emu_start(0x884D54, 0x884D69, count=16)
            self.cpu.reg_write(UC_X86_REG_ESI, 20)
            self.cpu.reg_write(UC_X86_REG_EAX, level)
            self.cpu.emu_start(0x884D7A, 0x884D87, count=8)
            self.assertEqual(struct.unpack("<I", self.cpu.mem_read(0x1DFF8, 4))[0], value)


if __name__ == "__main__":
    unittest.main()
