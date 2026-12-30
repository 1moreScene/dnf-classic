"""隔离执行 Citris-60 的穿脱入口、命令 19 组包与成功应答，截停在任何实际发送之前。"""
import re
import struct
import unittest
from itertools import product

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_physics_exe import ROOT
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills


class GunnerEquipment(OriginalSkills):
    """保留原 CNGunner、CNRDEquipment 虚表、部位冷却及基础穿戴资格。"""

    integers = (0x08, 0x14, 0x1C, 0xAC, 0xB4, 0xC4, 0x2C, 0x34, 0xCC, 0xBC)
    strings = (0, 4, 0x10, 0x3C, 0x58, 0x74, 0x90)

    def __init__(self):
        """提供两件已解码装备、背包、所属场景和当前角色。语言、时钟和缓冲区使用外部输入。"""
        super().__init__()
        self.bag = self.allocate(0x100)
        self.entries = self.allocate(0x400)
        self.scene = self.allocate(0x400)
        self.channel = self.allocate(0x500)
        self.incoming = self.allocate(0x900)
        self.worn = self.allocate(0x900)
        self.write_i(self.actor, 0xDF2844)
        self.write_i(0x108C6F4, self.bag)
        self.write_i(0x108BDD8, self.scene)
        self.write_i(self.scene + 0x30, self.allocate(0x200))
        self.write_i(0x108C708, self.allocate(0x20))
        self.write_i(self.read_i(0x108C708) + 4, 0xFFFF)
        self.write_i(0x10DC138, self.allocate(0x740))
        self.write_i(0x108C6F0, self.allocate(0x80))
        self.write_i(0x11646B0, self.channel)
        self.write_i(self.channel + 8, 1)
        self.write_i(self.bag + 0x20, self.entries)
        self.write_i(self.bag + 0x28, self.bag + 0x80)
        self.write_i(self.bag + 0x30, self.bag + 0x90)
        self.write_i(self.bag + 0x38, self.actor)
        self.protect(0x10873B8, 0)
        self.protect(self.bag, 0)
        self.protect(self.bag + 0x10, 232)
        self.protect(self.actor + 0x524 + 3 * 0x570, 60)
        for field in (0x2A0, 0x2A8, 0x2B0, 0x308):
            self.protect(self.scene + field, 0)
        for item in (self.incoming, self.worn):
            self.write_i(item, 0xD29DFC)
            self.write_i(item + 4, 2)
            self.write_i(item + 8, 1)
            self.write_i(item + 0xC, -1)
            self.cpu.mem_write(item + 0x54, bytes([0, 0, 1, 0, 0, 1]))
            self.protect(item + 0x138, -1)
            self.protect(item + 0x710, 0)

        # 测试件均为 CNRDEquipment，向 CNClearAvatar 的转换返回空。职业资料查找返回空白记录。
        self.cpu.mem_write(0xC5BA03, bytes.fromhex("31c0 817c2410 7047fb00 7404 8b442404 c3"))
        self.cpu.mem_write(0x4CD640, b"\xb8" + struct.pack("<I", self.attributes) + b"\xc3")
        self.cpu.mem_write(0xB2EB90, bytes.fromhex("8b442404 c3"))
        self.cpu.mem_write(0xB80E70, bytes.fromhex("31c0 c20800"))
        self.cpu.mem_write(0x936050, bytes.fromhex("31c0 c3"))
        for address in (0x6FE990, 0xB80E70, 0x488E63, 0x488EA2, 0xA5BD20, 0x951100):
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=address, end=address)

    def record(self, cpu, address, size, data):
        """记录原始虚调用、缓冲区实参、消息类别和词条，禁止发送、实际交换或打开窗口。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x6FE990:
            self.parts.append(self.read_i(sp + 4))
        elif address == 0xB80E70:
            self.chunks.append(bytes(cpu.mem_read(self.read_i(sp + 4), self.read_i(sp + 8))))
        else:
            if address == 0xA5BD20:
                self.message = self.read_i(sp + 12), self.read_i(sp + 4)
            if address == 0x951100:
                self.dialog = self.read_i(sp + 4)
            cpu.emu_stop()

    def request(self, state, *, job=2, part=9, scene=3, slot=3, remove=False,
                apc=False, cooling=False, sealed=False, incoming=(31000, 0), worn=(31301, 1)):
        """武器右键和快捷格走 48A720，拖动和卸下走 488A20，统一使用动作编号作输入。"""
        self.parts, self.chunks = [], []
        self.message = self.dialog = None
        self.protect(self.scene + 0x18, scene)
        self.protect(self.actor + 0x1E20, state)
        # APC 的控制角色由 4CDBE0 → 4BB110 读 +4C8，和全局本机角色比较。
        self.write_i(0x10DC134, self.attributes if apc else self.actor)
        self.write_i(self.actor + 0x2410, job)
        self.protect(self.actor + 0x3118, int(apc))
        self.write_i(self.bag + 0x2C, self.bag + 0x80)
        self.write_i(self.bag + 0x34, int(apc))
        self.write_i(self.channel + 0x21C, 0)
        self.write_i(self.actor + 0x1DB0 + 4 * part, self.worn)
        self.write_i(self.worn + 0x124, part)
        self.write_i(self.incoming + 0x124, part)
        self.protect(self.worn + 0x128, worn[1])
        self.protect(self.incoming + 0x128, incoming[1])
        self.write_i(self.incoming + 0x30, int(sealed))
        self.write_i(self.incoming + 0x10, incoming[0])
        self.write_i(self.worn + 0x10, worn[0])
        self.write_i(self.entries + 4 * slot, 0 if remove else self.incoming)
        self.write_i(0x108E03C + part * 8, int(cooling))
        self.write_i(self.actor + 0x31E4 + part * 8, int(cooling))
        if slot <= 8 and not remove:
            self.call(0x48A720, [slot], self.bag)
        else:
            self.call(0x488A20, [slot, part, 1], self.bag)
        return self.cpu.reg_read(UC_X86_REG_EIP)

    def reply(self, state, destination):
        """从已截获的命令 19 登记请求，模拟成功应答，改用收到时的动作，执行至穿脱虚函数入口。"""
        self.cpu.emu_start(0x488E68, 0x488F09, count=500)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x488F09
        assert self.read_i(self.bag + 0x2C) == self.bag + 0x84
        assert self.read_i(self.bag + 0x80) == 7
        self.protect(self.actor + 0x1E20, state)
        # 412A90…412ABF 已读完两个空间和槽。只提供这些输入，保留分派和请求队列消费。
        frame = 0x200E000
        self.write_i(frame - 0x9F, 0)
        self.write_i(frame - 0x120, 9)
        self.write_i(frame - 0xE, 3)
        self.write_i(frame - 0x118, 9)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x800)
        # 上例已实际执行过穿脱函数时，需让 Unicorn 重新生成在其入口停下的指令块。
        self.cpu.ctl_remove_cache(destination, destination + 1)
        self.cpu.emu_start(0x412AF3, destination, count=500)
        return self.cpu.reg_read(UC_X86_REG_EIP)

    def prepare_guns(self, raw):
        """从 ETC 构造原枪械表。保留清槽、装入和重读原指令，隔离属性重算、外观及声音资源。"""
        def trace(cpu, address, size, data):
            """核对清空、写入、刷新时看到的武器指针，同类型的新旧行相同也能识别是否重读。"""
            self.changes.append((address, self.read_i(self.actor + 0x1DD4)))

        def row(address, values):
            """按原整数或字符串句柄向量布局写一行。"""
            self.write_vector(address, values, 4, self.write_i)

        def literal(value):
            """用 UTF-16 文本地址标识外部资源，以便核对资源选择。"""
            data = value.decode('ascii').encode('utf-16-le') + b'\0\0'
            address = self.allocate(len(data))
            self.cpu.mem_write(address, data)
            return address

        integers, strings = [], []
        for block in raw.split(b'[sub type]')[1:]:
            assert int(block.split()[0]) == len(integers)
            integers.append(list(map(int, block.split(b'[integer]')[1].split(b'[/integer]')[0].split())))
            strings.append([literal(text) for text in block.split(b'`')[1::2]])
        self.write_vector(0x10DD5AC, integers, 16, row)
        self.write_vector(0x10DD5BC, strings, 16, row)
        for offset in (*self.integers, 0x24):
            self.protect(self.actor + 0x3340 + offset, 0)
        for item in (self.incoming, self.worn):
            self.protect(item + 0x170 + 0x36C, 0)

        # 只替换公共函数的外围通知、属性和外观回调，实际的 +444、+43C 和槽位存取照常执行。
        for table, pop, slots in (
            (0xDF2844, 0, (0x678, 0x67C, 0x5C0, 0x370, 0x458, 0x100)),
            (0xDF2844, 4, (0x62C, 0x630, 0x448, 0x36C, 0x440, 0x388, 0x2C)),
            (0xDF2844, 12, (0x790,)),
            (0xDF2844, 32, (0x550,)),
            (0xD29DFC, 0, (0xDC, 0xE0, 0x18C)),
            (0xD29DFC, 4, (0x190,)),
        ):
            stub = self.allocate(8)
            self.cpu.mem_write(stub, bytes.fromhex('31c0 c2') + struct.pack('<H', pop))
            for slot in slots:
                self.write_i(table + slot, stub)
        for address in (0xB44430, 0xB44A40, 0xB44A20):
            self.cpu.mem_write(address, b'\xc3')
        for address in (0xB43F60, 0xB43FA0, 0x406C50, 0x4BA270):
            self.cpu.mem_write(address, bytes.fromhex('c20400'))
        self.cpu.mem_write(0x4BD7E0, bytes.fromhex('83c8ff c3'))
        # 字符串查询及粒子管理器返回标识，音效字符串赋值时保存实参，避免依赖系统分配器。
        self.cpu.mem_write(0xB30C10, bytes.fromhex('8b01 c3'))
        self.cpu.mem_write(0xBD8030, bytes.fromhex('8b442408 c3'))
        self.cpu.mem_write(0x403410, bytes.fromhex('8b442404 8901 c20800'))
        self.cpu.mem_write(0x40ECB0, bytes.fromhex('8b442404 8901 c20400'))
        self.changes = []
        for address in (0x4C85D7, 0x4C84AF, 0x705710):
            self.cpu.hook_add(UC_HOOK_CODE, trace, begin=address, end=address)
        return integers, strings


class WeaponSwitchRequest(unittest.TestCase):
    """验证从角色当前状态到请求出口的完整分支。"""

    def setUp(self):
        """每个测试重新映射已校验摘要的原版 EXE。"""
        self.m = GunnerEquipment()

    def test_state_and_part(self):
        """直接执行虚表目标，覆盖全部已登记职业状态、装备槽和表外边界。"""
        m = self.m
        target = m.read_i(0xDF2844 + 0x648)
        self.assertEqual(target, 0x6FE990)
        m.parts = []
        for part in range(23):
            rejected = []
            for state in range(-1, 57):
                m.protect(m.actor + 0x1E20, state)
                if not m.call(target, [part], m.actor) & 255:
                    rejected.append(state)
            self.assertEqual(rejected, [7, 8, 22, 24, 27, 33, 37] if part == 9 else [])

    def test_request(self):
        """两职业换枪、同类型换枪、卸下逐状态检查真正在命令 19 里写入的两个端点。"""
        m = self.m
        cases = [(3, False, (31301, 1)), (9, False, (31001, 0)), (9, True, (31301, 1))]
        for job, state, (slot, remove, worn) in product((2, 5), range(56), cases):
            with self.subTest(job=job, state=state, slot=slot, remove=remove):
                result = m.request(state, job=job, slot=slot, remove=remove, worn=worn)
                self.assertEqual(m.parts, [9])
                if state in (7, 8, 22, 24, 27, 33, 37):
                    self.assertEqual(result, 0xA5BD20)
                    self.assertEqual(m.message, (16, 0x19F))
                    self.assertEqual(m.chunks, [])
                else:
                    self.assertEqual(result, 0x488E63)
                    self.assertEqual(m.chunks[0][:3], bytes([1, 19, 0]))
                    self.assertEqual(struct.unpack("<BHIIBHII", b"".join(m.chunks[1:])),
                                     (0, slot, 0 if remove else 31000, 1, 3, 9, worn[0], 0))

    def test_scene_and_order(self):
        """场景选择、封装确认、装备冷却、其他部位与 APC 自有物品分开取样。"""
        m = self.m
        for scene in range(12):
            checked = scene in (3, 4, 6, 7, 9, 10)
            self.assertEqual(m.request(8, scene=scene), 0xA5BD20 if checked else 0x488E63)
            self.assertEqual(m.parts, [9] if checked else [])
        self.assertEqual(m.request(8, part=11), 0x488E63)
        self.assertEqual(m.parts, [11])
        self.assertEqual(m.request(8, sealed=True, cooling=True), 0x951100)
        self.assertEqual(m.dialog, 40)
        self.assertEqual(m.parts, [])
        self.assertEqual(m.request(8, cooling=True), 0xA5BD20)
        self.assertEqual(m.message, (16, 0x19E))
        self.assertEqual(m.parts, [])
        self.assertEqual(m.request(8, apc=True), m.stop)
        self.assertEqual(m.parts, [9])
        self.assertIsNone(m.message)
        self.assertEqual(m.chunks, [])
        self.assertEqual(m.request(12, apc=True), m.stop)
        self.assertEqual(m.parts, [9])
        self.assertEqual(m.chunks, [])
        m.write_i(m.actor + 0x4C8, m.attributes)
        self.assertEqual(m.request(12, apc=True), 0x488EA2)
        self.assertEqual(m.chunks, [])

    def test_late_reply(self):
        """站立时请求成功后才进入蓄力所在的状态 8。应答仍能到达换装或卸下入口。"""
        m = self.m
        for remove, target in ((False, 0x706660), (True, 0x4E8720)):
            self.assertEqual(m.request(0, slot=9, remove=remove), 0x488E63)
            self.assertEqual(m.parts, [9])
            self.assertEqual(m.reply(8, target), target)
            self.assertEqual(m.parts, [9])
            self.assertEqual(m.read_i(m.bag + 0x2C), m.bag + 0x80)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(m.read_i(sp + 4), 9 if remove else m.incoming)

    def test_late_reply_gun_info(self):
        """原换装回执重读五种枪的 ETC 和装备覆盖项，同时核对技能 53 的动作及蓄力数据。"""
        m = self.m
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        paths = {int(k): 'equipment/' + v.lower() for k, v in re.findall(
            r'(\d+)\s+`([^`]+)`', archive.read('equipment/equipment.lst').decode('utf-8-sig'))}
        integers, strings = m.prepare_guns(archive.read('etc/gunnerdefaultguninfo.etc'))
        gun = m.actor + 0x3340
        preserved = {0x3414: 53, 0x3424: 1, 0x342C: -1, 0x3434: -1, 0x3448: 3, 0x3450: -1}
        clock = (400, 500, 2500)
        old_items = (31001, 31301, 31901, 32201, 31601)
        new_items = (31000, 31302, 31900, 32200, 31600, 31708, 31300)
        records = {item: archive.read(paths[item]) for item in (*old_items, *new_items)}
        kinds = {item: int(re.search(rb'(?im)^\[sub type\]\s+(\d+)', raw)[1]) for item, raw in records.items()}
        for group in (old_items, new_items):
            self.assertEqual(set(map(kinds.get, group)), set(range(5)))
        for job in (2, 5):
            self.assertEqual(m.call(0x4DABF0, [job, 9]), 31300)
        self.assertEqual(kinds[31300], 1)
        for job, old, item in product((2, 5), old_items, new_items):
            with self.subTest(job=job, old=old, item=item):
                remove = item == 31300
                entry, end = (0x4E8720, 0x48798B) if remove else (0x706660, 0x487852)
                # 卸下时背包格为空，4DEBA0 从角色默认件缓存取得 31300，再经同一 +43C 装入。
                m.write_i(m.actor + 0x2BA8 + 4 * 9, m.incoming if remove else 0)
                kind = kinds[item]
                overrides = re.search(rb'\[int data\]([\d\s-]+)', records[item])
                values = list(map(int, overrides[1].split())) if overrides else []
                m.write_vector(m.incoming + 8 + 0x70, values, 4, m.write_i)
                expected = integers[kind].copy()
                for index, value in enumerate(values):
                    if value != -1:
                        expected[index] = value
                m.write_i(m.worn + 0x124, 9)
                m.protect(m.worn + 0x128, kinds[old])
                m.call(0x705710, [gun, m.worn])
                self.assertEqual([m.call(0x402180, [], gun + o) for o in m.integers], integers[kinds[old]])
                m.changes.clear()
                self.assertEqual(m.request(0, slot=9, job=job, remove=remove,
                                           incoming=(item, kind), worn=(old, kinds[old])), 0x488E63)
                for offset, value in preserved.items():
                    m.protect(m.actor + offset, value)
                for index, value in enumerate(clock):
                    m.write_i(m.actor + 0x3A48 + 4 * index, value)
                self.assertEqual(m.reply(8, entry), entry)
                m.cpu.emu_start(entry, end, count=10000)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                self.assertEqual(m.changes, [(0x4C85D7, m.worn), (0x4C84AF, 0), (0x705710, m.incoming)])
                self.assertEqual(m.parts, [9])
                self.assertEqual(m.read_i(m.actor + 0x1DD4), m.incoming)
                self.assertEqual(m.call(m.read_i(0xDF2844 + 0x644), [], m.actor), kind)
                self.assertEqual(m.call(m.read_i(0xDF2844 + 0x44C), [9], m.actor), 0 if remove else m.incoming)
                self.assertEqual([m.call(0x402180, [], gun + o) for o in m.integers], expected)
                self.assertEqual(m.call(0x402180, [], gun + 0x24), expected[2])
                self.assertEqual([m.read_i(gun + o) for o in m.strings], strings[kind])
                for offset, value in {0x1E20: 8, **preserved}.items():
                    self.assertEqual(m.call(0x402180, [], m.actor + offset), value)
                self.assertEqual(struct.unpack('<3i', m.cpu.mem_read(m.actor + 0x3A48, 12)), clock)


if __name__ == "__main__":
    unittest.main()
