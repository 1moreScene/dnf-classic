"""以本机 Citris-60 的两张 STK 表重放 CNRatCreature，核对控制端的 18h。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows, ROOT
from consumable_research import Archive, REGISTRIES, declarations, registry


class RatCreature(unittest.TestCase):
    """抽数、动作帧和对象查询由夹具提供，保留实际取表、分派和动作切换的指令。"""

    def test_decide_buff(self):
        """检查两种 CRE 构造入口、物品表、累计值边界、默认项及各自的图标和动作。"""
        native = OriginalGameWindows()
        archive = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
        paths = {e['id']: e['path'] for e in registry(archive, REGISTRIES['stk'])}
        pet, table, data, dice = 0x2020000, 0x2030000, 0x2040000, 0x2050000
        native.write(pet + 0x7EC, table)
        native.cpu.mem_write(0x92B830, b'\xa1' + struct.pack('<I', dice) + b'\xc3')
        rolls = [(0, 20_000), (20_001, 60_000), (60_001, 80_000), (80_001, 85_000), (85_001, 99_999)]
        for species, location, cases in (
            (30, 0x88FD62, [(7314, 1, 4), (7315, 3, 7), (7316, 4, 0), (7317, 5, 5), (7313, 0, 2)]),
            (31, 0x88FD7F, [(7319, 2, 6), (7320, 3, 8), (7321, 4, 1), (7322, 5, 5), (7318, 0, 3)]),
        ):
            self.assertEqual(native.read(0x8985C8 + 4 * (species-1)), 0x898499)
            index = native.read(location)
            self.assertEqual(index, 7323 if species == 30 else 7324)
            script = declarations(archive.read(paths[index]))
            self.assertEqual(script['[stackable type]'], ['[upgradable legacy]', '0'])
            values = list(map(int, script['[int data]']))
            native.write(data, *values)
            native.write(table + 0xC0, data, data + len(values) * 4)
            for pair, expected in zip(rolls, cases):
                for draw in pair:
                    with self.subTest(index=index, draw=draw):
                        native.write(dice, 100_000 + draw)
                        native.call(0x88F890, pet)
                        self.assertEqual(tuple(native.read(pet + off) for off in (0x7DC, 0x7E4, 0x7E0)), expected)

    def test_release(self):
        """隔离通用 AI 更新与场景渲染，在末帧切换动作，只有控制席经 +4A4 发出物品号。"""
        native = OriginalGameWindows()
        cpu = native.cpu
        pet, vtable, owner, main, extra = (0x2020000, 0x2030000, 0x2040000, 0x2050000, 0x2060000)
        net, chan, code = 0x2070000, 0x2071000, 0x2072000
        native.write(pet, vtable)
        native.write(pet + 0x630, 4)
        native.write(pet + 0x69C, main)
        native.write(pet + 0x7DC, 7317, 5, 5)
        native.write(pet + 0x7F0 + 5*4, extra)
        native.write(owner, vtable)
        native.write(vtable + 0x4A4, native.read(0xDF1844 + 0x4A4))
        native.write(0x108C6E8, net)
        native.write(0x114F928, chan)
        native.write(0xD0128C, code + 0x150)
        native.write(net, vtable)
        native.write(chan, vtable)
        calls = []

        def capture(emulator, address, size, user):
            """收集写入器参数，在换动作时同步当前动作指针。"""
            args = emulator.reg_read(UC_X86_REG_ESP) + 4
            if address == code + 0xFC:
                native.write(pet + 0xD8, native.read(args))
            elif address == code + 8:
                calls.append((native.read(args), native.read(args+4)))
            elif address in (code + 0x24, code + 0x2C):
                calls.append(native.read(args))

        for entry, stub in (
            (0x4A8E70, 'a100300702 c3'), (0x5356D0, 'c3'), (0x4A0170, 'b80f000000 c3'), (0xAD9BC0, 'c20400'),
            (0x88FFB0, 'c20800'), (0x88F3F0, 'c20400'), (code + 0x150, 'b878563412 c3'),
        ):
            cpu.mem_write(entry, bytes.fromhex(stub))
        for slot, stub in (
            (0x68, 'b801000000 c3'), (0x198, 'b800000402 c3'), (0x130, '31c0 c3'),
            (0x104, 'c22800'), (0xFC, 'c20400'), (0x40, 'b807000000 c3'),
            (0x44, 'b81a000000 c3'), (8, 'c20800'), (0x24, 'c20400'), (0x2C, 'c20400'),
        ):
            target = code + slot if slot != 0x40 else code + 0x120
            native.write(vtable + slot, target)
            cpu.mem_write(target, bytes.fromhex(stub))
        # 网络对象的发送和主人的第二个身份字段使用不同的 +44 虚方法。
        native.write(chan, chan + 0x100)
        native.write(chan + 0x144, code + 0x200)
        cpu.mem_write(code + 0x200, bytes.fromhex('c21000'))
        cpu.hook_add(UC_HOOK_CODE, capture, begin=code, end=code+0x200)
        for controlled in (0, 1):
            calls.clear()
            native.write(pet + 0xD8, main)
            native.write(0x2073000, controlled)
            for frame in (13, 14, 14):
                native.write(main + 0xF8, frame)
                native.call(0x890180, pet)
                self.assertEqual(native.read(pet + 0xD8), main if frame == 13 else extra)
                expected = [(0x18, 2), 7, 26, 7317, 0x12345678] if controlled and frame == 14 else []
                self.assertEqual(calls, expected)


if __name__ == '__main__':
    unittest.main()
