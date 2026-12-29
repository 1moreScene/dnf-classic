"""三类物品的全表证据、临时频道及离屏背包回归。"""
from contextlib import closing
import csv
import json
import mysql_database
import subprocess
import unittest
from unittest.mock import patch

import test_characters as characters
import test_equipment as equipment
from test_equipment import right_click
from test_item_hover import OPEN, click
from test_skill_info import checkpoint, texts
from test_skill_quickslot import drag, pointer
from test_ui_runtime import png
from reference_characters import region


class MaterialData(unittest.TestCase):
    """独立清单与 Rust 消费者检查。"""

    def test_registry(self):
        """验证清单与当前 PVF 对应，不以脚本数量代替注册号数。"""
        from material_research import DOC, REGISTRIES, Archive, registry, declarations, digest
        archive = Archive((characters.ROOT / "dnf-client/Script.pvf").read_bytes())
        evidence = json.loads((DOC / "evidence/materials.json").read_bytes())
        self.assertEqual(digest(archive.data), evidence["project"])
        with (DOC / "items/materials.tsv").open(encoding="utf8") as stream:
            rows = {int(r["编号"]): r for r in csv.DictReader(stream, delimiter="\t")}
        self.assertEqual(len(rows), 913)
        for e in registry(archive, REGISTRIES["stk"]):
            raw = archive.read(e["path"])
            fields = declarations(raw)
            kind, param = fields["[stackable type]"]
            if kind not in ("[material]", "[material expert job]", "[quest]"):
                self.assertNotIn(e["id"], rows)
                continue
            row = rows.pop(e["id"])
            self.assertEqual((row["类型"], row["类型参数"], row["路径"], row["SHA256"]),
                             (kind, param, e["path"], digest(raw)))
            self.assertTrue(row["名称"])
            for key, value in row.items():
                if key.startswith("["):
                    self.assertEqual(value, " ".join(fields.get(key, [])))
        self.assertFalse(rows)
        meanings = json.loads((DOC / "stk-meanings.json").read_bytes())
        self.assertFalse(evidence["tags"].keys() - meanings.keys())
        self.assertEqual(len(evidence["images"]), 24)
        self.assertEqual(sum(len(v["frames"]) for v in evidence["images"].values()), 671)

    def test_consumers(self):
        """在真实脚本上逐项执行渲染、入包、分堆、期限与失败回滚。"""
        for args in (["-p", "dnf-client", "--lib", "material_items", "--", "--ignored"],
                     ["-p", "dnf-server", "--bin", "dnf-server", "material_items"]):
            result = subprocess.run(["cargo", "test", "--offline", *args], cwd=characters.ROOT,
                                    capture_output=True, timeout=900)
            self.assertEqual(result.returncode, 0, (result.stdout + result.stderr).decode("utf8", "replace"))
            self.assertIn(b"1 passed", result.stdout)


class MaterialPeer(characters.Peer):
    """给并行编译时的临时频道留出登录时间。"""

    def receive(self):
        """只放宽当前测试连接的等待时间。"""
        self.sock.settimeout(30)
        return super().receive()


class MaterialSession(unittest.TestCase):
    """仅使用独立账号、临时数据库和离屏回放。"""
    for method in ("start", "stop", "tearDown", "peer", "ui", "seed"):
        locals()[method] = getattr(equipment.EquipmentSession, method)

    def setUp(self):
        """建立本用例的连接和测试目录。"""
        self.enterContext(patch.object(characters, "Peer", MaterialPeer))
        equipment.EquipmentSession.setUp(self)

    def test_invalid_stack(self):
        """错误分栏、零数量及超过脚本上限的旧行都不得进入角色快照。"""
        self.seed([]).close()
        for slot, item, count in [(73, 3227, 1), (137, 3072, 1), (105, 3015, 1),
                                  (105, 3072, 0), (73, 7454, 101), (3, 3227, 1_000_001)]:
            with self.subTest(slot=slot, item=item, count=count):
                with closing(mysql_database.Session(self.root / "characters.json")) as db, db:
                    db.execute("DELETE FROM character_items")
                    db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                               "SELECT character_id,0,?,?,? FROM characters", (slot, item, count))
                peer = self.peer()
                peer.roster()
                peer.send(4, bytes(1))
                with self.assertRaises((EOFError, ConnectionError)):
                    peer.receive()

    def test_inventory(self):
        """三页都能查看，独立比较数量角标，普通右键不消耗，绝对到期不复活。"""
        items = [(3, 3015, 1), (4, 3015, 23), (73, 3015, 1), (74, 3015, 23),
                 (75, 7441, 1), (76, 7454, 99), (77, 7454, 100),
                 (137, 3227, 10), (138, 3600, 1), (105, 3072, 2), (106, 4041, 1)]
        self.seed([(0, slot, item, count, 0, b"", 0) for slot, item, count in items]).close()
        shot = self.root / "counts.png"
        swapped = self.root / "swapped.png"
        events = OPEN + [click("inventory:page:2"), dict(type="pointer_leave"),
                         dict(type="checkpoint", name="count", screenshot=str(shot)),
                         *drag((378, 220), (98, 455)),
                         dict(type="checkpoint", name="swapped", screenshot=str(swapped)),
                         *drag((98, 455), (378, 220)),
                         pointer(334, 206), checkpoint("normal"), *right_click(334, 206),
                         pointer(394, 206), checkpoint("expired"), click("inventory:page:3"),
                         pointer(334, 206), checkpoint("expert"), pointer(364, 206), checkpoint("card"),
                         click("inventory:page:4"), pointer(334, 206), checkpoint("quest"),
                         *right_click(334, 206), pointer(364, 206), checkpoint("scroll")]
        result, _ = self.ui(events, "material")
        pages = {k: v["ui"].get("item_info") for k, v in result["checkpoints"].items()}
        self.assertIsNone(pages["expired"])
        for key, name in (("normal", "哥布林手骨"), ("expert", "魔力溶解剂"),
                          ("quest", "寒气结晶"), ("scroll", "剑魂转职秘籍")):
            self.assertIn(name, texts(pages[key]))
        self.assertEqual(pages["card"]["id"], 3600)
        self.assertIn("光之城主赛格哈特", "".join(texts(pages["card"])))
        pixels = b"".join(png(shot)[2])
        other = b"".join(png(swapped)[2])
        for x, y in [(364, 206), (84, 441)]:
            top, bottom = (x, y, 28, 12), (x, y + 14, 28, 14)
            self.assertNotEqual(region(pixels, top), region(other, top))
            self.assertEqual(region(pixels, bottom), region(other, bottom))
        with closing(mysql_database.Session(self.root / "characters.json")) as db:
            current = db.execute("SELECT slot,item_id,additional FROM character_items WHERE space=0 ORDER BY slot")
            self.assertEqual(current.fetchall(), sorted(row for row in items if row[1] != 7441))


if __name__ == "__main__":
    unittest.main()
