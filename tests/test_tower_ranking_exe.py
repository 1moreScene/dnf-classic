"""在 Unicorn 的私有映像内运行 Citris-60 两塔成绩窗口，截取原调用参数。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EIP, UC_X86_REG_ESP)

from reference_dungeon_exe import DungeonMachine
from reference_npk import ROOT, filename_key, read_index, parse_img, resolve


class OriginalRanking(DungeonMachine):
    """替换外部计时、设备与字符串资源，保留原状态判断、数字测宽和绘制顺序。"""

    def __init__(self):
        """初始化窗口、表项、字体及角色存储，复用原始虚表对应的公开入口。"""
        super().__init__()
        self.events = []
        self.window = self.owner
        self.control = self.obj + 0x100
        self.device = self.obj + 0x200
        self.actor = self.obj + 0x400
        self.user = self.obj + 0x800
        self.preview = self.obj + 0x1000
        self.party = self.obj + 0x2000
        self.frames = self.obj + 0x3000
        self.write_i(self.window + 0x4C, self.control)
        self.write_i(self.window + 0x58, self.frames)
        self.write_i(self.window + 0x5C, self.frames + 0x1000)
        self.write_i(self.window + 0xA8, 255)
        self.write_i(0x108C6F0, self.vector)
        self.write_i(0x116A524, self.device)
        self.write_i(self.device, self.table)
        self.write_i(self.control, self.table)
        self.write_i(0x108C6BC, self.vector + 0x3000)
        self.write_i(self.vector + 0x302C, self.user)
        self.write_i(0x10DC134, self.actor)
        self.write_i(self.actor, 0xDF1844)
        self.write_i(self.actor + 0x15C, 97)
        self.write_i(self.user + 0x284, self.preview)
        self.write_i(self.preview, 0xD0A8C4)
        self.write_i(0x108C6CC, self.party)
        self.write_i(self.party + 0x14, self.user)
        self.write_i(self.party + 0x1C, self.user + 0x400)
        self.write_i(self.user + 0x684, self.preview)
        self.write_i(self.user + 0x688, self.actor)
        self.stub(0xBC3C70, 0)
        self.stub(0xBC3BF0, 2)
        self.stub(0xBE9320, 0)
        self.stub(0x4498C0, 0, "sound", 1)
        self.stub(0x449910, 0)
        self.stub(0xACCBD0, 1, "reward")
        self.stub(0xBA9E40, 0, "blend", 2)
        self.stub(0xBA9EB0, 0, "restore", 1)
        self.stub(0x401280, 0, "clip", 4)
        self.stub(0x4012D0, 0)
        self.stub(0xBCBBE0, 9, "draw")
        self.stub(0xBCBC60, 10, "scaled")
        self.stub(0xB305F0, 0, "format", 4)
        self.stub(0xADABE0, 0)
        self.stub(0xAD8760, 10, "rest")
        self.stub(0x4B4860, 5, "party")
        self.cpu.mem_write(0xB30C10, b'\xb8' + struct.pack('<I', self.vector + 0x5000) + b'\xc3')
        self.cpu.mem_write(self.vector + 0x5000, "我\0".encode("utf-16le"))
        self.cpu.mem_write(0xB2EB90, bytes.fromhex("8b442404 c3"))
        self.cpu.mem_write(0xBAC6E0, bytes.fromhex("8b442404 c1e006 01c8 c20400"))
        self.stub(0xC5CD26, 0)
        self.cpu.hook_add(UC_HOOK_CODE, self.itow, begin=0xC5CD26, end=0xC5CD26)
        for offset, count, name in ((0x10, 1, "open"), (0x4C, 1, None), (0x50, 0, None), (0x54, 4, "text")):
            self.write_i(self.table + offset, self.code + 0x300 + offset)
            self.stub(self.code + 0x300 + offset, count, name)
        for row in [0xD8, *range(0x188, 0x4F8, 0xB0)]:
            for slot in range(4):
                self.member(row, slot, "", 255)
        self.fixed_clock(0)

    def itow(self, cpu, address, size, data):
        """替换依赖操作系统的 CRT 整数转宽字符，补零和字符转帧号仍执行原 BB69F0。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        assert self.read_i(sp + 12) == 10
        cpu.mem_write(self.read_i(sp + 8), (str(self.read_i(sp + 4)) + "\0").encode("utf-16le"))

    def name_to_wide(self, cpu, address, size, data):
        """B3E570 仍由原 BC82A0 和 BC82F0 读长度与内容，仅替换本地代码页转换。"""
        src = self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
        text = bytes(cpu.mem_read(src, 256)).split(b"\0", 1)[0].decode("gbk")
        cpu.mem_write(self.vector + 0x6000, (text + "\0").encode("utf-16le"))

    def receive(self, body):
        """从 42A941 运行至公共返回点，日志及本地字符集接口用桩代替。"""
        self.write_i(self.vector + 0x190C, self.window)
        self.write_i(self.vector + 0x1910, self.window + 0x800)
        self.write_i(0x107F5AC, self.code + 0x800)
        self.stub(self.code + 0x800, 0)
        self.cpu.mem_write(0xB70FE0, b'\xb8' + struct.pack('<I', self.vector + 0x5800) + b'\xc3')
        self.cpu.mem_write(0xB71190, b'\xb8' + struct.pack('<I', self.vector + 0x6000) + b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, self.name_to_wide, begin=0xB71190, end=0xB71190)
        self.stub(0xB71040, 0)
        self.write_i(0x118C750, self.vector + 0x7000)
        self.write_i(0x118C754, len(body))
        self.cpu.mem_write(self.vector + 0x7000, body)
        self.cpu.reg_write(UC_X86_REG_EBX, 0)
        self.cpu.reg_write(UC_X86_REG_EBP, self.bp)
        self.cpu.reg_write(UC_X86_REG_ESP, self.bp - 0x4000)
        self.cpu.emu_start(0x42A941, 0x43841E, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x43841E
        assert self.read_i(0x118C754) == 0

    def member(self, row, slot, text, job):
        """按 423040、423060 的短字符串布局准备指定席位。"""
        base = self.window + row + slot * 0x2C
        self.cpu.mem_write(base + 4, (text + "\0").encode("utf-16le"))
        self.write_i(base + 0x14, len(text))
        self.write_i(base + 0x18, 7)
        self.write_i(base + 0x1C, job)

    def stub(self, address, pop, name=None, count=None):
        """替换一个外部调用并按其原调用约定截取压栈值。"""
        self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop * 4))
        if name:
            self.cpu.hook_add(UC_HOOK_CODE, self.capture, (name, pop if count is None else count),
                              begin=address, end=address)

    def capture(self, cpu, address, size, spec):
        """在桩返回前采集参数，图像保留资源索引、位置和 ARGB 透明度。"""
        name, count = spec
        sp = cpu.reg_read(UC_X86_REG_ESP)
        args = tuple(self.read_i(sp + 4 + 4 * i) for i in range(count))
        if name == "open":
            self.write_i(self.control + 0x10, args[0])
        if name in ("draw", "scaled"):
            args = (*args[:2], (args[2] - self.frames) // 64, args[6] >> 24 & 255, *args[3:5])
        if name == "sound":
            args = (bytes(cpu.mem_read(args[0], 48)).decode("utf-16le", "replace").split("\0")[0],)
        self.events.append((name, *args))

    def allocate(self, cpu, address, size, data):
        """在私有空页上为窗口的五个数字对象和各自的字符缓冲区分配空间。"""
        amount = self.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
        cpu.reg_write(UC_X86_REG_EAX, self.heap)
        self.heap += (amount + 3) & ~3
        assert self.heap < self.owner_table + 0x2000

    def draw_setup(self):
        """用已打包的 Citris-60 IMG 几何初始化 BAC6E0 的返回值，让原 BB6AC0、BB6D10 测宽和绘制。"""
        path = ROOT / "dnf-client/ImagePacks2/dungeon_tower_sprite_interface1.npk"
        with path.open("rb") as stream:
            entries = read_index(stream, path.stat().st_size, filename_key(ROOT / "raw-exe/DNF.exe"))
            frame = next(row for row in entries if row["path"].lower().endswith("deathtower_rank.img"))
            stream.seek(frame["offset"])
            img = parse_img(stream.read(frame["bytes"]))
        for index in range(len(img["frames"])):
            _, frame = resolve(img, index)
            for field, offset in (("width", 0x1C), ("height", 0x1E), ("canvas_width", 0x24), ("canvas_height", 0x26)):
                self.cpu.mem_write(self.frames + index * 64 + offset, struct.pack("<H", frame[field]))
        self.heap = self.owner_table + 0x1000
        for addr in (0x401E80, 0xC487F8):
            self.stub(addr, 0)
            self.cpu.hook_add(UC_HOOK_CODE, self.allocate, begin=addr, end=addr)
        self.run(0xACAE1A, 0xACB048, edi=-1)

    def invoke(self, address, argument, ms=0):
        """只调用一个窗口方法，要求它在指令预算内正常返回。"""
        self.events.clear()
        self.write_i(self.vector + 0x2000, ms)
        self.cpu.reg_write(UC_X86_REG_ECX, self.window)
        self.cpu.reg_write(UC_X86_REG_ESP, self.bp)
        self.write_i(self.bp, self.stop)
        self.write_i(self.bp + 4, argument)
        self.cpu.emu_start(address, self.stop, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return list(self.events)


class TowerRankingExeTest(unittest.TestCase):
    """分开验证时间推进、标题、分秒和榜单分支。"""

    def test_packet(self):
        """原 156 对首行人数和整榜准备标志独立处理，第二行新增一席不会改变第一行人数。"""
        for best, last_floor in [(0, 99), (1, 100)]:
            m = OriginalRanking()
            data = struct.pack("<IIBIB", 712345, 25, 1, 7, best)
            for i in range(-best, 5):
                for slot in range(4):
                    name = "甲".encode("gbk") if slot <= i + 1 else b""
                    data += struct.pack("<I", len(name)) + name + bytes([slot, 0])
                data += struct.pack("<HII", last_floor if i == 4 else 20 - i, 67000, 3)
            m.receive(data)
            self.assertEqual(m.read_i(m.window + 4), 1)
            self.assertEqual(m.read_i(m.window + 0xC4) & 0xFFFF, 0x100 + best)
            self.assertEqual(m.read_i(m.window + 0xF8), best * 21)
            self.assertEqual(m.read_i(m.window + 0xD4), 2)
            self.assertEqual(m.read_i(m.window + 0x4F8) & 255, int(last_floor == 100))
            self.assertEqual(m.read_i(m.window + 0xC8), 25)
            self.assertEqual(m.read_i(m.window + 0xCC), 712345)
            self.assertEqual(m.read_i(m.window + 0xD0), 7)
            self.assertIn(("sound", "M_RESULT"), m.events)

    def test_stages(self):
        """原状态方法在分界点才启动下一段，即使奖励已到也要走完第五段。"""
        m = OriginalRanking()
        for addr, name in [(0xAC9880, "back"), (0xAC9970, "title"),
                           (0xAC9F00, "score"), (0xAC9A90, "top")]:
            m.stub(addr, 1, name)
        self.assertIn(("sound", "M_RESULT"), m.invoke(0xACACB0, 1))
        for state, duration in enumerate([500, 800, 1200, 3000, 1499], 1):
            if state in (2, 3):
                events = m.invoke(0xACB070, m.control, 400)
                self.assertIn(("back" if state == 2 else "title", 127), events)
            if state == 5:
                self.assertIn(("title", 255), m.invoke(0xACB070, m.control, 750))
                self.assertIn(("title", 127), m.invoke(0xACB070, m.control, 751))
            self.assertNotIn(("reward", 2), m.invoke(0xACB070, m.control, duration - 1))
            self.assertEqual(m.read_i(m.window + 4), state)
            events = m.invoke(0xACB070, m.control, duration)
            self.assertEqual(m.read_i(m.window + 4), (state + 1) % 6)
            if state == 3:
                self.assertIn(("sound", "EVILTOWER_UI_NEW"), events)
            if state == 5:
                self.assertIn(("reward", 2), events)

    def test_packet_to_name_format(self):
        """同一个窗口从 156 读包走到原 B305F0，核对空席、独行和混合人数榜单的姓名与人数。"""
        for rows, expected in (
            (("甲",), [("甲", 1)]),
            (("", " 乙"), []),
            ((" 乙 丁", "戊", "壬癸子丑"), [("乙", 2), ("戊", 2), ("壬", 2)]),
            (("甲乙丙丁", "", "  己"), [("甲", 4), ("己", 4)]),
        ):
            with self.subTest(rows=rows):
                m = OriginalRanking()
                m.draw_setup()
                m.stub(0xAC9880, 1)
                data = struct.pack("<IIBIB", 123456, 25, 1, 7, 0)
                for i in range(5):
                    row = rows[i] if i < len(rows) else ""
                    for slot, letter in enumerate(row.ljust(4)):
                        name = letter.strip().encode("gbk")
                        data += struct.pack("<I", len(name)) + name + bytes([slot, 0])
                    data += struct.pack("<HII", 25 - i, 123456, i + 1)
                m.receive(data)
                m.invoke(0xACB070, m.control, 500)
                m.invoke(0xACB070, m.control, 800)
                calls = m.invoke(0xACB070, m.control, 800)
                formatted = []
                for event in calls:
                    if event[0] == "format":
                        _, target, token, name, count = event
                        self.assertEqual((target, token), (0, 7510))
                        formatted.append((bytes(m.cpu.mem_read(name, 2)).decode("utf-16le"), count))
                self.assertEqual(formatted, expected)
                if not rows[0]:
                    plain = next(e[4] for e in calls if e[:3] == ("text", 196, 305))
                    self.assertEqual(bytes(m.cpu.mem_read(plain, 2)).decode("utf-16le"), "乙")

    def test_record(self):
        """动态检查脚注、人物坐标、名次缺失、本人跳过、百分秒和新纪录印章。"""
        m = OriginalRanking()
        m.draw_setup()
        self.assertEqual([(e[1], e[2], e[4]) for e in m.invoke(0xAC9970, 191) if e[0] == "text"],
                         [(195, 435, 7511), (195, 450, 7512)])
        m.write_i(m.window + 4, 4)
        m.write_i(m.window + 0xC4, 0x101)
        m.write_i(m.window + 0xC8, 25)
        m.write_i(m.window + 0xCC, 712345)
        m.write_i(m.window + 0xD0, -1)
        m.member(0xD8, 0, "我", 0)
        m.member(0xD8, 1, "甲", 2)
        m.write_i(m.window + 0xF8, 44)
        m.write_i(m.window + 0x100, 2)
        calls = m.invoke(0xAC9F00, 255, 175)
        self.assertIn(("clip", 224, 143, 238, 157), calls)
        self.assertIn(("party", 224, 114, 15, 14, -1), calls)
        self.assertIn(("rest", m.device, 111, 209, 0, 7, 0, -1, -1, 0, 0), calls)
        self.assertIn(("text", 13, 79, -1, m.vector + 0x5000), calls)
        sprites = [e[1:4] for e in calls if e[0] == "draw"]
        self.assertIn((429, 60, 56), sprites)
        self.assertIn((429, 60, 57), sprites)
        self.assertEqual([frame for _, y, frame in sprites if y == 106], [8, 8, 9, 12, 11, 10])
        self.assertEqual([x for x, y, frame in sprites if y == 107 and frame == 17], [457, 507])
        self.assertEqual([e[1:5] for e in calls if e[0] == "scaled"], [(163, 178, 3, 208), (163, 178, 3, 255)])
        self.assertIn((163, 178, 3, 255, 0x40400000, 0x40400000),
                      [e[1:] for e in m.invoke(0xAC9F00, 255) if e[0] == "scaled"])
        m.write_i(m.window + 4, 3)
        self.assertFalse(any(e[0] == "scaled" for e in m.invoke(0xAC9F00, 255)))
        m.write_i(m.window + 4, 5)
        self.assertIn(("draw", 163, 178, 3, 126, 0x3F800000, 0x3F800000), m.invoke(0xAC9F00, 126))

    def test_top(self):
        """前五行只使用第一位有效成员名，空席仍计入头像间距。"""
        m = OriginalRanking()
        m.draw_setup()
        m.member(0x188, 1, "乙", 3)
        m.member(0x188, 3, "丙", 4)
        m.write_i(m.window + 0xD4, 2)
        m.write_i(m.window + 0x1A8, 28)
        m.write_i(m.window + 0x1AC, 60999)
        calls = m.invoke(0xAC9A90, 177)
        self.assertIn(("format", 0, 7510, m.window + 0x188 + 0x2C + 4, 2), calls)
        self.assertEqual([e[1:] for e in calls if e[0] == "clip"], [(184, 273, 198, 287), (224, 273, 238, 287)])
        self.assertEqual([e[1] for e in calls if e[0] == "draw" and e[3] == 51], [440, 479])
        m.invoke(0x423080, 1)
        calls = m.invoke(0xAC9A90, 177)
        self.assertEqual([e[1:3] for e in calls if e[0] == "draw"], [(101, 266 + 30 * i) for i in range(5)])
        self.assertEqual([e[4] for e in calls if e[0] == "text"], [7514] * 5)


if __name__ == "__main__":
    unittest.main()
