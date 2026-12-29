"""隔离执行同版 DNF.exe 的本机消息链和收件循环，核对 EMP 追加 13h 的派发顺序。"""
from collections import deque
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows
from reference_vapor_objects_exe import schedule_order


LOCAL = 0xBDF08F
SINGLE = 0xBDF175
GROUP = 0xBDF279


def marker(tag):
    """只给应用边界传 13h 和一个可区分的样本字母，不伪造完整命中资料。"""
    return b'\x13' + tag.encode('ascii')


class Dispatch:
    """沿用原机的 BDF380、BDF010 和链表，使用私有设备、应用回调及可控的外部输入。"""

    def __init__(self, follow, single='', groups=()):
        """构造本机席零、远端席一，聚合包由原 BDF240 循环逐段读取。"""
        m = self.exe = OriginalGameWindows()
        device, head, receiver, table, self.payload = (
            m.manager + n for n in (0x1000, 0x2000, 0x3000, 0x4000, 0x5000)
        )
        m.write(m.manager + 0x20, device, receiver, 0)
        m.write(device + 0x830, 0)
        m.cpu.mem_write(device + 0x848, b'\x01')
        m.write(m.manager + 0x34, head, 0)
        m.write(head, head, head)
        self.follow = follow
        self.pending = deque()
        self.events = []
        self.inputs = {
            0xBE19A0: deque(map(marker, single)),
            0xBE1A90: deque(
                b''.join(struct.pack('<H', len(part)) + part for part in map(marker, tags))
                for tags in groups
            ),
        }

        # 设备轮询和系统时钟为外部边界，仅改变本次 Unicorn 的私有映像。
        for address in (0xBE24D0, 0xBE2780):
            m.cpu.mem_write(address, b'\xc3')
        for address in self.inputs:
            m.cpu.mem_write(address, bytes.fromhex('c21400'))
        clock = m.stop + 0x200
        m.cpu.mem_write(clock, bytes.fromhex('33c0c3'))
        for address in (0xD015F8, 0xD0128C):
            m.write(address, clock)
        self.callback = m.stop + 0x100
        self.resume = m.stop + 0x110
        m.write(receiver, table)
        m.write(table + 4, self.callback)
        for address in (self.callback, self.resume):
            m.cpu.mem_write(address, bytes.fromhex('c20c00'))
        for address in (0xC487D4, *self.inputs, self.callback, self.resume):
            m.cpu.hook_add(UC_HOOK_CODE, self.boundary, begin=address, end=address)

    def boundary(self, cpu, address, size, user):
        """给设备提供样本，在应用回调里再调用原发送函数，保留当前收件调用栈。"""
        m = self.exe
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xC487D4:
            # OriginalGameWindows 的分配器已留 0x100，网络消息缓冲还需余下的空间。
            m.cursor += max(0, m.read(sp + 4) - 0x100)
            return
        if address in self.inputs:
            packets = self.inputs[address]
            body = packets.popleft() if packets else b''
            if body:
                cpu.mem_write(m.read(sp + 4), body)
                cpu.mem_write(m.read(sp + 16), b'\x01')
            cpu.reg_write(UC_X86_REG_EAX, len(body))
            return
        if address == self.callback:
            body = bytes(cpu.mem_read(m.read(sp + 8), m.read(sp + 12)))
            self.events.append((m.read(sp), body))
            self.pending.extend(self.follow.get(body, ()))
        if self.pending:
            # 以 thiscall 进入 BDF380，返回后仍在同一次应用回调内，继续提交剩余样本。
            body = marker(self.pending.popleft())
            cpu.mem_write(self.payload, body)
            m.write(sp - 24, self.resume, self.payload, len(body), 0, 1, 3)
            cpu.reg_write(UC_X86_REG_ESP, sp - 24)
            cpu.reg_write(UC_X86_REG_ECX, m.manager)
            cpu.reg_write(UC_X86_REG_EIP, 0xBDF380)

    def send(self, tags):
        """顺序发送本机消息，反复使用同一缓冲，验证原函数将正文独立复制入链。"""
        m = self.exe
        for tag in tags:
            body = marker(tag)
            m.cpu.mem_write(self.payload, body)
            m.call(0xBDF380, m.manager, self.payload, len(body), 0, 1, 3)

    def pump(self):
        """执行一轮原收件函数，返回各回调的真实返回地址、正文及本机队列余量。"""
        m = self.exe
        self.events.clear()
        m.call(0xBDF010, m.manager)
        if m.cpu.reg_read(UC_X86_REG_EIP) != m.stop:
            raise AssertionError('BDF010 未返回到隔离入口')
        return tuple(self.events), m.read(m.manager + 0x38)


class EmpDispatch(unittest.TestCase):
    """区分本机链上追加、远端收件追加和跨轮保留。"""

    def test_original_entries(self):
        """核对同版战斗帧、附加回调、发包虚表、13h 分派和两个网络读取入口。"""
        schedule_order()
        m = OriginalGameWindows()
        self.assertEqual(m.read(0xDBF860), 0x5D3170)
        self.assertEqual(m.read(0xD1CB34 + 0x44), 0x93FD00)
        self.assertEqual(m.read(0x946AF4 + 0x13 * 4), 0x944433)
        for address, expected in (
            (0x9447B5, 0x946CF0), (0x50B15E, 0x4C1660), (0x4C1E0E, 0x4BBE00),
            (0x5D320B, 0x4A8E70), (0x5D3282, 0x4FAF50),
            (0x93FE06, 0xBDF380), (0x93FE51, 0xBDF380), (0x93FF47, 0xBDF380),
            (0xBDF14C, 0xBE19A0), (0xBDF19D, 0xBE19A0),
            (0xBDF1CD, 0xBE1A90), (0xBDF2A8, 0xBE1A90),
        ):
            self.assertEqual(bytes(m.cpu.mem_read(address, 5)),
                             b'\xe8' + struct.pack('<i', expected - address - 5))
        for address, code in ((0x946D37, 'ff5268'), (0x946D55, 'ff5224'),
                              (0x4BBE10, '6a026a14'),
                              (0x4FB217, '6a13'), (0x4FB37E, 'ff5244'),
                              (0xBDF08C, 'ff5204'), (0xBDF172, 'ff5204'),
                              (0xBDF276, 'ff5004')):
            self.assertEqual(bytes(m.cpu.mem_read(address, len(code) // 2)), bytes.fromhex(code))

    def test_local_tail(self):
        """原链尾回调追加的消息在本轮可见，发送函数自己不执行应用回调。"""
        q = Dispatch({marker('A'): 'C'})
        q.send('A')
        self.assertEqual(q.events, [])
        self.assertEqual(q.pump(), (((LOCAL, marker('A')), (LOCAL, marker('C'))), 0))
        self.assertEqual(q.pump(), ((), 0))

    def test_shared_local_limit(self):
        """多个回调共享初始链长加二的名额，超出的消息仍按先后次序保留。"""
        for follow in ({marker('A'): 'CDE'}, {marker('A'): 'C', marker('B'): 'DE'}):
            with self.subTest(follow=follow):
                q = Dispatch(follow)
                q.send('AB')
                self.assertEqual(q.pump(), (tuple((LOCAL, marker(t)) for t in 'ABCD'), 1))
                self.assertEqual(q.pump(), (((LOCAL, marker('E')),), 0))

    def test_remote_single(self):
        """网络单包回调产生的本机消息只能由下轮本机阶段取出。"""
        q = Dispatch({marker('A'): 'C'}, single='A')
        self.assertEqual(q.pump(), (((SINGLE, marker('A')),), 1))
        self.assertEqual(q.pump(), (((LOCAL, marker('C')),), 0))

    def test_remote_group(self):
        """同一个聚合包的第二段先于第一段回调产生的本机追加消息。"""
        q = Dispatch({marker('A'): 'C'}, groups=['AB'])
        self.assertEqual(q.pump(), (((GROUP, marker('A')), (GROUP, marker('B'))), 1))
        self.assertEqual(q.pump(), (((LOCAL, marker('C')),), 0))

    def test_local_then_network(self):
        """混合输入时先派发本机链，再处理单包和聚合，回流消息保留提交顺序。"""
        q = Dispatch({marker('A'): 'B', marker('C'): 'E', marker('D'): 'F'},
                     single='C', groups=['D'])
        q.send('A')
        self.assertEqual(q.pump(), (((LOCAL, marker('A')), (LOCAL, marker('B')),
                                     (SINGLE, marker('C')), (GROUP, marker('D'))), 2))
        self.assertEqual(q.pump(), (((LOCAL, marker('E')), (LOCAL, marker('F'))), 0))


if __name__ == '__main__':
    unittest.main()
