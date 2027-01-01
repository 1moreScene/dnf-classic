"""在同版 PE 的私有映像和实际宽屏回放中核对拍卖行列表。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
    UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_skill_exe import OriginalSkills


def check_search_menu(case, results, menu, results_path, menu_path):
    """同一搜索页开菜单前后，仅对比文字前景，排除城镇背景、鼠标与角色动画。"""
    from pathlib import Path
    from reference_characters import Reference
    from reference_npk import decode_pixels, resolve
    from test_ui_runtime import png
    from viewport import INSET, SIZE

    def control(point, key):
        """返回同一代场景内的控件下标及状态。"""
        i = point['control_names'].index('game-window:auction:' + key)
        return i, point['ui']['states'][i]

    raw, image = Reference().images['sprite/interface/popup02.img']
    frame = resolve(image, 106)[1]
    w, h = frame['width'], frame['height']
    case.assertEqual((w, h, frame['color']), (100, 21, 16))
    _, bid = control(menu, 'menu:bid')
    left, top = bid['position']
    for name, action, dy, height in [('menu', 'window_body', 0, h*2),
                                     ('menu:bid', 'activate', 0, h),
                                     ('menu:buy', 'activate', h, h)]:
        i, _ = control(menu, name)
        hits = [(e['action']['type'], e['rect']) for e in menu['ui']['hits'] if e['control'] == i]
        case.assertEqual(hits, [(action, [left, top+dy, w, height])], name)

    before, after = [png(Path(p)) for p in (results_path, menu_path)]
    case.assertEqual(before[:2], SIZE)
    case.assertEqual(after[:2], SIZE)
    label = bytes.fromhex('ddc593')
    _, time = control(results, 'row:1:time')
    _, seller = control(results, 'row:1:seller')
    x, y = time['position']
    case.assertEqual(seller['position'], [x+37, y])
    case.assertEqual((time['text'], seller['text']), ('72小时', '乙方'))
    columns = [dx for dx in range(61) if any(
        row[(INSET+x+dx)*3:(INSET+x+dx+1)*3] == label for row in before[2][y:y+16])]
    # 两个字串各保留一列描边，期限的最右前景与卖方首字仍分开。
    case.assertEqual([dx for dx in columns if 34 <= dx <= 37], [34, 37])

    # 一口价使用未经悬停着色的 106，取第二行中它覆盖的文字像素核对混合。
    pixels = decode_pixels(raw, image, 106)[1]
    matches = 0
    for i in range(w*h):
        dy, dx = divmod(i, w)
        if dx < 35 or pixels[i*4:i*4+4] != b'\0\0\0\x99':
            continue
        pos = (INSET+left+dx)*3
        row = top+h+dy
        if before[2][row][pos:pos+3] == label:
            actual = after[2][row][pos:pos+3]
            for value, old in zip(actual, label):
                case.assertAlmostEqual(value, old*(255-153)/255, delta=1)
            matches += 1
    case.assertGreater(matches, 0)


def check_pagination(case, top, bottom):
    """由真实频道用例提供每页上下两端的场景快照，短页也必须保留空格。"""
    prefix = 'game-window:auction:'
    for point, scroll in [(top, 0), (bottom, 16)]:
        controls = {key[len(prefix):]: state for key, state in
                    zip(point['control_names'], point['ui']['states']) if key.startswith(prefix)}
        x, y = controls['column:0']['position']
        bar = controls['scroll']
        case.assertEqual((bar['range_max'], bar['value']), (16, scroll))
        case.assertEqual((bar['position'], bar['size']), ([x+471, y+18], [9, 176]))
        rows = [state['position'] for key, state in controls.items()
                if key.startswith('empty:') or (key.startswith('row:') and key.endswith(':bg'))]
        case.assertEqual(rows, [[x, y+18+37*i] for i in range(4 if scroll else 5)])
        for key, dx, dy in [('footer', 0, 166), ('page-base', 193, 178), ('page', 220, 183),
                            ('count:0', 324, 171), ('count:1', 324, 187),
                            ('prev', 198, 181), ('next', 258, 181)]:
            if scroll:
                case.assertEqual(controls[key]['position'], [x+dx, y+dy], key)
            else:
                case.assertNotIn(key, controls)


class OriginalAuctionRows(unittest.TestCase):
    """只替代外部图像和画布接口，保留原行状态判断、字符串和滚动条运算。"""

    def test_row_images(self):
        """执行 A3C9D0 到文本准备之前，记录普通绘图调用的顺序、帧号和原点。"""
        m = OriginalSkills()
        row = m.allocate(256)
        m.write_i(row+12, 101)
        m.write_i(row+20, 125)
        m.write_i(row+24, 206)
        m.cpu.mem_write(0xbac6e0, bytes.fromhex('8b442404 c20400'))
        m.cpu.mem_write(0xbcbaf0, bytes.fromhex('c20c00'))
        frames = []

        def capture(cpu, address, size, data):
            """读取 BCBAF0 的画布坐标和图像参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            frames.append(tuple(m.read_i(sp+i) for i in (4, 8, 12)))

        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0xbcbaf0, end=0xbcbaf0)
        # 收集完行底图就走本函数原来的收尾，避免加载装备、字库等其他对象。
        m.cpu.mem_write(0xa3ca53, b'\xe9'+(0xa3cfdd-0xa3ca58).to_bytes(4, 'little'))
        for visible, enabled, focus, images in [(0, 1, 101, []), (1, 0, 101, [27]),
                                                (1, 1, 102, [27]), (1, 1, 101, [27, 28])]:
            frames.clear()
            m.write_i(row+16, visible | enabled << 8)
            m.write_i(0x107f0a8, focus)
            m.call(0xa3c9d0, [], row)
            self.assertEqual(frames, [(125, 206, f) for f in images])

    def test_scroll_and_footer(self):
        """按原 BBA740 和 BBA750 访问轨道，再由 A3BBA0 自行决定是否画页脚。"""
        m = OriginalSkills()
        grid, bar, track = [m.allocate(512) for _ in range(3)]
        m.write_i(grid+0x178, bar)
        m.write_i(bar+0x78, track)
        m.write_i(track+0x84, 16)
        for count in (0, 1, 4, 5, 20):
            m.write_i(grid+0x184, count)
            for value in (-1, 0, 1, 15, 16, 17):
                m.call(0xbba740, [value], bar)
                self.assertEqual(m.read_i(track+0x80), min(16, max(0, value)))
                m.cpu.reg_write(UC_X86_REG_ECX, grid)
                m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
                m.cpu.emu_start(0xa3bba0, 0xa3bbc0, count=12)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),
                                 0xa3bbc0 if value >= 16 else 0xa3be50)

    def test_item_names(self):
        """运行 4849DE..484A63 的 UTF-16 计数、查找、删除和省略号追加。"""
        m = OriginalSkills()
        frame, raw = 0x200f000, m.allocate(128)
        for name, expected in [('黑铁剑', '黑铁剑'), ('ABCDEFGHIJKLM', 'ABCDEFGHIJKLM'),
                               ('ABCDEFGHIJKLMN', 'ABCDEFGHIJK...'),
                               ('一二三四五六七八九十十一十二', '一二三四五六七八九十十...')]:
            encoded = name.encode('utf-16-le')
            m.cpu.mem_write(raw, encoded+b'\0\0')
            m.cpu.reg_write(UC_X86_REG_ESP, frame-0x100)
            m.cpu.reg_write(UC_X86_REG_EBP, frame)
            m.write_i(frame-0x28, raw)
            m.write_i(frame-0x18, len(encoded)//2)
            m.write_i(frame-0x14, 63)
            m.write_i(frame+0xc, 26)
            m.cpu.emu_start(0x4849de, 0x484a63, count=2000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x484a63)
            actual = bytes(m.cpu.mem_read(raw, 2*m.read_i(frame-0x18)))
            self.assertEqual(actual.decode('utf-16-le'), expected)

    def test_average_hit_box(self):
        """原 A3D037..A3D07D 的四边均包含边界，报价零也构造提示。"""
        m = OriginalSkills()
        row = m.allocate(256)
        m.write_i(row+20, 125)
        m.write_i(row+24, 206)
        m.write_i(row+32, 36)
        for stop in (0xa3d07d, 0xa3d124, 0xa3d140):
            m.cpu.mem_write(stop, b'\xf4')
        for dx, dy, average, branch in [
            (329, 0, 50, 0xa3d124), (330, 0, 50, 0xa3d07d), (450, 36, 50, 0xa3d07d),
            (451, 36, 50, 0xa3d124), (400, -1, 50, 0xa3d124), (400, 37, 50, 0xa3d124),
            (400, 16, 0, 0xa3d07d), (400, 16, -1, 0xa3d140),
        ]:
            m.write_i(row+0x84, average)
            m.cpu.reg_write(UC_X86_REG_ESI, row)
            m.cpu.reg_write(UC_X86_REG_EDI, 125+dx)
            m.cpu.reg_write(UC_X86_REG_EAX, 206+dy)
            m.cpu.emu_start(0xa3d037, m.stop, count=50)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP)-1, branch)

    def test_price_colours(self):
        """执行原一口价和竞拍价的标签分支，在虚表绘制调用前检查颜色与坐标。"""
        m = OriginalSkills()
        row = m.allocate(256)
        m.write_i(row+20, 125)
        m.write_i(row+24, 206)
        for entry, stop, offset, dy, regular in [
            (0xa3cb8f, 0xa3cbc5, 0x80, 5, 0xff00b1ff),
            (0xa3cce7, 0xa3cd1a, 0x7c, 21, 0xff93c5dd),
        ]:
            for cost in (999, 1000, 1001):
                m.write_i(row+offset, cost)
                m.cpu.reg_write(UC_X86_REG_ESI, row)
                m.cpu.reg_write(UC_X86_REG_EAX, 1000)
                m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
                m.cpu.emu_start(entry, stop, count=50)
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual((m.read_i(sp), m.read_i(sp+4)), (460, 206+dy))
                self.assertEqual(m.read_i(sp+8) & 0xffffffff, regular if cost < 1000 else 0xff3232ff)

    def test_enhancement(self):
        """只替代 RTTI 和部位存储接口，让原 459F50 判断装扮，检查低五位与清零。"""
        m = OriginalSkills()
        row, item, table, slot = [m.allocate(256) for _ in range(4)]
        m.write_i(row+0xa3, 0xe7)
        m.write_i(item, table)
        m.write_i(table+0xf8, m.code+0xe00)
        m.cpu.mem_write(m.code+0xe00, b'\xb8'+slot.to_bytes(4, 'little')+b'\xc3')
        m.cpu.mem_write(0xc5ba03, b'\x89\xc8\xc3')
        for part, expected in [(-1, 7), (0, 0), (8, 0), (9, 7), (19, 7)]:
            m.write_i(slot, part)
            m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
            m.cpu.reg_write(UC_X86_REG_ESI, row)
            m.cpu.reg_write(UC_X86_REG_ECX, item)
            m.cpu.emu_start(0xa3ce17, 0xa3ce4c, count=100)
            self.assertEqual(m.cpu.mem_read(0x200f000-0xd, 1)[0], expected)

    def test_column_sort(self):
        """直接比较三种协议行。目录对象由编号返回，字符转换接口接收预铺的 UTF-16 名字。"""
        m = OriginalSkills()
        grid, obj, blocks, keys, a, b, first, last = [m.allocate(n) for n in
                                                     (512, 4, 8, 16, 96, 96, 128, 128)]
        m.write_i(obj, grid)
        m.write_i(blocks, keys)
        m.cpu.mem_write(0x8e9df0, bytes.fromhex('8b442404 c20400'))
        m.cpu.mem_write(0xb71070, bytes.fromhex('8b442404 c3'))
        for level, entry, name in [(1, first, '剑A'), (60, last, '剑B')]:
            m.write_i(entry+16, level)
            m.cpu.mem_write(entry+24, name.encode('utf-16-le')+b'\0\0')
            m.write_i(entry+40, len(name))
            m.write_i(entry+44, 7)
        for mode, function, item_at, name_at in [
            (0, 0xa3ec20, 0x2b, 20), (1, 0xa3eeb0, 0x1f, 16), (2, 0xa3f140, 0x27, 16),
        ]:
            m.write_i(grid+0x70, mode)
            queue = grid+0x128+mode*20
            m.write_i(queue+4, blocks)
            m.write_i(queue+8, 2)
            m.write_i(queue+16, 1)
            for idx, row, entry, title in [(0, a, first, 'A'), (1, b, last, 'B')]:
                m.write_i(row+8, -1 if idx == 0 else 100)
                m.write_i(row+12, 500 if idx == 0 else 200)
                m.cpu.mem_write(row+name_at, title.encode('utf-16-le')+b'\0\0')
                m.cpu.mem_write(row+item_at-2, bytes([10+idx]))
                m.write_i(row+item_at, entry)
                m.cpu.mem_write(row+item_at+4, bytes([0xe0 if idx == 0 else 1]))
            for column in range(6):
                m.write_i(keys, column)
                for direction in (1, 2):
                    m.write_i(grid+0xe0+24*mode+column*4, direction)
                    actual = [m.call(function, pair, obj) & 255 for pair in ([a, b], [b, a])]
                    self.assertEqual(actual, [direction == 1, direction == 2], (mode, column))
            # 价格升序优先，买断价不影响同竞拍价的次序。第二关键字为强化降序。
            m.write_i(grid+0xe0+24*mode+20, 1)
            m.write_i(b+8, -1)
            self.assertEqual([m.call(function, pair, obj) & 255 for pair in ([a, b], [b, a])], [0, 0])
            m.write_i(queue+16, 2)
            m.write_i(keys+4, 0)
            self.assertEqual([m.call(function, pair, obj) & 255 for pair in ([a, b], [b, a])], [0, 1])

    def test_column_priority(self):
        """执行 A3E8B0 的点击和优先级队列，隔离行渲染与已独立验证的比较器。"""
        m = OriginalSkills()
        grid, blocks = m.allocate(512), m.allocate(16)
        m.write_i(grid+16, 0x101)
        for fn in (0xa3b330, 0xa3e130, 0xa3c490, 0xa3c0f0):
            m.cpu.mem_write(fn, b'\xc3')
        for fn in (0xa3d160, 0xa3fab0):
            m.cpu.mem_write(fn, bytes.fromhex('c20400'))
        for idx in range(6):
            header = m.allocate(32)
            m.write_i(header+12, 100+idx)
            m.write_i(header+16, 0x101)
            m.write_i(grid+0xc8+idx*4, header)
        queue = grid+0x128
        m.write_i(queue+4, blocks)
        m.write_i(queue+8, 4)
        for idx in range(4):
            m.write_i(blocks+idx*4, m.allocate(16))
        for column, priority, directions in [
            (1, [1], [1]), (5, [5, 1], [1, 1]), (1, [1, 5], [2, 1]),
            (2, [2, 1, 5], [1, 2, 1]), (1, [1, 2, 5], [1, 1, 1]),
        ]:
            m.write_i(0x107f0b0, 100+column)
            m.call(0xa3e8b0, [], grid)
            values = [m.read_i(m.call(0xa3eba0, [i], queue)) for i in range(m.read_i(queue+16))]
            self.assertEqual(values, priority)
            self.assertEqual([m.read_i(grid+0xe0+4*idx) for idx in values], directions)

    def test_bottom_actions(self):
        """执行 966478..9664D6 的按钮分派，读取实际 +19A0 后交给原 A6BB70 绘制。"""
        from reference_game_cursor_exe import OriginalGameCursor
        cursor = OriginalGameCursor()
        window = 0x2040000
        cursor.write(window+8, cursor.manager)
        for idx, (offset, end_frame) in enumerate([(0xbc, 262), (0xc0, 258), (0xc8, 266)]):
            button = 0x2050000+idx*256
            cursor.write(window+offset, button)
            cursor.write(button+12, 101+idx)
            cursor.cpu.mem_write(button+17, b'\1')
            cursor.write(0x107f0a0, 101+idx)
            cursor.cpu.reg_write(UC_X86_REG_ESI, window)
            cursor.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            cursor.cpu.emu_start(0x966478, [0x96649a, 0x9664b8, 0x9664d6][idx], count=60)
            mode = cursor.read(cursor.manager+0x19a0)
            self.assertEqual(mode, 25+idx)
            self.assertEqual(cursor.draw(1, cursor_type=mode)[0], end_frame)
            cursor.now = 0
            self.assertEqual(cursor.draw(0, cursor_type=mode)[0], end_frame-3)

    def test_bid_position(self):
        """使用真实 BC9630 移动弹窗，确认 A3D2FF 取的是已存菜单原点，不再读取当前指针。"""
        from unicorn.x86_const import UC_X86_REG_EBX
        m = OriginalSkills()
        grid, menu, dialog, table = [m.allocate(512) for _ in range(4)]
        m.write_i(grid+0x190, menu)
        m.write_i(dialog, table)
        m.write_i(table+0x3c, m.code+0xe00)
        m.cpu.mem_write(m.code+0xe00, bytes.fromhex('89c8 c3'))
        for x, y in [(125, 188), (300, 220), (359, 224)]:
            m.write_i(menu+20, x)
            m.write_i(menu+24, y)
            m.cpu.reg_write(UC_X86_REG_ESI, grid)
            m.cpu.reg_write(UC_X86_REG_EBX, dialog)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            m.cpu.emu_start(0xa3d2ff, 0xa3d321, count=100)
            self.assertEqual((m.read_i(dialog+20), m.read_i(dialog+24)), (x-75, y-11))

    def test_row_menu(self):
        """运行 A3D4D0 → A3E130 → BB44B0 的列表类型、报价、隐藏项和关闭逻辑。"""
        m = OriginalSkills()
        grid, manager, row, empty, sidebar, table, entries = [
            m.allocate(n) for n in (512, 0x2000, 256, 256, 768, 64, 12)]
        m.write_i(0x108c6f0, manager)
        m.write_i(manager+0xb8, sidebar)
        m.write_i(sidebar+0xe8, sidebar+0x100)
        m.write_i(sidebar+0x100+0xa8, sidebar+0x200)
        m.write_i(0x12907c4, 300)
        m.write_i(0x12907c8, 220)
        m.write_i(0x107f0a0, 777)
        m.write_i(row+12, 777)
        m.write_i(row+16, 0x101)
        m.write_i(table+16, 0x551620)
        for idx in range(20):
            m.write_i(grid+0x74+idx*4, row if idx == 5 else empty)
        # 跳过与命令项无关的表头标题更新，保留各按钮自己的可见位和启用位。
        m.cpu.mem_write(0xa3d160, bytes.fromhex('c20400'))
        controls = [m.allocate(256) for _ in range(7)]
        menu, bid, buy, withdraw, up, down, bar = controls
        for offset, control in zip((0x190, 0x198, 0x194, 0x19c, 0x16c, 0x170, 0x178), controls):
            m.write_i(grid+offset, control)
            m.write_i(control, table)
            m.write_i(control+16, 0x101)
        m.write_i(menu+0xa8, 1)
        m.write_i(menu+0xb0, entries)
        m.write_i(menu+0xb4, entries+12)
        for idx, button in enumerate((bid, buy, withdraw)):
            m.write_i(button+12, 200+idx)
            m.write_i(entries+idx*4, button)
            m.write_i(button+32, 21)
        m.write_i(grid+0x70, -1)
        for mode, shown in [(0, [bid, buy]), (1, [withdraw]), (2, [buy])]:
            m.call(0xa3d4d0, [mode], grid)
            for price, buyout in ((100, 900), (-1, 900), (100, -1)):
                m.write_i(row+0x7c, price)
                m.write_i(row+0x80, buyout)
                m.write_i(0x107f0a0, 777)
                m.call(0xa3e130, [], grid)
                m.call(0xbb44b0, [], menu)
                self.assertEqual(m.read_i(grid+0x1a0), 5)
                self.assertEqual(m.read_i(menu+16) & 255, 1)
                visible = [b for b in (bid, buy, withdraw) if m.read_i(b+16) & 255]
                self.assertEqual(visible, shown)
                self.assertEqual([(m.read_i(b+20), m.read_i(b+24)) for b in visible],
                                 [(300, 220+21*i) for i in range(len(shown))])
                self.assertEqual((m.read_i(bid+17) & 255, m.read_i(buy+17) & 255),
                                 (price != -1 and mode != 2, buyout != -1))
                self.assertEqual([m.read_i(c+17) & 255 for c in (up, down, bar)], [0]*3)
                m.write_i(0x107f0a0, 0)
                m.cpu.mem_write(0x12907da, b'\1')
                m.call(0xa3e130, [], grid)
                self.assertEqual(m.read_i(menu+16) & 255, 0)
                m.cpu.mem_write(0x12907da, b'\0')
                m.call(0xa3e130, [], grid)
                self.assertEqual([m.read_i(c+17) & 255 for c in (up, down, bar)], [1]*3)

        # 两个入口都要写选中行，并在打开同一窗口前清除当前操作指针。
        m.write_i(row+0x80, 900)
        m.write_i(row+0x7c, 100)
        calls = []

        def dispatch(cpu, address, size, data):
            """记录 74、76 和 77 窗口构造入口，不实际创建表单。"""
            calls.append(address)

        for index, function in enumerate((0xa3d2c0, 0xa3b3d0, 0x951100)):
            m.cpu.mem_write(function, b'\xc3' if index < 2 else bytes.fromhex('c20c00'))
            m.cpu.hook_add(UC_HOOK_CODE, dispatch, begin=function, end=function)
            for action, clicked in [(25+index, 777), (0, 200+index)]:
                m.write_i(manager+0x19a0, action)
                m.write_i(0x107f0a0, clicked)
                m.write_i(menu+16, 0x101)
                m.write_i((bid, buy, withdraw)[index]+16, 0x101)
                m.call(0xa3e130, [], grid)
                self.assertEqual(calls.pop(), function)
                self.assertEqual(m.read_i(manager+0x19a0), 0)
                self.assertEqual(m.read_i(menu+16) & 255, 0)
                self.assertEqual(m.read_i(grid+0x1a0), 5)


if __name__ == '__main__':
    unittest.main()
