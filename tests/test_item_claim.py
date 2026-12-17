"""在临时频道和数据库中验证自助领取，不操作用户窗口或账号。"""
from contextlib import closing
import sqlite3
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
        for slot in range(9, 41):
            self.command(peer, opcode, item)
            update = self.read(peer, 14)
            self.assertEqual(struct.unpack_from("<BHHI", update), (0, 1, slot, 27900))
        self.command(peer, opcode, item, b"\2")
        self.gate(peer)
        self.command(peer, 15)
        self.read(peer, 27)
        self.command(peer, opcode, struct.pack("<I", 1110), b"\0")
        with closing(sqlite3.connect(self.root / "characters.sqlite")) as db:
            self.assertEqual(db.execute(
                "SELECT name,item_id,count(*) FROM character_items JOIN characters USING(character_id) "
                "GROUP BY name,item_id").fetchall(), [("领取乙", 27900, 32)])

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
                  point("potion"), click("take:1110"), wait, click("take:1110"), wait,
                  click("tab:2"), *search("7361"), point("expired"), *search(""),
                  point("materials"), click("take:2000"), wait,
                  click("tab:3"), click("take:3227"), wait,
                  click("tab:4"), click("take:39000"), wait, point("avatar"),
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
        self.assertEqual(rect[0] + rect[2], 630)
        self.assertEqual(opened["game-window:claim:title"]["text"], "物品自助领取")
        self.assertEqual([opened[f"claim:tab:{i}"]["text"] for i in range(5)],
                         ["装备", "消耗品", "材料", "副职材料", "装扮"])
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
            line = slice((left + 6) * 3, 320 * 3)  # 避开指针本身。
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
                                    for x in range((left + 41) * 3, 320 * 3, 3)), item)

        verify_names("colors", "rarity.png", 9, [(28200, 0), (28201, 1), (28207, 2)])
        verify_names("caps", "caps.png", 0, [(42600, 0), (42601, 2)])
        self.assertEqual(states("weapon")["claim:list"]["items"][0]["value"], 27900)
        self.assertIn("claim:icon:27900", states("weapon"))
        self.assertEqual(states("empty")["claim:list"]["items"], [])
        self.assertEqual(states("preedit")["claim:list"]["items"], [])
        self.assertTrue(all("诺顿的专家" in row["text"] for row in states("potion")["claim:list"]["items"]))
        self.assertTrue(states("expired")["claim:take:7361"]["disabled"])
        self.assertEqual(states("materials")["claim:scroll"]["range_max"] + len(hits), 376)
        self.assertEqual(states("avatar")["claim:scroll"]["range_max"] + len(hits), 12513)
        self.assertNotIn("claim:list", report["control_names"])
        self.assertIn("inventory:item:9", report["control_names"])
        spaces = report["game_ui"]["data"]["inventory"]["spaces"]
        for space, slot, item in [(0, 9, 27900), (0, 41, 1110), (0, 73, 2000), (0, 137, 3227), (1, 0, 39000)]:
            self.assertEqual(spaces[str(space)][str(slot)]["id"], item)
        self.assertEqual(spaces["0"]["41"]["additional"], 2)
        with closing(sqlite3.connect(self.root / "characters.sqlite")) as db:
            self.assertEqual(db.execute(
                "SELECT name,count(*) FROM character_items JOIN characters USING(character_id) "
                "GROUP BY name").fetchall(), [("测试自助甲", 5)])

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
