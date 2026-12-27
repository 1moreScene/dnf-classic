"""在本地 Citris-60 中复核 CNFighter 三个技能的 x86 消费与实际脚本资源。"""
import hashlib
from pathlib import Path
import re
import struct
import sys
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
    UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)

from reference_fighter_skills_exe import dungeon_data
from reference_pvf import Archive
from test_fighter_strikes import StrikeOracle

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from nen_aura_resources import dependencies


class NenOracle(StrikeOracle):
    """屏蔽文件、网络及属性容器，保留控制权判断、伤害运算、方向和所有原始分支。"""

    def __init__(self):
        """复用 4FA8F0 边界记录器并提供 PTL 和状态向量缓存。"""
        super().__init__()
        m = self.m
        stub = m.stop + 0x100 + 0x2D4
        m.write(self.table + 0x2D4, stub)
        self.virtual[stub] = (0x2D4, 1)
        m.cpu.mem_write(stub, bytes.fromhex("c20400"))
        for addr, data in [
            (0x562760, "c21800"), (0x43A310, "c3"), (0x402320, "c20400"),
            (0x476490, "c20400"), (0x4020F0, "c3"),
        ]:
            m.cpu.mem_write(addr, bytes.fromhex(data))

    def record(self, cpu, address, size, user):
        """伤害参数从传入的实际地下城行取值，调用方的减一百仍由原指令完成。"""
        super().record(cpu, address, size, user)
        if address in self.virtual and self.virtual[address][0] == 0x2D4:
            cpu.reg_write(UC_X86_REG_EAX, self.animation)
        if address == 0x562760:
            column = self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            self.columns.append(["562760", column])
            cpu.reg_write(UC_X86_REG_EAX, self.values[column])

    def execute(self, start, end, edi=0):
        """运行到原入口共同收尾。每次清除记录，角色方向与缓存保持在同一实例。"""
        m = self.m
        self.calls.clear()
        self.packets.clear()
        self.columns.clear()
        for register, value in [
            (UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, edi),
            (UC_X86_REG_EBX, 0), (UC_X86_REG_ESP, m.stack),
            (UC_X86_REG_EBP, m.stack + 0x400),
        ]:
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(start, end, count=1500)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end

    def release(self, skill, controlling):
        """6F723D 由登记的技能号和公共阶段号选取 +2CC，不从物件编号直接跳转。"""
        self.controls = controlling
        self.m.write(self.arguments, skill)
        self.m.write(self.actor + 0x2CF0, 1)
        self.execute(0x6F723D, 0x6F8797, self.arguments)
        return self.packets

    def tiger(self, index):
        """执行 6F5DD2、6F61BE、6F6437，验证原 ATK、主体和附层下标及状态参数。"""
        self.m.write(self.actor + 0x36C8, 1)
        self.m.write(self.actor + 0x20DC, index)
        self.m.write(self.actor + 0x36CC, *[self.animation + 4*i for i in (0, 1, 2, 3, 4, 6, 5)])
        self.m.write(self.actor + 0x27C, 18)
        self.execute(*({5: (0x6F61BE, 0x6F6365), 6: (0x6F6437, 0x6F65DE)}.get(index, (0x6F5DD2, 0x6F6116))))
        args = {key: row for key, row in self.calls}
        assert args["104"][1] == self.animation + index*4
        if index > 4:
            assert args["3B0"] == [47 + index] and args["1A4"] == [38 + index]
        return [row[0] for key, row in self.calls if key == "6B8"]


class NenTests(unittest.TestCase):
    """数据、原状态机以及渲染资源入口分开核对。"""

    @classmethod
    def setUpClass(cls):
        """锁定项目使用的 PE 与客户端 Script.pvf。"""
        for name, signature in [
            ("raw-exe/DNF.exe", "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"),
            ("dnf-client/Script.pvf", "a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697"),
        ]:
            assert hashlib.sha256((ROOT / name).read_bytes()).hexdigest() == signature
        cls.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")

    def test_dependencies(self):
        """七项装扮主体、攻击、附层以及两份 OBJ 依赖均应可直接解析。"""
        paths, labels = dependencies(self.pvf)
        self.assertEqual(len(paths), 34)
        self.assertIn("NEN_RIGERATK_FIN", labels)
        self.assertEqual(sum("whitetiger" in name for name in paths), 21)

        def read(path):
            """按原 EQU 与 LAY 查双层武器入口，忽略重复回车。"""
            return self.pvf.read(path).decode("cp949", "replace").replace("\r", "")

        equipment = read("equipment/equipment.lst")
        body = read("character/fighter/fighter.chr").split("[etc motion]")[1]
        names = re.findall(r"`Animation/([^`]+)`", body)[47:54]
        self.assertEqual(len(names), 7)
        for weapon in [29000, 29001, 29300, 29600, 29900, 30200]:
            path = "equipment/" + re.search(rf"^{weapon}\s+`([^`]+)`", equipment, re.M)[1]
            layers = re.findall(r"\[layer variation\]\n\d+\n`([^`]+)`\n<include> `([^`]+)`", read(path))
            self.assertEqual(len(layers), 2)
            for folder, lay in layers:
                motions = read(lay).split("[etc motion]")[1]
                self.assertEqual(re.findall(r"`%s/([^`]+)`", motions)[47:54], names)
                for name in names:
                    layer = self.pvf.read(path.rsplit("/", 1)[0] + "/" + folder + "/" + name)
                    self.assertEqual(layer[:2], self.pvf.read("character/fighter/animation/" + name)[:2])

    def test_guard_area(self):
        """逐级执行 651E40 和 408580，独立核对同队、高度、横轴和经 29 修正的纵轴界限。"""
        o = NenOracle()
        m = o.m
        m.write(0x102A120, 29)
        m.cpu.mem_write(0xC5C294, bytes.fromhex("83ec04db0c2458c3"))
        m.write(o.table + 8, 0x408580)
        for i, slot in enumerate([0x98, 0x9C, 0xA0, 0x1D0], start=1):
            stub = m.stop + 0x900 + i * 8
            m.write(o.table + slot, stub)
            m.cpu.mem_write(stub, bytes([0x8B, 0x41, 4*i, 0xC3]))
        m.write(o.actor, o.table, 400, 230, 0, 3)
        width, rows, _ = dungeon_data(self.pvf, "skill/fighter/nenguard.skl")
        for diameter in rows[1::width]:
            radius = diameter // 2
            height = 3 * radius // 2
            depth = int((radius + 1) * 29 * 0.01)
            m.write(o.actor + 0x8B0, radius)
            for x, y, z, team, result in [
                (radius, 0, height, 3, 1), (radius + 1, 0, 0, 3, 0),
                (0, 0, height + 1, 3, 0), (0, 0, 0, 2, 0),
                (0, depth, 0, 3, 1), (0, depth + 1, 0, 3, 0),
            ]:
                m.write(o.animation, o.table, 400 + x, 230 + y, z, team)
                actual = m.call(0x651E40, o.actor, o.animation) & 0xFF
                self.assertEqual(actual, result, (diameter, x, y, z, team))

    def test_release(self):
        """对一级和二十级检查发送者、观察席、方向、参数单位和原附加字节。"""
        o = NenOracle()
        for skill, name in [(40, "spiralnen"), (42, "nenguard")]:
            width, rows, o.static = dungeon_data(self.pvf, f"skill/fighter/{name}.skl")
            o.m.write(o.actor + 0x3574, 1)
            for level in [1, 20]:
                o.level = level
                o.values = rows[(level-1)*width:level*width]
                self.assertFalse(o.release(skill, False))
                packet, = o.release(skill, True)
                args = packet["args"]
                if skill == 40:
                    self.assertEqual(args[0:2], [21007, (o.values[0]-100) & 0xFFFFFFFF])
                    self.assertEqual(o.m.read(o.animation+0x59), o.values[1])
                    self.assertEqual(args[3:10], [0, 0, 0, 50, int(level==20), o.actor, 5])
                    self.assertEqual(packet["data"], struct.pack("<BHH", o.values[2], o.static[0], o.values[3]).hex())
                else:
                    self.assertEqual(args, [21010, level, 0, 0, 0, 0, 0, 4, 0, 0])
                    self.assertEqual(packet["data"], "")

    def test_white_tiger(self):
        """五段普通攻击和冲跳攻击取七个独立百分比，首三段保留武器表声音。"""
        o = NenOracle()
        width, rows, o.static = dungeon_data(self.pvf, "skill/fighter/nenmonsterwhitetiger.skl")
        self.assertEqual([o.m.read(0xDCEE44 + 4*k) for k in range(4)], [1, 1, 4, 3])
        for level in [1, 20]:
            o.values = rows[(level-1)*width:level*width]
            o.level = level
            for index in range(7):
                self.assertEqual(o.tiger(index), [[0, 2], [1, 3], [1, 3], [], [], [], []][index])
                self.assertEqual(o.m.read(o.actor+0x244), (o.values[index]-100) & 0xFFFFFFFF)
                self.assertEqual(o.m.read(o.actor+0x27C), 6 if index >= 4 else 18)
                columns = [[8, 9, 10, 11], [14, 9, 10, 11], [15, 9, 10, 11]]
                self.assertEqual([v for _, v in o.columns], [index] + (columns[index-4] if index >= 4 else []))


if __name__ == "__main__":
    unittest.main()
