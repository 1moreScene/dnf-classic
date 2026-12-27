"""执行本地原版擒月炎坐标、异常种类统计和狂 · 霸王拳攻击参数，供 Rust 脚本回归对照。"""
import hashlib
import json
import struct
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from test_fighter_brawler import cargo
from test_fighter_suplex import Archive, ROOT, SuplexOracle, dungeon_data

EVIDENCE = ROOT / "docs/pvf-script/evidence/fighter-brawler-grab.json"


class BrawlerOracle(SuplexOracle):
    """复用受体虚表与安全字段读写边界，保留原 523C10、6D8DC0 及整数浮点运算。"""

    def __init__(self):
        """提供 +434 的活动异常查询，按技能指针选择不同的 SKL 列。"""
        super().__init__()
        self.ride = self.skill + 0x100
        self.active = set()
        m = self.m
        stub = m.stop + 0x3e00
        m.write(self.table + 0x434, stub)
        self.virtual_calls[stub] = 0x434
        m.cpu.mem_write(stub, bytes.fromhex("c20400"))
        m.write(self.actor + 0x3514, self.target)

    def observe(self, cpu, addr, size, user):
        """5CB812 要求施放者状态 31 与受体状态九，其他姿态接口沿用上级实现。"""
        slot = self.virtual_calls.get(addr)
        if slot == 0x23C:
            cpu.reg_write(UC_X86_REG_EAX, 31 if cpu.reg_read(UC_X86_REG_ECX) == self.actor else 9)
        elif slot == 0x434:
            kind = self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            cpu.reg_write(UC_X86_REG_EAX, int(kind in self.active))
        else:
            super().observe(cpu, addr, size, user)

    def record(self, cpu, addr, size, user):
        """保留虚调用形参，不将 14 和 74 的等级数据拼在一起。"""
        if addr == 0x4D9B00:
            self.values = self.tables[cpu.reg_read(UC_X86_REG_ECX)]
        super().record(cpu, addr, size, user)
        if addr in self.virtual and self.virtual[addr][0] == 0x6A0:
            skill = self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            assert skill in (14, 74)
            cpu.reg_write(UC_X86_REG_EAX, self.skill if skill == 74 else self.ride)

    def trajectory(self, height, facing):
        """逐帧执行 5CB800，记录传给受体坐标虚函数的实参。"""
        self.height = (0, height)
        self.facing = facing
        m = self.m
        m.write(self.effect + 0x74, -1)
        for frame in range(14):
            self.point = None
            m.write(self.animation + 0xF8, frame)
            m.call(0x5CB800, self.effect)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop and self.point
            yield [height, facing, frame, *self.point]

    def count(self, kinds):
        """传入实际受体并从原函数读取活动种类数。"""
        self.active = kinds
        return self.m.call(0x6D8DC0, self.actor, self.target)

    def grip(self, row, kinds):
        """从原 SKL 读入两次攻击的初始值，分别运行 6DF035 和 6E884E 的乘除与回写。"""
        m = self.m
        base = m.stack + 0x400
        outputs = []
        for initial, start, stop in ((row[0]-100, 0x6DF035, 0x6DF088), (row[1]-100, 0x6E884E, 0x6E886B)):
            m.write(self.actor + 0x244, initial)
            m.write(base - 0x10, kinds)
            for reg, value in ((UC_X86_REG_EBX, kinds), (UC_X86_REG_ESI, self.actor if start == 0x6DF035 else initial),
                               (UC_X86_REG_EAX, row[3]), (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, base)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(start, stop, count=100)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == stop
            outputs.append(m.read(self.actor + 0x244) if start == 0x6DF035 else m.cpu.reg_read(UC_X86_REG_ESI))
        return outputs

    def punch(self, mount, crazy, kinds, final):
        """重装 ATK 之后执行原 6E7A80 或 6E7EA6，取传给直击和子 OBJ 的不同伤害。"""
        m = self.m
        self.tables = {self.ride: mount, self.skill: crazy}
        self.active = kinds
        base = m.stack + 0x400
        m.write(base - 0x14, self.ride)
        for reg, value in ((UC_X86_REG_EBX, self.actor), (UC_X86_REG_ESI, self.skill),
                           (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, base)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(0x6E7EA6 if final else 0x6E7A80, 0x6E800A, count=3000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6E800A
        direct = int(struct.unpack("<f", m.cpu.mem_read(self.actor + 0x234, 4))[0]) if final else m.read(self.actor + 0x244)
        return [direct, m.read(base - 0x10), m.cpu.reg_read(UC_X86_REG_EDI) & 0xffff]


def samples():
    """从原始映像和 PVF 提取可复核的输入、输出与版本标识。"""
    oracle = BrawlerOracle()
    m = oracle.m
    pvf = ROOT / "dnf-client/Script.pvf"
    a = Archive.open(pvf)
    columns, grip, recovery = dungeon_data(a, "skill/fighter/grabexplosion.skl")
    assert (columns, recovery) == (4, [500])
    w, ride, static = dungeon_data(a, "skill/fighter/mount.skl")
    v, crazy, oracle.static = dungeon_data(a, "skill/fighter/crazymount.skl")
    assert (w, v, static, oracle.static) == (3, 6, [7, 500], [8, 500, 40])
    entries = [m.read(0x6F8890 + 4 * (state-19)) for state in (26, 27, 31)]
    assert entries == [0x6EF575, 0x6EF67A, 0x6F0456]
    single = [oracle.count({i}) for i in range(18)]
    assert oracle.count(set(range(18))) == sum(single)
    return dict(exe_sha256=hashlib.sha256((ROOT / "raw-exe/DNF.exe").read_bytes()).hexdigest(),
                pvf_sha256=hashlib.sha256(pvf.read_bytes()).hexdigest(),
                entries=[hex(address) for address in entries], counted=single,
                grip=[[level, count, *oracle.grip(grip[(level-1)*columns:level*columns], count)]
                      for level in (1, 10, 20, 30) for count in (0, 1, 4, sum(single))],
                positions=[pt for height in (40, 105, 155) for facing in (0, 1)
                           for pt in oracle.trajectory(height, facing)],
                punches=[[i, j, len(kinds), int(final), *oracle.punch(ride[(i-1)*w:i*w], crazy[(j-1)*v:j*v], kinds, final)]
                         for i, j in ((5, 1), (14, 5), (20, 10), (30, 20))
                         for kinds in (set(), {1}, {1, 11, 15}) for final in (False, True)])


class BrawlerGrab(unittest.TestCase):
    """原版片段和生产代码分别执行，保持证据文件独立。"""

    def test_exe(self):
        """脚本参数固定，报告必须逐项匹配原始执行。"""
        self.assertEqual(samples(), json.loads(EVIDENCE.read_text(encoding="utf-8")))

    def test_runtime(self):
        """独立目录构建街霸，保留其余职业全部编译和断言。"""
        cargo("test", "--locked", "--offline", "-p", "dnf-game", "--lib", "fighter_brawler_grab")


if __name__ == "__main__":
    unittest.main()
