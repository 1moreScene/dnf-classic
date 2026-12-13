"""使用 Python 对照原指令，验证固定窗口层、业务焦点、关闭队列及代际句柄。"""
from pathlib import Path
import json
import subprocess
import tempfile
import unittest
from reference_game_windows_exe import OriginalGameWindows, ROOT


class GameWindows(unittest.TestCase):
    """只验证本轮真实公共机制，不以图像能输出代替业务完成。"""

    @classmethod
    def setUpClass(cls):
        """构建独立目标目录中的无窗口回放入口，避免与其它正在运行的构建混用产物。"""
        subprocess.run(["cargo", "build", "-q", "-p", "dnf-client", "--example", "window_manager_probe", "--locked", "--target-dir", "target/game-ui"], cwd=ROOT, check=True)
        cls.native = OriginalGameWindows()

    def replay(self, operations):
        """逐步读取真实 Rust 管理器的状态，不在测试里代写窗口状态机。"""
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "operations.json"
            path.write_text(json.dumps(operations), encoding="utf-8")
            result = subprocess.run([str(ROOT / "target/game-ui/debug/examples/window_manager_probe.exe"), str(path)], cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf-8")
            return json.loads(result.stdout)

    def test_native_popup_groups_and_tooltip_focus(self):
        """穷举一百九十一个原编号，边界及不夺焦点例外直接与 EXE 执行结果比对。"""
        catalog = json.loads((ROOT / "docs/resources/evidence/game-window-rtti.json").read_text(encoding="utf-8"))["popup_factory"]["types"]
        for item in catalog:
            if item["allocation_bytes"] is None:
                continue
            record = self.replay([dict(op="open", kind=dict(Popup=item["id"]))])[0]
            self.assertIsNone(record["error"])
            window = record["visible"][0]
            group = self.native.popup_group(item["id"])
            self.assertEqual(window["layer"], f"Popup{group}")
            self.assertEqual(window["focused"], self.native.focus_on_open(item["id"]))

    def test_parent_layers_remain_fixed_when_focused(self):
        """低层激活不能越过常驻窗口、个人信息或高层提示的原父容器。"""
        operations = [dict(op="open", kind=kind) for kind in [dict(Popup=43), dict(Popup=27), dict(Resident=0), dict(Popup=15), dict(Popup=24), dict(Popup=42)]]
        operations += [dict(op="focus", handle=3), dict(op="raise", handle=3), dict(op="raise", handle=1)]
        records = self.replay(operations)
        self.assertEqual([window["kind"] for window in records[-1]["visible"]], [dict(Popup=15), dict(Resident=0), dict(Popup=24), dict(Popup=27), dict(Popup=43), dict(Popup=42)])
        self.assertEqual([window["kind"] for window in records[-1]["visible"] if window["focused"]], [dict(Popup=15)])

    def test_native_reverse_hit_and_same_parent_raise(self):
        """本体命中执行原 BC9960→BC95B0→BC9870，不能变成全局前置操作。"""
        original = OriginalGameWindows()
        lower, upper, root = 0x2020000, 0x2021000, 0x2022000
        original.control(lower, [0, 0, 100, 100])
        original.control(upper, [50, 0, 100, 100])
        original.control(root, [0, 0, 0, 0], [lower, upper], kind=0)
        self.assertEqual(original.hit(root, [70, 30]), upper)
        self.assertEqual(original.children(root), [lower, upper])
        self.assertEqual(original.hit(root, [20, 30]), lower)
        self.assertEqual(original.children(root), [upper, lower])
        result = self.replay([dict(op="open", kind=dict(Popup=27)), dict(op="open", kind=dict(Popup=24)), dict(op="raise", handle=0)])[-1]
        self.assertEqual([window["kind"]["Popup"] for window in result["visible"]], [24, 27])

    def test_close_all_deferred_and_stale_handles(self):
        """常驻立即卸载、弹窗延迟回收，关闭后的旧句柄不能关闭复用的新实例。"""
        records = self.replay([dict(op="open", kind=dict(Resident=0)), dict(op="open", kind=dict(Popup=27)), dict(op="close_all"), dict(op="proc"), dict(op="open", kind=dict(Popup=27)), dict(op="close", handle=1)])
        self.assertEqual([window["kind"] for window in records[2]["visible"]], [dict(Popup=27)])
        self.assertEqual(records[3]["visible"], [])
        self.assertIsNotNone(records[5]["error"])
        self.assertEqual(len(records[5]["visible"]), 1)

    def test_resident_side_and_pool_capacity(self):
        """物品、装扮共用原右侧槽；十个聊天实例的第十一次打开只回收同类最旧实例。"""
        operations = [dict(op="open", kind=dict(Resident=0)), dict(op="open", kind=dict(Resident=1)), dict(op="close", handle=0)]
        operations += [dict(op="open", kind=dict(Popup=15)) for _ in range(11)]
        result = self.replay(operations)
        self.assertIsNotNone(result[2]["error"])
        self.assertEqual([window["kind"] for window in result[-1]["visible"]].count(dict(Popup=15)), 10)
        self.assertEqual([window["kind"] for window in result[-1]["visible"]].count(dict(Resident=1)), 1)

    def test_escape_dispatch_and_gameplay_focus_gate(self):
        """Esc 先按原 2、1、0 容器反向分派，角色输入门不销毁或重排窗口。"""
        operations = [dict(op="open", kind=kind) for kind in [dict(Popup=15), dict(Resident=0), dict(Popup=27), dict(Popup=43), dict(Popup=42)]]
        operations += [dict(op="escape", handled=dict(Popup=43)), dict(op="keepFocus"), dict(op="releaseFocus")]
        records = self.replay(operations)
        self.assertEqual(records[5]["dispatched"], [dict(Popup=42), dict(Popup=43)])
        self.assertFalse(records[6]["gameplay_input"])
        self.assertTrue(records[7]["gameplay_input"])
        self.assertEqual(records[5]["visible"], records[7]["visible"])


if __name__ == "__main__":
    unittest.main()
