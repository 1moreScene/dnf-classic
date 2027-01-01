"""用 Citris-60 的原始指令分辨斯卡萨的技能碰撞体与所属怪物。"""
import re
import unittest

from reference_passive_action import PassiveActionMachine
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
)


class ScasaObjects(unittest.TestCase):
    """原入口只隔离网络写入、时钟和角色身份访问，不替换物件的 +2B8。"""

    def test_scripts(self):
        """核对本体目录，并从物件编号表追到每个对象的攻击、破碎动作和附层。"""
        from audit_death_actions import CLIENT, registry, relative
        from reference_pvf import Archive
        from version_manifest import load_sources

        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        local = Archive.open(CLIENT / 'Script.pvf')
        boss = registry(original, 'monster')[61456]
        self.assertEqual(registry(local, 'monster')[61456], boss)
        folder = boss.rsplit('/', 1)[0] + '/'
        for path in original.by_path:
            if path.startswith(folder):
                self.assertEqual(local.read(path), original.read(path), path)
        objects = registry(original, 'passiveobject')
        current = registry(local, 'passiveobject')
        paths = set()
        for index in (8142, 8147, 8148, 8700):
            self.assertEqual(current[index], objects[index])
            paths.add(objects[index])
        seen = set()
        while paths:
            path = paths.pop()
            data = original.read(path)
            self.assertEqual(local.read(path), data, path)
            seen.add(path)
            if path.endswith(('.obj', '.act')):
                names = re.findall(r'`([^`]+\.(?:act|ani|atk|ptl))`', data.decode('cp949'), re.I)
                paths.update({relative(path, name) for name in names} - seen)

    def test_direct_behavior(self):
        """执行 AE6250 的 ON SET ACTION，验证 DIRECT 和普通行为各自的 33h 与控制权。"""
        for opcode, control, behavior in ((0, True, 3), (0x21, True, 3),
                                          (0x21, True, 1), (0x21, False, 1)):
            machine = PassiveActionMachine()
            machine.write(machine.obj, 0xD11AD4)
            machine.write(0x10DC134, int(control))
            machine.write(machine.obj + 0x158, 1)
            trigger, steps, params, behaviors = (
                machine.obj + offset for offset in (0x11000, 0x12000, 0x13000, 0x14000)
            )
            # 沿用原触发器与行为的 1C 步长，行为体留空，仅验证派发前写入的字段。
            machine.write(machine.action + 0x90, trigger, trigger + 0x1C)
            machine.write(machine.action + 0xA0, behaviors, behaviors + 4 * 0x1C)
            machine.write(trigger + 4, steps, steps + 2 * 0x34)
            machine.write(trigger + 0x18, 1)
            machine.write(steps, 0x0D)
            machine.write(steps + 0x34, opcode)
            machine.write(steps + 0x34 + 0x28, params, params + 12)
            machine.write(params, 0, 0, behavior)
            machine.call(0xAE6250, machine.action)
            expected = [0x33, 1, 0xF001, 7, 0, 0, 0, behavior, 1, 0xF001, 7]
            self.assertEqual(machine.packet, expected if control else [])

    def test_damage_identity(self):
        """4C1E0E 的 14h 使用直接攻击物，4FE5EC 的夹击修正另按 +2B8 比较。"""
        machine = PassiveActionMachine()
        obj, boss, target = machine.obj, machine.obj + 0x10000, machine.obj + 0x14000
        machine.write(obj, 0xD11AD4)
        machine.write(obj + 0x528, boss)
        machine.write(boss, 0xDF48A4)
        self.assertEqual(machine.call(machine.read(0xD11AD4 + 0x2B4), obj), boss)
        self.assertEqual(machine.call(machine.read(0xD11AD4 + 0x2B8), obj), boss)
        self.assertEqual(machine.read(0xD11AD4 + 0x268), 0x4AA6D0)

        # 装备效果报文写入直接对象双标识，攻击资料附加的异常取所属怪物。
        machine.cpu.reg_write(UC_X86_REG_EBP, machine.stack)
        machine.cpu.reg_write(UC_X86_REG_ESP, machine.stack - 0x200)
        machine.write(machine.stack + 0x10, obj)
        machine.run(0x46463E, 0x464657)
        self.assertEqual(machine.cpu.reg_read(UC_X86_REG_ESI), 0xF001)
        self.assertEqual(machine.cpu.reg_read(UC_X86_REG_EDI), 7)
        machine.write(machine.stack + 8, obj)
        machine.run(0x4C0343, 0x4C0351)
        self.assertEqual(machine.cpu.reg_read(UC_X86_REG_EAX), boss)

        # 原物件的 +40、+44 已由测试平台记录，另给受体提供独立标识和 +318 时钟。
        table = machine.slots
        machine.write(target, table)
        for offset, value in [(0x40, 0x111), (0x44, 11), (0x318, 49)]:
            address = machine.stop + 0x400 + offset
            machine.write(table + offset, address)
            machine.stub(address, 0, result=value)
        machine.cpu.reg_write(UC_X86_REG_EBP, machine.stack)
        machine.cpu.reg_write(UC_X86_REG_ESP, machine.stack - 0x200)
        machine.cpu.reg_write(UC_X86_REG_ESI, target)
        machine.write(machine.stack + 8, obj)
        machine.run(0x4C1A2A, 0x4C1A2D)
        machine.log.clear()
        machine.run(0x4C1DF4, 0x4BBE7E)
        self.assertEqual(machine.packet, [0x14, 2, 0xF001, 7, 0x111, 11])
        for offset in (0x40, 0x44):
            getter = machine.read(0xD11AD4 + offset)
            self.assertEqual([o for pc, o, _ in machine.log if pc == getter], [obj])

        # 同一只怪的两件技能物件不产生夹击。把上一击来源换成另一对象作阳性对照。
        for previous, expected in ((boss, 0), (target, 1)):
            machine.cpu.reg_write(UC_X86_REG_EBP, machine.stack)
            machine.cpu.reg_write(UC_X86_REG_ESP, machine.stack - 0x200)
            machine.cpu.reg_write(UC_X86_REG_ESI, obj)
            machine.write(machine.stack - 8, target)
            machine.write(machine.stack - 0x3E, 0)
            machine.write(target + 0x43C, previous)
            machine.run(0x4FE5D6, 0x4FE61D)
            self.assertEqual(machine.read(machine.stack - 0x3E) & 0xFF, expected)
