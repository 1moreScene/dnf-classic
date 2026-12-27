"""根特东门原版 x86 机器人、脚本决策与 Rust 双席回放。"""
from pathlib import Path
import re
import struct
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EDX, UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]


class GentEast(unittest.TestCase):
    """隔离原客户端资源、场景和网络接口，保留派生类分支与创建参数。"""

    def test_robot_scripts(self):
        """在 Citris-60 的 PVF 中追踪苏雷德的四条召唤、机器人原动画及爆炸物件的唯一攻击框。"""
        from audit_death_actions import registry, relative
        from reference_ani import parse
        from reference_pvf import Archive
        from version_manifest import load_sources, sha256

        path = load_sources()['client'] / 'Script.pvf'
        self.assertEqual(sha256(path), '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230')
        archive = Archive.open(path)
        monsters = registry(archive, 'monster')
        passive = registry(archive, 'passiveobject')
        owner = monsters[61112]
        destroy = relative(owner, 'Action/DestroyYou.act')
        self.assertIn(b'Action/DestroyYou.act', archive.read(owner))
        text = ' '.join(archive.read(destroy).decode('cp949').split())
        self.assertEqual(text.count('[SUMMON MONSTER] [INDEX] 60002'), 4)
        self.assertEqual(text.count('[NO EFFECT] [JUMP OUT]'), 4)
        self.assertIn('[APPENDAGE] 48000 [hp max] [%] 500', text)
        self.assertIn('[RESTORE] [HP] 500 [%]', text)
        for owner, tag, frames in [(monsters[60002], 'attack motion', 7),
                                   (monsters[60002], 'etc motion', 7),
                                   (passive[22214], 'basic motion', 1)]:
            file = re.search(r'\[' + tag + r'\]\s*`([^`]+)`', archive.read(owner).decode('cp949'))[1]
            clip = parse(archive.read(relative(owner, file)))['frames']
            self.assertEqual(len(clip), frames)
            attacks = [b['value']['value'] for f in clip for b in f['boxes'] if b['tag'] == '[ATTACK BOX]']
            self.assertEqual(attacks, [[-65, -45, -50, 130, 90, 100]] if frames == 1 else [])
            if tag == 'attack motion':
                self.assertEqual([p['value']['value'] for f in clip[:3] for p in f['parameters']
                                  if p['tag'] == '[DELAY]'], [40, 40, 40])

    def test_original_clock(self):
        """执行 DIM 写回、动作退出和重入。Move、Rest 的 time1 分别保存在本 ACT 的 +2E4。"""
        m = PassiveActionMachine()
        m.stub(0xbc3b90, 0, result=3800)
        m.stub(0xae6250, 0)
        m.stub(0xae6570, 0)
        key = m.slots + 0x200
        for i, act in enumerate((m.action, m.custom)):
            # 两棵表仅有同名键，另设空的抓取对象表供 AE6C70 清理。
            head = m.obj + 0x13000 + 0x400 * i
            node, empty = head + 0x80, head + 0x180
            m.write(act + 0x2e8, head, 1)
            m.write(head, node, node, node)
            m.write(head + 0x2c, 0x100)
            m.write(node, head, head, head)
            for string in (key, node + 0xc):
                m.cpu.mem_write(string + 4, 'time1\0'.encode('utf-16le'))
                m.write(string + 0x14, 5, 7)
            m.write(node + 0x28, 1000)
            m.write(act + 0x2b0, empty)
            m.write(empty, empty, empty, empty)
            m.write(empty + 0x14, 0x100)

        # AEF2CF 保留原查表、表达式 [3,4]、取来源时钟及节点写入，只更新 Move 对应的表。
        frame = m.stack + 0x600
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_EBP, frame)
        m.cpu.reg_write(UC_X86_REG_EDI, m.action)
        m.cpu.reg_write(UC_X86_REG_ESI, m.slots)
        m.cpu.reg_write(UC_X86_REG_EDX, frame - 0xdc)
        m.write(m.stack, key)
        m.write(frame - 0xc4 + 4, m.slots + 0x100, m.slots + 0x108)
        m.write(m.slots + 0x100, 3, 4)
        m.run(0xaef2cf, 0xaef36d)
        self.assertIn((0xbc3b90, m.obj + 0x50, []), m.log)
        for act, expected in ((m.action, 3800), (m.custom, 1000)):
            # 夹具默认隔离两个入口。先在栈上放好第一条 push 的值，从下一条开始执行。
            for address in (0xae6c71, 0xae6c31):
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ECX, act)
                m.write(m.stack, 0, m.stop, 0)
                m.run(address, m.stop)
                self.assertEqual(m.call(0xae6f30, act, key), expected)

    def test_original_trigger(self):
        """按 JumpRollingAttack2 第 8 个触发器复现同帧降高、行为自复位与外部复位。"""
        m = PassiveActionMachine()
        m.write(0x10dc134, 1)
        m.write(m.obj + 0x158, 1)
        m.write(m.read(m.action + 0x20) + 0xf8, 7)
        height = {2: 15}
        m.stub(m.read(0xd4cb04 + 0x94), 1, 1, result=height)
        trigger, behavior = m.obj + 0x11000, m.obj + 0x12000
        m.write(m.action + 0x90, trigger, trigger + 0x1c)
        m.write(m.action + 0xa0, behavior, behavior + 0x1c)
        m.write(trigger + 0x14, 1, 1)
        cursor = m.obj + 0x13000
        # 两个表各保留一组，行为中保留对本触发器的 RESET，不分配实际爆炸物件。
        for base, records in [(trigger, [(1, 7, 7), (0x19, 0), (0x1a,), (5, 4, 10), (0x1a,), (0, 6, 0, 0)]),
                              (behavior, [(9, 3, 0, 2)])]:
            m.write(base + 4, cursor, cursor + len(records) * 0x34)
            for code, *values in records:
                m.write(cursor, code)
                params = cursor + 0x2000
                m.write(cursor + 0x28, params, params + 4 * len(values))
                m.write(params, *values)
                cursor += 0x34
        expected = [0x33, 1, 0xf001, 7, 0, 0, 0, 0, 1, 0xf001, 7]
        for z in (20, 10, 8, 0):
            m.packet.clear()
            height[2] = z
            m.call(0xae4fa0, m.action, 7)
            self.assertEqual(m.packet, expected if z == 10 else [])
            self.assertEqual(m.read(trigger + 0x10), 0)
            self.assertEqual(m.read(trigger + 0x18), 1 if z > 10 else 0x101)
        m.call(0xae36c0, m.action, 0)
        self.assertEqual(m.read(trigger + 0x18), 1)
        m.call(0xae4fa0, m.action, 7)
        self.assertEqual(m.packet, expected)
        # SET FRAME 到非零帧同样走 AE3400，仅清除 +19。隔离日志和后续子动画定位。
        m.write(trigger + 0x10, 1)
        m.stub(0xbd28d0, 0)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ECX, m.action)
        m.write(m.stack, m.stop, 5)
        m.run(0xae45e0, 0xae461d)
        self.assertEqual(m.read(trigger + 0x10), 1)
        self.assertEqual(m.read(trigger + 0x18), 1)

    def test_original_jump(self):
        """从 7CD720 的状态八入口执行到 7CD83A，保留 522BB0 对重力和 ANI 时间的计算。"""
        m = PassiveActionMachine()
        table = 0xe2c97c
        m.write(m.obj, table)
        m.call(0x7cc150, m.obj)
        m.write(m.obj + 0xc8, m.slots)
        m.write(m.slots + 8 + 0x24, -1500)
        for offset, count, value in [(0x4bc, 6, 0), (0x3b0, 2, m.action), (0x104, 9, 0),
                                     (0x118, 4, 0), (0x4b0, 6, 0), (0xcc, 0, 1), (0x4c4, 3, 0)]:
            m.stub(m.read(table + offset), count, count, result=value)
        m.stub(0xad9bc0, 0)
        m.stub(0xad6f00, 1, 1, result=120)
        m.stub(0x522130, 2, 2)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.run(0x7cd720, 0x7cd83a)

        def arguments(offset):
            """按原虚表项筛出调用参数。"""
            return [v for a, _, v in m.log if a == m.read(table + offset)]

        self.assertEqual(arguments(0x4bc)[0][:4], [0, 0, 1000, 1000])
        self.assertEqual(arguments(0x3b0), [[0, 1], [0, 0]])
        self.assertEqual(arguments(0x104)[0][:2], [1000, m.action])
        self.assertEqual(arguments(0x4b0), [[0, 225, 225, 0, 0, 0], [1, 0, 0, 0, 0, 0]])
        self.assertEqual(arguments(0x4c4), [[1, 4, 0]])
        self.assertEqual([v for a, _, v in m.log if a == 0xad6f00], [[3]])
        [(axis, speed)] = [v for a, _, v in m.log if a == 0x522130]
        self.assertEqual(axis, 2)
        self.assertAlmostEqual(struct.unpack('<f', struct.pack('<I', speed))[0], 90., places=4)

    def test_original_explosion(self):
        """原 7CC150 的初值进入 7CCF10。两端均消失，只有控制席调用一次 4FA3A0。"""
        for right in (0, 1):
            for control in (0, 1):
                m = PassiveActionMachine()
                table = 0xe2c97c
                m.write(m.obj, table)
                self.assertEqual(m.read(table + 0x194), 0x7cdb90)
                self.assertEqual(m.read(table + 0x238), 0x7cd250)
                m.call(0x7cc150, m.obj)
                self.assertEqual(m.read(m.obj + 0x3024), 100)
                m.write(0xfc5cac, 32, m.slots, 0)
                for offset, value in ((0x98, 900), (0x9c, 300), (0xa0, 0), (0x23c, 8), (0xcc, right)):
                    m.stub(m.read(table + offset), 0, result=value)
                m.stub(m.read(table + 0x118), 4, 4)
                m.stub(m.read(table + 0x8c), 3, 3)
                # 排除 ANI 和 PTL 分配。保留原坐标计算、场外移动、控制门及附加数据写入。
                m.skip(0x7ccfc8, 0x7cd0e4)
                m.skip(0x7cd0e7, 0x7cd11b)
                m.stub(0x4a8e70, 0, result=control)
                m.stub(0x4fa3a0, 0, 12)
                for _ in range(2):
                    m.call(0x7ccf10, m.obj)
                self.assertEqual(m.read(m.obj + 0x302c) & 255, 1)
                self.assertEqual([v for a, _, v in m.log if a == m.read(table + 0x8c)],
                                 [[-10000 & 0xffffffff, -10000 & 0xffffffff, 0]])
                expected = [m.obj, 22214, 0, 938 if right else 862, 300, 20, right, 0, 4, m.slots, 0, 0]
                self.assertEqual([v for a, _, v in m.log if a == 0x4fa3a0], [expected] if control else [])
                if control:
                    self.assertEqual(m.read(m.slots), 100)
                # 4B07E0 传入来源，93B7A1 初始化方向四。+5C 从来源取方向，写入运动块翻转位。
                emitter = m.obj + 0x13000
                m.write(emitter, 0xd1cc0c)
                m.write(emitter + 0x12c, 4)
                m.call(m.read(0xd1cc0c + 0x60), emitter, m.obj)
                m.cpu.reg_write(UC_X86_REG_EDI, emitter)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.run(0x93be40, 0x93be76)
                self.assertEqual(m.read(emitter + 0x78) & 255, 1 - right)

    def test_original_modes(self):
        """7CBCF0 首次向前，追击时失去目标才回到 23。"""
        for mode, target, expected in [(0, 1, [23]), (5, 0, [23]), (5, 1, []),
                                       (21, 1, []), (23, 1, [5]), (23, 0, [23])]:
            m = PassiveActionMachine()
            table = 0xe2c97c
            m.write(m.obj, table)
            m.write(m.obj + 0x22dc, mode)
            m.write(m.obj + 0x2430, target)
            m.stub(0x50b180, 0)
            m.stub(m.read(table + 0x618), 1, 1)
            m.stub(m.read(table + 0x118), 4, 4)
            m.stub(m.read(table + 0x2ac), 0)
            m.call(m.read(table + 0x60c), m.obj)
            self.assertEqual([v[0] for a, _, v in m.log if a == m.read(table + 0x618)], expected)
            self.assertEqual([v[1] for a, _, v in m.log if a == m.read(table + 0x118)],
                             [16, 18] if mode == 0 else [])

    def test_original_frame(self):
        """以原更新函数检查第三帧刹停、末帧引爆和引爆后停止派发。"""
        m = PassiveActionMachine()
        table = 0xe2c97c
        m.write(m.obj, table)
        m.write(m.obj + 0xd8, m.action)
        m.stub(0x50d200, 0)
        m.stub(0x402180, 0, result=8)
        m.stub(m.read(table + 0xe8), 0, result=1)
        m.stub(m.read(table + 0x4c4), 3, 3)
        m.stub(0x7ccf10, 0)
        for frame, done, detonated in ((2, 0, 0), (3, 0, 0), (6, 1, 0), (6, 1, 1)):
            m.write(m.action + 0xf8, frame)
            m.write(m.action + 0x168, done * 0x20)
            m.write(m.obj + 0x302c, detonated)
            m.log.clear()
            m.call(m.read(table + 0x194), m.obj)
            self.assertEqual([v for a, _, v in m.log if a == m.read(table + 0x4c4)],
                             [[4, 4, 0]] if frame >= 3 and not detonated else [])
            self.assertEqual([a for a, _, _ in m.log].count(0x7ccf10), int(done and not detonated))

    def test_original_retirement(self):
        """7CC7C0 对自身、其他类型、其他来源的爆炸以及本机的爆炸走四条不同的路径。"""
        for case in ('self', 'other', 'other_owner', 'child'):
            m = PassiveActionMachine()
            table = 0xe2c97c
            m.write(m.obj, table)
            m.write(m.action, 0xd50344)
            m.stub(0x505d10, 1)
            m.stub(0xc5ba03, 0, 5, result=0 if case == 'other' else m.action)
            m.stub(m.read(0xd50344 + 0x198), 0, result=m.obj if case == 'child' else 0)
            m.stub(m.read(table + 0x11c), 1, 1)
            m.stub(m.read(table + 0x67c), 0)
            m.call(m.read(table + 0x168), m.obj, m.obj if case == 'self' else m.action)
            self.assertEqual([v[0] for pc, _, v in m.log if pc == m.read(table + 0x11c)],
                             [16, 18, 17] if case == 'self' else [])
            self.assertEqual([pc for pc, _, _ in m.log].count(m.read(table + 0x67c)), int(case == 'child'))

    def test_game(self):
        """从原图进入动作、发射、登记、观察端和回收，使用同一战斗更新入口。"""
        from test_antberr import CARGO
        subprocess.run(CARGO + ['-p', 'dnf-game', '--lib', 'gent_east', '--', '--test-threads=1'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
