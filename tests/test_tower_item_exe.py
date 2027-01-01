"""用本机原程序复核两塔的物品限制、图标遮罩和使用分派。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows, ROOT, load_pe
from reference_skill_exe import OriginalSkills
from test_item_icon_eligibility import OriginalItemIcon


class TowerIcon(OriginalItemIcon):
    """复用原角色、物品和绘制环境，补上地下城及角色类型判断。"""

    def __init__(self):
        """使用鬼剑士的原虚函数，场景查询提供本次用例的地下城。"""
        super().__init__()
        for offset in (0x2C, 0x34, 0x400, 0x6DC):
            self.write_i(self.actor_table + offset, self.read_i(0xDF1844 + offset))
        self.cpu.hook_add(UC_HOOK_CODE, self.record_method, begin=0x48A526, end=0x48A526)

    def record_method(self, cpu, address, size, data):
        """截取 +C4 返回的使用方式，只有命令测试继续执行至发包入口。"""
        self.method = cpu.reg_read(UC_X86_REG_EAX)
        if not self.to_command:
            cpu.emu_stop()

    def dungeon(self, limit):
        """从读数转为整数后执行原 DGN 写入和 495EB0 内的对应复制段。"""
        module = self.allocate(4)
        table = self.allocate(0x90)
        scene = self.allocate(0x98)
        current = self.allocate(0x290)
        self.write_i(0x108C6E8, module)
        self.write_i(module, table)
        self.write_i(table + 0x8C, self.code + 0x5100)
        self.cpu.mem_write(self.code + 0x5100, b'\xb8' + struct.pack('<I', scene) + b'\xc3')
        self.write_i(scene + 0x94, current)
        # 495ED2 和 495EE3 的临时 DGN 起点。以不同初值检查写入和复制均生效。
        declaration = self.frame - 0x4F8
        self.protect(declaration + 0x384, 3)
        self.protect(current + 0x284, 4)
        self.cpu.reg_write(UC_X86_REG_EBP, self.frame)
        self.cpu.reg_write(UC_X86_REG_ESP, self.frame - 0x800)
        self.cpu.reg_write(UC_X86_REG_EAX, limit)
        for obj, start, end in ((declaration, 0x8AD305, 0x8AD317),
                                (current, 0x4967D3, 0x496844)):
            self.cpu.reg_write(UC_X86_REG_EBX, obj)
            self.cpu.emu_start(start, end, count=200)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        assert self.call(0x402180, [], current + 0x284) == limit

    def icon(self, stk, *, limit=1, mode=10, flags=0x111, apc=0, **options):
        """安装物品及当前场景，再经同一实例的原 +0C 重新绘制。"""
        self.draw(stk=stk, **options)
        self.dungeon(limit)
        self.protect(self.read_i(0x108BDD8) + 0x18, mode)
        self.write_i(self.actor + 0xB4, flags)
        self.protect(self.actor + 0x3118, apc)
        self.protect(self.actor + 0x1E18, 0)
        self.calls, self.overlay = [], None
        self.call(self.read_i(self.read_i(self.item) + 12), [41, 52, 0, 1], self.item)
        return self.overlay

    def use(self, slot, *, space=0, to_command=False):
        """执行 48A720 至 48A400，提供零冷却、无附加材料的脚本和指定格。"""
        inventory = self.allocate(0x48)
        items = self.allocate(4 * (slot + 1))
        self.cpu.mem_write(inventory, bytes(0x48))
        self.write_i(inventory + 0x20, items)
        self.write_i(items + 4 * slot, self.item)
        self.protect(inventory + 0x10, slot + 1)
        state = self.allocate(8)
        self.write_i(0x108C708, state)
        self.write_i(state + 4, 0xFFFF)
        self.write_i(self.declaration + 0x228, 0)
        self.cpu.mem_write(0xB3FAD0, b'\xb8' + struct.pack('<I', self.declaration) + b'\xc2\x04\x00')
        self.cpu.mem_write(0x47E5B0, bytes.fromhex('31 c0 c3'))
        self.method = None
        self.to_command = to_command
        if to_command:
            self.protect(inventory, space)
            self.protect(0x10873B8, 0)
        self.call(0x48A720, [slot], inventory)
        return self.method

    def capture_stackable(self):
        """只提供空查询结果、固定的库存校验和写包出口，供各栏位共用。"""
        for address, code in ((0x56EF50, '31c0 c3'), (0x531140, '31c0 c20800'),
                              (0xB3CA20, 'c20400'), (0xB3CB00, 'c20800'), (0x936050, 'b878563412 c3')):
            self.cpu.mem_write(address, bytes.fromhex(code))
        parts = []

        def capture(cpu, address, size, data):
            """在原调用方写完命令和正文后停止，不实际连接频道。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == 0xB3CA20:
                parts.append(self.read_i(args))
            elif address == 0xB3CB00:
                parts.append(bytes(cpu.mem_read(self.read_i(args), self.read_i(args + 4))))
            else:
                cpu.emu_stop()

        for address in (0xB3CA20, 0xB3CB00, 0xB3DB10):
            self.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
        return parts


class TowerItems(unittest.TestCase):
    """检查资格、遮罩与输入分派，排除其他独立条件的影响。"""

    def test_item_types(self):
        """按物品实例类别过滤所有 STK，装备、宠物饲料及塔内物品各有边界。"""
        native = TowerIcon()
        overlay = (41, 52, 0x123456, 0x3F800000, 0x3F800000, 0, 0x4DFFFFFF,
                   0x4F800000, 0x4F800000)
        for stk in ((1004, 0, 0xD20D0C), (7396, 1, 0xD20D0C), (3231, 8, 0xD20D0C),
                    (5001, 3, 0xD37634), (25, 9, 0xD373C4)):
            with self.subTest(stk=stk):
                self.assertIsNone(native.icon(stk, limit=0, pet=True))
                self.assertEqual(native.icon(stk, limit=1, pet=True), overlay)
                self.assertEqual(native.calls, [0x483C8B, 0x483C97, 0x483CA3, 0x483CAF,
                                                0x483CF6, 0x483D06, 0x483D11, 0x483D1A])
        self.assertIsNone(native.icon(None))
        feed = (24, 10, 0xD377D4)
        self.assertIsNone(native.icon(feed, pet=True))
        self.assertEqual(native.icon(feed, pet=False), overlay)
        self.assertEqual(native.icon((6516, 0, 0xD20D0C), enabled=False), overlay)

    def test_character(self):
        """非塔模式、非角色、APC 和限制值不等于一都跳过这一项检查。"""
        native = TowerIcon()
        item = (1004, 0, 0xD20D0C)
        for options in (dict(mode=3), dict(flags=0x211), dict(apc=1), dict(limit=2)):
            with self.subTest(options=options):
                self.assertIsNone(native.icon(item, **options))
        self.assertIsNotNone(native.icon(item, flags=0x311))

    def test_use(self):
        """区分资格拒绝、允许普通消耗及仍不可主动使用的塔材料。"""
        native = TowerIcon()
        for slot in (3, 41):
            with self.subTest(slot=slot):
                item = (1004, 0, 0xD20D0C)
                self.assertIsNotNone(native.icon(item))
                self.assertIsNone(native.use(slot))
                self.assertIsNone(native.icon(item, limit=0))
                self.assertEqual(native.use(slot), 1)
                self.assertIsNone(native.icon((6515, 1, 0xD20D0C)))
                self.assertEqual(native.use(slot), 0)
                for index, vtable in ((6500, 0xD367B4), (6512, 0xD36C64),
                                       (6516, 0xD20D0C), (6518, 0xD36294), (6519, 0xD36294)):
                    self.assertIsNone(native.icon((index, 0, vtable)))
                    self.assertEqual(native.use(slot), 1, index)

    def test_plain_command(self):
        """6507 至 6510 从快捷格与背包格正常进入命令 47，截取实际写入的各段正文。"""
        native = TowerIcon()
        parts = native.capture_stackable()
        for index in range(6507, 6511):
            for slot in (3, 41):
                with self.subTest(index=index, slot=slot):
                    parts.clear()
                    self.assertIsNone(native.icon((index, 0, 0xD20D0C)))
                    self.assertEqual(native.use(slot, to_command=True), 1)
                    self.assertEqual(native.cpu.reg_read(UC_X86_REG_EIP), 0xB3DB10)
                    self.assertEqual(parts, [47, struct.pack('<H', slot), b'\0', struct.pack('<I', 0x12345678)])

    def test_plain_factory(self):
        """查实际增幅表及 STK，执行 59DE80 的通用回退、虚表安装和 47F700 效果选择。"""
        from consumable_research import Archive, REGISTRIES, declarations, registry
        archive = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
        rows = {e['id']: e['path'] for e in registry(archive, REGISTRIES['stk'])}
        amplify = declarations(archive.read('etc/amplifyitem.etc'))
        kinds = dict(zip(amplify['[option mapping table]'][::2], amplify['[option mapping table]'][1::2]))
        native = OriginalGameWindows()
        owner, tables, result, record = 0x2020000, 0x2030000, 0x2040000, 0x2041000
        native.write(0x108E464, owner)
        native.write(owner + 4, tables)
        for field, offset, lookup in (('[invest option]', 0xFC, 0x4855E0),
                                      ('[reinvest option]', 0x124, 0x485620)):
            table = tables + offset
            native.call(0x485C50, table)
            values = amplify[field]
            for option, index, count in zip(values[::3], values[1::3], values[2::3], strict=True):
                native.write(record, int(index), int(kinds[option]), int(count))
                native.call(0x48C650, table, result, record)
                self.assertEqual(native.call(lookup, 0, int(index)) & 255, 1)
            for index in range(6507, 6511):
                self.assertEqual(native.call(lookup, 0, index) & 255, 0)

        # 注册表仅提供 STK 记录。隔离基础构造、模板复制、数量写入和类型转换。
        item, declaration, actor, table = 0x2050000, 0x2051000, 0x2052000, 0x2053000
        native.write(0x108C670, declaration)
        native.write(0x108C66C, 0)
        native.write(0x10DC134, actor)
        native.write(actor, table)
        native.write(table + 0x34, 0x2054000)
        native.write(table + 0x60, 0x2054000)
        native.write(table + 0x118, 0x2054100)
        for address, code in (
            (0x439EA0, '81f9e4fa1301 0f94c0 0fb6c0 c20400'), (0xB3FAD0, '8bc1 c20400'),
            (0x401E80, 'b800000502 c3'), (0x48C1E0, 'c3'), (0x48C250, 'c3'), (0xC5B4EB, 'c21400'),
            (0x481930, 'c3'), (0x481660, 'c20400'), (0x484310, 'c20400'), (0xC5BA03, '31c0 c3'),
            (0x483F30, 'c3'), (0xB30C10, '31c0 c3'), (0x2054000, '31c0 c3'), (0x2054100, 'c21000'),
        ):
            native.cpu.mem_write(address, bytes.fromhex(code))
        calls = []

        def record_call(cpu, address, size, data):
            """按已核对的模板提供类型及组号，记录工厂路径、冷却、音效和战斗效果调用。"""
            if address == 0x481660:
                ptr = cpu.reg_read(UC_X86_REG_ECX)
                native.write(ptr + 0x10, native.read(cpu.reg_read(UC_X86_REG_ESP) + 4))
                native.write(ptr + 0xF4, 0, int(stk['[cooltime group]'][0]))
            else:
                calls.append(address)

        for address in (0x481660, 0x598590, 0x59DF94, 0x59E156, 0x47E610, 0x47F700, 0x483F30, 0x2054100,
                        0x47E1A0, 0x47E2A0, 0x47E6A0, 0x47DDF0, 0x47EBB0, 0x47D390, 0x47D540, 0x47FADC):
            native.cpu.hook_add(UC_HOOK_CODE, record_call, begin=address, end=address)
        for index in range(6507, 6511):
            with self.subTest(index=index):
                stk = declarations(archive.read(rows[index]))
                self.assertEqual(stk['[stackable type]'], ['[waste]', '1'])
                self.assertEqual(stk['[cool time]'], ['10000'])
                self.assertEqual(stk['[cooltime group]'], ['10'])
                self.assertEqual(set(stk), {
                    '[name]', '[name2]', '[explain]', '[grade]', '[rarity]', '[icon]', '[attach type]',
                    '[usable job]', '[/usable job]', '[minimum level]', '[field image]', '[stackable type]',
                    '[cool time]', '[cooltime group]', '[move wav]',
                })
                calls.clear()
                self.assertEqual(native.call(0x59DE80, 0, index, 1, 0, 0, -1, 0, 0, 1), item)
                self.assertEqual((native.read(item), native.read(item + 4), native.read(item + 0x10)),
                                 (0xD20D0C, 1, index))
                native.call(native.read(native.read(item) + 0xC0), item, actor, 0, 0)
                self.assertEqual(calls, [0x598590, 0x59DF94, 0x59E156, 0x47E610,
                                         0x47F700, 0x483F30, 0x2054100, 0x47FADC])


class TowerFactory(OriginalGameWindows):
    """执行原工厂、派生物品构造、使用及附加对象容器的插入与移除。"""

    def __init__(self):
        """提供空容器，隔离 CRT、基础模板、附加数据构造、时钟与表现回调。"""
        super().__init__()
        self.actor, self.table, self.vector = 0x2020000, 0x2030000, 0x2040000
        end, head = 0x2050000, 0x2050050
        self.write(self.actor, self.table)
        self.write(self.actor + 0x1B90, self.manager)
        self.write(self.table + 0x3E8, self.read(0xDF1844 + 0x3E8))
        self.write(self.manager + 4, self.vector, self.vector, self.vector + 512)
        self.write(self.manager + 0x18, end)
        self.write(self.manager + 0x24, head)
        self.write(self.manager + 0x34, 1)
        self.write(end, end, end)
        self.write(head, end, end)
        self.write(0x10DC134, 0)
        # 4770B0 的参数由下方回调采样，返回原 CNChangeStatus 虚表供真正的 +50 使用。
        for address, code in ((0x401E80, 'c3'), (0x58B240, '8bc1 c20400'),
                              (0x4770B0, 'c7014401d200 8bc1 c21400'), (0x48C250, 'c3'),
                              (0x47F700, 'c20c00'), (0x4A8E70, '31c0 c3'),
                              (0xBC3C70, 'c3'), (0xBC3BF0, 'c20800'),
                              (0x5B3DC0, 'c3'), (0x5B6520, 'c20400'),
                              (0xC5A890, '56578b7c240c8b7424108b4c24148bc7f3a45f5ec3')):
            self.cpu.mem_write(address, bytes.fromhex(code))
        for address in (0x401E80, 0x4770B0, 0x47F700, 0x5B5FC0, 0x579D00):
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=address, end=address)

    def observe(self, cpu, address, size, data):
        """按对象指针对应构造参数和实际挂接类别，并记录移除顺序。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        obj = cpu.reg_read(UC_X86_REG_ECX)
        if address == 0x401E80:
            cpu.reg_write(UC_X86_REG_EAX, self.cursor)
            self.cursor += (self.read(args) + 15) & ~15
            assert self.cursor < self.stack
        elif address == 0x4770B0:
            self.changes[obj] = struct.unpack('<iifiI', cpu.mem_read(args, 20))
        elif address == 0x47F700:
            self.events.append('base')
        elif address == 0x5B5FC0:
            target, source, flag, extra, category, limit, order = struct.unpack('<7i', cpu.mem_read(args, 28))
            assert (target, source, flag, extra, limit, order) == (self.actor, self.actor, 0, 0, -1, 0)
            self.events.append((*self.changes[obj], category))
        else:
            self.removed.append(self.read(args))

    def apply(self, index):
        """执行 5956A0，并沿返回实例的虚表执行原 +C0。"""
        self.events, self.changes, self.removed = [], {}, []
        self.cpu.reg_write(UC_X86_REG_EBX, index)
        item = self.call(0x5956A0, 0)
        table = self.read(item)
        self.call(self.read(table + 0xC0), item, self.actor, 0, 0)
        return table

    def active(self):
        """按管理器原顺序读取指针、分类和生效字节。"""
        pointers = (self.read(p) for p in range(self.vector, self.read(self.manager + 8), 4))
        return [(p, self.read(p + 0x5C), self.read(p + 0x50) & 0xFF) for p in pointers]


class TowerEffects(unittest.TestCase):
    """核对本地原版的塔药参数及通用附加对象管理。"""

    def test_factory(self):
        """分别核对属性、百分比开关、值、持续毫秒、构造末参和实际类别。"""
        native = TowerFactory()
        for index, effects in {
            6502: [(11, 1, 10, 1800000, 1, 103), (10, 1, 10, 1800000, 1, 104)],
            6503: [(4, 1, 10, 1800000, 1, 105), (5, 1, 10, 1800000, 1, 106)],
            6504: [(27, 0, 7, 600000, 1, 100)],
            6505: [(20 + i, 0, 15, 1800000, 1, 96 + i) for i in range(4)],
            6511: [(15, 0, 50, 60000, 1, 92)],
            6513: [(0, 0, 150, 30000, 1, 82), (1, 0, 150, 30000, 1, 84),
                   (3, 1, -100, 30000, 1, 83), (5, 1, -100, 30000, 1, 86),
                   (25, 1, -100, 30000, 1, 79)],
            6514: [(31, 1, 10, 1800000, 1, 102), (32, 1, 10, 1800000, 1, 101)],
            6518: [(11, 1, 5, 300000, 1, 103), (10, 1, 5, 300000, 1, 104)],
            6519: [(4, 1, 5, 300000, 1, 105), (5, 1, 5, 300000, 1, 106)],
        }.items():
            with self.subTest(index=index):
                self.assertEqual(native.apply(index), 0xD36294)
                self.assertEqual(native.events, ['base', *effects])
                self.assertEqual(len(native.changes), len(effects))

    def test_limit(self):
        """两种药剂交错使用，前五次并存，第六次分别替换最早的同类对象。"""
        native = TowerFactory()
        self.assertEqual([native.read(0xFD63D8 + 4 * i) for i in range(103, 107)], [5] * 4)
        for _ in range(5):
            for index in (6518, 6519):
                native.apply(index)
                self.assertEqual(native.removed, [])
        before = native.active()
        self.assertEqual([(c, a) for _, c, a in before], [(c, 1) for c in range(103, 107)] * 5)
        for index, first in ((6518, 0), (6519, 2)):
            native.apply(index)
            self.assertEqual(native.removed, [p for p, _, _ in before[first:first + 2]])
        after = native.active()
        self.assertEqual(len(after), 20)
        self.assertEqual(after[:16], before[4:])
        self.assertEqual([(c, a) for _, c, a in after[-4:]], [(c, 1) for c in range(103, 107)])

    def test_resistance(self):
        """属性 25 减去第三组的四项抗性和倍率，包括负抗性，不按传入值直接加减。"""
        native = OriginalSkills()
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        native.cpu.mem_write(0x438B60, raw[offset(0x438B60):offset(0x438B67)])
        obj, change, target = native.allocate(0xD8), native.allocate(24), native.allocate(0x100)
        native.write_i(obj, 0xD20144)
        native.write_i(obj + 4, native.actor)
        native.write_i(obj + 0x74, change)
        native.write_i(obj + 0x78, change + 24)
        native.protect(change, 25)
        native.protect(change + 8, 1)
        native.protect(change + 16, 0xC2C80000)
        for i, value in enumerate((7, -10, 11, 16, 0x3F800000, 0x3FC00000, 0x3F000000, 0x40000000)):
            at = 0x68 + i * 8
            native.protect(native.attributes + at, value)
            native.protect(target + at, value)
        native.call(0x5B0470, [target], obj)
        for at in range(0x68, 0xA8, 8):
            self.assertEqual(native.call(0x402180, [], target + at), 0)

    def test_clear(self):
        """6512 解除全部活动槽，只结束 +74 返回真的附加对象，不限一次。"""
        native = TowerFactory()
        native.apply(6518)
        native.apply(6519)
        changes = native.active()
        self.assertEqual([native.call(0x4712D0, p) & 0xFF for p, _, _ in changes], [0] * 4)
        # 将两个附加对象设为可解除，使用相同虚表检查两条分支。
        for p, _, _ in changes[::2]:
            native.cpu.mem_write(p + 0x52, b'\x01')
        status = 0x2060000
        native.write(status, status)
        native.write(status + 4, status + 8)
        native.cpu.mem_write(status + 8, bytes.fromhex('c21400'))
        slots, releases, refresh = [], [], []

        def capture(cpu, address, size, data):
            """仅记录状态查询、状态终止与角色属性刷新调用。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == status + 8:
                releases.append(struct.unpack('<5I', cpu.mem_read(args, 20)))
            elif address == status + 4 * 0x434:
                slots.append(native.read(args))
            else:
                refresh.append(cpu.reg_read(UC_X86_REG_ECX))

        for slot, code in ((0x434, bytes.fromhex('b001 c20400')),
                           (0x430, b'\xb8' + struct.pack('<I', status) + bytes.fromhex('c20400')),
                           (0x118, bytes.fromhex('c21000')), (0x53C, b'\xc3')):
            native.write(native.table + slot, status + 4 * slot)
            native.cpu.mem_write(status + 4 * slot, code)
        for address in (status + 8, status + 4 * 0x434, status + 4 * 0x53C):
            native.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
        self.assertEqual(native.apply(6512), 0xD36C64)
        self.assertEqual(native.events, ['base'])
        self.assertEqual(slots, list(range(18)))
        self.assertEqual(releases, [(0, native.actor, 0, 0, 0)] * 18)
        self.assertEqual(refresh, [native.actor])
        self.assertEqual([a for _, _, a in native.active()], [0, 1, 0, 1])

    def test_shockwave(self):
        """6506 和 1025 共用原创建调用，只有本端控制者创建 48001。"""
        native = TowerFactory()
        create = 0x2060000
        native.write(native.table + 0x2CC, create)
        native.cpu.mem_write(create, bytes.fromhex('c23400'))
        calls = []

        def capture(cpu, address, size, data):
            """记录 +2CC 实参，止于被动对象创建之前。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            calls.append(struct.unpack('<13I', cpu.mem_read(args, 52)))

        native.cpu.hook_add(UC_HOOK_CODE, capture, begin=create, end=create)
        native.cpu.mem_write(0x4A8E70, b'\xa1' + struct.pack('<I', create + 16) + b'\xc3')
        for control in (False, True):
            native.write(create + 16, int(control))
            for index in (6506, 1025):
                calls.clear()
                self.assertEqual(native.apply(index), 0xD361C4)
                self.assertEqual(native.events, ['base'])
                self.assertEqual(calls, [(48001, 2, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0)] if control else [])
