"""在临时频道和数据库中验证自助领取，不操作用户窗口或账号。"""
from viewport import INSET
from contextlib import closing
import mysql_database
import struct
import unittest

import test_characters as characters
import test_party as party
import test_dungeon_session as dungeon
from test_ui_runtime import png
from reference_game_windows_exe import OriginalGameWindows


class ItemClaimTests(unittest.TestCase):
    """复用真实频道、登录和客户端离屏回放。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    command = party.PartyTests.command
    read = party.PartyTests.read
    gate = party.PartyTests.gate
    select = party.PartyTests.select

    def test_channel_limits(self):
        """未选角、选图、未知编号、别的分栏及已过期物品不得写入，满栏要整笔回滚。"""
        peer = self.peer()
        peer.roster()
        peer.create("领取甲")
        peer.create("领取乙")
        opcode = 0xfffd
        item = struct.pack("<I", 27900)
        self.command(peer, opcode, item, b"\0")
        self.select(peer, 1)
        for invalid in (0, 1, 2, 3072, 7361, 0xffffffff):
            self.command(peer, opcode, struct.pack("<I", invalid), b"\0")
        self.command(peer, opcode, item + struct.pack("<I", 2), b"\0")
        # 数量标记只用于多件，不能用批量领取绕过页签、装扮属性和尾部校验。
        for invalid in (struct.pack("<IHI", 1110, 0xffff, 0),
                        struct.pack("<IHI", 1110, 0xffff, 1),
                        struct.pack("<IHI", 1110, 0xffff, 2) + b"\1",
                        *(struct.pack("<IHI", i, 0xffff, 2) for i in (27900, 3227, 39000, 39064, 2050))):
            self.command(peer, opcode, invalid, b"\0")
        # 有选项的装扮缺少选择、选项越界、普通装备附带选择都拒绝。
        for invalid in (struct.pack("<I", 39000), struct.pack("<IH", 39000, 6),
                        struct.pack("<IH", 27900, 1), struct.pack("<IH", 39064, 1)):
            self.command(peer, opcode, invalid, b"\0")
        for slot in range(9, 41):
            self.command(peer, opcode, item)
            update = self.read(peer, 14)
            self.assertEqual(struct.unpack_from("<BHHI", update), (0, 1, slot, 27900))
        self.command(peer, opcode, item, b"\2")
        self.gate(peer)
        self.command(peer, 15)
        self.read(peer, 27)
        self.command(peer, opcode, struct.pack("<I", 1110), b"\0")
        with closing(mysql_database.Session(self.root / "characters.json")) as db:
            self.assertEqual(db.execute(
                "SELECT name,item_id,count(*) FROM character_items JOIN characters USING(character_id) "
                "GROUP BY name,item_id").fetchall(), [("领取乙", 27900, 32)])

    def test_carry_limit(self):
        """绕开数量框直接发请求，验证超额整笔拒绝、已有超限保留、锁定和不同期限计数。"""
        peer = self.peer()
        peer.roster()
        peer.create("携带测试")
        with closing(mysql_database.Session(self.root / "characters.json")) as db, db:
            db.executemany(
                "INSERT INTO character_items(character_id,space,slot,item_id,additional,expires_at) "
                "SELECT character_id,?,?,?,?,? FROM characters",
                [(0, 3, 7454, 55, 0), (0, 73, 7454, 40, 4102444800),
                 (2, 0, 7454, 100, 0), (0, 42, 1110, 1000, 0), (0, 43, 1110, 7, 0)])
        self.select(peer, 0)
        # 在选角后模拟已有锁，确保入包时按事务内的真实状态判断。
        with closing(mysql_database.Session(self.root / "characters.json")) as db, db:
            db.execute("INSERT INTO character_item_locks SELECT character_id,0,3,0 FROM characters")

        def claim(item, amount, accepted):
            """成功后必须有物品更新，失败后下一条命令前不得有部分通知。"""
            body = struct.pack("<I", item) if amount == 1 else struct.pack("<IHI", item, 0xffff, amount)
            self.command(peer, 0xfffd, body, bytes([1 if accepted else 2]))
            if accepted:
                self.read(peer, 14)

        claim(1025, 1001, False)
        claim(1025, 7, True)
        claim(1025, 1000, False)
        claim(1025, 993, True)
        claim(1025, 1, False)
        claim(1110, 1, False)
        claim(7454, 6, False)
        claim(7454, 5, True)
        claim(2500005, 1, True)
        claim(2500005, 1, False)
        with closing(mysql_database.Session(self.root / "characters.json")) as db:
            self.assertEqual(db.execute(
                "SELECT space,slot,item_id,additional FROM character_items ORDER BY space,slot").fetchall(),
                [(0, 3, 7454, 55), (0, 41, 1025, 1000), (0, 42, 1110, 1000), (0, 43, 1110, 7),
                 (0, 73, 7454, 40), (0, 74, 7454, 5), (0, 169, 2500005, 1), (2, 0, 7454, 100)])

    def test_claim_quantity(self):
        """数量框绑定物品，取消和零不发放，狂龙之吼只允许补足剩余额度。"""
        from test_chatting import lines
        from test_item_hover import click
        from test_skill_info import checkpoint
        from test_skill_quickslot import ENTER

        peer = self.peer()
        peer.roster()
        peer.create("数量测试")
        peer.close()
        wait = dict(type="wait_server")
        potion = click("claim:take:1025")
        ok = click("stack-number:ok")
        events = ENTER + [
            click("claim:open"), click("claim:tab:1"), click("claim:search"),
            dict(type="commit", text="1025"), potion, checkpoint("initial"),
            dict(type="text", text="25"), click("stack-number:cancel"),
            potion, dict(type="key", key="Escape"), potion, dict(type="text", text="0"), ok, checkpoint("empty"),
            potion, dict(type="text", text="7"), dict(type="key", key="Enter"), wait,
            potion, dict(type="text", text="1000"), checkpoint("clamped"),
            dict(type="key", key="Enter"), wait,
            checkpoint("capped"), potion, checkpoint("full"),
            click("claim:search"), dict(type="key", key="SelectAll"), dict(type="commit", text="1110"),
            click("claim:take:1110"), dict(type="text", text="995"), ok, wait,
            click("claim:take:1110"), click("stack-number:plus-ten"), ok, wait, checkpoint("stepped"),
            click("claim:tab:2"), click("claim:search"), dict(type="key", key="SelectAll"),
            dict(type="commit", text="3037"), click("claim:take:3037"),
            dict(type="text", text="32000001"), ok, wait, checkpoint("no_room"),
        ]
        report, _ = self.ui(events, "claim-quantity")
        points = report["checkpoints"]
        first = points["initial"]
        editor = first["ui"]["states"][first["control_names"].index("stack-number:input")]["editor"]
        self.assertEqual(editor["text"], "1")
        self.assertNotIn("stack-number:input", points["empty"]["control_names"])
        self.assertNotIn("41", points["empty"]["game_ui"]["data"]["inventory"]["spaces"]["0"])
        clamped = points["clamped"]
        control = clamped["control_names"].index("stack-number:input")
        self.assertEqual(clamped["ui"]["states"][control]["editor"]["text"], "993")
        self.assertNotIn("stack-number:input", points["full"]["control_names"])
        self.assertIn("已超出物品持有数上限", "".join(lines(points["full"])))
        self.assertEqual(points["no_room"]["flow"]["modal"], {"type": "notice", "message": "物品栏空间不足"})
        for name in ("capped", "full"):
            bag = points[name]["game_ui"]["data"]["inventory"]["spaces"]["0"]
            self.assertEqual([(i["id"], i["additional"]) for i in bag.values() if i["id"] == 1025],
                             [(1025, 1000)])
        with closing(mysql_database.Session(self.root / "characters.json")) as db:
            self.assertEqual(db.execute("SELECT slot,additional FROM character_items ORDER BY slot").fetchall(),
                             [(41, 1000), (42, 1000)])
        bag = points["stepped"]["game_ui"]["data"]["inventory"]["spaces"]["0"]
        self.assertEqual((bag["42"]["id"], bag["42"]["additional"]), (1110, 1000))

    def test_claim_icon_hover_and_equipment_types(self):
        """在真实列表中检验礼盒命中、下拉层遮挡、联动分类和检索后生成的说明。"""
        from test_skill_info import checkpoint, texts
        from test_skill_quickslot import ENTER, key, pointer

        peer = self.peer()
        peer.roster()
        peer.create("筛选甲")
        peer.close()

        def click(name):
            """使用领取窗口的公共控件名。"""
            return dict(type="click", control="claim:" + name)

        def choose(level, index):
            """通过实际下拉行点击，覆盖选择事件和窗口重建。"""
            return [click(("category", "kind", "subtype")[level]),
                    pointer((163, 236, 312)[level], 105 + index * 16),
                    dict(type="mouse", down=True), dict(type="mouse", down=False)]

        def search(value):
            """替换当前搜索词。"""
            return [click("search"), dict(type="key", key="SelectAll"),
                    dict(type="commit", text=value) if value else dict(type="key", key="Backspace")]

        icon = pointer(164, 123)
        events = ENTER + [click("open"), pointer(148, 107), checkpoint("corner"),
                          pointer(180, 123), checkpoint("edge"), pointer(164, 139), checkpoint("gap"),
                          icon, dict(type="wheel", lines=-3), checkpoint("scroll"),
                          click("category"), icon, checkpoint("overlay"),
                          dict(type="mouse", down=True), dict(type="mouse", down=False),
                          checkpoint("weapon"), *choose(1, 1), checkpoint("sword"),
                          *choose(2, 1), icon, checkpoint("short_sword"),
                          *search("10000"), icon, checkpoint("mismatch"), *search(""),
                          *choose(0, 2), *choose(1, 1), *choose(2, 1), icon, checkpoint("cloth"),
                          *search("10000"), icon, checkpoint("match"),
                          *search(""), *choose(0, 3), *choose(1, 3), icon, checkpoint("ring"),
                          *choose(0, 4), icon, checkpoint("title"),
                          *choose(0, 0), *search("27900"), icon, checkpoint("normal"),
                          key("F6", True), checkpoint("details"), key("F6", False)]
        for tab, item in enumerate((1110, 2000, 3227, 39000), 1):
            events += [click(f"tab:{tab}"), *search(str(item)), icon, checkpoint(str(item))]
        events += [click("take:39000"), icon, checkpoint("modal")]
        report, _ = self.ui(events, "claim-types")
        points = report["checkpoints"]
        ui = {name: cp["ui"] for name, cp in points.items()}

        def state(name, control):
            """查找该检查点重建后的控件。"""
            return ui[name]["states"][points[name]["control_names"].index("claim:" + control)]

        def options(name, control):
            """读取实际挂载的中文菜单。"""
            return [v["text"] for v in state(name, control)["items"]]

        self.assertEqual(ui["corner"]["item_hover"]["context"], 24)
        self.assertEqual(ui["corner"]["item_hover"]["position"], [150, 109])
        self.assertEqual(ui["corner"]["item_info"]["id"], 10000)
        for name in ("edge", "gap", "overlay", "mismatch", "modal"):
            self.assertNotIn("item_info", ui[name], name)
        self.assertEqual(ui["scroll"]["item_info"]["id"], state("corner", "list")["items"][3]["value"])
        self.assertEqual(options("weapon", "category"), ["全部", "武器", "防具", "首饰", "称号"])
        self.assertEqual(options("weapon", "kind"), ["全部", "鬼剑士", "格斗家", "神枪手", "魔法师", "圣职者"])
        self.assertIn("光剑", options("sword", "subtype"))
        self.assertEqual(state("mismatch", "list")["items"], [])
        for name, expected in (("short_sword", "短剑"), ("cloth", "布甲"), ("cloth", "上衣"),
                               ("ring", "戒指"), ("title", "称号"), ("39000", "未选择属性")):
            self.assertIn(expected, texts(ui[name]["item_info"]), name)
        self.assertEqual(ui["match"]["item_info"]["id"], 10000)
        self.assertEqual(ui["normal"]["item_info"]["id"], 27900)
        self.assertTrue(ui["details"]["item_info"]["detailed"])
        for item in (1110, 2000, 3227, 39000):
            self.assertNotIn("claim:category", points[str(item)]["control_names"])
            self.assertEqual(ui[str(item)]["item_info"]["id"], item)

    def test_claim_filter_skins_at_left_edge(self):
        """拖到宽屏左侧，按 WindowCommon 原帧核对称号的禁用箭头和装扮搜索框。"""
        from reference_characters import Reference, region
        from test_item_hover import click
        from test_skill_quickslot import ENTER, pointer

        peer = self.peer()
        peer.roster()
        peer.create("筛选框")
        peer.close()

        def capture(name):
            """保留同一窗口切页前后的宽屏画布。"""
            return dict(type="checkpoint", name=name, screenshot=str(self.root / f"{name}.png"))

        events = ENTER + [
            click("claim:open"), click("claim:category"), pointer(163, 105 + 4 * 16),
            dict(type="mouse", down=True), dict(type="mouse", down=False),
            pointer(320, 38), dict(type="mouse", down=True), pointer(100, 38),
            dict(type="tick", milliseconds=100), dict(type="mouse", down=False), capture("title"),
            click("claim:tab:4"), dict(type="pointer_leave"), capture("avatar"),
            dict(type="visible", control="claim:search", value=False), capture("base"),
        ]
        report, _ = self.ui(events, "claim-filters")
        points = report["checkpoints"]
        common = "interface/windowcommon.img"
        ref = Reference()
        title = points["title"]
        actual = b"".join(png(self.root / "title.png")[2])
        ref.canvas = bytearray(actual)
        for name, frame in (("category", 59), ("kind", 62), ("subtype", 62)):
            with self.subTest(combo=name):
                index = title["control_names"].index("claim:" + name)
                state = title["ui"]["states"][index]
                self.assertEqual(state["disabled"], frame == 62)
                rect = next(h["rect"] for h in title["ui"]["hits"] if h["control"] == index and h["part"])
                # 箭头只有四角透明，其余像素必须与对应状态的原图一致。
                ref.sprite(common, frame, rect[:2])
                self.assertEqual(region(actual, rect), region(ref.canvas, rect))

        avatar = points["avatar"]
        index = avatar["control_names"].index("claim:search")
        x, y, width, _ = next(h["rect"] for h in avatar["ui"]["hits"] if h["control"] == index)
        self.assertLess(x, 0)
        self.assertGreater(x + width, 0)
        # BA3220 的 18 像素原图与 12 像素行高。隐藏输入框取底图，包含半透明的中段。
        top = y - ((18 - 12) // 2 + 1)
        ref.canvas = bytearray(b"".join(png(self.root / "base.png")[2]))
        ref.sprite(common, 63, (x - 6, top))
        for column in range(x - 3, x + width):
            ref.sprite(common, 64, (column, top))
        ref.sprite(common, 65, (x + width, top))
        actual = b"".join(png(self.root / "avatar.png")[2])
        rect = (x - 6, top, width + 9, 18)
        self.assertEqual(region(actual, rect), region(ref.canvas, rect))

    def test_town_search_and_inventory(self):
        """点击五栏真实物品，验证输入法、跨页搜索、滚轮、堆叠和重建后的背包。"""
        peer = self.peer()
        peer.roster()
        peer.create("测试自助甲")
        peer.create("测试自助乙")
        peer.close()

        def click(name):
            """在真实命中框内按下并释放。"""
            return dict(type="click", control="claim:" + name)

        def search(text):
            """替换已提交的查询，保留输入法候选与提交的区别。"""
            return [click("search"), dict(type="key", key="SelectAll"),
                    dict(type="commit", text=text) if text else dict(type="key", key="Backspace")]

        def point(name):
            """记录窗口名称、控件和服务端通知后的状态。"""
            return dict(type="checkpoint", name=name)

        wait = dict(type="wait_server")
        events = [wait, dict(type="key", key="Enter"), wait, click("open"), point("open"),
                  dict(type="pointer", x=225, y=129), dict(type="wheel", lines=-3), point("scroll"),
                  *search("光剑"), dict(type="pointer", x=500, y=405),
                  dict(type="checkpoint", name="idle", screenshot=str(self.root / "idle.png")),
                  dict(type="pointer", x=350, y=334),
                  dict(type="checkpoint", name="colors", screenshot=str(self.root / "rarity.png")),
                  *search("27900"), point("weapon"), click("take:27900"), wait,
                  click("tab:1"), point("empty"), click("search"), dict(type="key", key="SelectAll"),
                  dict(type="preedit", text="诺顿"), point("preedit"),
                  dict(type="commit", text="诺顿"), dict(type="commit", text="的专家"),
                  point("potion"), click("take:1110"), dict(type="key", key="Enter"), wait,
                  click("take:1110"), dict(type="click", control="stack-number:ok"), wait,
                  click("tab:2"), *search("7361"), point("expired"), *search(""),
                  point("materials"), click("take:2000"), dict(type="text", text="23"),
                  dict(type="click", control="stack-number:ok"), wait,
                  click("tab:3"), click("take:3227"), wait,
                  click("tab:4"), click("take:39000"), point("unselected"),
                  dict(type="click", control="ability:cancel"), point("cancelled"),
                  click("take:39000"), dict(type="click", control="ability:choice"),
                  dict(type="pointer", x=290, y=169), dict(type="mouse", down=True),
                  dict(type="mouse", down=False), point("selected"),
                  dict(type="click", control="ability:accept"), wait, point("avatar"),
                  *search("帽子"), dict(type="pointer", x=500, y=405),
                  dict(type="checkpoint", name="caps", screenshot=str(self.root / "caps.png")),
                  dict(type="click", control="game-window:claim:close"), dict(type="key", key="I")]
        report, _ = self.ui(events, "item-claim")

        def states(name):
            """按公共控件名检查实际列表数据和交互状态。"""
            cp = report["checkpoints"][name]
            return dict(zip(cp["control_names"], cp["ui"]["states"]))

        opened = states("open")
        self.assertEqual(opened["claim:open"]["text"], "物品领取")
        cp = report["checkpoints"]["open"]
        entry = cp["control_names"].index("claim:open")
        self.assertEqual(cp["ui"]["parameters"][entry]["type"], "basic_button")
        rect = next(hit["rect"] for hit in cp["ui"]["hits"] if hit["control"] == entry)
        self.assertEqual(rect[0] + rect[2], 630 + INSET)
        self.assertEqual(opened["game-window:claim:title"]["text"], "物品自助领取")
        self.assertEqual([opened[f"claim:tab:{i}"]["text"] for i in range(6)],
                         ["装备", "消耗品", "材料", "副职材料", "装扮", "徽章"])
        self.assertEqual(states("scroll")["claim:list"]["items"][0]["value"],
                         opened["claim:list"]["items"][3]["value"])
        # 隔离执行原版 CNRDEquipment 虚表 +20，直接对照控件颜色和最终文字像素。
        exe = OriginalGameWindows()
        # 586349–5863AE 的原列表设置，用 AD3530 / AD3550 计算每行的实际位置。
        listing = exe.manager + 0x1000
        column = opened["claim:list"]
        x, top = column["position"]
        exe.write(listing + 0x14, x - 6, top - 52)
        exe.write(listing + 0x90, 6, 52, 40, 216, 3)
        control = cp["control_names"].index("claim:list")
        hits = [hit["rect"] for hit in cp["ui"]["hits"] if hit["control"] == control]
        self.assertEqual(len(hits), 7)
        for i, (rect, row) in enumerate(zip(hits, column["items"], strict=True)):
            left = exe.call(0xAD3530, listing, i, 1)
            y = exe.call(0xAD3550, listing, i, 1)
            self.assertEqual(rect, [left, y, hits[0][2], 40])
            self.assertEqual(opened[f"claim:icon:{row['value']}"]["position"], [left + 5, y + 5])
        # 第六行仅四周出现加法光边，文字区域和三像素行间隙保持原样。
        normal = png(self.root / "idle.png")[2]
        hover = png(self.root / "rarity.png")[2]
        left, y, _, h = hits[5]
        for dy in range(-3, h + 3):
            line = slice((INSET + left + 6) * 3, (INSET + 320) * 3)  # 避开指针本身。
            different = normal[y + dy][line] != hover[y + dy][line]
            self.assertEqual(different, dy in (0, 1, 2, 3, 36, 37, 38, 39), dy)

        equ = exe.manager
        exe.write(equ, 0xD29DFC, 2)

        def verify_names(checkpoint, filename, slot, items):
            """用本版 EQU 的部位与品级构造原实例，校验名称所在列的 RGB 像素。"""
            rows = states(checkpoint)["claim:list"]
            image = png(self.root / filename)[2]
            exe.write(equ + 0x124, slot)
            for item, rarity in items:
                exe.write(equ + 0x74, rarity)
                rgba = exe.call(exe.read(exe.read(equ) + 0x20), equ).to_bytes(4, "little")
                index = next(i for i, row in enumerate(rows["items"]) if row["value"] == item)
                self.assertEqual(rows["list_layout"]["colors"][index], list(rgba))
                y = hits[index][1] + 15
                self.assertTrue(any(line[x:x+3] == rgba[:3] for line in image[y:y + 14]
                                    for x in range((INSET + left + 41) * 3, (INSET + 320) * 3, 3)), item)

        verify_names("colors", "rarity.png", 9, [(28200, 0), (28201, 1), (28207, 2)])
        verify_names("caps", "caps.png", 0, [(42600, 0), (42601, 2)])
        self.assertEqual(states("unselected")["game-window:ability:title"]["text"], "装扮套装属性设置窗")
        self.assertEqual(states("unselected")["ability:choice"]["selection"], -1)
        self.assertTrue(states("unselected")["ability:accept"]["disabled"])
        self.assertNotIn("ability:choice", states("cancelled"))
        self.assertEqual(states("selected")["ability:choice"]["selection"], 3)
        self.assertFalse(states("selected")["ability:accept"]["disabled"])
        self.assertNotIn("ability:choice", states("avatar"))
        self.assertEqual(states("weapon")["claim:list"]["items"][0]["value"], 27900)
        self.assertIn("claim:icon:27900", states("weapon"))
        self.assertEqual(states("empty")["claim:list"]["items"], [])
        self.assertEqual(states("preedit")["claim:list"]["items"], [])
        self.assertTrue(all("诺顿的专家" in row["text"] for row in states("potion")["claim:list"]["items"]))
        self.assertTrue(states("expired")["claim:take:7361"]["disabled"])
        # 376 种普通材料已含比尔马克的 3209，另有四种 [quest] 入场券，两座塔共用 4183。
        tickets = (4083, 4176, 4183, 4343)
        self.assertEqual(states("materials")["claim:scroll"]["range_max"] + len(hits), 376 + len(tickets))
        self.assertEqual(states("avatar")["claim:scroll"]["range_max"] + len(hits), 12513)
        self.assertNotIn("claim:list", report["control_names"])
        self.assertIn("inventory:item:9", report["control_names"])
        spaces = report["game_ui"]["data"]["inventory"]["spaces"]
        for space, slot, item in [(0, 9, 27900), (0, 41, 1110), (0, 73, 2000), (0, 137, 3227), (1, 0, 39000)]:
            self.assertEqual(spaces[str(space)][str(slot)]["id"], item)
        self.assertEqual(spaces["0"]["41"]["additional"], 2)
        self.assertEqual(spaces["0"]["73"]["additional"], 23)
        self.assertEqual(spaces["1"]["0"]["durability"], 3)
        with closing(mysql_database.Session(self.root / "characters.json")) as db:
            self.assertEqual(db.execute(
                "SELECT name,count(*) FROM character_items JOIN characters USING(character_id) "
                "GROUP BY name").fetchall(), [("测试自助甲", 5)])
            self.assertEqual(db.execute(
                "SELECT item_id,durability FROM character_items WHERE space=1").fetchall(), [(39000, 3)])

    def test_claim_emblem(self):
        """徽章独立检索、预览、按脚本限量和合堆，重登仍在装扮栏的徽章页。"""
        from test_item_hover import click
        from test_skill_info import checkpoint, texts
        from test_skill_quickslot import ENTER, pointer

        peer = self.peer()
        peer.roster()
        peer.create("领取徽章甲")
        peer.close()
        wait = dict(type="wait_server")
        events = ENTER + [click("claim:open"), click("claim:tab:5"), checkpoint("all"),
                          click("claim:search"), dict(type="commit", text="闪耀的红色徽章"),
                          pointer(160, 120), checkpoint("name"), click("claim:tab:2"), checkpoint("materials"),
                          click("claim:tab:5"), click("claim:search"), dict(type="key", key="SelectAll"),
                          dict(type="commit", text="2500005"), pointer(160, 120), checkpoint("exact"),
                          click("claim:take:2500005"), wait, click("claim:take:2500005"),
                          click("claim:search"), dict(type="key", key="SelectAll"), dict(type="commit", text="2050"),
                          click("claim:take:2050"), wait, click("claim:take:2050"), wait,
                          click("game-window:claim:close")]
        report, _ = self.ui(events, "claim-emblem")
        points = report["checkpoints"]

        def state(point, name):
            """取指定页签里实际建立的列表或滚动控件。"""
            cp = points[point]
            return cp["ui"]["states"][cp["control_names"].index("claim:" + name)]

        self.assertEqual(state("all", "scroll")["range_max"] + len(state("all", "list")["items"]), 507)
        self.assertEqual(state("materials", "list")["items"], [])
        self.assertIn("claim:take:2500005", points["name"]["control_names"])
        self.assertEqual(state("exact", "list")["items"][0]["value"], 2500005)
        self.assertEqual(points["exact"]["ui"]["item_info"]["id"], 2500005)
        self.assertIn("力量", "".join(texts(points["exact"]["ui"]["item_info"])))
        reopened, _ = self.ui(ENTER + [dict(type="key", key="I"), click("inventory:kind:1"),
                                       click("inventory:avatar-page:1")], "emblem-relogin")
        self.assertIn("inventory:avatar-item:169", reopened["control_names"])
        for snapshot in (report, reopened):
            bag = snapshot["game_ui"]["data"]["inventory"]["spaces"]["0"]
            # 2500005 声明 [stack limit] 1，第二枚不能领取。2050 使用默认上限。
            self.assertEqual([(bag[i]["id"], bag[i]["additional"]) for i in ("169", "170")],
                             [(2500005, 1), (2050, 2)])
            self.assertNotIn("171", bag)
            self.assertNotIn("73", bag)

    def test_avatar_ability_popup(self):
        """核对空属性、关闭和取消、长列表滚动及技能下标沿通知和数据库往返。"""
        peer = self.peer()
        peer.roster()
        peer.create("选择装扮")
        peer.close()

        def click(name):
            """通过控件的实际命中区触发事件。"""
            return dict(type="click", control=name)

        def find(item):
            """在当前装扮页按精确编号重新检索。"""
            return [click("claim:search"), dict(type="key", key="SelectAll"),
                    dict(type="commit", text=str(item)), click(f"claim:take:{item}")]

        def point(name):
            """保存公共控件的选择与输入状态。"""
            return dict(type="checkpoint", name=name)

        wait = dict(type="wait_server")
        escape = dict(type="key", key="Escape")
        events = [wait, dict(type="key", key="Enter"), wait, click("claim:open"), click("claim:tab:4"),
                  *find(39064), point("none"), click("ability:accept"), wait,
                  *find(42201), click("ability:choice"), point("skin"), escape, point("collapsed"),
                  escape, point("dismissed"), *find(42601), click("game-window:ability:close"),
                  *find(40601), click("ability:choice"), dict(type="wheel", lines=-7), point("scrolled"),
                  dict(type="pointer", x=290, y=169), dict(type="mouse", down=True),
                  dict(type="mouse", down=False), point("skill"), click("ability:accept"), wait]
        report, _ = self.ui(events, "avatar-ability")

        def states(name):
            """按弹窗内的真实控件名称读取回放状态。"""
            cp = report["checkpoints"][name]
            return dict(zip(cp["control_names"], cp["ui"]["states"]))

        self.assertTrue(states("none")["ability:choice"]["disabled"])
        self.assertEqual(states("none")["ability:choice"]["text"], "无附加属性")
        self.assertFalse(states("none")["ability:accept"]["disabled"])
        self.assertEqual(len(states("skin")["ability:choice"]["items"]), 2)
        self.assertIn("物理伤害追加减少", states("skin")["ability:choice"]["items"][0]["text"])
        self.assertIn("ability:choice", states("collapsed"))
        self.assertNotIn("ability:choice", states("dismissed"))
        options = states("scrolled")["ability:choice"]
        self.assertEqual(options["scroll"], 7)
        self.assertIn("鬼斩", options["items"][0]["text"])
        self.assertNotIn("无技能", options["items"][5]["text"])
        self.assertEqual(states("skill")["ability:choice"]["selection"], 10)
        self.assertNotIn("ability:choice", report["control_names"])
        self.assertIn("claim:list", report["control_names"])
        bag = report["game_ui"]["data"]["inventory"]["spaces"]["1"]
        self.assertEqual(bag["1"]["durability"], 10)
        with closing(mysql_database.Session(self.root / "characters.json")) as db:
            self.assertEqual(db.execute(
                "SELECT item_id,durability FROM character_items WHERE space=1 ORDER BY slot"
            ).fetchall(), [(39064, 0), (40601, 10)])

    def test_hidden_in_dungeon(self):
        """带着领取窗口走到洛兰，选图和进图时隐藏入口，回城后重新显示入口。"""
        dungeon.DungeonSession.create(self)
        events = dungeon.gate_events()
        events[3:3] = [dict(type="click", control="claim:open"), dict(type="checkpoint", name="town")]
        events += [
            dict(type="click", control="worldmap-start"), dict(type="wait_server"),
            dict(type="tick", milliseconds=1000), dict(type="wait_server"),
            dict(type="tick", milliseconds=2400), dict(type="checkpoint", name="room"),
            dict(type="key", key="Escape"), dict(type="click", control="system:town"),
            dict(type="wait_server"), dict(type="tick", milliseconds=1000), dict(type="wait_server"),
        ]
        report, _ = self.ui(events, "claim-dungeon")
        points = report["checkpoints"]
        self.assertIn("claim:list", points["town"]["control_names"])
        self.assertEqual(points["room"]["flow"]["page"], "dungeon")
        for stage in ("gate", "room"):
            self.assertFalse(any(name.startswith(("claim:", "game-window:claim:"))
                                 for name in points[stage]["control_names"]))
        self.assertEqual(report["flow"]["page"], "town")
        self.assertIn("claim:open", report["control_names"])
        self.assertNotIn("claim:list", report["control_names"])
