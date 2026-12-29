"""用真实 PE32 和同版客户端复算空投、工厂与风暴的读取边界。"""
from pathlib import Path
import json
import struct
import sys
import unittest

sys.path.insert(0,str(Path(__file__).resolve().parents[1] / "tools"))
from gunner_mechanic_air import OUTPUT, evidence, record, choice


class MechanicAir(unittest.TestCase):
    """原始档案、实参扰动与分布的独立核对。"""

    def test_citris(self):
        """核对原稿、运行档 SHA、两种模式两个等级、真实列号、七档角度与对象 RTTI。"""
        actual = evidence()
        self.assertEqual(actual, json.loads(OUTPUT.read_text()))
        self.assertEqual(actual["draws"], {"60014":75,"60015":22,"60016":1,"60017":2})
        self.assertEqual(len(actual["casts"]), 8)
        self.assertEqual(actual["actors"]["10607"]["quick"][0], [59,4])
        self.assertEqual(actual["actors"]["10613"]["quick"][:2], [[83,8],[59,11]])
        self.assertEqual(set(actual["actors"]["10613"]["keys"]), {"sparrow","drop"})
        self.assertEqual(actual["muzzle"][0], [63,73,25])
        self.assertEqual(len(actual["missiles"]), 12)
        first, second = actual["missiles"][:2]
        self.assertEqual([first["via"][0],second["via"][0]], [925,474])
        for flight in actual["missiles"]:
            self.assertEqual(flight["samples"][-1][1:4],flight["target"])
        self.assertEqual(len(actual["sparrow"]["sectors"]),11)
        self.assertEqual([a[2] for a in actual["sparrow"]["bearings"]],[0,90,180,270,334,111])

    def test_modified(self):
        """换输入后运行原释放路径，验证截断、半径除二和有符号百分比。"""
        drop = record(59, 3, [1,2,4,8,0,0,0,0,107,8], [660,140,12,7,51], 13)
        self.assertEqual((drop["index"], drop["parameter"],drop["x"]), (22223,107,0))
        self.assertEqual(bytes.fromhex(drop["data"]), struct.pack("<4BHH4B",1,2,4,8,660,140,12,7,51,8))
        factory = record(83, 5, [0,537,3,809,997], [9001,12000,47,0,0,76], 221)
        self.assertEqual((factory["index"],factory["parameter"],factory["x"]),(22255,12000,221))
        self.assertEqual(bytes.fromhex(factory["data"]),struct.pack("<HBHHHHh",537,3,404,498,9001,47,-24))
        self.assertEqual(choice([0,7,0,2]),{60015:7,60017:2})

    def test_machine_controller(self):
        """用原版虚表让创建角色与机体控制角色分席，实测两种指向指令的 4FC5B0 队列。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_ESI
        machine = OriginalGameWindows()
        obj, source, owner = (machine.manager + off for off in [0, 0x4000, 0x8000])
        machine.write(obj + 0xB4, 0x211)
        machine.write(obj + 0x2924, source)
        machine.write(obj + 0x4C8, owner)
        for table in (0xE2C97C, 0xE2D75C, 0xE2DE4C, 0xE2EC2C, 0xE2F31C):
            machine.write(obj, table)
            self.assertEqual(machine.read(table + 0x2A0), 0x4FC5B0)
            self.assertEqual(machine.read(table + 0x37C), 0x7AEA00)
            self.assertEqual(machine.read(table + 0x16C), 0x4BB110)
            self.assertEqual(machine.call(machine.read(table + 0x37C), obj), source)
            for seat in (0, source, owner):
                machine.write(0x10DC134, seat)
                self.assertEqual(machine.call(0x4A8E70, obj), int(seat == owner))

        machine.write(obj, 0xE2EC2C)
        machine.write(obj + 0x480, 1, -1)
        for seat in (source, owner):
            machine.write(0x10DC134, seat)
            machine.call(0x7CF6F0, obj, 700, 300)
            self.assertEqual([machine.read(obj + n) for n in (0x30E0, 0x30E4)], [700, 300])
            machine.cpu.reg_write(UC_X86_REG_ESP, machine.stack)
            machine.cpu.reg_write(UC_X86_REG_ESI, obj)
            machine.cpu.emu_start(0x7D1C01, 0x7D1C47, count=800)
            self.assertEqual(machine.cpu.reg_read(UC_X86_REG_EIP), 0x7D1C47)
            self.assertEqual(machine.read(obj + 0x30DC), int(seat == owner))
            self.assertEqual(machine.read(obj + 0x484), 18 if seat == owner else 0xFFFFFFFF)

        machine.write(obj, 0xE2F31C)
        machine.write(obj + 0x480, 1, -1)
        # 将外部随机数置零，散布、四参数拷贝和控制者判断均使用原版函数。
        machine.cpu.mem_write(0x92B830, b"\x31\xc0\xc3")
        for seat in (source, owner):
            machine.write(0x10DC134, seat)
            machine.call(0x7CF060, obj, 700, 300, 10, 129)
            self.assertEqual(machine.cpu.reg_read(UC_X86_REG_EIP), machine.stop)
            self.assertEqual(machine.read(obj + 0x484), 20 if seat == owner else 0xFFFFFFFF)
        begin = machine.read(obj + 0x48C)
        self.assertEqual([machine.read(begin + i * 4) for i in range(4)], [685, 290, 10, 129])

    def test_drop_axes(self):
        """运行 7CD5D7 至 7CD66B，保留虚表、物理对象和面向读取，拦截各写入入口以比对实参。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EIP
        m = OriginalGameWindows()
        obj, motion, body, vtbl = (m.manager + n for n in [0, 0x4000, 0x5000, 0x6000])
        m.write(obj, 0xE2C97C)
        m.write(obj + 0xC8, motion)
        m.write(motion, body)
        m.write(body, vtbl)
        m.write(vtbl + 12, m.stop + 16)
        entries = {0x4C8F20: 6, 0x4C9040: 6, 0x5004F0: 3, 0x4C9380: 2, m.stop + 16: 2}
        calls = []
        def observe(cpu, pc, size, user):
            """只记录调用时的 this 与压栈值。"""
            if pc in entries:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                calls.append((pc, cpu.reg_read(UC_X86_REG_ECX), [m.read(sp+4+i*4) for i in range(entries[pc])]))
        m.cpu.hook_add(UC_HOOK_CODE, observe)
        for addr, count in entries.items():
            m.cpu.mem_write(addr, bytes([194, count*4, 0]))
        for right, vx, vz in [(0, 200, -500), (1, 320, -400)]:
            calls.clear()
            m.write(body + 0x34, right)
            m.write(obj + 0x3030, vx, vz)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.emu_start(0x7CD5D7, 0x7CD66B, count=140)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x7CD66B)
            self.assertEqual(calls, [
                (0x4C8F20, obj, [0, 0, 1000, 1000, 0x3F800000, 0x3F800000]),
                (0x4C9040, obj, [0, vx, vx, 0, 0, 0]),
                (0x4C9040, obj, [1, 0, 0, 0, 0, 0]),
                (0x5004F0, obj, [right, 4, 1]),
                (0x4C9380, obj, [0, 0]),
                (m.stop+16, body, [2, struct.unpack("<I", struct.pack("<f", vz))[0]]),
            ])

    def test_hover_axis(self):
        """执行 CNTempester 共用待机分支，保留原高度、控制权、三轴存储及整毫秒计算。"""
        from reference_skill_exe import OriginalSkills
        from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW

        m = OriginalSkills()
        # 还原 OriginalPhysics 的固定 0.5 包装读取，449F70 本身仍执行原始指令。
        m.cpu.mem_write(0x438B60, b'\xd9\x05' + struct.pack('<I', m.vector + 0x100) + b'\xc3')
        obj, axis, body = m.actor, m.obj, m.obj + 8
        self.assertEqual(m.read_i(0xE2EC2C + 0x238), 0x7D01D0)
        self.assertEqual(m.read_i(0xE2EC2C + 0x210), 0x43E430)
        self.assertEqual(m.read_i(0xE2EC2C + 0x214), 0x43E430)
        self.assertEqual(m.read_i(0xE2EC2C + 0xA0), 0x4084A0)
        for height, z, velocity, acceleration, remaining in [
            (150, 0., 0x4408EE3E, -1000, 547),
            (150, 89.499, 0x43AEA47A, -1000, 349),
            (150, 89.5, 0x43AD3480, -1000, 346),
            (150, 89.7, 0x43AD3480, -1000, 346),
            (117, 190., 0xC3BF0CBB, 1000, 382),
            (0, 0., 0, 0, -1),
            (150, 150., 0, 0, -1),
        ]:
            with self.subTest(height=height, z=z):
                m.reset()
                m.cpu.mem_write(axis, bytes(0x220))
                m.write_i(obj, 0xE2EC2C)
                m.write_i(obj + 0xC8, axis)
                m.write_i(obj + 0x1F0, height)
                m.write_i(obj + 0x4C8, obj)
                m.write_i(0x10DC134, obj)
                m.write_i(axis + 0x74, obj)
                m.write_i(body, 0xD23820)
                m.protect(axis + 0xE8, 0)
                m.protect(obj + 0x1EF0, 0)
                m.cpu.mem_write(body + 12, struct.pack('<f', z))
                m.cpu.reg_write(UC_X86_REG_ESP, 0x20A0000)
                m.cpu.reg_write(UC_X86_REG_ESI, obj)
                m.cpu.reg_write(UC_X86_REG_FPCW, 0x27F)
                m.cpu.emu_start(0x4CA25F, 0x4CA2D8, count=2200)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4CA2D8)
                self.assertEqual(m.read_i(body + 0x18) & 0xFFFFFFFF, velocity)
                self.assertEqual(m.read_i(body + 0x24), acceleration)
                self.assertEqual(m.read_i(body + 0x30), remaining)

    def test_hover_install(self):
        """重放 16h 的 9458D0 到 945915，分别核对包内初始位置及 +620 写回的三轴。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (UC_X86_REG_EIP, UC_X86_REG_EDI, UC_X86_REG_EBP,
                                       UC_X86_REG_ESP, UC_X86_REG_EBX, UC_X86_REG_FPCW)
        m = OriginalGameWindows()
        obj, axis, frame = m.manager, m.manager + 0x4000, m.stack
        body = axis + 8
        # 只跳过场景登记、着色和拦截机状态 17 的动作。保留 500BB0、原三轴和虚表读写。
        for address, n in ((0x506F50, 0), (0xB48BA0, 3), (0xB48B70, 4),
                           (0x4A24B0, 1), (m.read(0xE2F31C + 0x238), 4)):
            m.cpu.mem_write(address, bytes([0xC2, n*4, 0]))
        m.write(0x108D90C, 1)
        m.cpu.mem_write(m.stop + 16, struct.pack('<f', 0.5))
        m.cpu.mem_write(0x438b60, b'\xd9\x05' + struct.pack('<I', m.stop + 16) + b'\xc3')
        positions = []
        def sample(cpu, pc, size, user):
            """在首个 +8C 返回后以及 +620 退出时读取实际浮点位置。"""
            positions.append(struct.unpack('<3f', cpu.mem_read(body+4, 12)))
        m.cpu.hook_add(UC_HOOK_CODE, sample, begin=0x9458E6, end=0x9458E6)
        m.write(obj + 0xC8, axis)
        m.write(body, 0xD23820)
        for template, height, z, action, expected in (
            (60018, 150, 0, 0, 150), (60041, 150, 0, 0, 150),
            (60018, 117, 42, 1, 117), (60041, 0, 42, 0, 42),
            (60025, 0, 40, 0, 40),
        ):
            with self.subTest(template=template, height=height):
                table = 0xE2F31C if template == 60025 else 0xE2EC2C
                self.assertEqual(m.read(table + 0x620), 0x7CE240 if template == 60025 else 0x500BB0)
                for slot in (0x210, 0x214):
                    self.assertEqual(m.read(table + slot), 0x43E430)
                m.write(obj, table)
                m.write(obj + 0x1F0, height)
                m.write(obj + 0x3008, int(template == 60041))
                m.write(frame - 0x2C, 340)
                m.write(frame - 0x1C, 290)
                m.write(frame - 0x58, z)
                m.write(frame + 0xB, action)
                m.write(frame - 0x24, 0, 0)
                m.cpu.reg_write(UC_X86_REG_ESP, frame - 0x200)
                m.cpu.reg_write(UC_X86_REG_EBP, frame)
                m.cpu.reg_write(UC_X86_REG_EDI, obj)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.cpu.reg_write(UC_X86_REG_FPCW, 0x27F)
                positions.clear()
                m.cpu.emu_start(0x9458D0, 0x945915, count=1400)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x945915)
                self.assertEqual(positions, [(340, 290, z)])
                self.assertEqual(struct.unpack('<3f', m.cpu.mem_read(body+4, 12)), (340,290,expected))
                self.assertEqual(m.read(frame + 0xB) & 0xFF, 0)
