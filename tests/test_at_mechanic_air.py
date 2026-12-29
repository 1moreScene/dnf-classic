"""用原版 x86 复核女枪空投、工厂和空战机械的角色分支、机体与炮口。"""
from pathlib import Path
import re
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                               UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from gunner_mechanic_air import (Archive, OriginalGameWindows, decode, original_pvf,
                                 record, registry, split)


class AirMachine(OriginalGameWindows):
    """角色和召唤物的虚方法边界只提供坐标、语音回调与原料。"""

    def __init__(self, female):
        """依照 +2414 和 +3008 分别设置角色性别与召唤物子类型。"""
        super().__init__()
        self.table = self.manager + 0x4000
        self.write(self.manager, self.table)
        self.write(self.manager + 0x2414, int(female))
        self.write(self.manager + 0x3008, int(female))

    def execute(self, start, stop, *, eax=0, ebx=1):
        """按输入寄存器执行到消费点，同步校验终止地址。"""
        for reg, value in ((UC_X86_REG_EAX, eax), (UC_X86_REG_EBX, ebx),
                           (UC_X86_REG_ESI, self.manager), (UC_X86_REG_ESP, self.stack),
                           (UC_X86_REG_EBP, self.stack + 256)):
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, stop, count=200)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == stop
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def voice(self, pointer):
        """原版虚调用的首参指向宽字符串。"""
        return self.cpu.mem_read(pointer, 80).decode("utf-16le", "ignore").split("\0", 1)[0]

    def voices(self):
        """执行 59 的语音调用、83 的语音选择、63 的模板入栈和语音调用。"""
        self.write(self.table + 0x118, self.stop)
        self.cpu.mem_write(self.stop, b"\xc2\x10\x00")
        self.cpu.mem_write(0x404540, b"\xc2\x04\x00")
        events = []

        def capture(cpu, address, size, userdata):
            """复制 +118 的源字符串和分组号，保留原调用顺序。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            events.append((self.voice(self.read(sp + 4)), self.read(sp + 8)))

        self.cpu.hook_add(UC_HOOK_CODE, capture, begin=self.stop, end=self.stop)
        self.execute(0x717A60, 0x717A94)
        factory = self.voice(self.execute(0x718BCF, 0x719C3F))
        self.execute(0x7114AD, 0x7114F6)
        return events, factory, self.read(self.stack + 256 - 16)

    def muzzle(self, slot, right):
        """将角色放在 (800,300,150)，保留 7D0DE5 的朝向和七档俯仰查表。"""
        self.write(self.manager + 0x30B4, slot)
        for i, coord in enumerate((800, 300, 150)):
            address = self.stop + i * 16
            self.write(self.table + 0x98 + i * 4, address)
            self.cpu.mem_write(address, b"\xb8" + struct.pack("<I", coord) + b"\xc3")
        z = self.execute(0x7D0DE5, 0x7D0E95, eax=int(right))
        return self.read(self.stack + 240), self.read(self.stack + 236), z

    def pitch(self, angle):
        """装入原版七套主体，执行机体 1Ah 的写参和虚表收包。保留原版时间差计算。"""
        main = self.stop + 512
        for key, address, code in [
            (0x3AC, main, b"\xb8\x00\x00\x00\x00\xc2\x04\x00"),
            (0x3B0, main+32, b"\x8b\x44\x24\x04\xc2\x04\x00"),
            (0xFC, main+64, b"\xc2\x04\x00"),
            (0x40, main+96, b"\xb8\x11\x02\x00\x00\xc3"),
            (0x44, main+128, b"\xb8\x17\x00\x00\x00\xc3"),
        ]:
            self.write(self.table+key, address)
            self.cpu.mem_write(address, code)
        self.execute(0x7D0162, 0x7D0199)
        self.write(self.manager+0x30B4, angle)
        self.execute(0x7CF8E2, 0x7CF900)
        sp = self.cpu.reg_read(UC_X86_REG_ESP)
        args = [self.read(sp+i*4) for i in range(7)]
        assert args == [self.manager, 0x211, 23, angle, 0, 0, 1], args
        self.write(self.manager+0x30B4, -1)
        body = self.manager + 0x6000
        self.write(self.manager+0xD8, body)
        self.write(body+0x54, 2742)
        self.write(body+0x158, 2500)
        event = []

        def record_body(cpu, pc, size, userdata):
            """记录 +FC 选取的主体与 ADB2A0 接收的经过时间。"""
            event.append(self.read(cpu.reg_read(UC_X86_REG_ESP)+4))

        bounds = [main+64, 0xADB2A0, 0xADAF80]
        for addr in bounds:
            self.cpu.mem_write(addr, b"\xc2\x04\x00")
        handles = [self.cpu.hook_add(UC_HOOK_CODE, record_body, begin=addr, end=addr) for addr in bounds]
        try:
            self.call(self.read(0xE2EC2C+0x2B0), self.manager, args[3], 0, 0)
        finally:
            for handle in handles:
                self.cpu.hook_del(handle)
        return self.read(self.manager+0x30B4), event

    def timers(self, age, cooldown, warning):
        """替换 BC3B90 的时间读数和状态投递边界，保留 S5 与 500 毫秒的裁决。"""
        self.write(self.manager+0x305C, cooldown)
        clock = self.manager + 0x7000
        self.write(clock, age)
        self.cpu.mem_write(0xBC3B90, b"\xa1" + struct.pack("<I", clock) + b"\xc3")
        self.execute(0x7D0A7C, 0x7D0AA1)
        self.write(self.table + 0x2A0, self.stop)
        self.cpu.mem_write(self.stop, b"\xc2\x14\x00")
        self.write(clock, warning)
        self.write(self.stack-20, 0)
        self.execute(0x7D1AF9, 0x7D1BB4)
        return self.read(self.manager+0x307C), self.read(self.stack-20)

    def prefer(self, current, candidate):
        """执行 7D0D0D，虚表 +8 传距离，7D1C50 的边界返回当轮先前分配计数。"""
        old, new = self.manager + 0x5000, self.manager
        self.write(self.table + 8, self.stop)
        self.write(old + 4, *current)
        self.write(new + 4, *candidate)
        self.cpu.reg_write(UC_X86_REG_EDI, self.manager)
        self.write(self.stack + 244, self.manager)
        self.write(self.stack + 252, old)
        self.cpu.mem_write(0x7D1C50, bytes.fromhex("8b4424048b4004c20400"))
        self.cpu.mem_write(self.stop, bytes.fromhex("8b4424048b4008c20800"))
        self.execute(0x7D0D0D, 0x7D0D69)
        return self.read(self.stack + 252) == new

    def move_boost(self, forward, frame):
        """+38C 给出前进动作指针。7D1880 比较当前对象并决定后层 ETC 编号。"""
        ani = self.manager + 0x8000
        self.write(ani + 0xF8, frame)
        self.execute(0x7D1880, 0x7D18A3, eax=ani if forward else ani + 512, ebx=ani)
        return self.cpu.reg_read(UC_X86_REG_EDI)


class AtMechanicAir(unittest.TestCase):
    """原版取值与 Rust 角色、场景用例互相核对。"""

    def test_at_mechanic_air_voice(self):
        """确认 +2414 只改变 59 的投掷声，另外两个技能另选一组语音。"""
        self.assertEqual(AirMachine(False).voices(), (
            [("GN_THROW", 0xFFFFFFFF), ("R_DROPSHIP_RADIO", 21), ("GN_TRMPESTER", 0xFFFFFFFF)],
            "GN_SPARROW_FACTORY", 60018))
        self.assertEqual(AirMachine(True).voices(), (
            [("R_DROPSHIP_RADIO", 21), ("FG_GFORCE", 0xFFFFFFFF)],
            "FG_SPARROW_FACTORY", 60041))

    def test_at_mechanic_air_muzzle(self):
        """两个模板各七档、左右朝向及移动首帧切换。"""
        for female, offsets in [
            (True, [(76, 83), (79, 69), (78, 54), (70, 39), (62, 23), (52, 14), (31, 9)]),
            (False, [(63, 73), (65, 60), (60, 45), (56, 31), (47, 26), (40, 14), (24, 7)]),
        ]:
            m = AirMachine(female)
            for i, (x, z) in enumerate(offsets):
                self.assertEqual(m.muzzle(i, False), (800 - x, 300, 150 + z))
                self.assertEqual(m.muzzle(i, True), (800 + x, 300, 150 + z))
            for forward in (False, True):
                base = 10 if forward else 12
                self.assertEqual(m.move_boost(forward, 0), base + int(female))
                self.assertEqual(m.move_boost(forward, 1), base + 1)

    def test_at_mechanic_air_assignment(self):
        """原比较分支的次数优先于距离。相同次数与距离时保留先前受体。"""
        m = AirMachine(True)
        for old in [(0, 23), (0, 90), (1, 12), (3, 60)]:
            for new in [(0, 23), (0, 90), (1, 12), (3, 60)]:
                self.assertEqual(m.prefer(old, new), new < old)

    def test_at_mechanic_air_pitch(self):
        """七档收发共享时间，机枪攻击槽零和六个 ETC 位置不同。"""
        m = AirMachine(True)
        for angle, body in enumerate([0, 3, 4, 5, 6, 7, 8]):
            self.assertEqual(m.pitch(angle), (angle, [body, 242, 0]))

    def test_at_mechanic_air_timer(self):
        """导弹延迟为本次 63 的 S5。寿命触发的预警不使用 S5。"""
        for age, cooldown in [(308, 91), (5200, 4700)]:
            for timer, requested in [(499, 0), (500, 18), (501, 18)]:
                self.assertEqual(AirMachine(True).timers(age, cooldown, timer),
                                 (age+cooldown, requested))

    def test_at_mechanic_air_delivery(self):
        """从本职业的脚本复算 15h，真实执行写入器并复核攻防双方使用的机体脚本。"""
        a = original_pvf()
        runtime = Archive.open(ROOT / "dnf-client/Script.pvf")
        table = {r["id"]: r["path"] for r in registry(a, "skill/atgunnerskill.lst")}
        sd = decode(a.read("data/skill/gunner.sd"))[1]
        offset = int(re.search(r"sf x offset[^0-9-]*(-?\d+)", sd, re.I)[1])
        for id_ in (59, 63, 83):
            raw = a.read(table[id_])
            self.assertEqual(raw, runtime.read(table[id_]))
            for mode in ("dungeon", "pvp"):
                for level in (1, 2):
                    s, row = split(raw, mode, level)
                    if id_ == 63:
                        self.assertGreaterEqual(len(row), 6)
                        self.assertGreaterEqual(len(s), 9)
                        continue
                    if id_ == 59:
                        expected = (22223, s[8], 0, struct.pack("<4BHH4B", *s[:4], *row[:5], s[9]))
                    else:
                        expected = (22255, row[1], offset, struct.pack("<HBHHHHh", s[1], s[2],
                                    s[3] // 2, s[4] // 2, row[0], row[2], row[5] - 100))
                    out = record(id_, level, s, row, offset)
                    self.assertEqual((out["index"], out["parameter"], out["x"], bytes.fromhex(out["data"])), expected)
        for name, count in (("tempester", 15), ("tempesterat", 16)):
            path = f"monster/gunner/robot/{name}.mob"
            raw = a.read(path)
            self.assertEqual(runtime.read(path), raw)
            etc = decode(raw)[1].split("[etc motion]")[1].split("[/etc motion]")[0]
            layers = re.findall(r"`([^`]+)`", etc)
            self.assertEqual(len(layers), count)
            if count == 16:
                self.assertEqual(layers[15], "TempesterATAni/EffectBoostStayGlow.ani")


if __name__ == "__main__":
    unittest.main()
