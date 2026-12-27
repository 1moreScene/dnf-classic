"""在固定的 DNF.exe、Script.pvf 以及离屏房间中检查冰雪宫殿和白色废墟。"""
import os
import re
import struct
import subprocess
import unittest
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_ani import parse
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


def original_spawn(actor_team, point, monster, level, offset, team, right):
    """从 AEC024 的等级钳制执行到原虚表 +2DC，隔离坐标、队伍读取和发包函数。"""
    m = PassiveActionMachine()
    table = m.read(m.obj)
    for slot, result in [(0x98, point[0]), (0x9c, point[1]), (0x1d0, actor_team)]:
        m.stub(m.read(table + slot), 0, result=result)
    frame = m.stack - 0x100
    m.cpu.mem_write(frame - 0xe0, bytes(0xf0))
    for n, value in [(0x64, m.obj), (0x58, monster), (0x3c, level), (0x20, offset[0]),
                     (0x10, offset[1]), (0x68, offset[2]), (0x4c, team), (0x28, int(right))]:
        m.write(frame - n, value)
    for register, value in [(UC_X86_REG_ESP, frame - 0x100), (UC_X86_REG_EBP, frame),
                            (UC_X86_REG_EBX, 0), (UC_X86_REG_EDI, m.obj)]:
        m.cpu.reg_write(register, value)
    assert m.read(table + 0x2dc) == 0x4fab70
    m.stub(0x4fab70, 16, 16)
    m.run(0xaec024, 0xaec1b7)
    return next(values[:8] for pc, obj, values in m.log if pc == 0x4fab70 and obj == m.obj)


def spirit(kind, slot, right, frame, controlling, target, body):
    """执行原上位精灵的帧、控制者、落点及附加数据写入，经 4FAA40 至 4FA3A0。"""
    m = PassiveActionMachine()
    water = kind in (604, 60020)
    table = 0xe35574 if water else 0xe36384
    values = m.obj + 0x16000
    m.write(values, *body)
    m.write(m.obj + 0x208, values, values + 4 * len(body))
    m.write(m.obj, table)
    m.write(m.obj + 0xd8, m.action)
    m.write(m.action + 0xf8, frame)
    m.write(m.obj + 0x2430, 0)
    m.write(m.obj + 0x3020, *([*target, 1] if water else [0, 0, *target]))
    m.write(0xfc5cac, 256, m.obj + 0x14000, 0)
    for method, value in [(0x98, 500), (0x9c, 300), (0xcc, int(right)), (0x37c, 0)]:
        m.stub(m.read(table + method), 0, result=value)
    m.stub(0x4a8e70, 0, result=int(controlling))
    m.stub(0xbc3b90, 0, result=500)
    m.stub(0xb2faa0, 1, result=1)
    m.stub(0x4fa3a0, 0, 12)
    for register, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x180),
                            (UC_X86_REG_ESI, m.obj), (UC_X86_REG_EDI, 0), (UC_X86_REG_EBX, 0)]:
        m.cpu.reg_write(register, value)
    if water:
        m.run(0x8254dc, 0x82563b)
    elif slot == 0:
        m.run(0x8260e8, 0x8262f4)
    else:
        m.run(0x825e84, 0x8260e1 if controlling and frame >= 4 else 0x8262f4)
    return [(args, bytes(m.cpu.mem_read(args[9], args[8]))) for pc, obj, args in m.log if pc == 0x4fa3a0]


class IcePalace(unittest.TestCase):
    """原对象分派、动作建立参数、地图指令和组队创建。"""

    def test_factories(self):
        """脚本机关走普通 610BEA 分支。投射物和预警有各自的原生工厂。"""
        for index in (8017, 8018, 8129, 8130, 8137, 8138, 8140, 8150, 8151, 8152, 8153,
                      8407, 8408, 8446, 8800, 8809, 30059, 48012, 30416):
            with self.subTest(index=index):
                expected = {30059: 0x616858, 48012: 0x618cce, 30416: 0x617ca8}
                self.assertEqual(PassiveActionMachine().factory(index), expected.get(index, 0x610bea))

    def test_summons(self):
        """用原 ACT 实参验证 8140 的连续五次召唤，及 8129、8130、8800、8809 的显式队伍覆盖。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        base = "passiveobject/actionobject/"
        frames = parse(archive.read(base + "trap/animation/emptyani2.ani"))["frames"]
        delays = [v["value"]["value"] for f in frames for v in f["parameters"] if v["code"] == 12]
        self.assertEqual(delays, [1000] + [10000] * 5)
        for path, owner, order in [
            ("trap/action/bantuman", 0, [1012]),
            ("trap/action/bantuwoman", 0, [1013]),
            ("trap/action/queen_switch", 100, [56701, 56702, 56703, 56704, 56708]),
            ("breakableobject/action/ice", 200, [1022]),
            ("breakableobject/action/iceshisuke", 200, [50078]),
        ]:
            text = " ".join(archive.read(base + path + ".act").decode("cp949").split())
            rows = re.findall(r"\[SUMMON MONSTER\] (.*?) \[/SUMMON MONSTER\]", text)
            self.assertEqual(len(rows), len(order))
            for row, index in zip(rows, order):
                match = re.fullmatch(
                    r"\[INDEX\] (\d+) \[LEVEL\] (\d+) \[POS\] (-?\d+) (-?\d+) (-?\d+) "
                    r"\[NO EFFECT\](?: \[TEAM\] (\d+))?", row)
                self.assertIsNotNone(match)
                mob, level, dx, dy, dz, team = map(int, match.groups("-1"))
                for right in (True, False):
                    self.assertEqual(
                        original_spawn(owner, [500, 400], mob, level, [dx, dy, dz], team, right),
                        [index, 100, 50, 500 + (dx if right else -dx), 400 + dy, 0, int(right), 0])

    def test_tiger_bind(self):
        """执行 86BE1A 至 86BF09 的两条高度分支，记录 +8C 和 +494，隔离角色属性及绘制。"""
        for offset in (-10, -40):
            for right in (False, True):
                for height in (55, 95):
                    m = PassiveActionMachine()
                    tiger, victim = m.obj, m.obj + 0x10000
                    m.write(tiger, 0xe41fdc if offset == -10 else 0xe426d4)
                    m.write(tiger+0x3008, victim)
                    m.write(tiger+0x302c, offset)
                    m.write(victim, m.slots)
                    for slot, value in [(0x98, 500), (0x9c, 320), (0xcc, int(right)), (0xf0, 75), (0x210, 12)]:
                        m.stub(m.read(m.read(tiger)+slot), 0, result=value)
                    for slot, count, result in [(0x8c, 3, 0), (0x494, 1, 0), (0xf0, 0, height)]:
                        m.write(m.slots+slot, m.stop+0x1000+slot)
                        m.stub(m.stop+0x1000+slot, count, count, result=result)
                    for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-0x100),
                                       (UC_X86_REG_EBX, 0), (UC_X86_REG_ECX, victim), (UC_X86_REG_ESI, tiger)]:
                        m.cpu.reg_write(reg, value)
                    m.run(0x86be1a, 0x86bf09)
                    self.assertEqual([args for pc, obj, args in m.log if obj == victim and args],
                                     [[500+(offset if right else -offset), 319, 12+max(0, 75-height)], [1]])

    def test_amazones(self):
        """861100 的随机门、状态四、倒地主体末帧和双轴边界使用原指令比较。"""
        for draw, state, frame, dx, dy, expected in [(29, 4, 6, 59, 9, True), (30, 4, 6, 59, 9, False),
                                                   (29, 3, 6, 59, 9, False), (29, 4, 5, 59, 9, False),
                                                   (29, 4, 6, 60, 9, False), (29, 4, 6, 59, 10, False)]:
            m = PassiveActionMachine()
            victim, animation = m.obj + 0x10000, m.obj + 0x15000
            m.write(m.obj, 0xe434cc)
            m.write(m.obj+0x2430, victim)
            m.write(m.obj+0x300c, 60, 10, 30)
            m.write(victim, m.slots)
            m.write(animation+0xf8, frame)
            m.stub(0x92b830, 0, result=draw)
            m.stub(0xc5ba03, 0, result=victim)
            m.stub(0x4a0170, 0, result=7)
            for slot, count, result in [(0x23c, 0, state), (0x100, 0, animation), (0x39c, 0, animation),
                                        (0xd0, 1, dx), (0xd4, 1, dy)]:
                m.write(m.slots+slot, m.stop+0x1000+slot)
                m.stub(m.stop+0x1000+slot, count, count, result=result)
            self.assertEqual(m.call(0x861100, m.obj) & 0xff, int(expected))

    def test_spirit(self):
        """检查原 4FAA40 的标记朝向、子方向、预警高度和每一个附加字节，控制权和周期接口隔离。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        for index, name, slot, obj, z, speed, extra in [
                (604, "water", 0, 30561, 300, 200, struct.pack("<f", 0)),
                (60020, "magewater", 0, 30561, 120, 200, struct.pack("<f", 0)),
                (607, "light", 0, 30560, 0, 100, struct.pack("<5f", 0, 1, 2, 30, 2000)),
                (607, "light", 1, 30562, 0, 100, struct.pack("<B4f", 0, 0, 2, 30, 2000))]:
            text = archive.read("monster/spirit/" + name + "higherspirit.mob").decode("cp949")
            fields = text.split("[int data]")[1].split("[/int data]")[0].split()
            values = [int(n) for n in fields]
            for right in (False, True):
                for frame, authority in [(3, True), (4, False), (4, True)]:
                    with self.subTest(index=index, slot=slot, frame=frame, authority=authority):
                        ans = spirit(index, slot, right, frame, authority, [350, 400], values)
                        if not authority or frame < 4:
                            self.assertEqual(ans, [])
                            continue
                        x, y = (350, 400) if slot == 0 else (625 if right else 375, 300)
                        [(args, data)] = ans
                        self.assertEqual(args[1:9], [48012, 1, x, y, 0, int(right), 0, 24 + len(extra)])
                        self.assertEqual(data, struct.pack("<Hi3h2Bhif", obj, 0, x, y, z,
                                                           0, 1, speed, len(extra), 1.) + extra)

    def test_spirit_timer(self):
        """从原 828ED7 发起计时，执行 B2FAA0 的首发边界、跨帧和同毫秒重复检查。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        text = archive.read("monster/spirit/lighthigherspirit.mob").decode("cp949")
        body = [int(n) for n in text.split("[int data]")[1].split("[/int data]")[0].split()]
        m = PassiveActionMachine()
        values, timer = m.obj + 0x16000, m.obj + 0x3030
        m.write(m.obj, 0xe36384)
        m.write(values, *body)
        m.write(m.obj + 0x208, values, values + 4 * len(body))
        for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x180),
                           (UC_X86_REG_ESI, m.obj)]:
            m.cpu.reg_write(reg, value)
        m.run(0x828ed7, 0x828f1f)
        self.assertEqual((m.read(timer), m.read(timer + 4)), (70, 25))
        times = [0, 69, 70, 500, 500, 569, 570, 640]
        self.assertEqual([m.call(0xb2faa0, timer, t) & 0xff for t in times],
                         [0, 0, 1, 1, 0, 0, 1, 1])

    def test_rooms(self):
        """使用真实房间和两份 NUDP 端点回放计时、受击、AI 以及战斗对象登记。"""
        for package, tests in [("game", ["peer::tests::ice_palace::"]),
                               ("client", ["ice_palace::", "breakable_ice_field", "breakable_ice_column"])]:
            subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "dnf-" + package,
                            "--lib", "--", *tests, "--test-threads=1"], cwd=ROOT, check=True,
                           env={**os.environ, "RUST_MIN_STACK": "12582912"})


if __name__ == "__main__":
    unittest.main()
