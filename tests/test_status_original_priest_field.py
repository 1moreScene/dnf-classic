"""复核同版圣职者场地、化身、脉轮和治疗的附加类别与下栏分帧。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_game_windows_exe import OriginalGameWindows


class PriestFieldStatus(unittest.TestCase):
    """仅执行本地原映像的回调与选帧入口，不建立客户端连接。"""

    def test_appendage_vtables(self):
        """按物件工厂、回调、附加虚表分辨头顶图像与快捷栏入口。"""
        exe = OriginalGameWindows()
        for obj, start in ((24010, 0x615B13), (24011, 0x615B4F),
                           (24019, 0x615CE5), (24020, 0x615D1F)):
            self.assertEqual(exe.read(0x61ADFC + (obj - 0x5DC2) * 4), start)
        self.assertEqual(exe.read(0xDF389C + 0x7B4), 0x75CCD0)
        for table in (0xDE4944, 0xD1FE4C, 0xD20634, 0xDC82EC):
            self.assertEqual(exe.read(table + 0x50), 0x578F40)
        self.assertEqual(exe.read(0xD20144 + 0x50), 0x5B5FC0)
        for rows, expected in (([(0, 26), (33, -1), (35, 0)], [1, 0x6E, 0x74]),
                               ([(1, 26), (12, 15)], [2, 0x42])):
            self.assertEqual([exe.call(0xA42BD0, exe.manager, *row) for row in rows], expected)

    def test_native_field_rows(self):
        """执行四个范围附加回调，用一级输入截取构造、追加和挂接实参，再调用原分帧。"""
        exe = OriginalGameWindows()
        cpu, source = exe.cpu, exe.manager
        receiver, effect, table = source + 0x1000, source + 0x2000, source + 0x3000
        exe.write(effect, table)
        exe.write(table + 0x98, table + 0x100)
        exe.write(table + 0x50, table + 0x120)
        rows, installs = [], []

        def record(machine, address, size, user):
            """在原调用的入口读栈，构造和资源分配由测试替代。"""
            args = machine.reg_read(UC_X86_REG_ESP) + 4
            if address == table + 0x120:
                installs.append([exe.read(args + i * 4) for i in range(7)])
            else:
                rows.append(struct.unpack("<iif", machine.mem_read(args, 12)))

        # 将测试数值作为已读出的浮点数，普通敌人的类型判断返回假。
        cpu.mem_write(0x438B60, bytes.fromhex("D9 01 C3"))
        exe.write(receiver, table)
        exe.write(table + 0x2C, table + 0x140)
        cpu.mem_write(table + 0x140, bytes.fromhex("31 C0 C2 04 00"))
        result = b"\xb8" + struct.pack("<I", effect)
        cpu.mem_write(0x401E80, result + b"\xc3")
        cpu.mem_write(0x4773C0, result + bytes.fromhex("C2 0C 00"))
        for address, tail in ((0x4770B0, result + bytes.fromhex("C2 14 00")),
                              (table + 0x100, bytes.fromhex("C2 0C 00")),
                              (table + 0x120, bytes.fromhex("C2 1C 00"))):
            cpu.mem_write(address, tail)
            cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        for obj, vtable, values, category, frames in (
            (24010, 0xD6DB30, [(11, 1, -15), (8, 1, -7), (33, 0, 7)], 0x2A, [0x3B, 0x3D, 0x6F]),
            (24011, 0xD6DB30, [], None, []),
            (24019, 0xD6FBB0, [(29, 0, 20)], 0x30, [0x41]),
            (24020, 0xD6FF70, [(8, 0, 100), (11, 0, 70)], 0x31, [0x38, 0x36]),
        ):
            with self.subTest(obj=obj):
                rows.clear()
                installs.clear()
                exe.write(source + 0x8C4, int(obj == 24011))
                exe.write(source + 0x884, 100, 70)
                exe.write(source + 0x8B4, 20)
                for offset, amount in ((0x88C, 15), (0x894, 7), (0x89C, 7)):
                    cpu.mem_write(source + offset, struct.pack("<f", amount))
                exe.call(exe.read(vtable + 4), source + 0x87C, receiver)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), exe.stop)
                self.assertEqual(rows, values)
                expected = [] if category is None else [[receiver, source, 0, 0, category, 0xFFFFFFFF, 0]]
                if obj == 24020:
                    expected.append([receiver, source, 0, 0, 0, 0xFFFFFFFF, effect])
                self.assertEqual(installs, expected)
                self.assertEqual([exe.call(0xA42BD0, source, k, int(v)) for k, _, v in rows], frames)


if __name__ == "__main__":
    unittest.main()
