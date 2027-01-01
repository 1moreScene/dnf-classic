"""从利库天井 8105 的原 ACT 验证控制席加速度、命中与落地销毁请求。"""
from pathlib import Path
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_object_compiler import ActionCompiler
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from audit_death_actions import registry, relative

ROOT = Path(__file__).resolve().parents[1]


def install_groups(m, groups):
    """按原容器布局安装编译结果，触发器和行为分别保留原序号。"""
    code = m.obj + 0x13000
    for kind, offset, table in [(0x50, 0x90, m.obj + 0x11000), (0x60, 0xA0, m.obj + 0x12000)]:
        rows = [row for tag, row in groups if tag == kind]
        m.write(m.action + offset, table, table + len(rows) * 0x1C)
        for row in rows:
            m.write(table + 4, code, code + len(row) * 0x34)
            m.write(table + 0x18, 1)
            for opcode, *values in row:
                params = code + 0x2000
                m.write(code, opcode)
                m.write(code + 0x28, params, params + 4 * len(values))
                m.write(params, *values)
                code += 0x34
            table += 0x1C


class RidgeSnowball(unittest.TestCase):
    """执行原 ACT 读取器和行为分派，隔离坐标、类型转换、网络写入与销毁入口。"""

    def test_registered_destroy_particles(self):
        """逐个登记编号解析销毁 PTL，核对旧场景持续推进时哪些发射器能在来源移除后继续发射。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        objects = registry(pvf, "passiveobject")
        self.assertEqual(len(objects), 2254)
        self.assertEqual({i for i, p in objects.items() if p not in pvf.by_path},
                         {824, 1049, 1052, 8114, 8327, 8445, 8507, 30096, 30097, 30261})
        paths, positive = {}, {}
        empty, missing, incomplete, burst = set(), set(), set(), set()
        for index, obj in objects.items():
            if obj not in pvf.by_path:
                continue
            rows = pvf.read(obj).decode("cp949").lower().splitlines()
            if "[destroy particle]" not in rows:
                continue
            self.assertEqual(rows.count("[destroy particle]"), 1, obj)
            name = rows[rows.index("[destroy particle]") + 1].strip("`")
            if not name or name == "[/destroy particle]":
                empty.add(index)
                continue
            path = paths[index] = relative(obj, name)
            if path not in pvf.by_path:
                missing.add(index)
                continue
            fields = pvf.read(path).decode("cp949").lower().splitlines()
            if "[creation frequency]" not in fields or "[object]" not in fields:
                incomplete.add(index)
                continue
            self.assertEqual(fields[fields.index("[object type]") + 1], "`[animation]`", path)
            frequency, count, time = [
                int(fields[fields.index(tag) + 1]) if tag in fields else 0
                for tag in ("[creation frequency]", "[maximum create number]", "[maximum create time]")
            ]
            if frequency == -1:
                self.assertGreater(count, 0, path)
                burst.add(index)
            else:
                self.assertGreater(frequency, 0, path)
                positive[index] = frequency, count, time
        self.assertEqual((len(paths), len(set(paths.values())), len(burst)), (182, 102, 172))
        self.assertEqual(empty, {8368, 8369, 8679, 8680, 8843, 30005})
        self.assertEqual(missing, {341, 8183, 8801})
        self.assertEqual(incomplete, {8129, 8130, 8802})
        self.assertEqual(positive, {8105: (1, 1, 0), 8572: (200, 100, 1000),
                                    8750: (2, 0, 0), 30510: (1000, 200, 70)})
        # 93D580 的两个端点均为零时没有定时终点。无数量且无时限的 8750 还会随来源停止。
        risk = {i for i, (freq, count, time) in positive.items()
                if (count > 0 or time > 0) and time <= 1 and max(0, count - 1) * 1000 // freq == 0}
        self.assertEqual(risk, {8105})
        self.assertEqual(paths[8105], "passiveobject/actionobject/trap/particle/snowballdestroy.ptl")

    def test_destroy_particle(self):
        """执行普通物件 +168 的销毁粒子分支，记录重置、定位、单次取样与场景交付。"""
        for removed_self in (False, True):
            m = PassiveActionMachine()
            m.write(m.obj + 0x7A0, m.custom)
            m.write(m.custom, 0xD1CC0C)
            m.write(m.obj + 0xD4, m.last)
            for offset, count in [(0x0C, 1), (0x28, 3), (0x5C, 1)]:
                m.stub(m.read(0xD1CC0C + offset), count, count)
            for offset, value in [(0x98, 410), (0x9C, 350), (0xA0, 20)]:
                m.stub(m.read(0xD4CB04 + offset), 0, result=value)
            m.stub(0x520160, 5, 5)
            m.cpu.reg_write(UC_X86_REG_EBX, m.obj if removed_self else m.action)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.write(m.stack - 0x1C, 0)
            m.run(0x4ADBC1, 0x4ADC4F if removed_self else 0x4ADD9A)
            batch = m.stack - 0x20
            self.assertEqual([row for row in m.log if row[1] != m.obj], [
                (0x456910, m.custom, [0]),
                (0x450D40, m.custom, [410, 350, 20]),
                (0x93BDA0, m.custom, [batch]),
                (0x520160, m.last, [m.obj, 2, 0, batch, 0]),
            ] if removed_self else [])

    def test_snowball_behavior(self):
        """进入时覆盖 OBJ 重力，命中事件（含 STUCK）或高度非正才由控制席执行行为一。"""
        self.assertEqual(PassiveActionMachine().factory(8105), 0x610BEA)
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        path = registry(pvf, "passiveobject")[8105]
        obj = pvf.read(path).decode("cp949").splitlines()
        gravity = int(obj[obj.index("[under gravity]") + 1])
        action = relative(path, obj[obj.index("[basic action]") + 1].strip("`"))
        lines = pvf.read(action).decode("cp949").splitlines()
        tokens = lines[lines.index("[TRIGGER]"):]
        groups = ActionCompiler().compile(*(int(v) if v.lstrip("-").isdigit() else v for v in tokens))
        for z, stuck, control, trigger in [
            (400, None, True, None), (1, None, True, None), (0, None, True, 2),
            (-1, None, True, 2), (104, False, True, 1), (104, False, False, None),
            (104, True, True, 1), (104, True, False, None), (0, None, False, None),
        ]:
            with self.subTest(z=z, stuck=stuck, control=control):
                m = PassiveActionMachine()
                install_groups(m, groups)
                m.write(0x10DC134, int(control))
                m.write(m.obj + 0x158, 1)
                m.stub(m.read(0xD4CB04 + 0x94), 1, result=z)
                m.stub(0xC5BA03, 0, result=m.obj)
                m.stub(0x4ABA40, 1, 1)

                # 无外部运动指针时 +8 是内嵌运动记录，+24 同时供 OBJ 与 ACT 写入。
                motion = m.obj + 0x23000
                m.write(m.obj + 0xC8, motion)
                m.write(m.slots + 0x60, gravity)
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_EDI, m.slots)
                m.run(0x4AD83D, 0x4AD85A)
                self.assertEqual(m.read(motion + 0x2C), (-1500) & 0xFFFFFFFF)
                m.call(0xAE6250, m.action)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual(m.read(motion + 0x2C), (-2000 if control else -1500) & 0xFFFFFFFF)
                header = [0x33, 1, 0xF001, 7, 0, 0]
                target = [1, 0xF001, 7]
                self.assertEqual(m.packet, header + [0, 0] + target if control else [])
                m.packet.clear()
                if stuck is not None:
                    # 4F952D 仅在 STUCK 跳过 +290，原 4F954F 始终向 AE5820 传第三个参数。
                    callback = m.read(0xD4CB04 + 0x290)
                    m.stub(callback, 1, 1)
                    m.write(m.stack + 12, 0, int(stuck))
                    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 64)
                    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    m.cpu.reg_write(UC_X86_REG_EDI, m.obj)
                    m.run(0x4F952D, 0x4F9554)
                    self.assertEqual((callback, m.obj, [m.obj]) in m.log, not stuck)
                else:
                    m.call(0xAE4FA0, m.action, 0)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual(m.packet, header + [trigger, 1] + target if trigger is not None else [])
                requests = [(obj, args) for pc, obj, args in m.log if pc == 0x4ABA40]
                self.assertEqual(requests, [(m.obj, [0])] if trigger is not None else [])


if __name__ == "__main__":
    unittest.main()
