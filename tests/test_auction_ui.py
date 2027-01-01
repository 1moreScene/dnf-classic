"""用原客户端列表逻辑和真实频道离屏回放核对拍卖行，不接触现有账号。"""
from contextlib import closing
from pathlib import Path
from struct import unpack_from
import unittest

import mysql_database
from reference_skill_exe import OriginalSkills
from test_auction import register, request
from test_hud_navigation import menu, shot
import test_mail
from test_options import ENTER, click, drag, point, pointer, tap
import test_town_presence


def button(key):
    """公共控件的命中区域由场景本身确定。"""
    return click('game-window:auction:' + key)


def enter_text(key, text):
    """正常聚焦并全选原有内容，包含服务器回填的金额。"""
    return [button(key), tap('SelectAll'), dict(type='text', text=text)]


def editor(point, key):
    """从实际控件状态读取编辑缓冲。"""
    index = point['control_names'].index('game-window:auction:' + key)
    return point['ui']['states'][index]['editor']['text']


def control(point, key):
    """从窗口实际生成的控件读取文字、位置与输入状态。"""
    return point['ui']['states'][point['control_names'].index('game-window:auction:' + key)]


def check_stack_badge(case, pictures):
    """直接核对 483660 的数量字形。只取原 IMG 中不透明的像素，不依赖物品图标底色。"""
    from reference_characters import Reference
    from reference_npk import resolve, decode_pixels
    from test_ui_runtime import png
    from viewport import WIDTH, INSET
    ref = Reference()
    name = 'sprite/interface/skillbuywindow.img'
    raw, image = ref.images[name]
    digit = 13 + 1 + 4
    frame = resolve(image, digit)[1]
    case.assertEqual(frame['color'], 14)
    pixels = decode_pixels(raw, image, digit)[1]
    for path, left, top in pictures:
        x, y = left + 27 - frame['canvas_width'], top + 1
        ref.sprite(name, digit, (x, y))
        actual = b''.join(png(Path(path))[2])
        opaque = 0
        for i in range(frame['height'] * frame['width']):
            if not (pixels[2*i+1] & 128):
                continue
            dy, dx = divmod(i, frame['width'])
            pos = ((y + frame['trim_y'] + dy)*WIDTH + INSET + x + frame['trim_x'] + dx)*3
            case.assertEqual(actual[pos:pos+3], ref.canvas[pos:pos+3], (path, dx, dy))
            opaque += 1
        case.assertGreater(opaque, 0)


WAIT = dict(type='wait_server')
OPEN = ENTER + [menu(2), click('contents:auction')]


class OriginalAuction(unittest.TestCase):
    """使用仓库原版 PE，隔离窗口和滚动条依赖。"""

    def test_confirm_positions(self):
        """执行 76、77 号窗口定位段，检查触发点、四边钳制及按钮相对位置。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_ESP
        m = OriginalSkills()
        owner, panel, yes, no = [m.allocate(256) for _ in range(4)]
        m.write_i(owner+8, panel)
        m.write_i(panel+28, 168)
        m.cpu.mem_write(0xbc9630, bytes.fromhex('8b4424048941148b442408894118c20800'))
        for start, end, button_offset in [(0xa3a02e, 0xa3a0c0, 208), (0xa3a193, 0xa3a225, 212)]:
            m.write_i(owner+button_offset, yes)
            m.write_i(owner+button_offset+4, no)
            for mx, my, h, x, y in [(0, 0, 78, 0, 0), (331, 406, 91, 206, 346), (639, 479, 117, 472, 363)]:
                m.write_i(0x12907c4, mx)
                m.write_i(0x12907c8, my)
                m.write_i(panel+32, h)
                m.cpu.reg_write(UC_X86_REG_ESI, owner)
                m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
                m.cpu.emu_start(start, end, count=100)
                self.assertEqual([(m.read_i(c+20), m.read_i(c+24)) for c in (panel,yes,no)],
                                 [(x,y), (x+23,y+h-37), (x+92,y+h-37)])

    def test_prices(self):
        """960C00 的两个上限使用有符号大于；保留无报价、倒挂和越界的不同提示。"""
        m = OriginalSkills()
        message = m.allocate(4)
        # 记录 B2EB90 请求的编号，替代 951100 的模态框构造。
        m.cpu.mem_write(0xb2eb90, bytes.fromhex('8b442404a3')+message.to_bytes(4, 'little')+b'\xc3')
        m.cpu.mem_write(0x951100, bytes.fromhex('c20c00'))
        for opening, instant, code in [
                (0, 0, 60130), (1, 0, 0), (0, 1, 0), (1, 1, 0),
                (100, 99, 60132), (300000000, 300000000, 0),
                (300000001, 1, 60131), (0, 300000001, 60131)]:
            m.write_i(message, 0)
            success = m.call(0x960c00, [opening, instant]) & 255
            self.assertEqual((success, m.read_i(message)), (int(code == 0), code))

    def test_pages(self):
        """直接调用 A3B6E0，边界依次经过 20 行分页和 60 行查询。"""
        native = OriginalSkills()
        grid = native.allocate(512)
        for count, pages in [(1, 1), (19, 1), (20, 1), (21, 2), (60, 3), (61, 4), (105, 6)]:
            native.call(0xa3b6e0, [count], grid)
            self.assertEqual((native.read_i(grid+392), native.read_i(grid+384)), (count, pages))

    def test_rows(self):
        """A3B330 逐行排位，第五行起点与底栏重叠，滚至 16 时只保留末四行。"""
        m = OriginalSkills()
        grid, table = m.allocate(512), m.allocate(32)
        m.write_i(grid+20, 125)
        m.write_i(grid+24, 188)
        # 局部替代外部控件的移动和可见性写入，保留 A3B330 的行号与坐标计算。
        m.cpu.mem_write(0xbc9630, bytes.fromhex('8b4424048941148b442408894118c20800'))
        m.write_i(table+16, m.code+0xe00)
        m.cpu.mem_write(m.code+0xe00, bytes.fromhex('8b44240489411cc20400'))
        rows = []
        for offset in [116+4*i for i in range(20)] + [356, 360]:
            row = m.allocate(32)
            rows.append(row)
            m.write_i(row, table)
            m.write_i(grid+offset, row)
        m.cpu.mem_write(0xbba750, bytes.fromhex('8b01c3'))
        bar = m.allocate(4)
        m.write_i(grid+376, bar)
        for scroll in (0, 1, 15, 16):
            m.write_i(bar, scroll)
            m.call(0xa3b330, [], grid)
            positions = [(i, m.read_i(row+20), m.read_i(row+24))
                         for i, row in enumerate(rows[:20]) if m.read_i(row+28)]
            self.assertEqual(positions, [(scroll+i, 125, 206+37*i) for i in range(min(5,20-scroll))])
            self.assertEqual([m.read_i(row+28) for row in rows[-2:]], [int(scroll == 16)]*2)


class AuctionWindows(unittest.TestCase):
    """频道建立真实物品和成交记录，客户端经菜单与鼠标提交下一笔命令。"""
    for method in ('setUp', 'tearDown', 'start', 'stop', 'seed', 'peer', 'ui', 'prepare'):
        locals()[method] = getattr(test_mail.Mailbox, method)
    select = test_town_presence.TownPresence.select

    def test_categories(self):
        """原版 9603A0 搜索限制以及 9619B9、961B5E、95FFF9 逐级显示、清空下级。"""
        self.prepare().close()
        events = OPEN + [shot('filters'), button('search'), shot('no-category'), tap('Enter')]
        events += enter_text('name', '剑') + [button('search'), shot('short-name'), tap('Enter'),
                                            button('rarity'), shot('rarity-list')]
        events += point(295, 162+35) + [shot('rarity-selected'), button('category:0'), shot('categories')]
        events += point(55, 203+35) + [shot('weapon-filter'), button('category:1')]
        events += point(55, 240+35) + [shot('class-filter'), button('reset'), shot('reset-filters')]
        cp = self.ui(events, 'filter')[0]['checkpoints']
        for key in ('no-category', 'short-name'):
            self.assertIn('请选择物品分类', str(cp[key]['flow']['modal']))
        for key in ('filters', 'reset-filters'):
            self.assertEqual(control(cp[key], 'category:0')['text'], '范围')
            for i in (1, 2):
                self.assertNotIn(f'game-window:auction:category:{i}', cp[key]['control_names'])
        self.assertEqual([i['text'] for i in control(cp['rarity-list'], 'rarity')['items']],
                         ['全部', '普通', '高级', '稀有', '神器'])
        self.assertEqual(control(cp['rarity-selected'], 'rarity')['selection'], 1)
        self.assertEqual(control(cp['weapon-filter'], 'category:0')['selection'], 1)
        self.assertNotIn('game-window:auction:category:2', cp['weapon-filter']['control_names'])
        self.assertEqual(control(cp['class-filter'], 'category:1')['selection'], 1)
        self.assertIn('game-window:auction:category:2', cp['class-filter']['control_names'])

    def test_register_and_cancel(self):
        """从物品栏拖入材料，拆分后询价并上架，检查撤销确认和退件。"""
        self.prepare().close()
        events = OPEN + [button('action:0'), shot('register'),
                         pointer(65, 257), shot('pricing-help'), pointer(289, 322), shot('deposit-help')]
        events += point(446, 195) + drag((348, 220), (76, 203)) + [shot('quantity')]
        events += [dict(type='text', text='4'), click('stack-number:ok'), WAIT, shot('quoted')]
        events += enter_text('opening', '100010001') + enter_text('instant', '200000000')
        events += [pointer(305, 155), shot('large-prices')]
        events += enter_text('opening', '100') + enter_text('instant', '900')
        prices, owned = shot('prices'), shot('owned')
        for mark in (prices, owned):
            mark.setdefault('screenshot', str(self.root / (mark['name'] + '.png')))
        events += [pointer(305, 155), prices, button('ok'), WAIT, shot('accepted'), tap('Enter'), owned]
        events += [button('row:1'), shot('withdraw-menu'), button('menu:withdraw'), shot('cancel'),
                   button('cancel'), button('withdraw'), button('row:1'), button('ok'), WAIT, shot('withdrawn')]
        cp = self.ui(events, 'register')[0]['checkpoints']
        self.assertEqual(control(cp['register'], 'average')['text'], '0金币')
        self.assertTrue(control(cp['register'], 'ok')['disabled'])
        self.assertIn('输入全价', cp['pricing-help']['ui']['help']['text'])
        self.assertIn('押金', cp['deposit-help']['ui']['help']['text'])
        self.assertIn('stack-number:panel', cp['quantity']['control_names'])
        self.assertIn('game-window:auction:item', cp['quoted']['control_names'])
        self.assertEqual(control(cp['quoted'], 'place-item')['text'], '请放入需要拍卖的物品')
        self.assertEqual(control(cp['quoted'], 'average')['text'], '每个0金币')
        self.assertEqual([editor(cp['quoted'], key) for key in ('opening', 'instant')], ['0', '0'])
        self.assertEqual(cp['quoted']['control_names'][cp['quoted']['ui']['focus']], 'game-window:auction:opening')
        for key, text, y in [('opening-text', '1亿1万1金币', 98), ('instant-text', '2亿金币', 122)]:
            state = control(cp['large-prices'], key)
            self.assertEqual((state['text'], state['position']), (text, [61 + 205, 170 + y]))
        self.assertEqual([editor(cp['prices'], key) for key in ('opening', 'instant')], ['100', '900'])
        self.assertIn('game-window:auction:message:0', cp['cancel']['control_names'])
        self.assertNotIn('game-window:auction:row:1', cp['withdrawn']['control_names'])
        check_stack_badge(self, [(prices['screenshot'], 61+2, 170+21),
                                 (owned['screenshot'], 30+95+5, 120+68+18+5)])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT additional FROM character_items WHERE slot=73").fetchone(), (16,))
            self.assertEqual(db.execute("SELECT item_id,additional FROM character_mail").fetchall(), [(3171,4)])
            self.assertEqual(db.execute("SELECT closed,settlement FROM auction_escrow").fetchall(), [(1,3)])

    def test_reject_and_close(self):
        """校验错误的检索范围和报价。按 Esc 逐层关闭，未提交的材料和押金须仍在本人库存。"""
        self.prepare().close()
        events = OPEN + enter_text('name', '炉岩炭') + enter_text('min', '120') + enter_text('max', '100')
        events += [button('search'), shot('level-error'), tap('Enter'), button('reset')]
        events += enter_text('name', '炉岩炭') + enter_text('reinforce', '03') + enter_text('reinforce-max', '02')
        events += [button('search'), shot('enhance-error'), tap('Enter'), button('reset'), button('action:0')]
        events += point(446, 195) + drag((348, 220), (76, 203))
        events += [dict(type='text', text='1'), click('stack-number:ok'), WAIT, shot('single-material'),
                   button('ok'), shot('empty-price'), tap('Enter')]
        events += enter_text('opening', '901') + enter_text('instant', '900')
        events += [button('ok'), shot('price-error'), tap('Enter'), tap('Escape'), shot('returned'),
                   tap('Escape'), shot('escaped')]
        cp = self.ui(events, 'reject')[0]['checkpoints']
        self.assertEqual([editor(cp['level-error'], k) for k in ('min', 'max')], ['120', '100'])
        self.assertEqual([control(cp['level-error'], k)['editor']['scroll'] for k in ('min', 'max')], [0, 0])
        self.assertEqual([editor(cp['enhance-error'], k) for k in ('reinforce', 'reinforce-max')], ['3', '2'])
        self.assertEqual(control(cp['single-material'], 'average')['text'], '每个0金币')
        for key, message in [('level-error','输入了错误的Lv信息'), ('enhance-error','输入了错误的强化信息'),
                             ('empty-price','请至少输入一个数值'), ('price-error','竞拍价不能比一口价高')]:
            self.assertIn(message, str(cp[key]['flow']['modal']))
        self.assertNotIn('game-window:auction:opening', cp['returned']['control_names'])
        self.assertIn('game-window:auction:search', cp['returned']['control_names'])
        self.assertNotIn('game-window:auction:search', cp['escaped']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(), (10000,))
            self.assertEqual(db.execute("SELECT additional FROM character_items WHERE slot=73").fetchone(), (20,))
            self.assertEqual(db.execute("SELECT count(*) FROM auction_escrow").fetchone(), (0,))

    def test_search_bid_buy(self):
        """卖方先登记两份，买方在搜索页录入竞价，再一口价买另一份。"""
        seller = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_progress SET gold=500000")
            db.execute("UPDATE character_items SET character_id=2 WHERE slot=73")
        self.select(seller, 1)
        for buyout in (900, 1200):
            self.assertEqual(request(seller, 193, register(buyout=buyout), 2), b'\1')
        first = unpack_from('<Q', request(seller, 198), 2)[0]
        second = 3-first
        results, menu_open = shot('results'), shot('search-menu')
        for mark in (results, menu_open):
            mark.setdefault('screenshot', str(self.root / (mark['name'] + '.png')))
        # 只填最高等级 61 应查到真实挂单。改为倒置区间时旧挂单不能继续显示。
        events = OPEN + enter_text('name', '炉岩炭') + enter_text('max', '61')
        events += [button('search'), WAIT, shot('level-61')]
        events += enter_text('min', '100') + [button('search'), dict(type='checkpoint', name='inverted'), tap('Enter')]
        events += enter_text('min', '00') + enter_text('max', '01')
        events += enter_text('reinforce', '00') + enter_text('reinforce-max', '99')
        events += [button('search'), WAIT, results]
        events += point(300, 220) + [menu_open, button('menu:bid'), shot('bid'),
                                    pointer(235, 237), shot('bid-help')]
        events += enter_text('amount', '300')
        events += [button('ok'), WAIT, shot('placed'), tap('Enter'), button('tab:1'), WAIT, shot('bids'),
                   button(f'row:{first}'), shot('bidding-menu')] + point(120, 157)
        events += [shot('menu-closed'), button('tab:0'), WAIT, button(f'row:{second}'),
                   button('menu:buy'), shot('buy'), button('cancel'), button('action:2'),
                   shot('buy-pointer'), button(f'row:{second}'), button('ok'), WAIT, shot('bought')]
        cp = self.ui(events, 'auction')[0]['checkpoints']
        self.assertEqual([editor(cp['level-61'], k) for k in ('min', 'max')], ['', '61'])
        self.assertIn('game-window:auction:row:1', cp['level-61']['control_names'])
        self.assertIn('输入了错误的Lv信息', str(cp['inverted']['flow']['modal']))
        self.assertNotIn('game-window:auction:row:1', cp['inverted']['control_names'])
        from test_auction_rows import check_search_menu
        check_search_menu(self, cp['results'], cp['search-menu'], results['screenshot'], menu_open['screenshot'])
        self.assertIn('game-window:auction:row:1', cp['results']['control_names'])
        self.assertIn('game-window:auction:row:2', cp['results']['control_names'])
        self.assertEqual(editor(cp['results'], 'name'), '炉岩炭')
        self.assertEqual([editor(cp['results'], k) for k in ('min', 'max', 'reinforce', 'reinforce-max')],
                         ['', '1', '0', '99'])
        self.assertEqual(control(cp['bid'], 'bid-label')['text'], '竞拍')
        self.assertEqual(editor(cp['bid'], 'amount'), '104')
        self.assertEqual(control(cp['bid'], 'amount')['position'], [300-75+38, 220-11+24])
        self.assertIn('100分之5', cp['bid-help']['ui']['help']['text'])
        self.assertTrue(control(cp['search-menu'], 'scroll')['disabled'])
        self.assertIn('game-window:auction:menu:buy', cp['bidding-menu']['control_names'])
        self.assertNotIn('game-window:auction:menu:bid', cp['bidding-menu']['control_names'])
        self.assertNotIn('game-window:auction:menu:buy', cp['menu-closed']['control_names'])
        self.assertIn('game-window:auction:record:0', cp['menu-closed']['control_names'])
        self.assertIn(f'game-window:auction:row:{first}', cp['bids']['control_names'])
        self.assertIn('game-window:auction:message:0', cp['buy']['control_names'])
        self.assertNotIn(f'game-window:auction:row:{second}', cp['bought']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT highest_bid,closed FROM auction_escrow WHERE id=?", (first,)).fetchone(), (300,0))
            self.assertEqual(db.execute("SELECT closed,settlement FROM auction_escrow WHERE id=?", (second,)).fetchone(), (1,1))
            self.assertEqual(db.execute("SELECT item_id,additional FROM character_mail WHERE character_id=1").fetchall(), [(3171,4)])

    def test_missing_price(self):
        """同一商品分别只挂竞拍价或一口价。禁用项、右键关闭及报价错误都不应发成交命令。"""
        from test_auction import NONE
        seller = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_progress SET gold=500000")
            db.execute("UPDATE character_items SET character_id=2 WHERE slot=73")
        self.select(seller, 1)
        for data in [register(bid=NONE), register(buyout=NONE)]:
            self.assertEqual(request(seller, 193, data, 2), b'\1')
        events = OPEN + enter_text('name', '炉岩炭') + [button('search'), WAIT]
        events += [button('row:1'), shot('buy-only'), dict(type='right_mouse', down=True),
                   dict(type='right_mouse', down=False), shot('right-closed'),
                   button('row:2'), shot('bid-only'), button('menu:bid')]
        for price in ('99', '101', '500001'):
            events += enter_text('amount', price) + [button('ok'), shot('invalid-'+price), tap('Enter')]
        events += [button('cancel'), shot('bid-dismissed')]
        cp = self.ui(events, 'missing-price')[0]['checkpoints']
        for key, disabled in [('buy-only','menu:bid'), ('bid-only','menu:buy')]:
            for command in ('menu:bid', 'menu:buy'):
                self.assertEqual(control(cp[key], command)['disabled'], command == disabled)
        self.assertNotIn('game-window:auction:menu', cp['right-closed']['control_names'])
        self.assertNotIn('game-window:auction:amount', cp['bid-dismissed']['control_names'])
        for price, text in [('99','比当前竞拍价少'), ('101','高5%'), ('500001','所持金币不足1金币')]:
            self.assertIn(text, str(cp['invalid-'+price]['flow']['modal']))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(), (500000,))
            self.assertEqual(db.execute("SELECT count(*) FROM auction_escrow WHERE bidder IS NOT NULL AND bidder != 0").fetchone(), (0,))

    def test_sealed_weapon(self):
        """核对同一把 27106 在买方搜索页、我的竞拍中的封装边框和等级遮罩。"""
        from reference_trade_icon import TradeIcon
        seller = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_progress SET gold=500000")
            db.execute("UPDATE character_items SET character_id=2 WHERE slot=9")
        self.select(seller, 1)
        self.assertEqual(request(seller, 193, register(9, 27106, 1), 2), b'\1')
        found, bidding = shot('sealed-search'), shot('sealed-bid')
        for mark in (found, bidding):
            mark.setdefault('screenshot', str(self.root / (mark['name'] + '.png')))
        # 分类按实际脚本等级筛选。55 级武器在 55～255 内，只填下限 61 时不再命中。
        events = OPEN + [button('category:0')] + point(55, 203+35)
        events += enter_text('min', '55') + enter_text('max', '255')
        events += [button('search'), WAIT, dict(type='checkpoint', name='inclusive'), button('reset')]
        events += [button('category:0')] + point(55, 203+35) + enter_text('min', '61')
        events += [button('search'), WAIT, dict(type='checkpoint', name='above'), tap('Enter'), button('reset')]
        events += enter_text('name', '远古逆袭之突刺剑') + [button('search'), WAIT, found,
                                                       button('action:1'), button('row:1')]
        events += enter_text('amount', '300') + [button('ok'), WAIT, tap('Enter'),
                                                button('tab:1'), WAIT, bidding]
        cp = self.ui(events, 'auction-weapon')[0]['checkpoints']
        self.assertEqual([editor(cp['inclusive'], k) for k in ('min', 'max')], ['55', '255'])
        self.assertEqual(control(cp['inclusive'], 'max')['editor']['scroll'], 0)
        self.assertIn('game-window:auction:row:1', cp['inclusive']['control_names'])
        self.assertEqual([editor(cp['above'], k) for k in ('min', 'max')], ['61', ''])
        self.assertIn('搜索结果不存在', str(cp['above']['flow']['modal']))
        self.assertNotIn('game-window:auction:row:1', cp['above']['control_names'])
        icon = TradeIcon()
        for mark in (found, bidding):
            self.assertIn('game-window:auction:row:1', cp[mark['name']]['control_names'])
            icon.assert_sealed(self, Path(mark['screenshot']), (30+95+5, 120+68+18+5))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT item,sealed,highest_bid FROM auction_escrow").fetchall(),
                             [(27106, 1, 300)])

    def test_pages_and_expensive_buy(self):
        """复制已验证的材料挂单填满三页。十倍警告确认一次后只进入购买问询，取消时没有扣款。"""
        seller = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_progress SET gold=500000")
            db.execute("UPDATE character_items SET character_id=2 WHERE slot=73")
        self.select(seller, 1)
        self.assertEqual(request(seller, 193, register(buyout=1000), 2), b'\1')
        cols = ("seller,created_at,space,slot,item,count,durability,enhance_type,enhance_value,"
                "sealed,attr,expires_at,bid,buyout,deadline,fee_percent,enchant_card,quality_seed,avatar_sockets")
        with closing(mysql_database.Session(self.db)) as db, db:
            for _ in range(61):
                db.execute(f"INSERT INTO auction_escrow({cols}) SELECT {cols} FROM auction_escrow WHERE id=1")
            db.execute("UPDATE auction_escrow SET closed=1,settlement=1,bidder=1,highest_bid=100 WHERE id=62")
        from test_auction_rows import check_pagination
        events = OPEN + enter_text('name', '炉岩炭') + [button('search'), WAIT]
        for name in ('one', 'two', 'three', 'four'):
            events += [shot(name), pointer(130, 360), dict(type='wheel', lines=-16), shot(name+'-bottom'),
                       button('prev' if name == 'four' else 'next')]
            if name in ('three', 'four'):
                events.append(WAIT)
        events += [shot('back'), pointer(130, 360), dict(type='wheel', lines=-3),
                   button('column:2'), button('column:1'), button('column:0'), button('column:0'),
                   pointer(120, 157), shot('sorted')]
        events += point(300, 220) + point(340, 251) + [shot('high'), button('ok'),
                   shot('proceed'), button('cancel'), shot('untouched')]
        cp = self.ui(events, 'auction-pages')[0]['checkpoints']
        for name, page in [('one',1), ('two',2), ('three',3), ('four',4), ('back',3)]:
            state = cp[name]
            names = state['control_names']
            self.assertIn(f'game-window:auction:row:{1+(page-1)*20}', names)
            if name != 'back':
                bottom = cp[name+'-bottom']
                check_pagination(self, state, bottom)
                self.assertEqual(control(bottom,'page')['text'], f'{page}/4')
        for phase in ('high','proceed'):
            self.assertIn('game-window:auction:message:0', cp[phase]['control_names'])
        self.assertEqual(control(cp['sorted'], 'column:0')['text'], '强化▼')
        self.assertEqual(control(cp['sorted'], 'column:1')['text'], '名称▲')
        self.assertEqual(control(cp['sorted'], 'column:2')['text'], 'Lv▲')
        self.assertEqual(control(cp['sorted'], 'scroll')['value'], 0)
        self.assertIn('game-window:auction:row:41', cp['sorted']['control_names'])
        self.assertNotIn('game-window:auction:message:0', cp['untouched']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(), (500000,))
            self.assertEqual(db.execute("SELECT count(*) FROM auction_escrow WHERE closed=0").fetchone(), (61,))
