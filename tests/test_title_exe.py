"""在独立 x86 地址空间执行称号选择、昵称、队伍、聊天留高和气球分派。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive
from reference_regeneration_exe import OriginalRegenerationClock
from test_pvf import decode


class Title(OriginalGameWindows):
    """保留原选择器、速度比较、首帧访问及投递顺序，在 ANI 更新与绘制边界记参。"""

    def __init__(self):
        """建立独立用户、队伍、城镇角色和四份拥有不同地址的单帧动作。"""
        super().__init__()
        self.actor, self.user, self.party = 0x2020000, 0x2025000, 0x2026000
        self.motion, self.frame, self.image = 0x2030000, 0x2031000, 0x2031100
        self.grades = [self.motion + n * 0x200 for n in (1, 2, 3)]
        self.write(0x108C6F0, self.manager)
        self.write(0xFD1768, 0x3F800000)
        self.write(0x1091FE8, 1)
        self.write(0x1091FA8, *self.grades)
        self.write(self.actor, 0xD0A8C4)
        self.write(self.actor + 0xB4, 0x12)
        self.write(self.actor + 0x15C, 101)
        self.write(self.actor + 0x1D0, self.user)
        self.write(self.user + 0x274, self.party)
        for motion in [self.motion, *self.grades]:
            self.write(motion + 0x60, self.frame, self.frame + 0x8C)
        self.write(self.frame, self.image)
        self.write(self.image + 0x1C, 31 | 11 << 16)
        self.write(self.image + 0x24, 73 | 29 << 16)
        self.events = []
        # 受控投影为恒等映射，称号投递完毕即结束，省略后面的姓名、工会与段位文字。
        self.cpu.mem_write(0x548F70, b'\xc3')
        self.cpu.mem_write(0xBC8210, b'\x8b\x44\x24\x04\x8a\x0d'
                           + struct.pack('<I', self.manager + 0x100) + b'\x88\x08\xc3')
        for address in (0x4B5379, 0x4B4DEC, 0x4B58D5, 0x4B6088):
            self.cpu.mem_write(address, b'\xc9\xc3')
        for address, words in ((0xADABE0, 0), (0xAD79D0, 2), (0xAD9230, 4)):
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', words * 4))
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, words, begin=address, end=address)

    def observe(self, cpu, address, size, words):
        """分别采集动画对象、调色参数及调用方实际传入的绘制坐标和水平翻转字节。"""
        ani = cpu.reg_read(UC_X86_REG_ECX)
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        if address == 0xAD9230:
            _, x, y, flip = struct.unpack('<IiiI', cpu.mem_read(args, 4 * words))
            self.events.append(('draw', ani, x, y, flip & 255))
        elif address == 0xAD79D0:
            self.events.append(('mask', ani, self.read(args), self.read(args + 4)))
        else:
            self.events.append(('update', ani))

    def caption(self, mode, points, ani):
        """给 4B4B70 提交一条完整姓名记录，分支到称号处理后的首条指令即返回。"""
        self.write(0, 0)
        self.write(self.manager + 8, mode)
        self.write(self.user + 0x1DC, points)
        self.events.clear()
        self.call(0x4B4B70, 0, 427, 380, self.actor, self.user, ani)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.events

    def block(self, start, end, esi, edi=0, ebx=0, limit=500):
        """执行两条已定位的指令之间的原始分支，确保没有超时或跳入别的消费者。"""
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x400)
        self.cpu.reg_write(UC_X86_REG_ESI, esi)
        self.cpu.reg_write(UC_X86_REG_EDI, edi)
        self.cpu.reg_write(UC_X86_REG_EBX, ebx)
        self.cpu.emu_start(start, end, count=limit)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def apply_bonus(self, value):
        """只代替 BC8210 的单字节输入，模式 5 到队伍 +40 的赋值由原指令完成。"""
        self.write(self.manager + 0x100, value)
        self.cpu.mem_write(self.stack - 0x23, b'\x05')
        self.cpu.mem_write(self.stack - 0x11, b'\0')
        self.block(0x426333, 0x4263B6, self.party)

    def reserve(self):
        """聊天消息的原始高度设为零，539BFC 直接通过城镇虚表 +1B0 查询动画。"""
        self.write(self.manager, self.actor)
        self.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        return self.block(0x539BE7, 0x539C11, self.manager)


class NativeTitle(unittest.TestCase):
    """只观察原指令分支和参数，不在宿主重新实现客户端的显示逻辑。"""

    def test_first_update(self):
        """原 4B4B70 在首次显示前不启动动作。气球两份同时构建，首次播放各自起算。"""
        exe = OriginalRegenerationClock()
        # 保留 AD9BC0、ADABE0、AD5C10、ADA970、ADA280 及计时器，仅省略帧副本、音画与挂点。
        for address in (0xAE0AA0, 0xAD6AF0, 0xAD6380, 0xAD8560, 0x548F70):
            exe.cpu.mem_write(address, b'\xc3')
        exe.cpu.mem_write(0x6B3110, b'\xc2\x04\0')
        exe.cpu.mem_write(0xAD9230, b'\xc2\x10\0')
        for address in (0x4B5379, 0x4B58D5):
            exe.cpu.mem_write(address, b'\xc9\xc3')
        manager, user, image = exe.allocate(0x100), exe.allocate(0x300), exe.allocate(0x100)
        exe.write_i(0x108C6F0, manager)
        exe.write_i(0x1091FE8, 1)
        exe.write_i(0xFD1768, 0x3F800000)
        exe.write_i(exe.actor, 0xD0A8C4)
        exe.write_i(exe.actor + 0xB4, 0x12)
        exe.write_i(exe.actor + 0x15C, 101)

        def motion(clock):
            """两帧各 100 毫秒，原计时器处于可用状态，执行 ADE055 和城镇 4B8C4F 的调用。"""
            ani, frames = exe.allocate(0x170), exe.allocate(2 * 0x8C)
            for offset, value in ((8, 1), (0x10, 1), (0x18, 0), (0x20, 0), (0x28, 0)):
                exe.protect(ani + 0x20 + offset, value)
            exe.write_i(ani + 0x134, ani + 0x134)
            exe.write_i(ani + 0x104, 0x42C80000)
            exe.write_i(ani + 0x168, 2)
            exe.write_i(ani + 0x60, frames)
            exe.write_i(ani + 0x64, frames + 2 * 0x8C)
            for frame in (frames, frames + 0x8C):
                exe.write_i(frame, image)
                exe.write_i(frame + 0x2C, frame + 0x2C + 100)
                exe.write_i(frame + 0x78, -1)
                exe.write_i(frame + 0x7C, -1)
            exe.call(0xAD9BC0, [1], receiver=ani)
            if clock == 2:
                exe.call(0xBC3E90, [2], receiver=ani + 0x20)
            return ani

        title, stay, move = motion(2), motion(1), motion(1)
        exe.write_i(exe.actor + 0x700, title)
        for now, mode, balloon, frames, elapsed in (
                (10, 2, stay, (-1, 0, -1), (0, 0, 0)),
                (110, 2, stay, (-1, 1, -1), (0, 100, 0)),
                (155, 2, move, (-1, 1, 0), (0, 145, 0)),
                (160, 1, stay, (0, 1, 0), (0, 150, 5)),
                (265, 2, move, (0, 1, 1), (105, 255, 110)),
                (275, 1, stay, (1, 0, 1), (115, 265, 120))):
            exe.write_i(exe.clock_data + 4, now)
            exe.write_i(exe.clock_data + 8, now)
            exe.write_i(manager + 8, mode)
            exe.write_i(0, 0)
            exe.call(0xADABE0, [], receiver=balloon)
            selected = exe.call(0x4B2600, [], receiver=exe.actor)
            exe.call(0x4B4B70, [427, 380, exe.actor, user, selected])
            self.assertEqual(tuple(exe.read_i(a + 0xF8) for a in (title, stay, move)), frames)
            self.assertEqual(tuple(exe.call(0xBC3B90, [], receiver=a + 0x20)
                                   for a in (title, stay, move)), elapsed)

    def test_caption(self):
        """对比三种昵称类型、空装备、空帧表、空首图、奇数画布宽和缩放。"""
        exe = Title()
        ani = exe.motion
        for mode, y in ((0, 380 - 101 - 34 - 26), (1, 380 - 101 - 12 - 29 - 17)):
            self.assertEqual(exe.caption(mode, 0, ani), [('update', ani), ('draw', ani, 391, y, 0)])
            self.assertEqual(exe.caption(mode, 0, 0), [])
        for mode in (2, 3):
            self.assertEqual(exe.caption(mode, 300, ani), [])
        exe.write(0xFD1768, 0x3FC00000)
        self.assertEqual(exe.caption(1, 0, ani)[-1], ('draw', ani, 391, 171, 0))
        self.assertEqual(exe.read(0xFD1768), 0x3FC00000)
        exe.write(exe.frame, 0)
        self.assertEqual(exe.caption(1, 0, ani), [])
        exe.write(ani + 0x60, 0, 0)
        self.assertEqual(exe.caption(1, 0, ani), [])

    def test_identity(self):
        """覆盖有符号边界、未穿称号时的覆盖动画、退队后恢复和聊天留高。"""
        exe = Title()
        town_party = 0x2030800
        exe.write(0x1091FE0, town_party)
        exe.write(town_party + 0x60, exe.frame, exe.frame + 0x8C)
        self.assertEqual(exe.reserve(), 14)
        self.assertEqual(exe.caption(1, 300, 0)[0], ('update', exe.grades[2]))
        self.assertEqual(exe.reserve(), 14)
        exe.write(exe.actor + 0x700, exe.motion)
        for value in (0, 1, 2, 255, 0):
            exe.apply_bonus(value)
            self.assertEqual(exe.read(exe.party + 0x40), int(bool(value)))
            self.assertEqual(exe.reserve(), 30)
            source = exe.call(0x4B2600, exe.actor)
            self.assertEqual(source, town_party if value else exe.motion)
            b, c, d = exe.grades
            for points, ani in ((-1, source), (99, source), (100, b), (199, b),
                                (200, c), (299, c), (300, d), (0x80000000, source)):
                self.assertEqual(exe.caption(1, points, source),
                                 [('update', ani), ('draw', ani, 391, 221, 0)])
        exe.write(exe.actor + 0x700, 0)
        self.assertEqual(exe.reserve(), 14)
        exe.apply_bonus(1)
        self.assertEqual(exe.reserve(), 30)

    def test_store_gate(self):
        """原摊位对象的开张字节只跳过姓名和主称号，另行查询的聊天高度保持不变。"""
        exe = Title()
        shop, table, town = 0x2040000, 0x2041000, 0x2042000
        exe.write(exe.manager + 8, 1)
        exe.write(exe.actor + 0x700, exe.motion)
        for slot in (0x72C, 0x7F0):
            exe.write(exe.actor + slot, shop)
            for state in (0, 1, 2, 0):
                exe.events.clear()
                exe.write(0, 0)
                exe.call(0x49DE90, shop, state)
                exe.block(0x4B6B8E, 0x4B6BDB, exe.actor, 380, 427)
                self.assertEqual(exe.events, [] if state == 1 else [
                    ('update', exe.motion), ('draw', exe.motion, 391, 221, 0)])
                self.assertEqual(exe.reserve(), 30)
            exe.write(exe.actor + slot, 0)
        # 保留 4B16E0 中两个地点的完整比较和 49DE90，只省略摊位和人物的位置写入。
        exe.write(exe.actor + 0x7F0, shop)
        exe.write(0x108BDD8, exe.manager)
        exe.write(exe.manager + 0x24, town)
        exe.write(town + 0x7C, 1, town + 0x100)
        exe.write(town + 0x100, 0)
        exe.write(shop, table)
        exe.write(table + 0x8C, table + 0x400)
        exe.cpu.mem_write(table + 0x400, b'\xc2\x0c\0')
        exe.cpu.mem_write(exe.read(0xD0A8C4 + 0x1BC), b'\xc2\x08\0')
        for city, area, opened in ((2, 0, 0), (1, 1, 0), (1, 0, 1)):
            exe.call(0x49E0F0, shop, city, area, 785, 158)
            exe.call(0x4B16E0, exe.actor)
            self.assertEqual(exe.read(shop + 0x1D0), opened)
            exe.call(0x4B1780, exe.actor)
            self.assertEqual(exe.read(shop + 0x1D0), 0)

    def test_equipment(self):
        """战斗指针按装备首个自定义动作读取，队伍标记只对具有用户的对象生效。"""
        exe = Title()
        table, equip, items = 0x2040000, 0x2041000, 0x2042000
        exe.write(exe.actor, table)
        exe.write(table + 0x2C, 0x4A5CA0)
        exe.write(table + 0x764, table + 0x900)
        exe.cpu.mem_write(table + 0x900, b'\x8b\x81\xd0\x01\0\0\xc3')
        exe.write(exe.actor + 0xB4, 0x111)
        self.assertEqual(exe.call(0x4C6E60, exe.actor), 0)
        exe.write(exe.actor + 0x1DD8, equip)
        exe.write(equip, table)
        exe.write(table + 0x158, 0x45E540)
        self.assertEqual(exe.call(0x4C6E60, exe.actor), 0)
        exe.write(items, exe.motion, exe.motion + 0x200)
        exe.write(equip + 0x7A8, items, items)
        self.assertEqual(exe.call(0x4C6E60, exe.actor), 0)
        exe.write(equip + 0x7AC, items + 8)
        self.assertEqual(exe.call(0x4C6E60, exe.actor), exe.motion)
        self.assertEqual(exe.call(0x45E540, equip, 2), 0)
        exe.write(0x109224C, items + 0x100)
        exe.apply_bonus(1)
        self.assertEqual(exe.call(0x4C6E60, exe.actor), items + 0x100)
        exe.write(exe.actor + 0x1D0, 0)
        self.assertEqual(exe.call(0x4C6E60, exe.actor), exe.motion)

    def test_town_equipment(self):
        """原换装分支先释放旧动作，再按类型、用户、首项与空字符串判断是否构建新动作。"""
        exe = Title()
        equ, names, path = 0x2040000, 0x2041000, 0xD246AC
        exe.write(exe.stack - 0x10, equ)
        exe.write(equ + 0x668, 0xD24668)
        exe.write(names, path, 0xD24634)
        # 名称以普通指针提供。分配器返回指定空间，构造函数返回 this，时钟选择记录到 +20。
        exe.cpu.mem_write(0xB30C10, b'\x8b\x01\xc3')
        exe.cpu.mem_write(0x401E80, b'\xb8' + struct.pack('<I', exe.motion) + b'\xc3')
        exe.cpu.mem_write(0xADE330, b'\x89\xc8\xc2\x10\0')
        exe.cpu.mem_write(0xBC3E90, b'\x8b\x44\x24\x04\x89\x01\xc2\x04\0')
        exe.cpu.mem_write(0xADAE70, b'\xc3')
        exe.cpu.mem_write(0x402000, b'\xc3')
        for slot, points, count, name, expected in (
                (9, 0, 1, path, 0), (10, 0, 0, path, 0), (10, 0, 2, 0xD0A648, 0),
                (10, 100, 1, path, 0), (10, 99, 1, path, exe.motion)):
            exe.write(exe.user + 0x1DC, points)
            exe.write(equ + 0x98, names, names + count * 4)
            exe.write(names, name)
            exe.block(0x4B8B98, 0x4B8C54, exe.actor, ebx=slot)
            self.assertEqual(exe.read(exe.actor + 0x700), expected)
        self.assertEqual(exe.read(exe.motion + 0x20), 2)
        for slot, expected in ((9, exe.motion), (10, 0)):
            exe.block(0x4B8298, 0x4B82DA, exe.actor, ebx=slot)
            self.assertEqual(exe.read(exe.actor + 0x700), expected)

    def test_apc(self):
        """用原 DF1844 虚表执行战斗姓名入口，比较同组、异组、隐藏和缺少 AIC 资料。"""
        exe = Title()
        local, template, equip, items, table = 0x2040000, 0x2041000, 0x2042000, 0x2043000, 0x2044000
        exe.write(0x108BDD8, exe.manager)
        exe.write(exe.manager + 8, 1)
        exe.write(0x10DC134, local)
        exe.write(local, 0xDF1844)
        exe.write(exe.actor, 0xDF1844)
        exe.write(exe.actor + 0xB4, 0x11)
        # 仅将受保护整数字段的读取换成直接取值，保留 +34、+51C、+594、+764 和组号比较。
        exe.cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        exe.write(exe.actor + 0x3114, template, 1)
        exe.write(exe.actor + 0x1DD8, equip)
        exe.write(equip, table)
        exe.write(table + 0x158, 0x45E540)
        exe.write(equip + 0x7A8, items, items + 4)
        exe.write(items, exe.motion)
        for user, team, gauge, camouflage, y in (
                (0, 0, 0, 0, None), (exe.user, 0, 0, 0, 212), (exe.user, 1, 0, 0, 221),
                (exe.user, 1, 1, 0, 212), (exe.user, 1, 1, 1, None), (exe.user, 0, 0, 1, 212)):
            exe.events.clear()
            exe.write(template + 0xBD0, user)
            exe.write(template + 0xB44, gauge)
            exe.write(exe.actor + 0x47C, team)
            exe.write(exe.actor + 0x2134, camouflage)
            exe.block(0x4E6D43, 0x4E6D99, exe.actor, 380, 427)
            self.assertEqual(exe.events, [] if y is None else [
                ('update', exe.motion), ('draw', exe.motion, 391, y, 0)])

    def test_nickname_toggle(self):
        """执行 94F2F0 原手动与自动分支，只替换选项、按键查询和计时器外部读写。"""
        exe = Title()
        options, ui, keyboard, table = 0x2040000, 0x2041000, 0x2042000, 0x2043000
        exe.write(0x108C714, options)
        exe.write(0x116A528, keyboard)
        exe.write(exe.manager + 0x50, ui)
        exe.write(keyboard, table)
        exe.write(table + 0x14, table + 0x100)
        exe.cpu.mem_write(0xB2C480, b'\x8b\x01\xc2\x04\0')
        exe.cpu.mem_write(0xB47940, b'\x8b\x44\x24\x04\xc2\x04\0')
        exe.cpu.mem_write(table + 0x100, b'\x8b\x41\x04\xc2\x04\0')
        exe.cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        exe.cpu.mem_write(0xBC3B90, b'\x8b\x01\xc3')
        exe.cpu.mem_write(0xBC3CB0, b'\xc2\x04\0')
        exe.cpu.mem_write(0xBC3C70, b'\xc3')
        exe.cpu.mem_write(0xBC3BF0, b'\x8b\x44\x24\x04\x89\x41\x28\xc2\x08\0')
        exe.write(exe.manager + 8, 1)
        exe.write(exe.manager + 0x34, 5000)
        for manual, pressed, blocked, elapsed, mode in (
                (1, 0, 0, 5000, 1), (1, 1, 1, 5000, 1), (1, 1, 0, 0, 2),
                (1, 1, 0, 0, 1), (0, 1, 0, 4999, 1), (0, 0, 0, 5000, 2), (0, 0, 0, 5001, 1)):
            exe.write(options, manual)
            exe.write(keyboard + 4, pressed)
            exe.write(ui + 0x1A4, blocked)
            exe.write(exe.manager + 0xC, elapsed)
            exe.call(0x94F2F0, exe.manager)
            self.assertEqual(exe.read(exe.manager + 8), mode)
            self.assertEqual(exe.read(exe.manager + 0x34), 5000)

    def test_balloons(self):
        """原 ETC 的全部编号进入 4B61B0。待机、移动、朝向、透明度、前后景分别核验。"""
        exe = Title()
        pvf = Archive.open(ROOT / 'dnf-client' / 'Script.pvf')
        fields = decode(pvf.read('etc/titleballooninfo.etc'))[1].strip().splitlines()
        self.assertEqual((fields[0], fields[-1]), ('[title balloon info]', '[/title balloon info]'))
        rows = list(zip(*[iter(fields[1:-1])] * 6, strict=True))
        self.assertEqual(len(rows), 47)
        entries, pairs, physics = 0x2050000, 0x2051000, 0x2052000
        exe.write(0x108D8E4, entries, entries + 24 * len(rows))
        exe.write(0x1091FC8, pairs)
        exe.write(exe.actor + 0xC8, physics)
        exe.write(physics + 8, physics + 0x100)
        exe.write(physics + 0x108, physics + 0x200)
        # 水平速度查询只返回输入浮点数，运动方向枚举由原 4A69C0 计算。
        exe.cpu.mem_write(physics + 0x200, b'\xd9\x41\x50\xc2\x04\x00')
        checked = set()
        for i, (first, second, _, _, x, y) in enumerate(rows):
            stay = 0x2060000 + 0x400 * i
            move = stay + 0x200
            exe.write(entries + 24 * i, int(first), int(second), 0, 0, int(x), int(y))
            exe.write(pairs + 8 * i, stay, move)
            for item in (int(first), int(second)):
                if item == -1:
                    continue
                checked.add(item)
                for left in (False, True):
                    exe.write(physics + 0x3C, int(not left))
                    for speed in (-6, -5, 0, 5, 6):
                        exe.cpu.mem_write(physics + 0x58, struct.pack('<f', speed))
                        ani = move if abs(speed) > 5 else stay
                        flip = speed < 0 if ani == move else left
                        for pet, alpha in ((0, 255), (1, 128)):
                            exe.events.clear()
                            exe.call(0x4B61B0, 0, 0, 427, 380, exe.actor, item, 0, pet, alpha)
                            rise = 101 + int(y)
                            self.assertEqual(exe.events, [
                                ('update', ani), ('mask', ani, 0xFF000000, alpha << 24 | 0xFFFFFF),
                                ('draw', ani, 427 + (-int(x) if left else int(x)),
                                 380 - (max(120, rise) if pet else rise), int(flip)),
                            ])
        self.assertEqual(len(checked), 54)
        for after, item, alpha in ((1, 26029, 255), (0, 26029, 0), (0, -1, 255), (0, 26002, 255)):
            exe.events.clear()
            exe.call(0x4B61B0, 0, after, 427, 380, exe.actor, item, 0, 0, alpha)
            self.assertEqual(exe.events, [])

    def test_invalid_title(self):
        """把 26495 原始 ANI 交给 ADB420，检查模板失败、穿戴后的空首图、姓名更新和聊天留高。"""
        exe = Title()
        directory = 'equipment/character/common/title/'
        name = 'titleanimation/welcome_of_seria.ani'
        raw = Archive.open(ROOT / 'dnf-client/Script.pvf').read(directory + name)
        payload, template, path = 0x2040000, 0x2041000, 0x2042000
        exe.cpu.mem_write(payload, raw)
        exe.cpu.mem_write(path, (directory + name + '\0').encode('utf-16-le'))
        exe.cpu.mem_write(path + 0x200, (directory + '\0').encode('utf-16-le'))
        # 把 89AB20 的文件结果放入已经分配的输入缓冲。原帧向量、声明读取和错误分支全部执行。
        exe.write(0x1163A08, 7)
        exe.write(0x11639CC, payload)
        exe.write(0x116430C, 0x101)
        exe.write(0x107F5AC, 0x2043000)
        for addr in (0x405070, 0x8EFF70, 0xADA6A0, 0x46FF00, 0x470250, 0x2043000):
            exe.cpu.mem_write(addr, b'\xc3')
        exe.cpu.mem_write(0x899460, b'\xb0\x01\xc3')
        exe.cpu.mem_write(0x89AB20, b'\xb0\x01\xc3')
        exe.cpu.mem_write(0x402980, b'\xc2\x0c\0')
        rejected = []

        def observe_error(cpu, address, size, data):
            """记录原失败出口收到的参数编号和已消费字节数。"""
            rejected.append((cpu.reg_read(UC_X86_REG_EAX), cpu.reg_read(UC_X86_REG_EBX) - payload))

        exe.cpu.hook_add(UC_HOOK_CODE, observe_error, begin=0xADBFBE, end=0xADBFBE)
        self.assertEqual(exe.call(0xADE5A0, template, path, 0, 0, 0), template)
        self.assertEqual(rejected, [(0x6574, 11)])
        self.assertEqual(exe.read(template + 0x168) & 0x20, 0x20)
        # B3EFF0 以刚刚构造的模板替代缓存查找，保留 ADE330、ADDF90、ADB2F0 和城镇赋值。
        exe.cursor = 0x2090000
        exe.cpu.mem_write(0xB3EFF0, b'\xb8' + struct.pack('<I', template) + b'\xc2\x18\0')
        exe.cpu.mem_write(0xAD9BC0, b'\xc2\x04\0')
        exe.cpu.mem_write(0xADA4C0, b'\xc2\x1c\0')
        exe.cpu.mem_write(0xBC3E90, b'\xc2\x04\0')
        exe.cpu.mem_write(0x401E80, b'\xb8' + struct.pack('<I', exe.motion) + b'\xc3')
        exe.cpu.mem_write(0xB30C10, b'\x8b\x01\xc3')
        equ, names = 0x2044000, 0x2045000
        exe.write(exe.stack - 0x10, equ)
        exe.write(equ + 0x668, path + 0x200)
        exe.write(equ + 0x98, names, names + 4)
        exe.write(names, path + 2 * len(directory))
        exe.block(0x4B8B98, 0x4B8C54, exe.actor, ebx=10, limit=100000)
        ani = exe.read(exe.actor + 0x700)
        self.assertEqual(ani, exe.motion)
        self.assertEqual(exe.read(ani + 0x64) - exe.read(ani + 0x60), 71 * 0x8C)
        self.assertEqual(exe.read(exe.read(ani + 0x60)), 0)
        self.assertEqual(exe.caption(1, 0, ani), [])
        self.assertEqual(exe.reserve(), 30)

    def test_missing_pack(self):
        """让两个打开入口都报告失败，确认仍交回空包，并执行真正的 GetImage。"""
        exe = Title()
        pack = 0x2040000
        exe.write(0x116B2B4, exe.manager)
        exe.write(exe.manager + 0x98, exe.image)
        exe.write(0x107F5AC, pack + 0x200)
        exe.cpu.mem_write(pack + 0x200, b'\xc3')
        exe.cpu.mem_write(0xBAF2F0, b'\x31\xc0\xc2\x08\x00')
        exe.cpu.mem_write(0xBAF770, b'\x31\xc0\xc3')
        for kind in (0, 3):
            exe.write(pack + 0x90, kind)
            exe.write(exe.stack - 0x1C, 7)
            exe.write(exe.stack - 0x38, 7)
            self.assertEqual(exe.block(0xB3F7AA, 0xB3F830, 0, pack), pack)
            for frame in (0, 1, 546, -1):
                self.assertEqual(exe.call(0xBAC6E0, pack, frame), exe.image)


if __name__ == '__main__':
    unittest.main()
