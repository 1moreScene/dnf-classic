"""只检验成员与回调清单的生成和拒绝条件，游戏行为由独立 Rust 测试和回放验证。"""
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import skill_members as index
import skill_member_callbacks as events


class MemberIndexTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """读同一份登记底稿和生成数据，负例只修改内存副本。"""
        cls.original = index.read(index.TABLE)
        cls.records = index.read(index.DOC / "members.tsv")
        cls.by_id = {r["编号"]: r for r in cls.records}

    def test_owners(self):
        """无直接方法的类也要入表，每条成员保留所属类和独立登记号。"""
        ids = [r["编号"] for r in self.original if r["分类"] in ("类", "成员方法")]
        self.assertEqual(ids, [r["编号"] for r in self.records])
        self.assertEqual(len(self.by_id), len(ids))
        classes = {r["编号"] for r in self.records if r["分类"] == "类"}
        methods = [r for r in self.records if r["分类"] == "成员方法"]
        self.assertEqual((len(classes), len(methods)), (58, 883))
        self.assertEqual(len(classes - {m["所属类ID"] for m in methods}), 19)
        for row in methods:
            self.assertEqual(self.by_id[row["所属类ID"]]["0627原名"], row["受体"])
            if row["迁移状态"] in ("已接入", "沿用"):
                self.assertTrue(row["已核业务调用"], row["编号"])

    def test_overload_and_duplicate(self):
        """同名同参个数的实例、整数和同地址重复登记须分开。"""
        instance, layer = self.by_id["A275"], self.by_id["A276"]
        self.assertEqual(instance["同参考名登记"], "A275 A276")
        self.assertEqual(instance["显式参数个数"], layer["显式参数个数"])
        self.assertNotEqual(instance["参数类型或声明"], layer["参数类型或声明"])
        self.assertFalse(instance["同目标重复登记"] or layer["同目标重复登记"])
        self.assertEqual(self.by_id["A944"]["同参考名登记"], "A944 A954 A955")
        self.assertEqual(self.by_id["A944"]["同目标重复登记"], "")
        for key in ("A954", "A955"):
            self.assertEqual(self.by_id[key]["同目标重复登记"], "A954 A955")

    def test_calls_not_just_definitions(self):
        """移除调用而只留同名声明、注释时，旧的计时器核对必须失败。"""
        for key in (36, 43):
            name = index.REVIEW[key][2]
            method = name.split(".")[-1]
            self.assertIn(name, index.reviewed(key)[1])
            with patch.object(Path, "read_text", return_value=f"fn {method}() {{}} // {name}()"):
                with self.assertRaises(ValueError):
                    index.reviewed(key)

    def test_callback_integrity(self):
        """缺号、重复、返回变化、受体互换、分支与调用点漂移均须拒绝。"""
        rows = [r for r in self.original if r["分类"] == "回调"]
        self.assertTrue(events.callback_review(rows))
        for invalid in (rows[:-1], rows + [rows[-1]]):
            with self.assertRaises(ValueError):
                events.callback_review(invalid)
        for left, right, key in ((43, 93, "返回读取"), (152, 153, "参数类型或声明"),
                                 (98, 99, "分支条件"), (234, 235, "0627调用点")):
            invalid = rows.copy()
            self.assertNotEqual(rows[left-1][key], rows[right-1][key])
            invalid[left-1] = {**rows[left-1], key: rows[right-1][key]}
            with self.assertRaises(ValueError):
                events.callback_review(invalid)

    def test_callback_groups(self):
        """分组遗漏和重复都不能通过总数检查。"""
        for groups in (events.GROUPS[:-1], events.GROUPS + events.GROUPS[-1:]):
            with patch.object(events, "GROUPS", groups):
                with self.assertRaises(ValueError):
                    events.callback_review(self.original)


if __name__ == "__main__":
    unittest.main(verbosity=2)
