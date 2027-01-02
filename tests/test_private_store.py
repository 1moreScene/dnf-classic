"""个人商店使用独立 MySQL 库和随机端口，验证买卖双方的实际频道包与托管余额。"""
from contextlib import closing
from concurrent.futures import ThreadPoolExecutor
from struct import pack
import json
import os
from pathlib import Path
from tempfile import mkdtemp
from threading import Event
import unittest

import mysql_database
import test_npc
from test_mail import wire
from reference_characters import Reference, region
from reference_npk import ROOT, parse_img
from reference_trade_icon import TradeIcon
from test_ui_runtime import png
from viewport import check_frame
import test_town_presence
from test_town_presence import area, position, users, enter_street, walk


def listing(slot, price, source, amount):
    """9839A1 每行写商店槽、单价、原空间、原槽、附加值。"""
    return pack("<HIBHI", slot, price, 0, source, amount)


class Booth(Reference):
    """单独读取原 Store.img，取摊位未遮住的地毯以及店招无字右边缘。"""

    def __init__(self):
        """本图复用分解商店清单，不初始化其余城镇角色资源。"""
        self.path = "sprite/character/common/privatestore/donkey/store.img"
        client = ROOT / "dnf-client"
        packages = json.loads((client / "disjoint-shop-resources.json").read_bytes())["packages"]
        pkg, entry = next((p, e) for p in packages for e in p["entries"] if e["path"].lower() == self.path)
        with (client / pkg["output"]).open("rb") as f:
            f.seek(entry["offset"])
            raw = f.read(entry["bytes"])
        self.images = {self.path: (raw, parse_img(raw))}

    def assert_street(self, case, shots, x, y):
        """49F100 根据裁剪宽高定位 3，再按 IMG 裁剪原点绘制。49FDEC 在招牌上加色叠加 1。"""
        street, hover = [b"".join(png(shots[name])[2]) for name in ("street", "hover")]
        frame = self.images[self.path][1]["frames"][3]
        origin = x - frame["width"] // 2, y - 3 * frame["height"] // 2
        rect = x - 64, y - 16, 50, 34
        self.canvas = bytearray(street)
        self.sprite(self.path, 3, origin)
        case.assertEqual(region(street, rect), region(self.canvas, rect), "地毯的左半幅与原图不符")
        self.canvas = bytearray(street)
        self.sprite(self.path, 1, (x - 66, y - 189), effect=2)
        rect = x + 60, y - 179, 6, 38
        expected = region(self.canvas, rect)
        case.assertNotEqual(region(street, rect), expected, "选区未覆盖店招悬停光")
        case.assertEqual(region(hover, rect), expected, "鼠标指向摊位本体时未高亮同一店招")


class PrivateStore(unittest.TestCase):
    """从个人房间到公开街道，所有物品均由正式选角消息和背包规则校验。"""
    setUp, tearDown = test_npc.NpcSession.setUp, test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed = test_npc.NpcSession.peer, test_npc.NpcSession.seed

    def ui(self, actions, side):
        """默认在本次用例的临时目录读回宽屏像素，指定截图目录时保留证据。"""
        parent = Path(os.environ.get("DNF_NAV_SCREENSHOTS") or self.root)
        parent.mkdir(parents=True, exist_ok=True)
        # 正式回放使用独占写入，保留前一次证据并隔离并行执行。
        root = Path(mkdtemp(prefix=f"private-{side}-", dir=parent))
        self.shots = {}
        for a in actions:
            if a.get("type") == "checkpoint":
                path = root / f"private-{side}-{a['name']}.png"
                self.shots[a["name"]] = path
                a["screenshot"] = str(path)
        result = test_npc.NpcSession.ui(self, actions, root.name)
        for image in self.shots.values():
            check_frame(image)
        return result

    # 84 记录摊位位置，24 仍保留不在摊位中心的店主原位置。
    place = pack("<BBHH", 1, 0, 865, 198)
    gate = position(474, 326, 2)
    title = wire("材料与装备")

    def characters(self, service=8):
        """在测试库给账号开通权限，并保留封装、耐久和品级以便收摊复核。"""
        self.db = self.root / "characters.json"
        a = self.seed([(0, 9, 27106, 711, 31, b"", 0), (0, 73, 3171, 20, 0, b"", 0)])
        self.assertEqual(a.create("顾客")[0], b"\1")
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_items SET sealed=1,enhance_type=128 WHERE slot=9")
            db.execute("UPDATE character_progress SET gold=10000")
            if service:
                db.execute("INSERT INTO account_premiums SELECT DISTINCT account_id,?,UNIX_TIMESTAMP()+3600 FROM characters", (service,))
        return a

    def prepare(self, service=8, avatar=None):
        """使用正式选角进入私人房间并过门，独立核对当前可见区域。"""
        a = self.characters(service)
        if avatar is not None:
            with closing(mysql_database.Session(self.db)) as db, db:
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,"
                           "durability,avatar_sockets,expires_at) VALUES(1,1,4,39000,1,1,?,4102444800)", (avatar,))
        test_town_presence.TownPresence.select(self, a, 0)
        a.send(88, pack("<BBHH", 1, 1, 474, 234))
        self.assertEqual(a.receive(), (1, 88, b"\0\3"))
        self.seller = test_town_presence.TownPresence.cross(self, a, self.gate, 0, 785, 158)
        self.assertEqual(a.private_store_list, b"\0")
        return a

    def create_stall(self, a):
        """创建者先收到回执，再收到与同街玩家一致的位置通知。"""
        a.send(88, self.place)
        self.assertEqual(a.receive(), (1, 88, b"\1"))
        self.assertEqual(a.receive(), (0, 78, pack("<H", a.actor) + self.place))
        a.send(88, self.place)
        self.assertEqual(a.receive(), (1, 88, b"\0\3"))

    def stock(self, a):
        """第二行失败时首行也必须回滚；正式开张后原背包与托管不再重叠。"""
        self.create_stall(a)
        first = listing(1, 100, 73, 5)
        for wrong in [listing(1, 1, 9, 711), listing(2, 100, 73, 3), listing(13, 50, 10, 1)]:
            a.send(90, self.title + b"\2" + first + wrong)
            self.assertEqual(a.receive(), (1, 90, b"\0\3"))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM private_store_items").fetchone(), (0,))
            self.assertEqual(db.execute("SELECT additional FROM character_items WHERE slot=73").fetchone(), (20,))
        a.send(90, self.title + b"\2" + first + listing(13, 20000, 9, 711))
        frames = [a.receive() for _ in range(4)]
        self.assertEqual(frames[2:], [(0, 81, pack("<H", a.actor) + self.title), (1, 90, b"\1")])
        self.assertEqual([f[2][0] for f in frames if f[:2] == (0, 13)], [0, 1])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT store_slot,price,item_id,additional,sealed FROM private_store_items ORDER BY store_slot").fetchall(),
                             [(1, 100, 3171, 5, 0), (13, 20000, 27106, 711, 1)])

    def visit(self, a):
        """另一角色后过门，先接收 84 街道商店列表，再获得 24 角色列表。"""
        b = self.peer()
        b.roster()
        test_town_presence.TownPresence.select(self, b, 1)
        row = area(b.actor, 0, 785, 158)
        b.send(37, self.gate)
        b.send(38, row[2:-1])
        self.assertEqual(b.receive(), (1, 38, bytes(2)))
        for code, body in [(2, a.identity), (3, a.activity), (23, row),
                           (84, b"\1" + pack("<H", a.actor) + self.title + b"\1" + self.place),
                           (24, users(row, self.seller))]:
            self.assertEqual(b.receive(), (0, code, body))
        for code, body in [(2, b.identity), (3, b.activity), (23, row)]:
            self.assertEqual(a.receive(), (0, code, body))
        return b

    def test_sale(self):
        """先拒绝非访客、超量和金币不足，再部分成交，最后核验返还和访客逐出。"""
        a = self.prepare()
        self.stock(a)
        b = self.visit(a)
        buy = pack("<HI", 1, 2)
        b.send(85, buy)
        self.assertEqual(b.receive(), (1, 85, bytes([0, 21])))
        view = pack("<BHB", 1, a.actor, 2)
        view += pack("<HIIIBHIBH", 1, 100, 3171, 5, 0, 0, 0, 0, 0)
        view += pack("<HIIIBHIBH", 13, 20000, 27106, 711, 0, 31, 0, 128, 0)
        for n in range(2):
            b.send(86, pack("<I", a.actor))
            self.assertEqual(b.receive(), (1, 86, view))
            if not n:
                b.send(87)
                self.assertEqual(b.receive(), (1, 87, b"\1"))
        for slot, amount, code in [(1, 6, 57), (13, 1, 10)]:
            b.send(85, pack("<HI", slot, amount))
            self.assertEqual(b.receive(), (1, 85, bytes([0, code])))
        b.send(85, buy)
        receipts = [b.receive() for _ in range(4)]
        self.assertEqual(receipts[0], (0, 83, buy))
        self.assertEqual([f[2][0] for f in receipts if f[:2] == (0, 13)], [0, 1])
        result, = [body for kind, code, body in receipts if (kind, code) == (1, 85)]
        self.assertEqual(result[:5], pack("<BI", 1, 9800))
        self.assertEqual(result[13:], pack("<HIIBHIBH", 73, 3171, 2, 0, 0, 0, 0, 0))
        sale = pack("<BIIHI", 1, 10192, 3171, 1, 2) + wire("顾客") + pack("<II", 200, 8)
        self.assertEqual(a.receive(), (0, 82, sale))
        b.send(85, pack("<HI", 1, 4))
        self.assertEqual(b.receive(), (1, 85, bytes([0, 57])))
        a.send(89)
        frames = [a.receive() for _ in range(4)]
        self.assertEqual([f[:2] for f in frames[:2]], [(0, 13), (0, 13)])
        self.assertEqual(frames[2:], [(0, 79, pack("<H", a.actor)), (1, 89, b"\1")])
        self.assertCountEqual([b.receive(), b.receive()], [(0, 80, b""), (0, 79, pack("<H", a.actor))])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(), [(10192,), (9800,)])
            self.assertEqual(db.execute("SELECT character_id,item_id,additional,durability,sealed,enhance_type FROM character_items ORDER BY character_id,slot").fetchall(),
                             [(1, 27106, 711, 31, 1, 128), (1, 3171, 18, 0, 0, 0), (2, 3171, 2, 0, 0, 0)])
            self.assertEqual(db.execute("SELECT COUNT(*) FROM private_store_items").fetchone(), (0,))

    def test_timed_avatar(self):
        """成交装扮按绝对到期日转移，附加值随浏览时刻递减，原始镶嵌孔不得丢失。"""
        sockets = pack("<HIHI", 1, 0, 1, 0) + bytes(18)
        a = self.prepare(avatar=sockets)
        self.create_stall(a)
        a.send(90, self.title + b"\1" + pack("<HIBHI", 0, 100, 1, 4, 1))
        self.assertIn((1, 90, b"\1"), [a.receive() for _ in range(4)])
        b = self.visit(a)
        b.send(86, pack("<I", a.actor))
        k, op, data = b.receive()
        self.assertEqual((k, op, data[:14]), (1, 86, pack("<BHBHII", 1, a.actor, 1, 0, 100, 39000)))
        self.assertGreater(int.from_bytes(data[14:18], "little"), 1)
        self.assertEqual(data[-34:], pack("<I", 30) + sockets)
        body = pack("<HI", 0, 1)
        b.send(85, body)
        receipts = [b.receive() for _ in range(4)]
        self.assertIn((0, 83, body), receipts)
        receipt, = [data for kind, op, data in receipts if (kind, op) == (1, 85)]
        self.assertEqual(receipt[-34:], pack("<I", 30) + sockets)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT character_id,item_id,avatar_sockets,expires_at FROM "
                                        "character_items WHERE space=1").fetchall(), [(2, 39000, sockets, 4102444800)])

    def test_recovery(self):
        """拍卖优惠券同样可开店。模拟进程退出并重启两次，邮件不得重复发放。"""
        a = self.prepare(service=29)
        self.stock(a)
        for _ in range(2):
            self.stop()
            self.start()
            with closing(mysql_database.Session(self.db)) as db:
                self.assertEqual(db.execute("SELECT item_id,additional,durability,sealed FROM character_mail ORDER BY id").fetchall(),
                                 [(3171, 5, 0, 0), (27106, 711, 31, 1)])
                self.assertEqual(db.execute("SELECT COUNT(*) FROM private_store_items").fetchone(), (0,))

    def test_disconnect_rollback(self):
        """摊主断线时模拟收摊回滚。访客立即退出，重选摊主只退一次寄售物品。"""
        a = self.prepare()
        self.stock(a)
        b = self.visit(a)
        b.send(86, pack("<I", a.actor))
        self.assertEqual(b.receive()[:2], (1, 86))
        mysql_database.ddl(self.db, "CREATE TRIGGER reject_return BEFORE DELETE ON private_store_items "
                           "FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='fixture reject return'")
        a.close()
        self.assertCountEqual([b.receive(), b.receive()], [(0, 80, b""), (0, 79, pack("<H", a.actor))])
        self.assertEqual(b.receive(), (0, 6, pack("<H", a.actor)))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM private_store_items").fetchone(), (2,))
            self.assertEqual(db.execute("SELECT COUNT(*) FROM character_mail").fetchone(), (0,))
            self.assertEqual(db.execute("SELECT additional FROM character_items WHERE character_id=1 AND slot=73")
                             .fetchone(), (15,))
            mysql_database.ddl(self.db, "DROP TRIGGER reject_return")
            seller = self.peer()
            for _ in range(2):
                seller.roster()
                test_town_presence.TownPresence.select(self, seller, 0)
                self.assertEqual(seller.mail_count, 2)
                self.assertEqual(db.execute("SELECT COUNT(*) FROM private_store_items").fetchone(), (0,))
                self.assertEqual(db.execute("SELECT item_id,additional,durability,sealed FROM character_mail "
                                            "ORDER BY id").fetchall(), [(3171, 5, 0, 0), (27106, 711, 31, 1)])
                seller.send(7)
                self.assertEqual(seller.receive(), (1, 7, b"\1\0"))

    def test_denied(self):
        """无任一有效账号权益时，公开街道也不能摆摊。"""
        a = self.prepare(service=None)
        a.send(88, self.place)
        self.assertEqual(a.receive(), (1, 88, b"\0\3"))

    def test_display_and_sell_windows(self):
        """由本人驴子点选地面，标价对话框阻止点击穿透，正式开店后禁止再次上架。"""
        self.characters().close()
        click = test_npc.click
        right = test_npc.test_equipment.right_click
        enter = test_npc.ENTER + enter_street() + walk('Down', 600)
        actions = enter + [dict(type="checkpoint", name="street"), dict(type="click", control="private:donkey")]
        # 角色正上方是通往私人房间的传送门，选道路上的有效地面。
        actions += click(145, 347) + [dict(type="wait_server"), dict(type="checkpoint", name="prepare")]
        # 982989 打开即聚焦。空店不能开张，公告存在时点击右下撤销不能收摊。
        actions += [dict(type="text", text="材料与装备"), dict(type="click", control="private:open")]
        actions += click(185, 404) + [dict(type="checkpoint", name="empty"), dict(type="click", control="dialog-ok")]
        actions += right(348, 220) + [dict(type="checkpoint", name="price")]
        actions += click(181, 397) + [dict(type="checkpoint", name="blocked")]
        actions += [dict(type="click", control="private:edit:cancel")]
        actions += right(348, 220) + [dict(type="text", text="100"), dict(type="click", control="private:edit:ok"),
                                     dict(type="checkpoint", name="display")]
        actions += [dict(type="click", control="inventory:page:2")]
        # 984B81 累加上一件短剑的 100，单独这组 3 件尚未达到上限。
        actions += right(348, 220) + [dict(type="text", text="715827850"), dict(type="click", control="private:edit:ok"),
                                     dict(type="text", text="3"), dict(type="click", control="stack-number:ok"),
                                     dict(type="checkpoint", name="overflow"), dict(type="click", control="dialog-ok")]
        actions += right(348, 220) + [dict(type="text", text="200"), dict(type="click", control="private:edit:ok"),
                                     dict(type="checkpoint", name="stack"), dict(type="text", text="3"),
                                     dict(type="click", control="stack-number:ok"),
                                     dict(type="checkpoint", name="split")]
        actions += [dict(type="click", control="private:open"), dict(type="wait_server"),
                    dict(type="checkpoint", name="selling"), dict(type="click", control="private:cancel"),
                    dict(type="wait_server"), dict(type="checkpoint", name="closed")]
        report = self.ui(actions, "display")[0]["checkpoints"]
        for point, key in [("street", "private:donkey"), ("prepare", "private:insert"),
                           ("price", "private:price"), ("blocked", "private:price"),
                           ("display", "private:item:0"), ("stack", "stack-number:input"),
                           ("split", "private:item:1"), ("split", "inventory:item:73"),
                           ("selling", "private:item:1"), ("selling", "private:label:0")]:
            self.assertIn(key, report[point]["control_names"])
        self.assertNotIn("inventory:item:9", report["display"]["control_names"])
        self.assertEqual(report["prepare"]["control_names"][report["prepare"]["ui"]["focus"]], "private:title-input")
        self.assertIn("private:open", report["empty"]["control_names"])
        self.assertEqual(report["empty"]["flow"]["modal"]["message"], "还未指定出售的物品")
        # 标价窗和数量窗共用中文文字按钮，保留原面板坐标、按钮命中范围与输入焦点。
        for phase, prefix, panel in [("price", "private:edit", "private:edit:panel"),
                                     ("blocked", "private:edit", "private:edit:panel"),
                                     ("stack", "stack-number", "stack-number:panel")]:
            cp = report[phase]
            names, ui = cp["control_names"], cp["ui"]
            left, top = ui["states"][names.index(panel)]["position"]
            for key, label, offset in [("ok", "确认", 25), ("cancel", "取消", 86)]:
                idx = names.index(f"{prefix}:{key}")
                self.assertEqual(ui["states"][idx]["text"], label)
                hits = [h["rect"] for h in ui["hits"] if h["control"] == idx and h["action"]["type"] == "activate"]
                self.assertEqual(hits, [[left+offset, top+41, 56, 23]])
        self.assertEqual(report["price"]["control_names"][report["price"]["ui"]["focus"]], "private:price")
        self.assertEqual(report["overflow"]["flow"]["modal"]["message"], "已超出交易的总金额上限")
        self.assertNotIn("private:item:1", report["overflow"]["control_names"])
        self.assertIn("inventory:item:73", report["overflow"]["control_names"])
        self.assertNotIn("private:insert", report["selling"]["control_names"])
        # 店主在第 0 格看见本人背包已有的封装标志，空格底图由同一次准备窗口取样。
        TradeIcon().assert_sealed(self, self.shots["selling"], (38, 283), background=self.shots["prepare"])
        self.assertNotIn("private:inside", report["closed"]["control_names"])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT item_id,additional FROM character_items ORDER BY slot").fetchall(),
                             [(27106, 711), (3171, 20)])

    def test_drag_and_insert(self):
        """从店名输入框切到背包，跨帧拖放、取出和放入都用真实左键，最后实际开店。"""
        self.characters(29).close()
        click, pointer = test_npc.click, test_npc.pointer
        actions = test_npc.ENTER + enter_street() + walk('Down', 600)
        actions += [dict(type='click', control='private:donkey')] + click(145, 347)
        actions += [dict(type='wait_server'), dict(type='text', text='材料与装备')]
        # 第一个背包格拖到商店第二行末格，不能用自动寻找首个空格代替落点。
        actions += [pointer(348, 220), dict(type='mouse', down=True), pointer(244, 329),
                    dict(type='tick', milliseconds=50), dict(type='mouse', down=False),
                    dict(type='checkpoint', name='drag-price'), dict(type='text', text='100'),
                    dict(type='click', control='private:edit:ok'), dict(type='checkpoint', name='dragged')]
        actions += click(171, 362) + click(244, 329) + [dict(type='checkpoint', name='removed')]
        actions += click(129, 362) + click(348, 220)
        actions += [dict(type='checkpoint', name='insert-price'), dict(type='text', text='100'),
                    dict(type='click', control='private:edit:ok'), dict(type='checkpoint', name='inserted')]
        actions += click(109, 401) + [dict(type='wait_server'), dict(type='checkpoint', name='selling')]
        actions += click(195, 401) + [dict(type='wait_server'), dict(type='checkpoint', name='closed')]
        report = self.ui(actions, 'drag-insert')[0]['checkpoints']
        for phase in ('drag-price', 'insert-price'):
            self.assertIn('private:price', report[phase]['control_names'], phase)
        self.assertIn('private:item:13', report['dragged']['control_names'])
        self.assertNotIn('inventory:item:9', report['dragged']['control_names'])
        self.assertNotIn('private:item:13', report['removed']['control_names'])
        self.assertIn('inventory:item:9', report['removed']['control_names'])
        self.assertIn('private:item:0', report['inserted']['control_names'])
        self.assertIn('private:item:0', report['selling']['control_names'])
        self.assertNotIn('private:insert', report['selling']['control_names'])
        self.assertNotIn('private:inside', report['closed']['control_names'])

    def test_touch_stall(self):
        """触屏点驴子选址，长按拖装备，点放入拆分材料，开店后收摊核对库存。"""
        from test_mobile_touch import ENTER, WAIT, play, save
        from test_touch_inventory import bag, drag, tap
        self.characters(29).close()
        folder = Path(mkdtemp(prefix='stall-touch-', dir=os.environ.get('DNF_NAV_SCREENSHOTS') or self.root))
        events = ENTER + enter_street() + walk('Down', 600)
        events += tap((370, 257)) + tap((145, 347)) + [WAIT, save('prepare', folder)]
        events += [dict(type='commit', text='材料与装备')]
        events += drag((348, 220), (244, 329), 420) + [save('price', folder), dict(type='commit', text='100')]
        events += tap((214, 345)) + [save('equipment', folder)]
        events += tap((455, 190)) + tap((129, 362)) + tap((348, 220))
        events += [save('material', folder), dict(type='commit', text='200')] + tap((318, 236))
        events += [save('amount', folder), dict(type='commit', text='3')] + tap((320, 235))
        events += [save('display', folder)] + tap((109, 401)) + [WAIT, save('selling', folder)]
        events += tap((195, 401)) + [WAIT, save('closed', folder)]
        report = play(self.root, events, self.address)
        for phase, key in [('prepare', 'private:title-input'), ('price', 'private:price'),
                           ('equipment', 'private:item:13'), ('material', 'private:price'),
                           ('amount', 'stack-number:input'), ('display', 'private:item:0'),
                           ('selling', 'private:item:13'), ('selling', 'private:item:0')]:
            self.assertIn(key, report[phase]['control_names'], phase)
        self.assertNotIn('private:insert', report['selling']['control_names'])
        self.assertEqual(bag(report['selling'])['0']['73']['additional'], 17)
        self.assertNotIn('9', bag(report['selling'])['0'])
        self.assertEqual(bag(report['closed'])['0']['73']['additional'], 20)
        self.assertNotIn('private:inside', report['closed']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items ORDER BY slot').fetchall(),
                             [(27106, 711), (3171, 20)])

    def test_buy_window(self):
        """买家从 86 恢复封装短剑边框；取消、再购买两份材料后，未售短剑仍须封装。"""
        a = self.prepare()
        self.stock(a)
        actions = [dict(type='wait_server'), dict(type='key', key='ArrowRight'),
                   dict(type='key', key='Enter'), dict(type='wait_server')] + enter_street()
        actions += [dict(type="checkpoint", name="street"), test_npc.pointer(450, 319), dict(type="checkpoint", name="hover"),
                    dict(type="click", control=f"private:enter:{a.actor}"),
                    dict(type="wait_server"), dict(type="checkpoint", name="shop")]
        actions += [test_npc.pointer(242, 328), dict(type="checkpoint", name="equipment")]
        actions += test_npc.test_equipment.right_click(242, 328)
        actions += [dict(type="checkpoint", name="funds"), dict(type="click", control="dialog-ok")]
        actions += [test_npc.pointer(82, 294), dict(type="checkpoint", name="price")]
        actions += [dict(type="click", control="private:buy")] + test_npc.click(82, 294)
        actions += [dict(type="checkpoint", name="amount"), dict(type="text", text="1"),
                    dict(type="click", control="stack-number:ok"), dict(type="checkpoint", name="single"),
                    dict(type="click", control="private:edit:cancel")]
        actions += test_npc.test_equipment.right_click(82, 294)
        actions += [dict(type="text", text="2"), dict(type="click", control="stack-number:ok"),
                    dict(type="checkpoint", name="confirm"),
                    dict(type="click", control="private:edit:ok"), dict(type="wait_server"),
                    dict(type="checkpoint", name="bought"), dict(type="key", key="Escape"),
                    dict(type="wait_server"), dict(type="checkpoint", name="closed")]
        report = self.ui(actions, "browse")[0]["checkpoints"]
        for point, key in [("street", f"private:store:{a.actor}"), ("shop", "private:buy"),
                           ("shop", "private:item:13"), ("amount", "stack-number:input"),
                           ("confirm", "private:edit:ok"), ("bought", "private:item:1")]:
            self.assertIn(key, report[point]["control_names"])
        self.assertNotIn("private:insert", report["shop"]["control_names"])
        amount = dict(zip(report["amount"]["control_names"], report["amount"]["ui"]["states"]))
        self.assertEqual(amount["stack-number:input"]["editor"]["text"], "1")
        self.assertEqual(amount["stack-number:panel"]["position"], [0, 258])
        street = dict(zip(report["street"]["control_names"], report["street"]["ui"]["states"]))
        owner = street[f"private:owner:{a.actor}"]
        x, y = street[f"private:store:{a.actor}"]["position"]
        self.assertEqual(street[f"private:carpet:{a.actor}"]["position"], [x - 65, y - 51])
        self.assertEqual(owner["position"][1], y - 3 * 63 + 42)
        self.assertEqual(owner["text"], "Lv.1 装扮甲")
        Booth().assert_street(self, self.shots, x, y)
        self.assertIn("余额不足", report["funds"]["flow"]["modal"]["message"])
        self.assertNotIn("stack-number:input", report["funds"]["control_names"])
        for phase, label, total in [("single", "炉岩炭", 100), ("confirm", "[炉岩炭]2个", 200)]:
            p = report[phase]
            message = "".join(state["text"] for name, state in zip(p["control_names"], p["ui"]["states"])
                              if name.startswith("private:edit:line:"))
            self.assertTrue(message.startswith(label), message)
            self.assertIn(str(total), message)
        # 984DC4 的原点 (29,168) 加 (9,115)，982020 按 7 列和 32 像素步长定位第 13 格。
        ref = TradeIcon()
        for phase in ("shop", "bought"):
            with self.subTest(phase=phase):
                self.assertIn("private:item:13", report[phase]["control_names"])
                ref.assert_sealed(self, self.shots[phase], (38 + 6 * 32, 283 + 32))
        self.assertNotIn("private:inside", report["closed"]["control_names"])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT additional FROM private_store_items WHERE store_slot=1").fetchone(), (3,))
            self.assertEqual(db.execute("SELECT item_id,additional FROM character_items WHERE character_id=2").fetchall(), [(3171, 2)])

    def test_sellout_window(self):
        """访客收到开张公告即买走唯一一件装备。店主 UI 需主动发出 89，退去摊位并保留 1338 公告。"""
        self.characters().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_items SET attribute=4 WHERE character_id=1 AND slot=9")
        buyer = self.peer()
        buyer.roster()
        test_town_presence.TownPresence.select(self, buyer, 1)
        test_town_presence.TownPresence.cross(self, buyer, self.gate, 0, 785, 158)
        buyer.sock.settimeout(float(os.environ.get("DNF_TEST_PEER_TIMEOUT", "35")))

        def buy_last_item():
            """只等待协议事件，买家不主动退出，不用定时休眠伪造店主的关店时机。"""
            while True:
                kind, opcode, body = buyer.receive()
                if (kind, opcode) == (0, 81):
                    break
            self.assertEqual(body[2:], self.title)
            owner = int.from_bytes(body[:2], "little")
            buyer.send(86, pack("<I", owner))
            kind, opcode, data = buyer.receive()
            self.assertEqual((kind, opcode, data[:4]), (1, 86, pack("<BHB", 1, owner, 1)))
            self.assertEqual(data[4:14], pack("<HII", 0, 100, 27106))
            buyer.send(85, pack("<HI", 0, 1))
            frames = [buyer.receive() for _ in range(4)]
            self.assertEqual([f[:2] for f in frames], [(0, 83), (1, 85), (0, 13), (0, 13)])
            self.assertEqual(frames[1][2][:5], pack("<BI", 1, 9900))
            self.assertCountEqual([buyer.receive(), buyer.receive()], [(0, 80, b""), (0, 79, pack("<H", owner))])

        actions = test_npc.ENTER + enter_street() + walk("Down", 600)
        actions += [dict(type="click", control="private:donkey")] + test_npc.click(145, 347)
        actions += [dict(type="wait_server"), dict(type="text", text="材料与装备")]
        actions += test_npc.test_equipment.right_click(348, 220)
        actions += [dict(type="text", text="100"), dict(type="click", control="private:edit:ok"),
                    dict(type="click", control="private:open"), dict(type="wait_server"),
                    dict(type="wait_status", control="dialog-ok"), dict(type="wait_server"),
                    dict(type="wait_status", control="private:donkey"), dict(type="checkpoint", name="receipt"),
                    dict(type="click", control="dialog-ok"), dict(type="checkpoint", name="closed")]
        with ThreadPoolExecutor(max_workers=1) as watchers:
            visitor = watchers.submit(buy_last_item)
            try:
                report = self.ui(actions, "sellout")[0]["checkpoints"]
            except Exception:
                buyer.close()
                raise
            visitor.result()
        receipt = report["receipt"]
        self.assertNotIn("private:inside", receipt["control_names"])
        text = receipt["flow"]["modal"]["message"]
        self.assertIn("[顾客]以100金币购得(手续费4金币)", text)
        self.assertNotIn("+4", text)
        self.assertIsNone(report["closed"]["flow"]["modal"])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(),
                             [(10096,), (9900,)])
            self.assertEqual(db.execute("SELECT character_id,sealed,attribute FROM character_items WHERE item_id=27106").fetchall(),
                             [(2, 1, 4)])

    def test_competing_visitors(self):
        """两次在同一访客输入中到达 83。部分售出后数量框保留，卖完后由最终确认发出 1353。"""
        owner = self.prepare()
        other = self.peer()
        other.roster()
        self.assertEqual(other.create("先客")[0], b"\1")
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_progress SET gold=10000 WHERE character_id=3")
        test_town_presence.TownPresence.select(self, other, 2)
        test_town_presence.TownPresence.cross(self, other, self.gate, 0, 785, 158, [(owner, self.seller)])
        self.stock(owner)
        for op in (78, 81):
            self.assertEqual(other.receive()[:2], (0, op))
        other.send(86, pack("<I", owner.actor))
        self.assertEqual(other.receive()[:2], (1, 86))
        done = Event()

        def compete():
            """依据正式客户端已经写出的检查点购买，附近发言和离场各作一次同频道的顺序标志。"""
            try:
                for phase, count in [("ready", 2), ("confirm", 3)]:
                    while not (phase in getattr(self, "shots", {}) and self.shots[phase].exists()):
                        if done.wait(0.05):
                            return
                    other.send(85, pack("<HI", 1, count))
                    while True:
                        kind, opcode, body = other.receive()
                        if kind == 1:
                            self.assertEqual((opcode, body[0]), (85, 1))
                            break
                    for _ in range(2):
                        self.assertEqual(other.receive()[:2], (0, 13))
                    if phase == "ready":
                        other.send(17, pack("<BHI", 3, other.actor, 0) + wire("先买两个"))
            finally:
                other.close()

        actions = [dict(type='wait_server'), dict(type='key', key='ArrowRight'),
                   dict(type='key', key='Enter'), dict(type='wait_server')] + enter_street()
        actions += [dict(type="wait_status", town_players=2), dict(type="click", control=f"private:enter:{owner.actor}"),
                    dict(type="wait_server")] + test_npc.test_equipment.right_click(82, 294)
        actions += [dict(type="text", text="4"), dict(type="checkpoint", name="ready"),
                    dict(type="wait_status", chat_last="先客 : 先买两个"), dict(type="click", control="stack-number:ok"),
                    dict(type="checkpoint", name="partial"), dict(type="click", control="dialog-ok"),
                    dict(type="click", control="stack-number:cancel")] + test_npc.test_equipment.right_click(82, 294)
        actions += [dict(type="text", text="2"), dict(type="click", control="stack-number:ok"),
                    dict(type="checkpoint", name="confirm"), dict(type="wait_status", town_players=1),
                    dict(type="checkpoint", name="sold"), dict(type="click", control="private:edit:ok"),
                    dict(type="checkpoint", name="short"), dict(type="click", control="dialog-ok")]
        with ThreadPoolExecutor(max_workers=1) as watchers:
            visitor = watchers.submit(compete)
            try:
                report = self.ui(actions, "race")[0]["checkpoints"]
            finally:
                done.set()
                visitor.result()
        self.assertEqual(report["partial"]["flow"]["modal"]["message"], "物品数量不足")
        self.assertIn("stack-number:input", report["partial"]["control_names"])
        self.assertIn("private:edit:ok", report["sold"]["control_names"])
        self.assertNotIn("private:item:1", report["sold"]["control_names"])
        self.assertNotIn("private:edit:ok", report["short"]["control_names"])
        self.assertEqual(report["short"]["flow"]["modal"]["message"], "物品不足")
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(),
                             [(10480,), (10000,), (9500,)])
