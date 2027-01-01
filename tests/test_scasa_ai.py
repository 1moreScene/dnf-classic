"""用同版 x86 的判断、冷却读取和子树分派复核斯卡萨受击分支。"""
import struct
import subprocess
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)

from test_monster_control import OriginalMaster
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class ScasaAi(unittest.TestCase):
    """保留原条件运算、随机余数和攻击表读取，只给出测试节点和抽样值。"""

    def test_event(self):
        """对照 Event.ai 中两次随机、直接嵌套的真分支、默认负返回及 0 和 8 的冷却。"""
        m = OriginalMaster()
        root, ai, variables, slots = 0x2060000, 0x2061000, 0x2062000, 0x2063000
        m.write(0x10a2e7c, variables)
        m.write(ai, m.obj)
        m.write(m.obj + 0x2610, slots, slots + 27 * 96)
        m.write(m.obj + 0x2d68, 1)

        def value(cpu, address, size, data):
            """只为原 542730、542790、5427F0 和树的操作数表提供键值地址。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            table = cpu.reg_read(UC_X86_REG_ECX)
            key = m.read(m.read(sp + 4))
            base = {variables + 0x20: variables + 0x100,
                    variables + 0x2c: variables + 0x200}.get(table, table)
            cpu.reg_write(UC_X86_REG_EAX, base + key * 4)

        def sample(cpu, address, size, data):
            """执行原 539FD0 调用，只替换 92B830 的全局随机源。"""
            cpu.reg_write(UC_X86_REG_EAX, draws.pop(0))

        for address, hook, body in ((0x53dfc0, value, 'c20400'), (0x92b830, sample, 'c3')):
            m.cpu.mem_write(address, bytes.fromhex(body))
            m.cpu.hook_add(UC_HOOK_CODE, hook, begin=address, end=address)

        def node(i, op, var, inputs, yes=0, no=0, result=-1):
            """53CBE1 将没有 [true] 的直接子树装到 +14，542D34 在返回常量前优先追踪子树。"""
            p = root + i * 0x80
            m.write(p, 0xd2f5bc, ai, result, -1, root + 0x80 * no if no else 0,
                    root + 0x80 * yes if yes else 0, op, var)
            m.cpu.mem_write(p + 0x38, struct.pack('<' + 'f' * len(inputs), *inputs))
            m.write(p + 0x44, -1)

        node(0, 4, 17, [1], yes=1)
        node(1, 10, 2, [80], yes=2)
        node(2, 6, 0, [0, 100], yes=3)
        node(3, 11, 7, [10], yes=4, no=5)
        node(4, 19, 0, [0], result=0)
        node(5, 6, 0, [0, 100], yes=6)
        node(6, 11, 7, [20])
        node(7, 19, 0, [8], result=8)
        # 该处原脚本省略 [true]。执行直接子树登记，跳过已按上面输入构造完毕的子节点读取。
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
        m.cpu.reg_write(UC_X86_REG_EBX, root + 6 * 0x80)
        m.cpu.reg_write(UC_X86_REG_EAX, root + 7 * 0x80)
        m.cpu.emu_start(0x53cc05, 0x541fcd, count=20)
        self.assertEqual(m.read(root + 6 * 0x80 + 0x14), root + 7 * 0x80)
        for hit, hp, first, second, cooling, expected in (
            (0, 40, 11, 20, -1, -1), (1, 81, 11, 20, -1, -1),
            (1, 80, 10, 20, -1, 0), (1, 80, 10, 20, 0, -1),
            (1, 80, 11, 20, -1, 8), (1, 60, 11, 21, -1, -1),
            (1, 40, 111, 120, 0, 8), (1, 39, 11, 20, 8, -1),
        ):
            for var, number, cap in [(17, 1 if hit else -1, 0), (2, hp, 100)]:
                m.cpu.mem_write(variables + 0x100 + 4 * var, struct.pack('<f', number))
                m.cpu.mem_write(variables + 0x200 + 4 * var, struct.pack('<f', cap))
            for slot in (0, 8):
                m.write(slots + 96 * slot, int(cooling != slot))
            draws = [first, second]
            self.assertEqual(m.call(0x542d10, root), expected & 0xffffffff,
                             (hit, hp, first, second, cooling))
            self.assertEqual(len(draws), 2 if not hit or hp > 80 else int(first <= 10))

    def test_cooltime_order(self):
        """执行 7ADA0F…7ADB13 和原计时分支，读取 7AC930 入口见到的上一帧抓挠开关。"""
        m = PassiveActionMachine()
        m.write(m.obj, 0xdf48a4)
        self.assertEqual(m.read(0xdf48a4 + 0x6ec), 0x7ac930)
        case = m.cpu.mem_read(0x50eac4 + 8, 1)[0]
        self.assertEqual(m.read(0x50eaa8 + case * 4), 0x50e58f)
        active, durations, timers = 0x2060000, 0x2061000, 0x2062000
        m.write(m.obj + 0x2610, m.slots, m.slots + 27 * 96)
        m.write(m.obj + 0x2bc8, durations)
        m.write(m.obj + 0x2c3c, timers, timers + 27 * 48)
        m.write(m.obj + 0x2c58, active)
        m.write(durations + 4 * 4, 5000)
        m.write(m.slots + 4 * 96 + 4, 4)
        m.stub(m.read(0xdf48a4 + 0x38), 0, result=1)
        m.stub(0xbc3c70, 0)
        m.stub(0xbc3bf0, 2)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex('8b01 c3'))
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.cpu.reg_write(UC_X86_REG_EDI, 4)
        m.run(0x50e5bf, 0x50e9a0)
        self.assertEqual(m.read(active), 1 << 4)
        observed = []

        def think(cpu, address, size, data):
            """在 AI 入口记录两份槽值，隔离无关的移动和目标更新。"""
            manager = m.read(0x1298bc8)
            values = []
            for offset in (0x44, 0x48):
                entry = m.read(manager + offset) + 4 * 4
                values.append(m.read(entry) ^ entry ^ m.read(0x1298bcc))
            self.assertEqual(*values)
            observed.append(values[0])

        m.cpu.mem_write(0x7ac930, b'\xc3')
        m.cpu.hook_add(UC_HOOK_CODE, think, begin=0x7ac930, end=0x7ac930)
        m.skip(0x50d200, 0x50d818)
        m.cpu.mem_write(0x50d911, b'\xc3')
        for elapsed in (5000, 5001, 5020):
            m.write(timers + 4 * 48, elapsed)
            m.run(0x7ada0f, 0x7adb13)
        self.assertEqual(observed, [0, 0, 1])
        self.assertEqual(m.read(active), 0)
        # 当恢复后仍处在同槽的状态 8，50E5BF 启动新周期。计时期间再次进入该分支不得重新计时。
        m.log.clear()
        for _ in range(2):
            m.cpu.reg_write(UC_X86_REG_EDI, 4)
            m.run(0x50e5bf, 0x50e9a0)
            self.assertEqual(m.read(active), 1 << 4)
        self.assertEqual([obj for pc, obj, _ in m.log if pc == 0xbc3bf0], [timers + 4 * 48])

    def test_runtime(self):
        """由原房间的攻击树、事件入口和 05h 回放核对边界。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
                        '--', 'charnak_scasa_ai_', '--test-threads=1'], cwd=ROOT, check=True)
