"""执行 Citris-60 的 G 系附加参数写入端。只替换技能读取、角色属性和物件表外部调用。"""
import hashlib
from pathlib import Path
import re
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_ESI

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from gunner_common_evidence import Archive, OriginalGameWindows, original_pvf, registry
from gunner_mechanic_gseries_apc import collect
from reference_ani import parse


def tables(raw, pvp):
    """保留静态与等级列宽，按所选场景使用覆盖表。"""
    text = raw.decode("cp949")
    mode = re.search(r"\[pvp\](.*?)\[/pvp\]", text, re.S)
    if pvp:
        text = mode[1]

    def values(tag):
        """读取原列，禁止越级取末行。"""
        return list(map(int, text.split(f"[{tag}]", 1)[1].split(f"[/{tag}]", 1)[0].split()))

    width, *data = values("level info")
    return values("static data"), list(zip(*[iter(data)] * width, strict=True))


class GSeriesMachine(OriginalGameWindows):
    """原版 x86 执行 6FFCE0、7002E0、7008E0，保留关联技能选择、分支、乘除取整和缓冲区写入。"""

    def __init__(self):
        """保持三个技能地址与返回值可区分。+48 返回已发布的组合编号。"""
        super().__init__()
        self.actor = self.manager + 0x1000
        self.buffer = self.manager + 0x9000
        self.write(self.actor, self.manager)
        self.write(self.actor + 0x3B08, self.actor, self.actor)
        self.write(0xFC5CAC, 256, self.buffer, 0)
        self.slot = {self.stop + off: off for off in (0x48, 0x1DC, 0x670, 0x6A0)}
        for addr, off in self.slot.items():
            self.write(self.manager + off, addr)
            self.cpu.mem_write(addr, b"\xc2\x04\x00" if off in (0x670, 0x6A0) else b"\xc3")
        for addr, size in ((0x562570, 8), (0x562690, 32), (0x562760, 24)):
            self.cpu.mem_write(addr, struct.pack("<BH", 0xC2, size))
        self.cpu.hook_add(UC_HOOK_CODE, self.external)

    def external(self, cpu, address, size, user):
        """不替换写报文或倍率分支中的指令，所有 SKL 读取按原列索引和请求等级执行。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address in self.slot:
            slot = self.slot[address]
            if slot == 0x48:
                value = 0x01230045
            elif slot == 0x1DC:
                value = 60
            elif slot == 0x670:
                value = self.levels.get(self.read(sp + 4), 0)
            else:
                value = self.read(sp + 4)
        elif address in (0x562570, 0x562690, 0x562760):
            skill = cpu.reg_read(UC_X86_REG_ECX)
            static, rows = self.scripts[skill]
            col = self.read(sp + 4)
            if address == 0x562570:
                value = static[col]
            else:
                rank = self.read(sp + 8)
                assert rank == self.levels[skill] and rank > 0
                value = rows[rank - 1][col]
        else:
            return
        cpu.reg_write(UC_X86_REG_EAX, value)

    def packet(self, skill):
        """执行至 4FA610 前或读取下一个管理状态前，返回实际附加区和射弹参数。"""
        start, end = {79: (0x6FFCE0, 0x6FFEF0), 80: (0x7002E0, 0x700600), 81: (0x7008E0, 0x700BA0)}[skill]
        self.write(self.stack, self.stop, 0, 0, 0)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        self.cpu.emu_start(start, end, count=1000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        payload = self.cpu.mem_read(self.buffer, self.read(0xFC5CB4))
        if skill == 79:
            return (*struct.unpack("<HBH", payload), self.read(self.cpu.reg_read(UC_X86_REG_ESP) + 8))
        return struct.unpack("<IHHBBhh" if skill == 80 else "<IHHhIB", payload)


class TestGunnerMechanicGSeries(unittest.TestCase):
    """比对对象表、武器伤害百分比与 G 系关联列。"""

    @classmethod
    def setUpClass(cls):
        """同版客户原包和项目包逐文件比对，拒绝不同版本的输入。"""
        source = original_pvf()
        assert hashlib.sha256(source.data).hexdigest() == "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230"
        project = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.apcs = collect(source)
        cls.scripts = {}
        for job in ("gunner", "atgunner"):
            scripts = {}
            for row in registry(source, f"skill/{job}skill.lst"):
                if row["id"] in (79, 80, 81):
                    body = source.read(row["path"])
                    assert project.read(row["path"]) == body
                    scripts[row["id"]] = body
            assert len(scripts) == 3
            cls.scripts[job] = scripts
        objects = [r for r in registry(source, "passiveobject/passiveobject.lst") if 22247 <= r["id"] <= 22252]
        assert [Path(r["path"]).stem for r in objects] == ["g1", "g1bullet", "g2manager", "g2", "g3manager", "g3"]
        for row in objects:
            assert project.read(row["path"]) == source.read(row["path"])
        cls.graphics = {}
        for name in ("g1/attack2", "g1/transformeffect", "g2/transformeffect"):
            path = f"passiveobject/character/gunner/animation/{name}.ani"
            raw = source.read(path)
            assert project.read(path) == raw
            cls.graphics[name] = parse(raw)

    def test_graphics(self):
        """原版枪口与改装使用一次性图形。动画时长独立于主机待机和弹体爆炸。"""
        for name, animation in self.graphics.items():
            with self.subTest(name=name):
                self.assertFalse(any(p["tag"] == "[LOOP]" and p["value"]["value"]
                                     for p in animation["global_parameters"]))
                frames = animation["frames"]
                delays = [p["value"]["value"] for f in frames for p in f["parameters"]
                          if p["tag"] == "[DELAY]"]
                self.assertEqual(delays, [60 if name == "g1/attack2" else 50] * 3)
                self.assertFalse(any(f["boxes"] for f in frames))

    def check_columns(self, machine, levels):
        """检查两种场景、技能等级、关联技能未学和人为修改后每一字节的变化。"""
        machine.levels = dict(zip((79, 80, 81), levels, strict=True))
        columns = {i: (s, rows[machine.levels[i] - 1]) for i, (s, rows) in machine.scripts.items()}

        def bonus(skill, col):
            """关联技能无有效等级时不读表。"""
            return columns[skill][1][col] if machine.levels[skill] else 0

        def damage(skill, col, percent):
            """计算写入 ATK +14 前的有符号增量。"""
            return bonus(skill, col) * (100 + percent) // 100 - 100

        s, row = columns[79]
        extra = bonus(80, 2) + bonus(81, 2)
        self.assertEqual(machine.packet(79), (row[2], s[6], s[7], damage(79, 0, extra) & 0xFFFFFFFF))
        if levels[1]:
            s, row = columns[80]
            extra = bonus(79, 3) + bonus(81, 3)
            self.assertEqual(machine.packet(80), (0x01230045, s[3], s[4] // 2, s[5], s[6],
                                                  damage(80, 0, extra), damage(80, 1, extra)))
        if levels[2]:
            s, row = columns[81]
            extra = bonus(79, 4) + bonus(80, 3)
            self.assertEqual(machine.packet(81), (0x01230045, s[1], s[3], damage(81, 0, extra), row[1], s[5]))

    def test_apc_inputs(self):
        """全部职业登记逐条核验。只把动作和事件选择的 KEY 计为可达入口。"""
        self.assertEqual(sum(self.apcs["jobs"].values()), 202)
        self.assertEqual([self.apcs["jobs"][k] for k in (2, 5)], [41, 8])
        table = self.apcs["apcs"]
        self.assertEqual({k: row["reached"] for k, row in table.items() if row["reached"]}, {
            10201: [27, 29, 43, 63], 10304: [27, 28, 50], 10406: [27, 28, 50],
            10403: [43], 10607: [43, 59], 10610: [29], 11400: [27, 28],
            10613: [27, 59, 83], 10618: [27, 46, 63], 25617: [27, 46, 63], 25618: [28, 79],
        })
        self.assertEqual(table[10613]["quick"][3:], [[79, 20], [80, 5], [81, 6]])
        self.assertEqual(table[25618]["quick"][0], [79, 8])
        self.assertFalse(set(range(22247, 22253)) & set(table[25618]["limited"]))
        for index in (10613, 25618):
            self.assertTrue(table[index]["equipment"])
            self.assertTrue(all(path.endswith(".equ") for _, _, _, path in table[index]["equipment"]))

    def test_raptor_reaction(self):
        """672D60 原攻击反应按 S5 对时钟累计次数取余，零保持入参。"""
        m = OriginalGameWindows()
        for interval in (0, 1, 2, 5):
            for counter in range(1, 13):
                m.write(m.manager + 0x320, 37)
                m.write(m.manager + 0x8A0, interval)
                m.write(m.manager + 0x8BC, counter)
                m.cpu.reg_write(UC_X86_REG_ESI, m.manager)
                m.cpu.emu_start(0x672D60, 0x672D7E, count=20)
                self.assertEqual(m.read(m.manager + 0x320),
                                 37 if interval == 0 else int(counter % interval == 0))

    def test_rolling_thunder(self):
        """逐次执行三次充电和控制权判断，截在 5C37C0 之前核实子件与空附加区。"""
        m = OriginalGameWindows()
        for fn in (0xBC3B90, 0x4A8E70):
            m.cpu.mem_write(fn, b"\xc3")
        m.cpu.mem_write(0x5C37C0, b"\xc2\x10\x00")
        sent = []
        def stub(cpu, address, size, user):
            """只替换时钟、控制权和报文投递。"""
            if address == 0xBC3B90:
                cpu.reg_write(UC_X86_REG_EAX, now)
            elif address == 0x4A8E70:
                cpu.reg_write(UC_X86_REG_EAX, controlling)
            elif address == 0x5C37C0:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                sent.append((now, cpu.reg_read(UC_X86_REG_ECX),
                             *(m.read(sp + 4 * i) for i in range(1, 5))))
        m.cpu.hook_add(UC_HOOK_CODE, stub)
        m.write(m.manager + 0x888, 63)
        m.write(m.manager + 0x8B4, 500, 501, 502)
        for controlling in (0, 1):
            sent.clear()
            m.call(0xB2FA40, m.manager + 0x8A0, 379, 3, 0, 0)
            m.call(0xB2FA60, m.manager + 0x8A0)
            for now in (100, 478, 479, 860, 1236, 1237, 1616, 2000):
                m.cpu.reg_write(UC_X86_REG_ESI, m.manager)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(0x66FF87, 0x670115, count=200)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x670115)
            expected = [(time, 500 + i, 2, 0, 0, 1) for i, time in enumerate((479, 860, 1237))]
            self.assertEqual(sent, expected if controlling else [])

    def test_packets(self):
        """两套职业各自的两种模式均通过原指令生成附加数据，95 另有独立的测试。"""
        m = GSeriesMachine()
        for job, files in self.scripts.items():
            for pvp in (False, True):
                m.scripts = {skill: tables(raw, pvp) for skill, raw in files.items()}
                for levels in ((1, 0, 0), (3, 1, 0), (7, 5, 1), (20, 16, 13)):
                    with self.subTest(job=job, pvp=pvp, levels=levels):
                        self.check_columns(m, levels)
                m.scripts[79][0][7] = 137
                m.scripts[80][0][4] = 155
                m.scripts[81][0][3] = 2221
                m.scripts[79][1][0] = (137, 18000, 113, 19, 23, 37)
                m.scripts[80][1][0] = (57, 212, 43, 59)
                m.scripts[81][1][0] = (82, 98765, 71, 83)
                self.check_columns(m, (1, 1, 1))


if __name__ == "__main__":
    unittest.main()
