"""隔离执行 Citris-60 的宠物按键、决斗场蓄力、台词门和控制权，并核对波比的频道通知。"""
import re
import struct
import time
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
import test_creature
import test_pvp
from reference_physics_exe import OriginalPhysics, ROOT
from reference_pvf import Archive
from test_pvf import decode


class CreatureMachine(OriginalPhysics):
    """复用原版 PE 映射和版本校验。用桩提供主人、按键、模式和台词表查询。"""

    def __init__(self):
        """保留虚表 +37C、+388、534180 和决斗场分支的原指令。"""
        super().__init__()
        self.module = self.vector + 0x300
        self.pad = self.vector + 0x400
        self.write_i(0x108BDD8, self.module)
        self.write_i(self.owner, self.owner_table)
        self.write_i(self.owner + 0x2C58, self.obj)
        self.write_i(self.obj, self.table)
        self.write_i(self.pad, self.pad + 4)
        self.write_i(self.table + 0x37C, 0x8952E0)
        for i, (slot, value, pop) in enumerate([
                (self.table + 0x23C, 0, 0), (self.table + 0x68, 1, 0),
                (self.table + 0x198, self.owner, 0), (self.owner_table + 0x75C, self.pad, 0),
                (self.pad + 4 + 0x48, 1, 8), (self.owner_table + 0x690, 0, 0),
                (self.table + 0x3BC, 0, 8)]):
            code = self.code + 0x800 + i * 16
            self.cpu.mem_write(code, b'\xb8' + struct.pack('<IBH', value, 0xC2, pop))
            self.write_i(slot, code)
        self.cpu.mem_write(0x402180, bytes.fromhex('8b 01 c3'))
        self.cpu.mem_write(0x4A8E70, bytes.fromhex('b8 01 00 00 00 c3'))
        self.cpu.mem_write(0x8A7BF0, bytes.fromhex('31 c0 c3'))
        self.cpu.mem_write(0x8A9860, bytes.fromhex('31 c0 c3'))
        self.cpu.mem_write(0x9577F0, b'\xc3')
        self.events = []
        self.cpu.hook_add(UC_HOOK_CODE, self.trace, begin=0x8A9860, end=0x8A9860)

    def trace(self, cpu, _address, _size, _data):
        """只记录输入脚本表的实际触发事件，台词查找返回空串。"""
        self.events.append(self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 16))

    def run(self, begin, stop, *, esi=None, edi=0, ebx=0):
        """单步区间使用独立调用帧，保留场景和宠物的对象数据。"""
        sp = 0x200E000
        self.write_i(sp, self.stop)
        for reg, value in ((UC_X86_REG_ESP, sp), (UC_X86_REG_ESI, esi or self.obj),
                           (UC_X86_REG_EDI, edi), (UC_X86_REG_EBX, ebx),
                           (UC_X86_REG_ECX, self.obj)):
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(begin, stop, count=1000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == stop

    def press(self, mode, state, action):
        """推进原蓄力判断，再按真实角色分派；内存 518 置位让非决斗场进入不可用状态。"""
        self.events.clear()
        self.write_i(self.module + 0x18, mode)
        self.write_i(self.table + 0x388, action)
        self.write_i(self.obj + 0x518, 1)
        self.write_i(self.obj + 0x628, state)
        self.run(0x534180, self.stop)
        self.run(0x4EE658, 0x4EE70C, esi=self.owner)
        return self.read_i(self.obj + 0x628), self.events.copy()


class NativeCreaturePvp(unittest.TestCase):
    """核对模式 4 的真实按键路径，同时用已准备状态验证二次拦截。"""

    def test_button(self):
        """冷启动及重置后 3、2 均不进发动。直接给定 0、1 时只查 WRD 事件 28。"""
        vm = CreatureMachine()
        for address, state in [(0x533E72, 3), (0x532FB2, 2)]:
            vm.run(address, address + 10)
            self.assertEqual(vm.read_i(vm.obj + 0x628), state)
        for action in (0x534470, 0x88F5A0, 0x893490, 0x7B3AE0):
            for state in (3, 2, 1, 0):
                expected = [28] if state in (0, 1) and action != 0x7B3AE0 else []
                self.assertEqual(vm.press(4, state, action), (state, expected))
            self.assertEqual(vm.press(3, 2, action), (3, []))
        vm.write_i(vm.module + 0x18, 4)
        vm.run(0x53377A, 0x53377F)
        self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EBX), 4)
        vm.run(0x5337EE, 0x533981, ebx=4)
        vm.write_i(vm.module + 0x18, 3)
        vm.run(0x5337EE, 0x533804, ebx=4)

    def test_vtables_and_words(self):
        """按构造登记核对派生入口和实际关联的 WRD。未登记文件不算作可达技能。"""
        vm = CreatureMachine()
        tables = [a for a in range(0xE821E4, 0xE89850, 4) if vm.read_i(a + 0x360) == 0x532270]
        self.assertEqual(len(tables), 29)
        self.assertEqual({vm.read_i(t + 0x37C) for t in tables}, {0x8952E0})
        self.assertEqual({vm.read_i(t + 0x388) for t in tables}, {0x534470, 0x88F5A0, 0x893490, 0x7B3AE0})
        for table in tables:
            self.assertEqual(vm.read_i(table + 0x3B0), 0x5F0CD0 if table == 0xE871D4 else 0x5336E0)
        for op in (126, 131):
            self.assertEqual(vm.read_i(0x438438 + 4 * op), 0x4272F2)
        for va in (0x887E98, 0x888008):
            self.assertEqual(vm.cpu.mem_read(va, 2), b'\x6a\x7c')
        pvf = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        root = 'creature/script/'
        scripts = re.findall(r'(\d+)\s*`([^`]+)`', decode(pvf.read(root+'creature.lst'))[1])
        self.assertEqual(len(scripts), 36)
        for species, path in scripts:
            script = decode(pvf.read(root+path))[1]
            self.assertIn('[press creature button]', script)
            self.assertEqual('[pvp]' in script, species != '13')

    def test_counter_control(self):
        """6 和 12 的状态申请第四参为零。对方玩家不由本机控制时 +428 必须早退。"""
        vm = CreatureMachine()
        for va, op in [(0x893DAB, b'\x6a\x00'), (0x885FCC, b'\x53')]:
            self.assertEqual(vm.cpu.mem_read(va, len(op)), op)
        vm.cpu.mem_write(0x4A8E70, bytes.fromhex('31 c0 c3'))
        vm.run(0x4BF9E0, 0x4BFD45)

    def test_bobo_ticks(self):
        """分别执行城镇和战斗对象的计时原指令。终点取实际发言、清空正文或直接返回。"""
        vm = CreatureMachine()
        clock, current, duration = vm.code + 0x900, vm.vector + 0x600, vm.vector + 0x604
        vm.write_i(0xD015F8, clock)
        vm.cpu.mem_write(clock, b'\xa1' + struct.pack('<I', current) + b'\xc3')
        vm.cpu.mem_write(0x531AD0, b'\xb8' + struct.pack('<I', vm.obj + 0x1D0) + b'\xc3')
        start = 10000
        for begin, address, last, send in [
            (0x888120, 0x10DD978, 0x2EC, 0x887F40),
            (0x8880B0, 0x10DD980, 0x7D8, 0x887DE0),
        ]:
            for limit in (60000, 120000):
                vm.write_i(address, start)
                vm.write_i(duration, limit)
                vm.write_i(vm.obj + last, start - 5000)
                vm.write_i(vm.obj + last + 4, duration)
                vm.write_i(vm.obj + last + 24, 5000)
                for elapsed, end in [(0, vm.stop), (1, send), (5001, vm.stop),
                                     (5002, send), (limit, send), (limit + 1, 0xB313C0)]:
                    vm.write_i(current, start + elapsed)
                    vm.run(begin, end)
                    if end == send:
                        self.assertEqual(vm.read_i(vm.obj + last), start + elapsed)


class BoboChat(unittest.TestCase):
    """以正式频道和独占角色验证 124 命令与 126 通知。"""

    setUp, tearDown = test_creature.CreatureSession.setUp, test_creature.CreatureSession.tearDown
    start, stop = test_creature.CreatureSession.start, test_creature.CreatureSession.stop
    peer, seed = test_creature.CreatureSession.peer, test_creature.CreatureSession.seed
    setup_items = test_creature.CreatureSession.setup_items
    recv = test_creature.CreatureSession.recv
    players = test_pvp.Pvp.players
    select = test_pvp.Pvp.select

    def test_room(self):
        """四端同频道核对房间、同队、观察和旁房过滤，同时排除重复的普通聊天通知。"""
        peers = a, b, c, d = self.players(4, items=[(3, 19, 63023, 0, 0)])
        for host in (a, d):
            self.assertEqual(test_pvp.request(host, 53, bytes([1, 0, 0, 0, 0])), b'\1')
        for guest in (b, c):
            self.assertEqual(test_pvp.request(guest, 54, bytes([1, 0, 0]))[0], 1)

        def say(kind, text, targets, ordinary=False):
            """用 208 的应答确认之前的消息都已到达。"""
            time.sleep(.13)
            data = text.encode('gbk')
            raw = struct.pack('<I', len(data)) + data
            a.send(17 if ordinary else 124, struct.pack(
                '<BHI', kind, a.actor if ordinary else 0, 0 if ordinary else a.actor) + raw)
            for peer in peers:
                peer.send(208)
                got = []
                while True:
                    typ, op, body = peer.receive()
                    if (typ, op) == (1, 208):
                        break
                    if typ == 0 and op in (12, 126, 131):
                        got.append((op, body))
                expected = (12 if ordinary else 126, struct.pack('<BH', kind, a.actor) + raw)
                self.assertEqual(got, [expected] if peer in targets else [], (text, peer.actor))

        say(5, '波比喊话', [a, b, c])
        say(11, '红队', [a, c])
        self.assertEqual(test_pvp.request(c, 55, bytes([2, 3])), b'\1')
        say(11, '旁观席不能收到队内喊话', [a])
        say(5, '旁观席能收到房间喊话', [a, b, c])
        say(3, '房间内不能发到城镇', [])
        say(5, '人物正常发言', [a, b, c], ordinary=True)

    def test_message(self):
        """先检查未穿戴、错误主人、超长和词表，再要求本人只收到合法通知。"""
        self.setup_items([(0, 63023, 1)])
        peer = self.p

        def send(text, actor=peer.actor):
            """独立拼装原 887E98 的聊天频道、零 WORD、主人 DWORD 和长度正文。"""
            data = text.encode('gbk')
            peer.send(124, struct.pack('<BHII', 3, 0, actor, len(data)) + data)
            return struct.pack('<BHI', 3, peer.actor, len(data)) + data

        send('未穿戴')
        peer.send(19, struct.pack('<BHIIBHII', 7, 0, 63023, 1, 3, 19, 0, self.check))
        self.assertEqual(peer.receive(), (1, 19, struct.pack('<BBHIBH', 1, 7, 0, 1, 3, 19)))
        for op in (14, 2, 2, 21):
            self.recv(op)
        send('错误主人', peer.actor + 1)
        send('超' * 71)
        send('Ase xZ')
        expected = send('你好伙伴')
        self.assertEqual(self.recv(126), expected)


if __name__ == '__main__':
    unittest.main()
