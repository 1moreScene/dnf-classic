"""通过原版 6D9650 出手及 6504C0 检查蓄念炮、技能 35 联动与雷龙方向。"""
import json
import re
import struct
import unittest
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from test_fighter_projectiles import Original, ROOT, Archive, dungeon_data
from reference_game_windows_exe import OriginalGameWindows, UC_HOOK_CODE

REPORT = ROOT / "docs/pvf-script/evidence/nen-attack.json"
DRAGON = ROOT / "docs/pvf-script/evidence/nen-dragon.json"


class Nen(Original):
    """仅给原始测试机补充两个被动技能的读取，不改写伤害、插值或移动构造。"""

    def hook(self, cpu, address, size, ignored):
        """原调用者通过技能号和技能对象分别查询有效等级、静态和随等级数据。"""
        m = self.m
        arg = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        if address == m.stop + 0x670 and arg in (35, 78):
            value = self.passive if arg == 35 else self.charge
        elif address == 0x562570 and receiver in (35, 78):
            value = (self.blind if receiver == 35 else self.extra)[arg]
        elif address == 0x562690 and receiver == 78:
            value = self.charged[arg]
        else:
            return super().hook(cpu, address, size, ignored)
        cpu.reg_write(UC_X86_REG_EAX, value)

    def shoot(self, amount):
        """逐条执行原发射函数，记录移动块改动、附加字节和未经符号扩展的出手位置。"""
        m = self.m
        self.spawn = []
        self.controls = True
        m.call(0x6d9650, self.actor, amount)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        row, = self.spawn
        row.update(amount=amount, rank=self.rank, charge=self.charge, passive=self.passive,
                   life=m.read(self.ptl + 0x59), speed=m.read(self.ptl + 0x12))
        return row


def evidence():
    """覆盖长按越界、刚开始蓄力、正好满蓄、不同等级和 35 的乘加顺序。"""
    p = Archive.open(ROOT/'dnf-client/Script.pvf')
    x = Nen()
    x.id = 12
    width, values, x.static = dungeon_data(p, 'skill/fighter/energyball.skl')
    ext, charged, x.extra = dungeon_data(p, 'skill/fighter/energyballcharge.skl')
    text = p.read("skill/fighter/blindtoleranceup.skl").decode("cp949")
    x.blind = list(map(int, re.search(r"\[static data\](.*?)\[/static data\]", text, re.S)[1].split()))
    rows = []
    for rank, charge in [(1, 1), (11, 6), (20, 10)]:
        x.rank, x.charge = rank, charge
        x.row = values[(rank-1)*width:rank*width]
        x.charged = charged[(charge-1)*ext:charge*ext]
        for x.passive in [0, 1]:
            for amount in [0, 1, 49, 99, 100, 151]:
                rows.append(x.shoot(amount))
    return dict(rows=rows)


def steering():
    """执行 6504C0..650769，原生读取方向选择、转向搜索和取最短路径，直行分支自然返回。"""
    m = OriginalGameWindows()
    table, head, actor = m.manager, m.manager + 0x1000, m.manager + 0x2000
    m.write(head, table)
    m.write(actor, table)
    m.write(head + 0x87c, actor)
    for offset, length in [(0x668, 4), (0x118, 16)]:
        m.write(table + offset, m.stop + offset)
        m.cpu.mem_write(m.stop + offset, b"\xc2" + struct.pack("<H", length))

    def axis(cpu, address, size, ctx):
        """角色的公共 +668 返回测试中指定的水平或垂直键。"""
        cpu.reg_write(UC_X86_REG_EAX, axes[m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)])

    def end(cpu, address, size, ctx):
        """在主方向写入 +880 后停止，不模拟后续游戏网络、声音和运动轴接口。"""
        cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, axis, begin=m.stop+0x668, end=m.stop+0x668)
    m.cpu.hook_add(UC_HOOK_CODE, end, begin=0x650769, end=0x650769)
    rows = []
    for direction in range(10):
        for horizontal in [0, 1, 4]:
            for vertical in [2, 3, 4]:
                axes = [horizontal, vertical]
                m.write(0, 0)
                m.write(head + 0x880, direction)
                m.call(0x6504c0, head)
                assert m.cpu.reg_read(UC_X86_REG_EIP) in (0x650769, m.stop)
                rows.append([direction, horizontal, vertical, m.read(head + 0x880)])
    return rows


class NenAttack(unittest.TestCase):
    """用当前 Citris-60 运行结果与随项目留存的证据比较。"""

    def test_original(self):
        """同时验证写入位置与时长、速度、伤害、感电的字节级一致性。"""
        self.assertEqual(evidence(), json.loads(REPORT.read_text(encoding="utf-8")))

    def test_dragon(self):
        """验证十二行各十个方向，与生产代码的转向选择顺序一致。"""
        self.assertEqual(steering(), json.loads(DRAGON.read_text(encoding="utf-8")))
        m = Nen().m
        for i, base in enumerate([0, 2, 3, 5, 7, 8]):
            for j, step in enumerate([1, -1]):
                row = struct.unpack("<10i", m.cpu.mem_read(0xdbca48 + (2*i+j)*40, 40))
                self.assertEqual(row, tuple((base+k*step) % 10 for k in range(10)))


if __name__ == "__main__":
    unittest.main()
