"""隔离运行本地 Citris-60 中 8540 的行为、消息和状态申请，保留原接收门和写包代码。"""
from pathlib import Path
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine
from test_monster_slot_evidence import Archive, registry, relative


# 双字标识、控制席和物件编号是回放输入。发送和接收始终使用同一组值。
SOURCE = (0xF001, 7)
BOSS = (0x211, 10000)
CONTROLLER = 11


class AttackCommand(PassiveActionMachine):
    """保留 8540 的虚表和 CNAIMonster 的状态、控制者、请求和消息入口。"""

    def __init__(self, *, local=True, state=0, controller=CONTROLLER):
        """把 OBJ 的 +528 指向本次发射它的首领。隔离场景查找、类型检查、状态取值和网络接口。"""
        super().__init__()
        boss = self.boss = self.obj + 0x22000
        table, player, player_table = self.obj + 0x28000, self.obj + 0x2A000, self.obj + 0x2A100
        self.cpu.mem_write(table, bytes(self.cpu.mem_read(0xDF48A4, 0x780)))
        self.write(self.obj + 0x158, 1)
        self.write(self.obj + 0x528, boss)
        self.write(boss, table)
        self.write(boss + 0x480, 1, -1)
        self.write(boss + 0x4C8, player)
        self.write(player, player_table)
        self.write(0x10DC134, player if local else player + 0x800)
        for offset, value in [(0x40, BOSS[0]), (0x44, BOSS[1])]:
            self.write(table + offset, self.stop + 0x500 + offset)
            self.stub(self.stop + 0x500 + offset, 0, result=value)
        self.write(table + 0x2C, self.stop + 0x52C)
        self.stub(self.stop + 0x52C, 1, 1, result={0x11: 1, 0x211: 1, 0x81: 0})
        self.write(player_table + 0x44, self.stop + 0x844)
        self.stub(self.stop + 0x844, 0, result=controller)
        self.stub(0xC5BA03, 0, 5, result=boss)
        self.stub(0x51CC50, 2, 2, result={BOSS[0]: boss, SOURCE[0]: self.obj})
        self.stub(0x402180, 0, result=state)
        # 基类已连接网络的包头、字节和双字节入口，补齐 +2C 的四字节写入。
        self.net = self.read(0x108C6E8)
        self.write(self.read(self.net) + 0x2C, self.stop + 0x12C)
        self.stub(self.stop + 0x12C, 1, 1, result=1)
        self.cpu.mem_map(0x2100000, 0x30000)
        self.write(self.net + 0x10A060, player)
        self.write(player + 0x90, player)
        # ACT 行为 0 只有一条 SEND MESSAGE，整数项依次为消息种类和原攻击槽。
        trigger, behavior, command, args = (self.obj + i for i in (0x10000, 0x11000, 0x12000, 0x13000))
        self.write(self.action + 0x90, trigger, trigger + 0x1C)
        self.write(trigger + 0x18, 1)
        self.write(self.action + 0xA0, behavior, behavior + 0x1C)
        self.write(behavior + 4, command, command + 0x34)
        self.write(command, 0x14)
        self.write(command + 0x28, args, args + 8)
        self.write(args, 1, 1)
        self.log.clear()
        self.trace = []
        self.requests = []
        for pc in (0xAEDB44, 0x7AC586, 0x7AC5BB, 0x7AC5C5):
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=pc, end=pc)

    def observe(self, cpu, pc, size, data):
        """只记录实际经过的分支和 +2A0 调用前的五个实参。"""
        self.trace.append(pc)
        if pc == 0x7AC5BB:
            sp = cpu.reg_read(UC_X86_REG_ESP)
            state, vector, priority, force, extra = struct.unpack('<5I', cpu.mem_read(sp, 20))
            begin, end = self.read(vector + 4), self.read(vector + 8)
            values = [self.read(p) for p in range(begin, end, 4)]
            self.requests.append((state, values, priority, force, extra))

    def packets(self):
        """按实际写入口的字段宽度和提交顺序读取网络输出，末项为提交用的来源指针。"""
        result = []
        widths = {0x120: '<B', 0x124: '<H', 0x12C: '<I'}
        for pc, _, args in self.log:
            offset = pc - self.stop
            if offset == 0x108:
                opcode, kind = args
                body = bytearray()
            elif offset in widths:
                body.extend(struct.pack(widths[offset], args[0]))
            elif offset == 0x144:
                result.append((kind, opcode, bytes(body), args[2]))
        return result

    def issue(self):
        """从已选中 61109 的 CHECKUP OBJECT 0 起，执行 AFDB50 至两次提交并返回。"""
        targets, instruction = self.obj + 0x14000, self.obj + 0x16000
        self.write(targets + 4, targets + 0x20, targets + 0x24)
        self.write(targets + 0x20, self.boss)
        self.write(instruction + 0x28, instruction + 0x40, instruction + 0x4C)
        self.write(instruction + 0x40, 6, 0, 0)
        self.call(0xAFDB50, self.action, 0, instruction, targets, 0)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.packets()

    def replay(self, packet):
        """按原分派位置交给 33h 或 34h，保留目标查找实参、控制者比较及状态请求。"""
        _, opcode, body, _ = packet
        cursor = 0

        def read_field(cpu, pc, size, data):
            """+54 与 +5C 依次取两字节和四字节，保留原读包长度。"""
            nonlocal cursor
            width = 2 if pc == self.stop + 0xB54 else 4
            dest = self.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            assert cursor + width <= len(body)
            cpu.mem_write(dest, body[cursor:cursor + width])
            cursor += width

        for offset in (0x54, 0x5C):
            entry = self.stop + 0xB00 + offset
            self.write(self.read(self.net) + offset, entry)
            self.cpu.hook_add(UC_HOOK_CODE, read_field, begin=entry, end=entry)
            self.stub(entry, 1, 1, result=1)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESI, self.net)
        self.run(*{0x33: (0x946928, 0x946A71), 0x34: (0x943177, 0x943202)}[opcode])
        lookups = [tuple(args) for pc, _, args in self.log if pc == 0x51CC50]
        assert lookups == ([BOSS, SOURCE] if opcode == 0x33 else [BOSS])
        return self.packets(), cursor


class GblAttackCommand(unittest.TestCase):
    """从原 OBJ、ACT 和机器码分别核对命中行为、消息与受体门槛。"""

    def test_declaration(self):
        """实读 8540 的动作，区分受体攻击命令与自身销毁。"""
        pvf = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf')
        obj = registry(pvf, 'passiveobject')[8540]
        path = relative(obj, re.search(r'\[basic action\]\s+`([^`]+)`', pvf.read(obj).decode('cp949'))[1])
        self.assertEqual(path, 'passiveobject/actionobject/monster/action/darkattack2.act')
        act = ' '.join(pvf.read(path).decode('cp949').split())
        self.assertIn('[ON ATTACKSUCCESS] [WHICH] [MONSTER] [CHECKUP] [IS INDEX] 61109 [/IS INDEX] '
                      '[/CHECKUP] [DO BEHAVIOR] [CHECKUP OBJECT] 0 [DO BEHAVIOR] [ME] 1 [/TRIGGER] '
                      '[BEHAVIOR] [SEND MESSAGE] [ATTACK_COMMAND] 1 [/BEHAVIOR] '
                      '[BEHAVIOR] [DESTROY] [/BEHAVIOR]', act)
        self.assertEqual(PassiveActionMachine().factory(8540), 0x610BEA)

    def test_source_controller(self):
        """只有来源控制席发 33h 后再发 34h，旁观席回放 33h 不再提交消息。"""
        actor = AttackCommand()
        packets = actor.issue()
        self.assertEqual(packets, [
            (1, 0x33, struct.pack('<9H', *SOURCE, 0, 0, 0, 0, 1, *BOSS), 0),
            (2, 0x34, struct.pack('<4HI', *BOSS, CONTROLLER, 1, 1), actor.obj),
        ])
        self.assertEqual(AttackCommand(local=False).issue(), [])
        remote = AttackCommand(local=False)
        self.assertEqual(remote.replay(packets[0]), ([], 18))
        self.assertEqual(remote.trace, [0xAEDB44])

    def test_distinct_controllers(self):
        """分别布置来源与受体控制者，区分谁提交消息和消息中填写谁的对象号。"""
        actor = AttackCommand()
        parent, other = actor.obj + 0x31000, actor.obj + 0x36000
        actor.write(actor.obj + 0x528, parent)
        actor.write(parent, actor.read(actor.boss))
        actor.write(parent + 0x4C8, actor.read(actor.boss + 0x4C8))
        actor.write(actor.boss + 0x4C8, other)
        actor.write(other, other + 0x100)
        actor.write(other + 0x144, actor.stop + 0x944)
        actor.stub(actor.stop + 0x944, 0, result=22)
        self.assertEqual(actor.issue()[1], (2, 0x34, struct.pack('<4HI', *BOSS, 22, 1, 1), actor.obj))
        actor.log.clear()
        actor.write(0x10DC134, other)
        self.assertEqual(actor.issue(), [])

    def test_receiver(self):
        """执行目标 +1BC 至 7AC586、+2A0 和 +2A4。05h 的末个字节为攻击槽，长度为一。"""
        command = AttackCommand().issue()[1]
        target = AttackCommand()
        self.assertEqual(target.replay(command),
                         ([(2, 5, struct.pack('<HHBHB', *BOSS, 8, 1, 1), target.boss)], 12))
        self.assertEqual(target.trace, [0x7AC586, 0x7AC5BB, 0x7AC5C5])
        self.assertEqual(target.requests, [(8, [1], 0, 0, 0)])
        self.assertEqual(target.read(target.boss + 0x484), 8)
        for state in (1, 3, 8):
            with self.subTest(state=state):
                target = AttackCommand(state=state)
                self.assertEqual(target.replay(command), ([], 12))
                self.assertEqual(target.trace, [0x7AC586])
                self.assertEqual(target.read(target.boss + 0x484), 0xFFFFFFFF)
        self.assertEqual(AttackCommand(local=False).replay(command), ([], 12))
        # 4F90D0 比较包内控制者号后立即返回，后面的消息号和攻击槽均未读取。
        self.assertEqual(AttackCommand(controller=22).replay(command), ([], 6))


if __name__ == '__main__':
    unittest.main()
