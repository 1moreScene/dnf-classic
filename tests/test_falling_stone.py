"""在同版私有映像中核对落石、落地火花、接触和绘制提交，不启动原客户端。"""
import json
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_ani import parse
from reference_collision_exe import OriginalCollision
from reference_npk import decode_pixels, filename_key, parse_img
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from test_hellparty_resources import entries
from audit_death_actions import registry, relative
from version_manifest import ROOT, load_sources, sha256

DATA = ROOT / "dnf-client"
DIR = "passiveobject/monster/skeleton/"
STONE, SPARK = 0xD8EBA4, 0xD8EF3C
DESTROY = [0x17, 2, 0xF001, 7]


def construct(index, controller=True):
    """从 610710 的分配返回处继续，保留派生构造、附层链表插入及虚表安装。"""
    m = PassiveActionMachine()
    pc = m.factory(index)
    assert pc == {344: 0x610B71, 8856: 0x6170C1, 30390: 0x6170C1, 30389: 0x617087}[index]
    # 基类的动画、位置、附层哨兵和销毁开关分别提供存储，令清零行为可观察。
    m.write(m.obj + 0x11C, 0)
    m.write(m.obj + 0x538, 0x0101)
    m.write(m.obj + 0xC8, m.slots)
    m.write(m.obj + 0xD4, m.custom, m.last)
    m.write(m.obj + 0xE0, m.action, 0)
    m.write(m.action, m.action, m.action)
    m.stub(0x49C040, 2, 2, receiver=True)
    m.stub(0x405070, 0)
    m.stub(0xBC3BF0, 2, 2)
    m.stub(0x43E640, 1, 1, result={0: 500})
    m.stub(0xADE330, 4, 4, receiver=True)
    m.stub(0x64C710, 2, 2, receiver=True)
    m.stub(0x521F20, 1, 1)
    m.stub(0xBC3E90, 1)
    m.stub(0xAD9BC0, 1)
    m.stub(0xADABE0, 0)
    # 首次分配交付预置的主体，其余 ANI、链表节点和 PTL 使用独立桩地址。
    m.skip(0x401E80, 0xC487D4)
    m.cpu.reg_write(UC_X86_REG_EAX, m.obj)
    m.cpu.reg_write(UC_X86_REG_ESP, m.cpu.reg_read(UC_X86_REG_ESP) + 4)
    m.run(pc, m.stop)
    # 跳过公共动作推进、首次音效和动画结束事件，保留 4AAE90 的运动检查及真实 17h。
    m.write(m.obj + 0x7E4, 1)
    m.write(m.obj + 0x49C, 0x0101)
    m.write(0x10DC134, int(controller))
    m.stub(0x4FD180, 0)
    m.stub(0x4AAB70, 0)
    m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
    m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01 c3"))
    return m


class FallingStone(unittest.TestCase):
    """保留原分支，分别核对资源、世界判交、落地更新和受击后的请求。"""

    def test_factory(self):
        """检查原构造的路径常量、链表层号、移动开关及 30389 的定时器实参。"""
        for index in (344, 8856, 30390, 30389):
            m = construct(index)
            spark = index == 30389
            table = m.read(m.obj)
            self.assertEqual(table, SPARK if spark else STONE)
            self.assertEqual(m.read(table + 0x194), 0x6CE820 if spark else 0x6CE3F0)
            self.assertEqual(m.read(m.obj + 0x538), 0x0101 if spark else 0)
            self.assertIn((0x49C040, m.obj, [index, 0]), m.log)
            names = {}
            for pc, obj, args in m.log:
                if pc in (0xADE330, 0x64C710):
                    self.assertEqual(args[0], m.obj + 0x21C)
                    names[obj] = bytes(m.cpu.mem_read(args[1], 64)).decode("utf-16le").split("\0")[0]
            layers = [(100, "Animation/FallingStoneGlow.ani")]
            if spark:
                layers.append((200, "Animation/FallingSpark.ani"))
                self.assertIn((0xBC3BF0, m.obj + 0x87C, [500, 0]), m.log)
            else:
                ptl, = [args[0] for pc, obj, args in m.log if pc == 0x521F20 and obj == m.slots]
                self.assertEqual(names[ptl], "Particle/FallingStone.ptl")
            node = m.read(m.action)
            for layer, name in layers:
                self.assertEqual((m.read(node + 8), names[m.read(node + 12)]), (layer, name))
                self.assertEqual(m.read(node + 0x18) & 0xFFFFFF, 0)
                node = m.read(node)
            self.assertEqual(node, m.action)

    def test_stone_skeleton(self):
        """固定 1001 的原攻击槽 4，执行无念气罩分支，记录控制席的 30390 创建实参。"""
        for control in (True, False):
            m = PassiveActionMachine()
            table = 0xE3DA74
            m.write(m.obj, table)
            m.write(m.obj + 0xD4, m.custom, m.action)
            m.write(m.obj + 0x1E20, 8)
            m.write(m.obj + 0x20DC, 4)
            m.write(m.obj + 0x2430, m.slots)
            m.write(m.slots, table)
            m.write(0x10DC134, int(control))
            m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
            m.stub(0x7D8A10, 0)
            m.stub(0x7D9E50, 5, 5)
            m.stub(0x4FA3A0, 0, 12)
            m.stub(0x92B830, 0, result=33)
            m.stub(0x43E640, 1, 1, result={3: 5, 4: 180, 5: 500})
            for slot, count, value in [(0x104, 10, 0), (0x3B0, 1, m.last), (0x2D4, 1, 0),
                                       (0x118, 4, 0), (0xCC, 0, 1), (0x16C, 0, 1),
                                       (0x98, 0, 300), (0x9C, 0, 285), (0xA0, 0, 0)]:
                m.stub(m.read(table + slot), count, count, result=value)
            for frame in (0, 1, 2, 2):
                m.write(m.action + 0xF8, frame)
                m.call(m.read(table + 0x194), m.obj)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual([args[0] for pc, _, args in m.log if pc == 0x4BBD80], [100, 200])
            expected = [[m.obj, 30390, 0, 300, 285, 180, 1, 0, 0, 0, 0, 0]]
            expected += [[m.obj, 30390, 0, 267, 252, 713, 1, 0, 0, 0, 0, 0]] * 5
            self.assertEqual([args for pc, _, args in m.log if pc == 0x4FA3A0],
                             expected if control else [])

    def test_landing(self):
        """将 93D260 运动结果交给 6CE3F0，区分越地失效、恰好落地和已请求注销。"""
        for age, z, control, pending, spawn, remove in [
            (1449, 31, True, False, False, False), (1450, 30, True, False, True, True),
            (1501, 0, True, False, True, True), (1510, -6, True, False, False, True),
            (1450, 30, False, False, False, False), (1450, 30, True, True, False, False),
        ]:
            with self.subTest(age=age, control=control, pending=pending):
                m = construct(8856, control)
                p = m.slots + 0x1000
                m.write(m.obj + 0x1BC, int(pending))
                m.write(m.slots + 0x78, p)
                m.write(p, 0xD22D94)
                # 同版 FallingStone.ptl 的 103 字节运动块。出生点取第一轮预警高度。
                block = struct.pack("<3i3H12iiH4iBiH2i", 300, 285, 450, 0, 0, 1,
                                    *([0] * 12), 0, 0, 400, 0, 0, 0, 0, 3500, 3, 100, 100)
                m.cpu.mem_write(p + 4, block)
                m.write(p + 0xB0, 1)
                m.write(p + 0x6C, age)
                m.write(p + 0x94, 3500)
                m.call(0x93D260, p)
                xyz = struct.unpack("<iii", m.cpu.mem_read(p + 0xA0, 12))
                self.assertEqual(xyz, (300, 285, z))
                self.assertEqual(m.read(p + 0xB0) & 255, int(z >= 0))
                for slot, value in zip((0x98, 0x9C, 0xA0, 0xCC), (*xyz, 1)):
                    m.stub(m.read(STONE + slot), 0, result=value)
                sound = m.read(STONE + 0x118)
                m.stub(sound, 4, 4)
                m.stub(0x4FA3A0, 0, 12)
                m.stub(0x548E20, 2, 2)
                m.call(0x6CE3F0, m.obj)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual(m.packet, DESTROY if remove else [])
                events = [(pc, args) for pc, _, args in m.log
                          if pc in (sound, 0x4FA3A0, 0x548E20, m.stop + 0x108)]
                self.assertEqual(events, [
                    (sound, [0xDBC8A4, 0xFFFFFFFF, 0, 0]),
                    (0x4FA3A0, [m.obj, 30389, 0, 300, 285, 0, 1, 0, 0, 0, 0, 0]),
                    (m.stop + 0x108, [0x17, 2]), (0x548E20, [4, 500]),
                ] if spawn else [(m.stop + 0x108, [0x17, 2])] if remove else [])

    def test_hit(self):
        """运动受阻不注销。实际攻击回调再经零贯穿的 4F97C0 请求注销，重复接触只发一次。"""
        for index in (344, 8856, 30389):
            for control in (True, False):
                m = construct(index, control)
                table = m.read(m.obj)
                m.stub(0x4F9130, 3)
                m.stub(0x4F9350, 3)
                m.write(m.obj + 0x514, 1)
                if table == STONE:
                    m.call(m.read(table + 0x288), m.obj, 0, 0, 0)
                    self.assertFalse(m.packet)
                for _ in range(2):
                    m.call(m.read(table + 0x268), m.obj, m.custom, 0, 0)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                    self.assertEqual(m.packet, DESTROY if control else [])

    def test_target_and_team(self):
        """执行 51D8C0 及两类的 +248 和 +24C，替换几何、命中表和 13h 发送边界。"""
        for index in (8856, 30389):
            m = construct(index)
            target, world, source = m.obj + 0x8000, m.obj + 0x9000, m.obj + 0xA000
            m.write(source, STONE)
            m.write(source + 0x47C, 100)
            m.write(target, STONE)
            m.stub(0xC5BA03, 0)
            m.stub(0x4FC500, 0)
            m.write(m.obj + 0x620, 18, 18, 18)
            table = m.read(m.obj)
            m.call(m.read(table + 0x364), m.obj, source)
            self.assertEqual((m.read(m.obj + 0x47C), m.read(m.obj + 0x528)), (100, source))
            self.assertEqual((m.read(table + 0x248), m.read(table + 0x24C)), (0x4FED50, 0x4FB7F0))
            for offset, obj in [(0xB4, m.obj), (0xDC, target)]:
                head = world + offset * 4
                m.write(world + offset, head)
                m.write(head, head + 0x10)
                m.write(head + 0x10, head, head, obj, 0)
            # 让 +16C 读取测试席位。攻击方为席位 2，本机为席位 1。
            m.cpu.mem_write(0x4A9980, bytes.fromhex("8b41 04 c3"))
            m.write(m.obj + 4, 2)
            m.write(m.obj + 0x268, 1)
            for slot, count in [(0x1B4, 1), (0x1B0, 1), (0x1D4, 0), (0x32C, 2)]:
                m.stub(m.read(table + slot), count)
            m.stub(0x46FF00, 0)
            m.stub(0x470250, 0)
            m.stub(0x4FA010, 0, 5, result=1)
            m.stub(0x4FAF50, 0, 5)
            for seat, team, hit in [(1, 0, True), (1, 100, False), (2, 0, False)]:
                m.write(target + 4, seat)
                m.write(target + 0x47C, team)
                m.log.clear()
                m.call(0x51D8C0, world)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual([pc for pc, _, _ in m.log if pc in (0x4FA010, 0x4FAF50)],
                                 [0x4FA010, 0x4FAF50] if hit else [])

    def test_spark(self):
        """原插值和 +140 淡出主体，500 毫秒关闭判交，观察席等待控制席的 17h。"""
        for control in (True, False):
            m = construct(30389, control)
            m.write(m.obj + 0x8A4, 500)
            for now, alpha in [(0, 255), (250, 127), (499, 0), (500, 0), (501, 0)]:
                m.write(m.obj + 0x87C, now)
                m.log.clear()
                m.call(0x6CE820, m.obj)
                self.assertEqual(m.read(m.obj + 0x1A4), (alpha << 24) | 0xFFFFFF)
                self.assertEqual(m.read(m.obj + 0x49C) & 0xFFFF, 0x0101 if now < 500 else 0)
                self.assertEqual(m.packet, DESTROY if control and now >= 500 else [])
                self.assertEqual([pc for pc, _, _ in m.log if pc in (m.stop + 0x108, 0x4AAB70)],
                                 [m.stop + 0x108, 0x4AAB70] if control and now == 500 else [0x4AAB70])

    def test_draw(self):
        """执行 4A6E70 的主体及附层遍历，在 AD9230 前截取同一画面上的三个 ANI 实例。"""
        m = construct(30389)
        m.write(m.obj + 0x87C, 250)
        m.write(m.obj + 0x8A4, 500)
        m.call(0x6CE820, m.obj)
        m.write(m.obj + 0x194, -1, 0)
        for slot, value in [(0x98, 300), (0x9C, 285), (0xA0, 0), (0xCC, 1), (0x28, m.action)]:
            m.stub(m.read(SPARK + slot), 0, result=value)
        m.stub(m.read(SPARK + 0x18C), 4)
        m.stub(0x51BE10, 2, result=315)
        m.stub(0x51BE50, 3, result=258)
        m.stub(0xAD9230, 4, 4)
        layers = [obj for pc, obj, _ in m.log if pc == 0xADE330]
        m.call(0x4A6E70, m.obj)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        self.assertEqual([(obj, args[1:3]) for pc, obj, args in m.log if pc == 0xAD9230],
                         [(obj, [315, 258]) for obj in [m.last, *layers]])
        self.assertEqual((m.read(m.last + 0x90), m.read(m.last + 0x94)), (5, 0x7FFFFFFF))
        for obj in layers:
            self.assertEqual((m.read(obj + 0x90), m.read(obj + 0x94)), (0, 0))

    def test_scripts_and_boxes(self):
        """读取登记路径和脚本实值，用原 ANI 两个攻击框与指定受击框执行完整 4FA010。"""
        pvf = Archive.open(DATA / "Script.pvf")
        skeleton = pvf.read(registry(pvf, "monster")[1001]).decode("cp949").splitlines()
        self.assertEqual(skeleton[skeleton.index("[int data]") + 4:skeleton.index("[/int data]")],
                         ["5", "180", "500"])
        objects = registry(pvf, "passiveobject")
        for index, name in [(344, "fallingstone1"), (8856, "fallingstone_infected"),
                            (30390, "fallingstone"), (30389, "fallingstonespark")]:
            owner = objects[index]
            self.assertEqual(owner, DIR + name + ".obj")
            rows = pvf.read(owner).decode("cp949").splitlines()
            self.assertEqual(rows[rows.index("[piercing power]") + 1], "0")
            self.assertEqual(relative(owner, rows[rows.index("[basic motion]") + 1].strip("`")),
                             DIR + "animation/fallingstone.ani")
            if index == 30389:
                self.assertEqual(rows[rows.index("[int data]") + 1], "500")
        self.assertEqual(pvf.read(DIR + "particle/fallingstone.ptl").splitlines(),
                         [b"[z axis]", b"[move type]", b"`[straight line]`", b"[move variable 1]",
                          b"0", b"0", b"[gravity]", b"400", b"[life time]", b"3500",
                          b"[landing type]", b"`[vanish]`"])
        frame, = parse(pvf.read(DIR + "animation/fallingstone.ani"))["frames"]
        attack = [b["value"]["value"] for b in frame["boxes"] if b["code"] == 15]
        self.assertEqual(attack, [[-13, -10, 5, 25, 20, 26], [-18, -10, -1, 36, 20, 35]])
        m = OriginalCollision()
        for z, height in [(0, 26), (30, 25), (60, 1), (62, None)]:
            contact = m.animation(dict(attack=attack, damage=[[-9, -9, 0, 18, 18, 60]],
                                       attacker_position=[300, 285, z], target_position=[300, 285, 0],
                                       attacker_facing_right=True, target_facing_right=False))
            self.assertEqual(contact and contact["size"][2], height)

    def test_source_images(self):
        """按同版源包核对附层和主体各图帧，原版目录未配置时仅跳过外部归档检查。"""
        try:
            client = load_sources()["client"]
        except (ValueError, FileNotFoundError) as error:
            self.skipTest(str(error))
        self.assertEqual(sha256(client / "Script.pvf"),
                         "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230")
        key = filename_key(ROOT / "raw-exe/DNF.exe")
        pvf = Archive.open(client / "Script.pvf")
        installed = Archive.open(DATA / "Script.pvf")
        for path in pvf.by_path:
            if path.startswith(DIR) and ("fallingstone" in path or "fallingspark" in path):
                self.assertEqual(pvf.read(path), installed.read(path), path)
        for group, stem in [("dungeon-monster-objects", "bigstone"), ("dungeon-event", "damagerspark")]:
            name = f"sprite/monster/skeleton/stone/{stem}.img"
            manifest = json.loads((DATA / f"{group}-resources.json").read_bytes())
            origin, = manifest["image_candidates"][name]
            expected = dict(entries(client / origin["source"], key, {name}))[name]
            actual, = [raw for pack in manifest["packages"]
                       for _, raw in entries(DATA / pack["output"], key, {name})]
            self.assertEqual(actual, expected)
            for frame in (0, 1):
                self.assertTrue(decode_pixels(actual, parse_img(actual), frame)[0])


if __name__ == "__main__":
    unittest.main()
