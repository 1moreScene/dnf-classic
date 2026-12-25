"""在同版原指令中记录 CNNightVisionKagel 的类型查询、台词、加减速与状态请求。"""
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from test_monster_slot_evidence import Archive, ROOT, Constructors, dispatch, registry
from audit_death_actions import placements


class NightVisionKagel(unittest.TestCase):
    """用两个开关区分 84A7C0 的目标顺序与 849970 的亮灯筛选。"""

    def test_maps(self):
        """核对登记表、类型、定向时钟与含卡格的所有天空之城布局。"""
        m = Constructors()
        self.assertEqual(dispatch(m, 1100), ['CNNightVisionKagel', '7b4fe0', 'dfea5c',
                                             '84aad0', '849ef0', '84aa10'])
        self.assertEqual([m.read(0xdfea5c + offset) for offset in (0x5fc, 0x610, 0x614, 0x6c8)],
                         [0x84a940, 0x849820, 0x8497a0, 0x848a20])
        self.assertEqual([m.read(0xd2a768 + 16*25 + 4*n) for n in range(4)], [300]*4)
        self.assertEqual(m.read(0xd2a948 + 4*25), 0)
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        self.assertNotIn(b'[width]', pvf.read(registry(pvf, 'passiveobject')[889]))
        maps = registry(pvf, 'map')
        found = {}
        for i, path in maps.items():
            if not path.endswith('.map'):
                continue
            data = pvf.read(path)
            if b'1100' not in data or b'889' not in data:
                continue
            actors = list(placements(data.decode('cp949')))
            if ('monster', 1100) in actors and ('passiveobject', 889) in actors:
                self.assertEqual(actors.count(('passiveobject', 889)), 1)
                found[i] = actors.count(('monster', 1100))
        self.assertEqual(found, {2203: 1, 2208: 1, 2210: 1, 2213: 1, 2216: 2, 2217: 1,
                                 2402: 1, 2410: 1, 2417: 1})

    def test_switch(self):
        """保留三个派生回调，替换场景接口、RTTI、容器、加密属性写入和状态队列。"""
        m = OriginalGameWindows()
        obj, room, vt = m.manager, m.manager + 0x4000, m.manager + 0x5000
        first, second = room + 0x2000, room + 0x3000
        m.write(obj, vt)
        m.write(obj + 0xd4, room)
        m.write(room + 0x10, room + 0x100, room + 0x108)
        m.write(room + 0x100, first, second)
        for switch, x, y in ((first, 1092, 214), (second, 1613, 222)):
            m.write(switch, vt, x, y)
            m.write(switch + 0x1d8, 889)
        for slot, code in {
            0x2c: 'b001 c20400', 0x98: '8b4104 c3', 0x9c: '8b4108 c3',
            0xc4: '8b442404 89410c c20400', 0x23c: '8b4110 c3', 0x2a0: 'c21400',
            0x368: '8bc1 c20400', 0x36c: 'c20400', 0x56c: 'c20800',
            0x618: '8b442404 8981dc220000 c20400', 0x6bc: '8b4114 c20800'
        }.items():
            m.write(vt + slot, m.stop + 4 * slot)
            m.cpu.mem_write(m.stop + 4 * slot, bytes.fromhex(code))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 c3'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b4118 c3'))
        m.cpu.mem_write(0x8483f0, b'\xc3')
        m.cpu.mem_write(0x849a20, b'\xc3')
        m.cpu.mem_write(0x46f2f0, bytes.fromhex('c20400'))
        m.cpu.mem_write(0x46f410, bytes.fromhex('c20400'))
        m.cpu.mem_write(0x406070, bytes.fromhex('c20c00'))
        m.cpu.mem_write(0x407070, bytes.fromhex('c20400'))
        m.cpu.mem_write(0x557bf0, b'\xc3')
        calls = []

        def record(cpu, address, size, user):
            """在派生回调的外部接口记录实际栈参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            arg = m.read(sp+4)
            if address == 0x406070:
                calls.append(('xy', m.read(m.read(sp+12))))
            elif address == 0x407070:
                calls.append(('slot', m.read(arg)))
            elif address in (0x46f2f0, 0x46f410):
                calls.append((address, cpu.reg_read(UC_X86_REG_ECX)-obj, m.read(arg)))
            elif address == m.stop+4*0x56c:
                calls.append(('speech', arg, m.read(sp+8)))
            else:
                calls.append(('state', arg))

        for target in (0x406070, 0x407070, 0x46f2f0, 0x46f410, m.stop+4*0x56c, m.stop+4*0x2a0):
            m.cpu.hook_add(UC_HOOK_CODE, record, begin=target, end=target)
        self.assertEqual(m.call(0x849970, obj), 0)
        m.write(second+0x888, 1)
        self.assertEqual(m.call(0x849970, obj), second)
        m.write(obj+0x18, 1)
        m.call(0x84aad0, obj)
        self.assertEqual(calls, [('xy', 1092), ('xy', 214), ('state', 17),
                                 ('speech', 24, 0), (0x46f2f0, 0x230, 0x3f000000)])
        calls.clear()
        m.call(0x84aad0, obj)
        self.assertFalse(calls)
        m.call(0x84aa10, obj)
        self.assertEqual(calls, [('xy', 1092), ('xy', 214), ('state', 17)])
        calls.clear()
        m.write(obj+0x22dc, 25)
        m.call(0x84aa10, obj)
        self.assertFalse(calls)
        m.write(obj+0x14, 1)
        m.call(0x84aad0, obj)
        self.assertEqual(calls, [('slot', 0), ('state', 8)])
        calls.clear()
        for x, right in ((1612, 1), (1613, 1), (1614, 0)):
            m.write(obj+4, x)
            m.write(obj+0x22dc, 25)
            m.call(0x84a940, obj)
            self.assertEqual(m.read(obj+12), right)
            self.assertEqual(m.read(obj+0x22dc), 13)
            self.assertEqual(calls, [('slot', 0), ('state', 8)])
            calls.clear()
        m.write(second+0x888, 0)
        m.call(0x84aad0, obj)
        self.assertEqual(calls, [('speech', 24, 1), (0x46f410, 0x230, 0x3f000000)])
        calls.clear()
        m.write(obj+0x18, 0)
        m.write(first+0x888, 1)
        m.call(0x84aad0, obj)
        m.call(0x84aad0, obj)
        self.assertEqual(calls, [('speech', 24, 0), (0x46f2f0, 0x230, 0x3f000000)])


if __name__ == '__main__':
    unittest.main()
