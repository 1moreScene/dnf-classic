"""仅在隔离 CPU 上执行本地 Citris-60 的生命源泉回调、同类比较和退出分派。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


class Fountain(unittest.TestCase):
    """保留原虚表和技能回调，外部对象、场景、时钟、内存及声音由回放提供。"""

    def test_landing_clock(self):
        """5DE950 首次观察倒地立即返回，下次才取 +530，保护到期和 H_Life 都是恢复前置。"""
        m = OriginalGameWindows()
        parent, holder, table, module, gift, changes = (m.manager + i * 0x1000 for i in range(6))
        m.write(parent, 0xDE53EC, holder)
        caster = m.manager + 0x6000
        m.write(parent + 0x38, caster)
        m.write(parent + 0x50, 1)
        m.write(parent + 0x78, module)
        m.write(parent + 0x84, 123)
        m.write(holder, table, 4, 2)
        m.write(gift, changes)
        m.write(changes + 0x50, m.stop + 0x500)
        # 只代替普通计时、范围扫描、外部构造、事件接收者与设备。+64 保留原撤销。
        for addr, code in [
                (0x578EA0, 'c3'), (0x578430, 'c3'), (0xBC3B90, '8b01c3'),
                (0xB48BA0, 'c20c00'), (0xB48B70, 'c21000'),
                (0x402180, '8b01c3'), (0x472690, '8bc1c21000'), (0x5AEB50, 'c20400'),
                (m.stop + 0x500, 'c21c00')]:
            m.cpu.mem_write(addr, bytes.fromhex(code))
        m.cpu.mem_write(0x401E80, b'\xb8'+struct.pack('<I', gift)+b'\xc3')
        for i, (slot, code) in enumerate([(0x23C, '8b4104c3'), (0x530, '8b4108c3'),
                                          (0x128, 'c20c00'), (0x118, 'c21000')],1):
            ptr = m.stop + i * 0x100
            m.write(table + slot, ptr)
            m.cpu.mem_write(ptr, bytes.fromhex(code))
        seen = []
        calls = {0xB48BA0: 3, 0xB48B70: 4, m.stop + 0x300: 3, m.stop + 0x500: 7}

        def record(cpu, addr, size, data):
            """记录原调用点的参数，不修改分支和阶段。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            seen.append((addr, [m.read(sp+4+4*i) for i in range(calls[addr])]))

        for addr in calls:
            m.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        entry = m.read(m.read(parent)+4)
        self.assertEqual(entry, 0x5DE950)
        hp = m.manager + 0x9000
        intercept = m.read(m.read(parent) + 0x34)
        self.assertEqual(intercept, 0x5DE020)
        for request, final, phase in [(200, 200, 0), (0, 1, 1), (500, 1, 1), (0, 1, 1)]:
            m.write(hp, request)
            m.call(intercept, parent, hp, 0)
            self.assertEqual((m.read(hp), m.read(parent + 0xA8)), (final, phase))
        m.call(entry, parent)
        self.assertEqual((m.read(parent+0xA8), seen), (2, []))
        # 外部切走时原回调只返回。状态重衔接在角色侧验证。
        m.write(holder+4, 0)
        m.call(entry, parent)
        self.assertEqual((m.read(parent+0xA8), seen), (2, []))
        m.write(holder+4, 4, 1)
        m.call(entry, parent)
        self.assertEqual((m.read(parent+0xA8), seen), (2, []))
        m.write(holder+8, 2)
        m.write(holder+0x80, 137)
        m.call(entry, parent)
        self.assertEqual(m.read(parent+0xA8), 3)
        end = m.read(parent+0xAC)
        self.assertEqual(end, 137+0x7D0)
        self.assertEqual(seen, [(0xB48BA0, [1,1,0]), (0xB48B70, [1,0,0,0x7D0]),
                                (m.stop+0x300, [1,0x7D0,0])])
        for clock, visual, active in [(end-1, 3, 1), (end, 2, 1), (end, 3, 0)]:
            m.write(holder+0x80, clock)
            m.write(parent+0xD8, visual)
            m.call(entry,parent)
            self.assertEqual(m.read(parent+0x50)&255, active)
        self.assertEqual(len(seen), 4)
        self.assertEqual(seen[-1][1], [holder, caster, 0, 0, 0, 0xFFFFFFFF, 0])

    def test_damage_request(self):
        """5DE9B9…5DEA62 仅控制席且没有待发倒地时才组装状态四，观察席不重复请求。"""
        m = OriginalGameWindows()
        parent, holder, table, module = (m.manager + i * 0x1000 for i in range(4))
        m.write(parent, 0xDE53EC, holder)
        m.write(parent + 0x78, module)
        m.write(parent + 0xA8, 1)
        m.write(holder, table)
        send = m.stop + 0x300
        m.write(table + 0x23C, m.stop + 0x100)
        m.write(table + 0x2A8, m.stop + 0x200)
        m.write(table + 0x2A0, send)
        # 时钟、外部动作、待发队列、控制权和向量存储使用替身，入参由原指令依次压栈。
        for addr, code in [
                (0x578EA0, 'c3'), (0x578430, 'c3'), (0x4A8E70, '8b410cc3'),
                (m.stop + 0x100, '8b4104c3'), (m.stop + 0x200, '8b4108c3'),
                (0x407070, 'c20400'), (0x557BF0, 'c3'), (send, 'c21400')]:
            m.cpu.mem_write(addr, bytes.fromhex(code))
        args, requests = [], []

        def record(cpu, addr, size, data):
            """收集五个整数及状态、优先级和通知标记。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if addr == send:
                requests.append([m.read(sp + i * 4) for i in (1, 3, 4, 5)])
            else:
                args.append(m.read(m.read(sp + 4)))

        for addr in (0x407070, send):
            m.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        for pending, local in [(4, 1), (0, 0), (0, 1)]:
            m.write(holder + 4, 0, pending, local)
            m.call(m.read(m.read(parent) + 4), parent)
            self.assertEqual(m.read(parent + 0xA8), 1)
            if pending or not local:
                self.assertEqual((args, requests), ([], []))
        self.assertEqual(args, [4, 0, 1, 400, 400])
        self.assertEqual(requests, [[4, 3, 0, 0]])

    def test_attached_group(self):
        """5DE0D0 实取所属持有者。5DE8F0 比较首项。5782C0 在持有者退出时只移除它的 28h。"""
        m = OriginalGameWindows()
        parent, owner, holder, target, table, group, items, own, other, row, module, root, node = (
            m.manager+i*0x1000 for i in range(13))
        api = parent + 0x70
        m.write(parent, 0xDE53EC, holder)
        m.write(parent+0x38, owner)
        m.write(api, 0xDE53C0)
        m.write(parent+0x78, module)
        m.write(module+4, holder, api)
        m.write(module+0x6C, root, 1)
        m.write(root, node, node)
        m.write(node, root, root, 0, target)
        m.write(target, table, group)
        m.write(table+0x68, m.stop+0x100)
        m.write(table+0x3E8, m.stop+0x200)
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('b801000000c3'))
        m.cpu.mem_write(m.stop+0x200, bytes.fromhex('8b4104c3'))
        m.write(group+4, items, items+8)
        m.write(items, other, own)
        for effect, source in [(other,owner),(own,holder)]:
            m.write(effect, 0xD20144, target)
            m.write(effect+0x38, source)
            m.write(effect+0x5C, 0x28)
            m.write(effect+0x50, 1)
            self.assertEqual(m.call(m.read(m.read(api)+0x14),api,effect)&255,1)
            self.assertEqual(m.call(m.read(m.read(api)+0x1C),api,effect)&255,int(source==holder))
        # 438B60 的外部数值读取器返回普通单精度，原始比较仍在 5DE8F0 执行。
        m.cpu.mem_write(0x438B60, bytes.fromhex('d901c3'))
        m.write(other+0x74, row, row+24)
        m.cpu.mem_write(row+0x10,struct.pack('<f',3.0))
        for new, keep in [(2.,1),(3.,1),(4.,0)]:
            m.cpu.mem_write(api+0x20,struct.pack('<f',new))
            self.assertEqual(m.call(m.read(m.read(api)+0x18),api,other,target)&255,keep)
        m.call(0x5782C0,module,holder)
        self.assertEqual((m.read(own+0x50)&255,m.read(other+0x50)&255),(0,1))
        self.assertEqual(m.read(module+0x70),0)


if __name__ == '__main__':
    unittest.main()
