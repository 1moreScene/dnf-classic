"""用同版 PE32 的 HP 请求、实际赋值和生命源泉附加贯通控制席与观察席。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                               UC_X86_REG_ESP)

from reference_hp_request_exe import OriginalHpRequest


class Actor(OriginalHpRequest):
    """沿用 HP 原指令夹具。挂入 DE53EC 的实际有效位、+34 和原附加容器遍历。"""

    def reset(self):
        """基础角色保留真正 4BE060、4C3A30 及 4C5E30，装备与发送器是外部接口。"""
        super().reset()
        manager = self.actor + 0x5000
        entries = manager + 0x40
        self.gift = manager + 0x100
        self.write_i(self.actor + 0x1B90, manager)
        self.write_i(manager + 4, entries)
        self.write_i(manager + 8, entries + 4)
        self.write_i(entries, self.gift)
        self.write_i(self.gift, 0xDE53EC)
        self.write_i(self.gift + 4, self.actor)
        self.write_i(self.gift + 0x50, 1)

    def run_requests(self, controlled, *values):
        """提供当前场景、时钟和 HP，记录原 0Ch 字段及 +410 后的真实生命。"""
        return self.request(dict(
            environment=dict(controlling=controlled, overkill_eligible=False, now_ms=121,
                             maximum=[1000]),
            state=dict(value=2, dead=False, synchronization_started_ms=-1),
            operations=[dict(value=value, immediate=False) for value in values]))

    def receive(self, value):
        """身份检查后，从原 943C52 执行到 +410 返回，直接查看生命和附加阶段。"""
        frame = 0x200F000
        self.write_i(frame + 0x10, value)
        for reg, val in [(UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBX, 0),
                         (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 0x100)]:
            self.cpu.reg_write(reg, val)
        self.cpu.emu_start(0x943C52, 0x943C63, count=100000)
        self.assert_end(0x943C63)
        return (self.call(0x402180, [], receiver=self.actor + 0x1AE4),
                self.read_i(self.gift + 0xA8))

    def assert_end(self, address):
        """达到指定返回点，避免耗尽指令额度后误认成功。"""
        assert self.cpu.reg_read(UC_X86_REG_EIP) == address


class FountainHp(unittest.TestCase):
    """普通伤害、延时负变化和无关治疗以同一角色赋值入口对照。"""

    def test_life_on_assignment(self):
        """0Ch 发送的是原请求。+34 在发送后才将其改为一点，接收端走同一写入器。"""
        for requested in [0, -3]:
            with self.subTest(requested=requested):
                m = Actor()
                trace = m.run_requests(True, 1, requested, 200)
                self.assertEqual([x['state']['value'] for x in trace], [1, 1, 1])
                self.assertFalse(any(x['state']['dead'] for x in trace))
                sent = [c for x in trace for c in x['calls'] if c[0] == 'synchronize']
                self.assertEqual(sent, [['synchronize', 37, 501, requested, 1 - requested]])
                self.assertEqual(m.read_i(m.gift + 0xA8), 1)
                m.run_requests(False, requested)
                self.assertEqual(m.receive(1), (1, 0))
                self.assertEqual(m.receive(200), (200, 0))
                self.assertEqual(m.receive(requested), (1, 1))
                self.assertEqual(m.receive(requested), (1, 1))
                self.assertEqual(m.receive(200), (1, 1))
                self.assertFalse(any(c[0] == 'synchronize' for c in m.calls))

    def test_burn_progress(self):
        """5AEC60 逐次交付，控制席 0Ch 发送非正值。观察席只走接收入口也能触发同一附加。"""
        from reference_game_windows_exe import OriginalGameWindows
        m, observer = Actor(), Actor()
        m.run_requests(True, 2)
        observer.run_requests(False, 2)
        m.calls.clear()
        observer.calls.clear()
        original = OriginalGameWindows()
        m.cpu.mem_write(0x438B60, bytes(original.cpu.mem_read(0x438B60, 0x160)))
        obj, table = 0x20A0000, 0x20A1000
        m.write_i(obj, table)
        m.write_i(obj + 4, m.actor)
        m.write_i(obj + 0x38, m.actor)
        m.cpu.mem_write(0x578EA0, b'\xc3')
        m.write_i(m.actor_table + 0x360, 0x4BC950)
        m.write_i(m.actor_table + 0x40C, 0x4BE060)
        m.write_i(table + 0x64, m.code + 0x9800)
        m.cpu.mem_write(m.code + 0x9800, bytes.fromhex('c20400'))
        for field, value in [(0x70, struct.unpack('<I', struct.pack('<f', -56.))[0]),
                             (0x78, 1000), (0x84, 0)]:
            m.protect(obj + field, value)
        for now in [0, 20, 40, 1000]:
            m.calls.clear()
            m.write_i(0x20C7020, now)
            m.call(0x5AEC60, [], receiver=obj)
            hp = m.call(0x402180, [], receiver=m.actor + 0x1AE4)
            sent = [c for c in m.calls if c[0] == 'synchronize']
            if now < 40:
                self.assertEqual((hp, sent, m.read_i(m.gift + 0xA8)),
                                 (2 if now == 0 else 1, [], 0))
                continue
            self.assertEqual((hp, m.read_i(m.gift + 0xA8)), (1, 1))
            self.assertEqual(len(sent), 1)
            requested, decrease = sent[0][-2:]
            self.assertLessEqual(requested, 0)
            self.assertEqual(decrease, 1 - requested)
            self.assertEqual(observer.receive(requested), (1, 1))
        self.assertFalse(any(c[0] == 'synchronize' for c in observer.calls))

    def test_hit_branch(self):
        """4C1CB4 的两种持续变化挂接后直接到 +404，绕过 4C1E0E 的 14h 发送点。"""
        for kind, constructor, args in [(2, 0x472690, 4), (4, 0x472880, 3)]:
            with self.subTest(kind=kind):
                m = Actor()
                m.run_requests(True, 2)
                frame = 0x200F000
                attack = m.actor + 0x5500
                change = attack + 0x400
                vtable = change + 0x120
                attach = m.code + 0x7A00
                m.write_i(change, vtable)
                m.write_i(vtable + 0x50, attach)
                m.cpu.mem_write(attach, bytes.fromhex('c21c00'))
                m.cpu.mem_write(0x401E80, b'\xb8' + struct.pack('<I', change) + b'\xc3')
                m.cpu.mem_write(constructor, b'\x8b\xc1\xc2' + struct.pack('<H', args * 4))
                m.write_i(attack, vtable)
                m.write_i(vtable + 0x1A8, attach + 0x20)
                m.cpu.mem_write(attach + 0x20, bytes.fromhex('8bc1c3'))
                m.write_i(attack + 0x178, kind)
                m.write_i(frame - 0x14, 56)
                for reg, val in [(UC_X86_REG_EAX, attack), (UC_X86_REG_EDI, attack),
                                 (UC_X86_REG_ESI, m.actor), (UC_X86_REG_EBP, frame),
                                 (UC_X86_REG_ESP, frame - 0x100)]:
                    m.cpu.reg_write(reg, val)
                calls = []

                def record(cpu, addr, size, data):
                    """外部构造和附加回调只读栈。保留原分支、伤害取负和时长实参。"""
                    sp = cpu.reg_read(UC_X86_REG_ESP)
                    calls.append((addr, [m.read_i(sp + 4), m.read_i(sp + 8)]))

                for address in [constructor, attach, 0x4C1E0E]:
                    m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
                m.cpu.emu_start(0x4C1CB4, 0x4C1E16, count=2000)
                m.assert_end(0x4C1E16)
                amount = struct.unpack('<i', struct.pack('<f', -56.))[0] if kind == 2 else -56
                self.assertEqual(calls, [(constructor, [amount, 1000]), (attach, [m.actor, attack])])


if __name__ == '__main__':
    unittest.main()
