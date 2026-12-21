"""执行诺伊佩拉的原版分派、行为请求和本地 Rust 回放。"""
from pathlib import Path
import subprocess
import unittest

from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESP

from monster_reaction_evidence import Constructors
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class RevivalActors(unittest.TestCase):
    """原版执行在固定哈希的隔离映像中进行，网络只记录写入的参数。"""

    def test_dispatch(self):
        """7C22C0 对这五个模板均分派到 CNAIMonster，动作由脚本决定。"""
        machine = Constructors()
        for index in (56801, 61000, 56408, 61004, 61423):
            machine.selected = None
            machine.call(0x7C22C0, 0, index, 58, 0, 0)
            self.assertEqual(machine.selected, (0x7C898A, 0x7ACF30))

    def test_send_do_behavior(self):
        """执行 AED095 至 AED0C1 和 AFD450，以 8255 的控制权决定是否发送目标行为 0。"""
        for controlling in (False, True):
            m = PassiveActionMachine()
            m.write(0x10DC134, int(controlling))
            m.write(m.obj + 0x158, 1)
            m.write(m.stack - 0x18, 0)
            m.write(m.slots, m.obj)
            m.write(m.stack - 0x1A4 + 4, m.slots, m.slots + 4)
            m.cpu.reg_write(UC_X86_REG_EDI, m.slots)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x400)
            m.run(0xAED095, 0xAED0C1)
            # 此处记录的是进入 16 位字段写入器前的整数，-1 在报文中截为 FFFF。
            expected = [0x33, 2, 0xF001, 7, 0, 0, 0xFFFFFFFF, 0, 1, 0xF001, 7]
            self.assertEqual(m.packet, expected if controlling else [])

    def test_axis_filter(self):
        """用 4C8A70 转发碰撞轴，执行 AE73A0 到行为目标分派前，比较默认掩码和指定轴。"""
        for axis in (None, 0, 1, 2):
            for blocked in (0, 1, 2):
                m = PassiveActionMachine()
                self.assertEqual(m.read(0xDF48A4 + 0x288), 0x4C8A70)
                self.assertEqual(m.read(0xD23FC4 + 0x1C), 0xAE73A0)
                m.write(0x10DC134, 1)
                m.write(m.obj + 0x158, 1)
                row, cursor = m.slots, m.obj + 0x13000
                m.write(m.action + 0x90, row, row + 0x1C)
                # ON MOVE COLLISION、AXIS INDEX 和 DO BEHAVIOR ME 0。
                records = [(0x11,)]
                if axis is not None:
                    records.append((0x2F, axis))
                records.append((0, 0, 0, 0))
                m.write(row + 4, cursor, cursor + len(records) * 0x34)
                m.write(row + 0x18, 1)
                for code, *args in records:
                    m.write(cursor, code)
                    m.write(cursor + 0x28, cursor + 0x1000, cursor + 0x1000 + 4 * len(args))
                    if args:
                        m.write(cursor + 0x1000, *args)
                    cursor += 0x34
                m.stub(0xAFDB50, 4, 4)
                m.call(0x4C8A70, m.obj, blocked, 0, 0)
                dispatched = [args[0] for pc, _, args in m.log if pc == 0xAFDB50]
                expected = blocked < 2 if axis is None else blocked == axis
                self.assertEqual(dispatched, [0] if expected else [])

    def test_battle(self):
        """使用实际地图、AI、ACT 核对房间选择、动作和行为接收。"""
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib",
                        "revival_actors"], cwd=ROOT, check=True)
