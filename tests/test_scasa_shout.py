"""核对斯卡萨吼叫 ACT 与 AI 对同一接触的不同入口。"""
import unittest
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from version_manifest import load_sources


class ScasaShout(unittest.TestCase):
    """以 CNAIMonster 的原控制权判断和实际 ACT 事件分派为准。"""

    def test_attack_contact(self):
        """4F952D 到 AE59E4 仅隔离 +290 的效果和行为投递，保留 STUCK 与控制权分支。"""
        pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        script = pvf.read('monster/newmonsters/dragon/scasa/action/shout_2_loop.act')
        trigger = script.split(b'[TRIGGER]')[-1].split(b'[/TRIGGER]')[0]
        self.assertEqual(trigger.split(), b'[ON ATTACKSUCCESS] [DO BEHAVIOR] [ME] 3'.split())
        for controller in (True, False):
            for stuck in (True, False):
                with self.subTest(controller=controller, stuck=stuck):
                    m = PassiveActionMachine()
                    table = 0xDF48A4
                    self.assertEqual(m.read(table + 0x268), 0x7AB650)
                    self.assertEqual(m.read(table + 0x4D0), 0x7ACC70)
                    self.assertEqual(m.read(table + 0x16C), 0x4BB110)
                    m.write(m.obj, table)
                    m.write(m.obj + 0x4C8, 11)
                    m.write(0x10DC134, 11 if controller else 22)
                    # +11C 是当前动作，斯卡萨没有 +128 的独立处理动作。
                    m.write(m.obj + 0x128, 0)
                    m.stub(m.read(table + 0x290), 1, 1)
                    m.stub(0xAFDB50, 4, 4)
                    # AE5820 遍历 1Ch 触发器；09h 事件与 00h 行为各占一项 34h 的记录。
                    t = m.slots
                    m.write(m.action + 0x90, t, t + 0x1C)
                    m.write(t + 4, t + 0x100, t + 0x168)
                    m.write(t + 0x18, 1)
                    m.write(t + 0x100, 9)
                    m.write(t + 0x134, 0)
                    m.write(t + 0x134 + 0x28, t + 0x200, t + 0x20C)
                    m.write(t + 0x200, 0, 0, 3)
                    m.write(m.stack + 12, 0, int(stuck))
                    for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x500),
                                       (UC_X86_REG_ESI, m.obj), (UC_X86_REG_EDI, m.custom)]:
                        m.cpu.reg_write(reg, value)
                    m.run(0x4F952D, 0x4F956B)
                    self.assertEqual(m.read(m.action + 0x84), m.custom if controller else 0)
                    self.assertEqual([args[1] for pc, _, args in m.log if pc == 0xAFDB50],
                                     [t + 0x134] if controller else [])
                    self.assertEqual(sum(pc == m.read(table + 0x290) for pc, _, _ in m.log),
                                     int(not stuck))
