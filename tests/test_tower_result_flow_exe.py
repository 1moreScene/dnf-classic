"""在原 x86 排名、奖励、翻牌与菜单函数上检查切换条件，不启动游戏进程。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDI,
                              UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows
from reference_npk import ROOT, decode_pixels, filename_key, parse_img, read_index


class TowerResult(OriginalGameWindows):
    """固定虚拟时钟和绘制、声音等外部接口，保留原窗口切段与每席翻牌逻辑。"""

    def __init__(self, limit):
        """建立排名、奖励、控件和副本的原字段，场景的 +308 是脚本规定的牌位数。"""
        super().__init__()
        self.rank, self.prize = 0x2020000, 0x2030000
        self.rank_root, self.prize_root = 0x2040000, 0x2040100
        self.buttons = [0x2040200, 0x2040300, 0x2040400]
        self.write(0x108C6F0, self.manager)
        self.write(self.manager + 0x190C, self.rank, self.prize)
        self.write(self.rank + 0x4C, self.rank_root)
        self.write(self.prize + 0x3C, self.prize_root)
        self.write(self.prize + 0x44, 0x2060000)
        self.write(self.prize + 0xDA8, *self.buttons)
        self.write(0x108BDD8, 0x2050000)
        self.write(0x2050048, 0x2050100)
        self.write(0x2050114, 0x2050200)
        self.write(0x2050294, 0x2050300)
        self.write(0x2050608, limit)
        self.write(0x108C6CC, 0)
        self.write(0x116A524, 0x2040500)
        for control in (self.rank_root, self.prize_root, *self.buttons, 0x2040500):
            self.write(control, 0x2040600)
            self.write(control + 0x10, 0x101)
        self.write(0x2040610, 0x2040700)
        self.write(0x204064C, 0x2040700, 0x2040710, 0x2040720)
        self.write(0xD0128C, 0x2040710)
        self.write(0x107F5AC, 0x2040710)
        # 时间、控件显隐、图像、数字、文本和声音由测试环境接收，记录每次调用实参。
        self.events = []
        self.time = 0
        for address, pop in {
                0xBC3B90: 0, 0xBC3C70: 0, 0xBC3BF0: 8, 0xBC3CB0: 4,
                0x2040700: 4, 0x2040710: 0, 0x2040720: 16,
                0xBAC6E0: 4, 0xBB1B10: 4, 0xBCBBE0: 36, 0xBCBC60: 40, 0xBCBAF0: 12,
                0xBA9E40: 0, 0xBA9EB0: 0, 0xB2EB90: 0, 0xA5BD20: 20, 0xBB6D10: 16,
                0xB3CA20: 4, 0xB3CB00: 8, 0xB3DB10: 0,
                0x4498C0: 0, 0x449910: 0, 0xACAB30: 0,
                0xAC9970: 4, 0xAC9A90: 4, 0xAC9F00: 4}.items():
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.sink, begin=address, end=address)
        self.call(0xACCBD0, self.prize, 0)
        self.call(0xACACB0, self.rank, 1)

    def sink(self, cpu, address, size, data):
        """截取绘制和消息参数，图像仅提供原第 8 帧宽度和第 3 帧高度。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xBCBBE0:
            args = struct.unpack('<3I3f3I', cpu.mem_read(sp + 4, 36))
        elif address == 0xBCBC60:
            args = struct.unpack('<3I2f', cpu.mem_read(sp + 4, 20))
        elif address == 0xB3CB00:
            pointer, length = struct.unpack('<2I', cpu.mem_read(sp + 4, 8))
            args = tuple(cpu.mem_read(pointer, length))
        else:
            args = struct.unpack('<4I', cpu.mem_read(sp + 4, 16))
        self.events.append((address, *args))
        if address == 0xBC3B90:
            cpu.reg_write(UC_X86_REG_EAX, self.time)
        elif address == 0xBAC6E0:
            frame = 0x2060000 + 0x40 * args[0]
            self.cpu.mem_write(frame + 0x1C, struct.pack('<HH', 147, 29))
            cpu.reg_write(UC_X86_REG_EAX, frame)
        elif address == 0xB2EB90:
            cpu.reg_write(UC_X86_REG_EAX, 0x207B000 if args[0] == 868 else args[0])

    def run_frame(self, rank, age):
        """依次调用一次根控件绘制，读取这次处理后的段号，时长以本段起点为零。"""
        self.events.clear()
        self.time = age
        if rank:
            self.call(0xACB070, self.rank, self.rank_root)
        else:
            self.call(0xACCEE0, self.prize, self.prize_root)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.read((self.rank if rank else self.prize) + 4)

    def issue(self, count, experience, rights):
        """由通知消费者设置一席的发牌数、个人经验和资格，使用空奖以隔离装备构造。"""
        seat = self.call(0x4230C0, self.prize, 0)
        self.call(0x423090, seat, 0)
        for index in range(count):
            card = self.call(0x4230A0, seat, index)
            self.call(0xACBF90, card, -1, 0)
        self.call(0xACB580, self.prize, experience)
        self.call(0x4230E0, self.prize, 1)
        self.call(0x4230F0, self.prize, rights)


class PrizeControls(TowerResult):
    """由原界面构造金币、普通装备的卡槽和姓名样式，保留实际的文本对齐及头像裁剪。"""

    def __init__(self, item_name='破损的铁剑'):
        """提供一名在场角色、装备 27000 的脚本字段和字体测宽接口。"""
        super().__init__(10)
        self.trace = []
        self.widths = {}
        self.write(0x108C6CC, 0x2070000)
        self.write(0x2070010, 0x2071000)
        self.write(0x2071284, 0x2072000, 0x2073000)
        self.write(0x10DC134, 0x2073000)
        self.write(0x2072000, 0xD0A8C4)
        self.write(0x20721F4, 0x2074000)
        # 由职业 0 的原初始化分支提供头像偏移，再由 4B4860 合成裁剪矩形与待机脚点。
        self.cpu.reg_write(UC_X86_REG_EDI, 0x2072000)
        self.cpu.reg_write(UC_X86_REG_ESI, 0)
        self.cpu.reg_write(UC_X86_REG_EAX, 0)
        self.cpu.emu_start(0x4B4212, 0x4B42A3, count=32)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x4B42A3
        self.write(0x1087284, 0x2075000)
        self.write(0x2075000, 0x2075100)
        self.write(0x2075124, 0x2075200)
        self.write(0x2075154, 0x2075300)
        self.write(0x2040500, 0xEE4994)
        self.write(0x108C66C, 0x2076000)
        self.write(0x2077014, 0)
        self.write(0x2077068, 1)
        self.write(0x108C65C, 0x2078000)
        self.write(0x2078000, 0x2078100)
        self.write(0x2078110, 0x2078200)
        self.write(0x2C, 0x3000)
        self.write(0x12C5338, 0)
        self.write(0x3000, 0x2079000)
        for at, value in [(0x207B000, '金币'), (0x207B200, '测试角色'), (0x207B400, item_name),
                          (0x207B600, 'Item/weapon/swordman/sswd.img')]:
            self.cpu.mem_write(at, (value + '\0').encode('utf-16le'))
        for address, pop in {
                0xB3FAD0: 4, 0xB30C10: 0, 0x4843A0: 0, 0x59DE80: 0, 0xC5BA03: 0,
                0x401280: 0, 0x4012D0: 0, 0xAD89C0: 20, 0x401080: 16,
                0x2075200: 8, 0x2075300: 24, 0x2078200: 4}.items():
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
        for address in (0xB3FAD0, 0xB30C10, 0x4843A0, 0x59DE80, 0xC5BA03, 0x401280,
                        0xAD89C0, 0x401080, 0x2075200, 0x2075300, 0x2078200,
                        0xBCBBE0, 0xB97D60, 0x4B4860):
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=address, end=address)
        self.call(0xACCBD0, self.prize, 0)
        self.seat = self.call(0x4230C0, self.prize, 0)
        self.call(0x423090, self.seat, 0)
        self.call(0x4230E0, self.prize, 1)
        for index, (item, extra) in enumerate([(0, 4774), (27000, 500)]):
            card = self.call(0x4230A0, self.seat, index)
            self.call(0xACBF90, card, item, extra)
            self.write(card, 4)
        self.call(0xACCBD0, self.prize, 5)

    def wide(self, pointer):
        """读取调用时已经完成截断及拼接的 UTF-16 文本。"""
        return bytes(self.cpu.mem_read(pointer, 128)).decode('utf-16le', 'replace').split('\0')[0]

    def record(self, cpu, address, size, data):
        """只替换脚本查表、系统格式化、字体测量和绘制终点，记录原控件及实际文字落笔点。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        a, b, c, d, e, f = struct.unpack('<6I', cpu.mem_read(sp + 4, 24))
        if address == 0xB3FAD0:
            cpu.reg_write(UC_X86_REG_EAX, 0x2077000 if receiver == 0x2076000 and a == 27000 else 0)
        elif address == 0xB30C10:
            values = {0x20731DC: 0x207B200, 0x20776D8: 0x207B400, 0x2077064: 0x207B600}
            cpu.reg_write(UC_X86_REG_EAX, values[receiver])
        elif address in (0x4843A0, 0x59DE80, 0xC5BA03, 0x2078200):
            cpu.reg_write(UC_X86_REG_EAX, 0)
        elif address == 0x401080:
            pattern = self.wide(c)
            args = (self.wide(self.read(d)), self.read(d + 4))
            self.trace.append(('format', pattern, *args))
            cpu.mem_write(a, (pattern % args + '\0').encode('utf-16le'))
        elif address == 0x4B4860:
            self.trace.append(('avatar', a, b, c, d, e))
        elif address == 0x401280:
            self.trace.append(('clip', a, b, c, d))
        elif address == 0xAD89C0:
            self.trace.append(('pose', b, c))
        elif address == 0xBCBBE0 and self.read(sp) == 0xACC6C8:
            self.trace.append(('icon', a, b, (c - 0x2060000) // 0x40, d, e))
        elif address == 0x2075200:
            cpu.reg_write(UC_X86_REG_EAX, self.widths[self.wide(a)])
        elif address == 0xB97D60:
            style = struct.unpack('<BBHHBB', cpu.mem_read(self.read(receiver + 0x34), 8))
            self.trace.append(('control', a, b, self.wide(d), style))
        elif address == 0x2075300:
            self.trace.append(('text', b, c, self.wide(f), e, d))


class TestTowerFlow(unittest.TestCase):
    """通知先于画面到齐、死亡之塔中途失败和迷妄之塔的较短牌列。"""

    def test_rank(self):
        """157 和 158 的赋值不能跳过剩下的排名显示。"""
        m = TowerResult(10)
        self.assertEqual(m.run_frame(True, 499), 1)
        self.assertEqual(m.run_frame(True, 500), 2)
        m.issue(4, 0, 1)
        for stage, duration in [(2, 800), (3, 1200), (4, 3000), (5, 1499)]:
            self.assertEqual(m.run_frame(True, duration - 1), stage)
            self.assertEqual(m.read(m.prize + 4), 0)
            self.assertEqual(m.run_frame(True, duration), stage + 1 if stage < 5 else 0)
        self.assertEqual(m.read(m.prize + 4), 2)

    def test_reward(self):
        """原函数按副本上限遍历槽位，只让实际收到的槽依次开牌，最后才显示经验和菜单。"""
        for limit, cards, duration, experience, rights in [(10, 4, 2600, 0, 0), (5, 5, 2200, 120, 1)]:
            with self.subTest(limit=limit):
                m = TowerResult(limit)
                m.issue(cards, experience, rights)
                m.call(0xACCBD0, m.prize, 2)
                for stage, end in [(2, 800), (3, 1000)]:
                    self.assertEqual(m.run_frame(False, end - 1), stage)
                    self.assertEqual(m.run_frame(False, end), stage + 1)
                self.assertEqual(m.run_frame(False, 0), 4)
                self.assertEqual(sum(e[0] == 0xBCBBE0 and e[3] == 0x20601C0 for e in m.events), limit)
                for age in range(100, duration, 100):
                    self.assertEqual(m.run_frame(False, age), 4)
                self.assertEqual(m.run_frame(False, duration - 1), 4)
                self.assertEqual(m.run_frame(False, duration), 5)
                self.assertEqual(sum(e[0] == 0xBCBBE0 and e[3] == 0x20601C0 for e in m.events), limit - cards)
                self.assertEqual(m.run_frame(False, 239), 5)
                self.assertNotIn(0xBB6D10, [e[0] for e in m.events])
                self.assertEqual(m.run_frame(False, 240), 5)
                self.assertIn((0xBB6D10, 454, 419, experience, 255), m.events)
                for stage, end in [(5, 2000), (6, 1200)]:
                    self.assertEqual(m.run_frame(False, end - 1), stage)
                    self.assertEqual(m.run_frame(False, end), stage + 1)
                self.assertEqual([m.read(b + 0x11) & 255 for b in m.buttons], [rights, rights, 1])
                self.assertEqual([m.read(b + 0x18) for b in m.buttons], [76, 106, 136])
                self.assertEqual([e[1:4] for e in m.events if e[0] == 0xA5BD20],
                                 [] if rights else [(7513, 0xFF9BC8E6, 16)])

    def test_background(self):
        """从实际挂载包读取两张预载底图，把原尺寸和偏移交给原绘制器的空帧检查。"""
        m = TowerResult(10)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for frame, owner, pack in [(1, 0x440607, 'dungeon_monsters_v2.npk'), (33, 0x440727, 'dungeon_finale.npk')]:
            name = bytes(m.cpu.mem_read(m.read(owner), 100)).decode('utf-16le').split('\0')[0]
            path = ROOT / 'dnf-client/ImagePacks2' / pack
            with path.open('rb') as source:
                entries = read_index(source, path.stat().st_size, key)
                entry = next(e for e in entries if e['path'].lower() == name.lower())
                source.seek(entry['offset'])
                data = parse_img(source.read(entry['bytes']))['frames'][frame]
            geometry = tuple(data[k] for k in ('width', 'height', 'trim_x', 'trim_y', 'canvas_width', 'canvas_height'))
            self.assertEqual(geometry, (1, 1, 0, 0, 0, 0))
            ptr = 0x2060000 + 0x40 * frame
            m.write(ptr + 4, 1)
            m.cpu.mem_write(ptr + 0x1C, struct.pack('<6H', *geometry))
            self.assertEqual(m.call(0xB967B0, ptr) & 255, 0)

    def test_reward_panel(self):
        """两塔用同一张完整底框。核对图集像素、原绘制参数、淡入淡出和实际覆盖的槽位。"""
        path = ROOT / 'dnf-client/ImagePacks2/dungeon_tower_sprite_interface1.npk'
        with path.open('rb') as source:
            entries = read_index(source, path.stat().st_size, filename_key(ROOT / 'raw-exe/DNF.exe'))
            entry = next(e for e in entries if e['path'].lower() == 'sprite/interface/deathtower_reward.img')
            source.seek(entry['offset'])
            raw = source.read(entry['bytes'])
        image = parse_img(raw)
        panel = image['frames'][8]
        self.assertEqual(tuple(panel[k] for k in ('color', 'width', 'height', 'trim_x', 'trim_y')),
                         (16, 147, 318, 0, 0))
        self.assertEqual(image['frames'][3]['height'], 29)
        self.assertEqual(image['frames'][7]['height'], 29)
        _, pixels = decode_pixels(raw, image, 8)
        # 迷妄之塔最后一个槽占 y=208…236。底框起始 y=79，蓝色下沿在本帧第 315 行。
        for row in range(237 - 79, 315):
            start = row * panel['width'] + 4
            self.assertEqual(pixels[start * 4:(start + 139) * 4], b'\0\0\0\xff' * 139)
        for limit in (5, 10):
            with self.subTest(limit=limit):
                m = TowerResult(limit)
                m.issue(0, 0, 1)
                m.call(0xACCBD0, m.prize, 3)
                # 零张实发，未发的各槽均可见。阶段 6 先绘上次保存的透明度再更新。
                for age, stage, color in [(500, 3, 0x7FFFFFFF), (1000, 4, 0xFFFFFFFF),
                                          (0, 5, 0xFFFFFFFF), (800, 5, 0xFFFFFFFF),
                                          (2000, 6, 0xFFFFFFFF), (500, 6, 0xFFFFFFFF),
                                          (510, 6, 0x7FFFFFFF)]:
                    self.assertEqual(m.run_frame(False, age), stage)
                    # ACB440 的混合模式 2 已结束，下一次 ACD04B 开始画经验条。
                    end = next(i for i, e in enumerate(m.events) if e[0] == 0xBA9EB0)
                    start = next(i for i, e in enumerate(m.events) if i > end and e[0] == 0xBA9E40)
                    draws = [e for e in m.events[end + 1:start] if e[0] in (0xBCBBE0, 0xBCBC60)]
                    self.assertEqual(draws[1], (0xBCBBE0, 249, 79, 0x2060200, 1., 1., 0., color,
                                                0x4F800000, 0x4F800000))
                    self.assertEqual([e[3] for e in draws], [0x2060000, 0x2060200, 0x2060040]
                                     + [0x20601C0] * limit)
                    self.assertEqual([e[1:3] for e in draws[3:]], [(254, 84 + i * 31) for i in range(limit)])

    def test_card_scale(self):
        """逐段检查第一张牌翻面的实际帧号和纵向缩放，后半段除数仍为 100。"""
        m = TowerResult(10)
        m.issue(1, 0, 1)
        m.call(0xACCBD0, m.prize, 3)
        self.assertEqual(m.run_frame(False, 1000), 4)
        self.assertEqual(m.run_frame(False, 1200), 4)
        for t, frame, scale in [(1201, 3, 0.98), (1225, 3, 0.5), (1250, 3, 0.0),
                                (1251, 4, 0.01), (1275, 4, 0.25), (1300, 4, 0.5)]:
            self.assertEqual(m.run_frame(False, t), 4)
            event, = [e for e in m.events if e[0] == 0xBCBC60]
            self.assertEqual(event[1:5], (254, 84, 0x2060000 + frame * 0x40, 1.0))
            self.assertAlmostEqual(event[5], scale)

    def test_prize_controls(self):
        """走原席位、卡、头像、文字入口，确认金币与普通装备的实际绘制调用和文字对齐。"""
        m = PrizeControls()
        # 受控测宽含奇数和偶数，检查 BC76D0 对齐的舍入方向，不模拟字体栅格化。
        m.widths = {'测试角色': 48, '金币 4774': 54, '破损的铁剑': 61}
        self.assertEqual(m.run_frame(False, 700), 5)
        style = (0, 1, 200, 1, 1, 0)
        full = 0xFFFFFFFF
        scale = 0x3F35C28F
        self.assertEqual(m.trace, [
            ('avatar', 261, 50, 16, 16, full),
            ('clip', 261, 50, 277, 66),
            ('pose', 259, 150),
            ('control', 233, 53, '测试角色', style),
            ('text', 309, 53, '测试角色', 1, full),
            ('icon', 255, 85, 10, scale, scale),
            ('format', '%s %d', '金币', 4774),
            ('control', 234, 93, '金币 4774', style),
            ('text', 307, 93, '金币 4774', 1, full),
            ('icon', 255, 116, 1, scale, scale),
            ('control', 234, 124, '破损的铁剑', style),
            ('text', 303, 124, '破损的铁剑', 1, full),
        ])
        # 只改变字体报告的文字宽度，原控件原点与文字纵坐标应保持不变。
        m.widths = dict.fromkeys(m.widths, 90)
        m.trace.clear()
        m.run_frame(False, 900)
        self.assertEqual([e[1:3] for e in m.trace if e[0] == 'text'], [(288, 53), (289, 93), (289, 124)])

    def test_long_prize_name(self):
        """用重名字符检验 ACC0F0 从第十个字符开始查找截断点，再把结果交给同一居中绘制器。"""
        for source, label in [('0123456789A', '0123456789A'), ('0123456789AB', '0123456789..'),
                              ('01234567899B', '012345678..')]:
            with self.subTest(source=source):
                m = PrizeControls(source)
                m.widths = {'测试角色': 48, '金币 4774': 54, label: 75}
                self.assertEqual(m.run_frame(False, 700), 5)
                self.assertEqual(m.trace[-1], ('text', 296, 124, label, 1, 0xFFFFFFFF))

    def test_icon_pivot(self):
        """BCBBE0 从像素宽高取中心，截取虚表 +A0 入参对比画布相同、裁剪不同的两张图。"""
        m = OriginalGameWindows()
        image = 0x2040000
        m.write(image, 0xEE62EC)
        for size in (28, 25):
            m.cpu.mem_write(image + 0x1C, struct.pack('<6H', size, size, 0, 0, 28, 28))
            m.write(m.stack, m.stop, 255, 85, image, 0x3F35C28F, 0x3F35C28F, 0, -1, 0x4F800000, 0x4F800000)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0xBCBBE0, 0xB96EF0, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xB96EF0)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(struct.unpack('<2f', m.cpu.mem_read(sp + 0x24, 8)), (size // 2, size // 2))

    def test_eplp(self):
        """ACB590 仅对悬停去重和节流，缺票时保留回城命令。"""
        m = TowerResult(10)
        for permit in (0, 1):
            m.call(0xACCBD0, m.prize, 0)
            m.call(0x4230F0, m.prize, permit)
            m.call(0xACCBD0, m.prize, 7)
            for age, kind, choice, allowed in [
                    (499, 2, 2, False), (500, 2, 2, True), (1000, 2, 2, False),
                    (0, 1, 0, permit), (0, 1, 1, permit), (0, 1, 2, True)]:
                m.time = age
                m.events.clear()
                m.call(0xACB590, m.prize, choice, kind)
                sent = [(e[0], e[1]) for e in m.events if e[0] in (0xB3CA20, 0xB3CB00)]
                self.assertEqual(sent, [(0xB3CA20, 75), (0xB3CB00, kind), (0xB3CB00, choice)] if allowed else [])

    def test_score(self):
        """保留原设置和场景类型分支，检查普通地下城和两塔是否调用评分绘制。"""
        for mode, enabled, drawn in [(3, True, True), (3, False, False), (10, True, False)]:
            m = OriginalGameWindows()
            m.cpu.mem_write(0xB2C480, b'\xb8' + struct.pack('<I', enabled) + b'\xc2\x04\x00')
            m.cpu.mem_write(0x402180, b'\xb8' + struct.pack('<I', mode) + b'\xc3')
            m.cpu.mem_write(0x54CCE0, b'\xc3')
            m.write(0x108BDD8, m.manager)
            m.write(m.manager + 0x2C, 0x2030000)
            m.write(0x2030014, 0x2040000)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0xA4B5DE, 0xA4B618, count=60)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xA4B618)
            self.assertEqual(m.read(m.stack - 4) == 0xA4B618, drawn)
