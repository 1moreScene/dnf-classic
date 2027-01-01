"""在隔离的 Citris-60 x86 映像中检查通知 155、移交和角色复位。"""

import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows


class TowerTransition(unittest.TestCase):
    """使用原函数及虚表，仅为每项检查提供它需要的外部对象。"""

    actor = 0x2020000
    swordman = 0xDF1844
    tower = 0x2030000
    map_info = 0x2040000
    scene = 0x2050000

    def setUp(self):
        """建立模式十场景，并将数值读取边界接到测试输入。"""
        self.m = m = OriginalGameWindows()
        self.calls = []
        m.write(0x108BDD8, m.manager)
        m.write(m.manager + 0x28, self.map_info)
        m.write(m.manager + 0x48, self.tower)
        m.write(self.map_info + 0x1DC, 10)
        m.write(self.actor, self.swordman)
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))

    def block(self, start, end, esi, ebx=0, edi=0):
        """按指定寄存器进入原指令片段，必须到达预期的下一基本块。"""
        m = self.m
        for reg, value in ((UC_X86_REG_ESI, esi), (UC_X86_REG_EBX, ebx),
                           (UC_X86_REG_EDI, edi), (UC_X86_REG_EBP, m.stack),
                           (UC_X86_REG_ESP, m.stack - 0x400)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=50000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)

    def observe(self, address, nargs):
        """记录原调用点实际传入的接收者和参数，不改变被调代码。"""
        def record(cpu, pc, size, user):
            """从 thiscall 的 ECX 和调用栈读取入参。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            args = tuple(self.m.read(sp + 4 + 4 * i) for i in range(nargs))
            self.calls.append((pc, cpu.reg_read(UC_X86_REG_ECX), args))

        self.m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)

    def stub(self, address, nargs=0, value=0):
        """对外部依赖给出常量返回值，由被调方清理指定数量的栈参数。"""
        self.m.cpu.mem_write(address, struct.pack("<BIBH", 0xB8, value, 0xC2, 4 * nargs))

    def test_notification_155_loads_selected_map_then_transfers(self):
        """通知暂存坐标，后续更新把相同坐标交给装图和对象移交。"""
        m = self.m
        dungeon = 0x2060000
        m.write(self.tower + 0x14, dungeon)
        m.write(dungeon + 0x94, self.map_info)
        m.write(m.stack - 0x4C, 4)
        for address, nargs in ((0xBC3C70, 0), (0xBC3BF0, 2), (0xBE93E0, 0), (0x54BBA0, 0)):
            self.stub(address, nargs)
        self.block(0x42A339, 0x42A346, m.manager, ebx=3)
        self.assertEqual(m.read(self.tower + 0x18), 1)
        for address in (0x494520, 0x5504B0):
            self.observe(address, 2)
            self.stub(address, 2)
        self.block(0xB0890C, 0xB0893E, self.tower)
        self.assertEqual(self.calls, [(0x494520, self.map_info, (4, 3)),
                                      (0x5504B0, dungeon, (4, 3))])

    def test_tower_living_role_and_normal_room(self):
        """首层回满，后续层保留且截断，阵亡席位和普通换房跳过这组复位。"""
        m = self.m
        reset, hp, mp = (m.read(self.swordman + s) for s in (0x35C, 0x410, 0x418))
        m.write(0x108C6CC, 0x2060000)
        m.write(0x206001C, 0x2061000)
        m.write(0x2061288, self.actor)
        m.write(m.stack + 8, 0x1C)
        for address, nargs in ((reset, 3), (hp, 3), (mp, 2)):
            self.observe(address, nargs)
            self.stub(address, nargs)
        for slot, value in ((0x240, 62), (0x41C, 110), (0x244, 85), (0x420, 94)):
            self.stub(m.read(self.swordman + slot), value=value)
        for floor, args, life in ((1, (2, 0, 1), 85), (2, (0, 1, 1), 62), (25, (0, 1, 1), 62)):
            m.write(self.tower + 0x130, floor)
            self.calls.clear()
            self.block(0x550700, 0x550826, 0)
            self.assertEqual(self.calls, [(reset, self.actor, args), (hp, self.actor, (life, 0, 1)),
                                          (mp, self.actor, (94, 1))])
        self.calls.clear()
        m.write(self.actor + 0x1E18, 1)
        self.block(0x550700, 0x550A75, 0)
        m.write(self.map_info + 0x1DC, 3)
        m.write(self.actor + 0x1E18, 0)
        self.block(0x550700, 0x550826, 0)
        self.assertEqual(self.calls, [])

    def test_later_floor_resets_action_and_active_statuses(self):
        """执行鬼剑士 +35C，记录站立、异常关闭、装备回调及跳过的冷却和附加清空。"""
        m, a = self.m, self.actor
        m.write(0x10DC134, a)
        m.write(0x1298BC8, 0x2060000)
        m.write(0x2060044, 0x2061000, 0x2062000)
        m.write(a + 0xC8, 0x2063000)
        m.write(0x2063008, 0x2064000)
        m.write(0x206400C, 0x2070000)
        m.write(a + 0x49C, 0x10000, 7)
        m.write(a + 0x4C8, 123)
        m.write(a + 0xB4, 0x111)
        m.write(a + 0x184, 2)
        m.write(a + 0x1E20, 4)
        m.write(a + 0x1F5C, 1)
        m.write(a + 0xE0, 0x2069000)
        m.write(0x2069000, 0x2069000)
        m.write(a + 0x1B90, 0x2069100)
        # 在计时、动作资源、技能重算和属性读取的边界返回。
        for address in (0x473460, 0xBC3E40, 0x43B330, 0x578450, 0xBC3B90, 0xB2FA60,
                        0x522710, 0x4A8E70, 0x442220, 0x4F4110):
            self.stub(address)
        for address, nargs in ((0xBC3CB0, 1), (0x441A70, 1), (0x2070000, 2),
                               (0x521B20, 1), (0x4A24B0, 1)):
            self.stub(address, nargs)
        for slot, nargs in ((0x34, 0), (0x1AC, 0), (0x2AC, 0), (0x214, 0), (0x494, 1),
                            (0x118, 4), (0x238, 4), (0x360, 0), (0x500, 0), (0x5C0, 0),
                            (0x714, 1), (0x71C, 2), (0x724, 1), (0x67C, 0),
                            (0x36C, 1), (0x51C, 0), (0x140, 3), (0x14C, 2), (0x158, 4)):
            self.stub(m.read(self.swordman + slot), nargs)
        # 每个异常均有独立实例，关闭函数仅记录入参。另置一个不活动实例及一个空槽。
        effects = [0x2065000 + i * 0x40 for i in range(18)]
        m.write(a + 0x1B48, *effects)
        for instance in effects:
            m.write(instance, 0x2066000)
        m.write(0x2066004, 0x2070100, 0x2070200)
        m.write(0x2066028, 0x2070500)
        self.stub(0x2070500, 1)
        self.stub(0x2070100, 5)
        self.stub(0x2070200, value=1)
        m.write(a + 0x1B48 + 4, 0)
        m.write(effects[2], 0x2066100)
        m.write(0x2066104, 0x2070100, 0x2070300)
        self.stub(0x2070300)
        m.write(a + 0x1DB0 + 22 * 4, 0x2067000)
        m.write(0x2067000, 0x2068000)
        m.write(0x20681E0, 0x2070400)
        self.stub(0x2070400, 3)
        stand = m.read(self.swordman + 0x238)
        for address, nargs in ((0x4A7960, 3), (0x2070500, 1), (stand, 4),
                               (0x7A70A0, 1), (0x2070100, 5), (0x4D9F30, 1), (0x579F90, 0),
                               (0x484CF0, 1), (0x4E31A0, 0), (0x2070400, 3)):
            self.observe(address, nargs)
        m.call(m.read(self.swordman + 0x35C), a, 0, 1, 1)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        self.assertEqual(self.calls, [
            (0x4A7960, a, (0, 0xFFFFFFFF, 0)),
            *((0x2070500, obj, (0,)) for obj in effects[:1] + effects[3:]),
            (stand, a, (0, 0, 1, 1)),
            (0x7A70A0, a, (1,)),
            *((0x2070100, obj, (0,) * 5) for obj in effects[:1] + effects[3:]),
            (0x4D9F30, a, (1,)), (0x2070400, 0x2067000, (0, 1, 1)),
        ])
        self.assertEqual(m.read(a + 0x184), 0)
        self.assertEqual(m.read(a + 0x480) & 255, 1)
        self.assertEqual(m.read(a + 0x49C), 0x0101)
        self.assertEqual(m.read(a + 0x4A0), 0)
        self.assertEqual(m.read(a + 0x4C8), 0)

    def test_old_scene_removal_and_living_followers(self):
        """普通换房和换层都清有时限对象，塔另对怪物调用失活和摘除。"""
        m, scene = self.m, self.scene
        limited, monster, fireball, apc = 0x2060000, 0x2061000, 0x2065000, 0x2070000
        for obj, table, kind in ((limited, 0xD22174, 0), (monster, 0xDF48A4, 0x211),
                                 (fireball, 0xD4CB04, 0x221), (apc, self.swordman, 0x111)):
            m.write(obj, table)
            m.write(obj + 0xB4, kind)
            m.write(obj + 0xC4, 7)
            m.write(obj + 0x158, 1)
            self.stub(m.read(table + 0x168), 1)
            self.stub(m.read(table), 1)
            self.observe(m.read(table), 1)
        m.write(monster + 0x4B8, self.actor, 1)
        m.write(apc + 0x4B8, self.actor, 1)
        m.write(fireball + 0x528, self.actor)
        m.write(m.stack - 0x14, scene)
        for obj_map in (scene + 0xAC, scene + 0xD4):
            m.write(obj_map + 0x14, 0x2058000)
            m.write(obj_map + 0x24, 1)
        self.observe(0x500EE0, 1)
        self.observe(0x51DAA0, 3)
        for mode in (3, 10):
            m.write(self.map_info + 0x1DC, mode)
            m.write(scene + 0x10, 0x2051000, 0x2051010)
            m.write(0x2051000, limited, monster, fireball, apc)
            m.write(scene + 0x90, 0x2052000, 0x205200C)
            m.write(0x2052000, monster, fireball, apc)
            self.calls.clear()
            self.block(0x550640, 0x5506C5, self.tower)
            expected = [(0x51DAA0, scene, (limited, 0, 0)), (0x4A1800, limited, (1,))]
            if mode == 10:
                expected += [(0x500EE0, monster, (0,)), (0x51DAA0, scene, (monster, 0, 0)),
                             (0x7AF370, monster, (1,))]
            self.assertEqual(self.calls, expected)
            remaining = [m.read(p) for p in range(m.read(scene + 0x90), m.read(scene + 0x94), 4)]
            self.assertEqual(remaining, [fireball, apc] if mode == 10 else [monster, fireball, apc])

    def test_211_boss_knockdown_can_defer_inactivation(self):
        """核对 +64 对倒地资源存在的领主先处理附加，分离随行位与失活条件。"""
        m, mob = self.m, 0x2060000
        m.write(mob, 0xDF48A4)
        m.write(mob + 0xB4, 0x211)
        m.write(mob + 0x4B8, self.actor, 1)
        m.write(mob + 0x1B90, 0x2064000)
        m.write(m.manager + 0x18, 10)
        self.observe(0x579700, 1)
        for kind, down, dummy, active in ((0, 1, 0, 0), (3, 0, 0, 0), (3, 1, 0, 1),
                                          (8, 1, 0, 1), (8, 1, 1, 0)):
            m.write(mob + 0x158, 1)
            m.write(mob + 0x2268, kind)
            m.write(mob + 0x1B08, down)
            m.write(mob + 0x2D3C, dummy)
            self.calls.clear()
            m.call(m.read(m.read(mob) + 0x64), mob, 0)
            self.assertEqual(m.read(mob + 0x158), active)
            self.assertEqual(self.calls, [(0x579700, 0x2064000, (mob,))] if active else [])

    def test_8085_direct_parent_is_not_a_room_follower(self):
        """用 8085 的原虚表和创建片段对照随行来源与直接父对象。"""
        m, obj, a = self.m, 0x2060000, self.actor
        m.write(obj, 0xD4CB04)
        m.write(obj + 0x4B8, a, 1)
        self.block(0x4FC0EB, 0x4FC16B, obj)
        self.block(0x4AD87B, 0x4AD885, obj)
        m.write(a + 0x47C, 6)
        for slot in range(0x1DC, 0x200, 4):
            self.stub(m.read(self.swordman + slot))
        self.stub(0x404590, 1)
        m.call(m.read(m.read(obj) + 0x364), obj, a)
        self.assertEqual(m.read(obj + 0xB4), 0x221)
        self.assertEqual(m.read(obj + 0x47C), 6)
        self.assertEqual((m.read(obj + 0x528), m.read(obj + 0x52C)), (a, a))
        self.assertEqual((m.read(obj + 0x4B8), m.read(obj + 0x4BC)), (0, 0))
        self.block(0x550997, 0x550A26, a, edi=obj)
        self.block(0x550AF4, 0x550BEE, self.scene, edi=obj)
        # 对照一个设置了随行关系的同类型实例，确认门限取两字段。
        m.write(obj + 0x4B8, a)
        self.block(0x550997, 0x550A26, a, edi=obj)
        m.write(obj + 0x4BC, 1)
        self.block(0x550997, 0x5509AD, a, edi=obj)

    def test_tower_destroys_unexpired_8085_only_after_transfer(self):
        """活动中的 221h 和未移交的 111h 留在旧世界时，前者析构，后者仅摘除。"""
        m, scene, obj, apc = self.m, self.scene, 0x2060000, self.actor
        m.write(m.stack - 0x14, scene)
        m.write(scene + 0x10, 0x2051000, 0x2051008)
        m.write(0x2051000, obj, apc)
        m.write(scene + 0x90, 0x2052000, 0x2052008)
        m.write(0x2052000, obj, apc)
        for offset, head in ((0xB4, 0x2053000), (0xDC, 0x2054000)):
            m.write(scene + offset, head)
            m.write(head, head, head)
        m.write(0x1298BC8, 0x2061000)
        m.write(0x2061044, 0x2062000, 0x2063000)
        m.write(obj, 0xD4CB04)
        m.write(obj + 0xB4, 0x221)
        m.write(apc + 0xB4, 0x111)
        for item in (obj, apc):
            m.write(item + 0xD4, scene)
            m.write(item + 0x158, 1)
            destructor = m.read(m.read(item))
            self.stub(destructor, 1)
            self.observe(destructor, 1)
        leave = m.read(self.swordman + 0x168)
        self.stub(leave, 1)
        self.observe(leave, 1)
        self.stub(0xBC3C70)
        self.stub(0xBC3CB0, 1)
        m.write(self.map_info + 0x1DC, 3)
        self.block(0x551216, 0x55130B, self.tower)
        self.assertEqual(self.calls, [])
        self.assertEqual(m.read(obj + 0xD4), scene)
        m.write(self.map_info + 0x1DC, 10)
        self.block(0x551216, 0x551235, self.tower)
        self.assertEqual(self.calls, [(leave, apc, (obj,)), (0x4B0C80, obj, (1,))])
        self.assertEqual((m.read(obj + 0xD4), m.read(apc + 0xD4)), (0, 0))
        self.assertEqual((m.read(scene + 0x10), m.read(scene + 0x90)), (0, 0))


if __name__ == "__main__":
    unittest.main()
