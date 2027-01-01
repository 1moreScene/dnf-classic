"""通过公共 Scene 回放重叠窗口、拖动、失焦、Esc 与关闭后复用，不操作用户桌面。"""
from pathlib import Path
import json
import os
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class GameUiWindows(unittest.TestCase):
    """界面生成和输入消费者一起运行，检测窗口管理器与场景之间的断链。"""

    @classmethod
    def setUpClass(cls):
        """构建当前界面回放入口，使用处理后的 Citris 原素材。"""
        if program := os.environ.get("DNF_TEST_GAME_UI"):
            cls.program = Path(program)
        else:
            subprocess.run(["cargo", "build", "-q", "-p", "dnf-client", "--example", "game_ui", "--locked", "--target-dir", "target/game-ui"], cwd=ROOT, check=True)
            cls.program = ROOT / "target/game-ui/debug/examples" / ("game_ui.exe" if os.name == "nt" else "game_ui")

    def replay(self, actions, growth=0):
        """输入角色仅是显式测试数据，不作为运行时初始物品或属性。"""
        appearance=[dict(slot=slot,item=item,attribute=0,look=0,enchant=0) for slot,item in [(1,39400),(4,40600),(5,41000),(7,41800),(8,42200),(9,27000)]]
        case = dict(character=dict(slot=0, name="鬼剑士", job=0, growth=growth, level=1, pvp_grade=0, appearance=appearance), keys=["I", "M"], actions=actions)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "scene.json"
            path.write_text(json.dumps(case, ensure_ascii=False), encoding="utf-8")
            result = subprocess.run([str(self.program), str(path)], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
            self.assertEqual(result.returncode, 0, result.stderr)
            return json.loads(result.stdout)

    def windows(self, step):
        """按真正活动所有者读取窗口，不能把已回收到池的实例计作可见窗口。"""
        return {json.dumps(window["kind"]): window for window in step["game_ui"]["manager"]["instances"] if window["visible"]}

    def test_title_drag_keeps_fixed_layers_and_focus(self):
        """拖动右侧窗口后，下方物品栏不因焦点穿越个人信息的父容器。"""
        result = self.replay([dict(op="pointer", position=[440, 30]), dict(op="mouse", down=True), dict(op="pointer", position=[240, 100]), dict(op="mouse", down=False), dict(op="pointer", position=[200, 200]), dict(op="mouse", down=True), dict(op="mouse", down=False)])
        moved = self.windows(result["steps"][3])
        self.assertEqual(moved[json.dumps(dict(Resident=0))]["position"], [134, 110])
        self.assertEqual(moved[json.dumps(dict(Popup=27))]["position"], [42, 88])
        manager = result["game_ui"]["manager"]
        personal = moved[json.dumps(dict(Popup=27))]["handle"]
        self.assertEqual(manager["focus"], personal)
        inventory_controls=[i for i,name in enumerate(result["names"]) if name.startswith("game-window:inventory:")]
        personal_controls=[i for i,name in enumerate(result["names"]) if name.startswith("game-window:personal:")]
        self.assertLess(max(inventory_controls),min(personal_controls))

    def test_press_rebuild_still_closes_only_its_owner(self):
        """标题激活引起重建时仍续接同一按钮捕获，释放关闭按钮只关闭所属窗口。"""
        result = self.replay([dict(op="pointer", position=[566, 38]), dict(op="mouse", down=True), dict(op="mouse", down=False)])
        self.assertEqual(list(self.windows(result)), [json.dumps(dict(Popup=27))])

    def test_escape_cancels_drag_and_preserves_hud(self):
        """关闭全部后拖动释放不再作用于销毁窗口，HUD 独立保留。"""
        result = self.replay([dict(op="pointer", position=[440, 30]), dict(op="mouse", down=True), dict(op="pointer", position=[240, 100]), dict(op="key", key="Escape"), dict(op="pointer", position=[500, 300]), dict(op="mouse", down=False)])
        self.assertEqual(self.windows(result), {})
        self.assertIn("hud:background", result["names"])
        self.assertIsNone(result["ui"]["focus"])

    def test_reopened_window_does_not_inherit_old_pressed_button(self):
        """按住旧关闭按钮时通过快捷键关闭再打开，旧释放不能关闭新代际。"""
        result = self.replay([dict(op="pointer", position=[566, 38]), dict(op="mouse", down=True), dict(op="key", key="I"), dict(op="key", key="I"), dict(op="mouse", down=False)])
        self.assertEqual(len(self.windows(result)), 2)
        self.assertEqual(self.windows(result)[json.dumps(dict(Resident=0))]["handle"]["generation"], 2)

    def test_os_focus_loss_cancels_title_capture(self):
        """系统失焦后移动不继续拖动游戏窗口，恢复时须重新按下。"""
        result = self.replay([dict(op="pointer", position=[440, 30]), dict(op="mouse", down=True), dict(op="window_focus", focused=False), dict(op="pointer", position=[200, 150]), dict(op="mouse", down=False)])
        self.assertEqual(self.windows(result)[json.dumps(dict(Resident=0))]["position"], [334, 40])

    def test_upper_window_body_blocks_lower_close_button(self):
        """上层空白也必须遮挡下层关闭按钮，不能只让可点击子控件拦截输入。"""
        result=self.replay([dict(op="pointer",position=[440,30]),dict(op="mouse",down=True),dict(op="pointer",position=[156,190]),dict(op="mouse",down=False),dict(op="pointer",position=[282,198]),dict(op="mouse",down=True),dict(op="mouse",down=False)])
        self.assertEqual(len(self.windows(result)),2)
        self.assertEqual(result["game_ui"]["manager"]["focus"],self.windows(result)[json.dumps(dict(Popup=27))]["handle"])

    def test_job_name_follows_current_chr_growtype(self):
        """五种转职显示名逐项对照原 CHR 引用和本地中文词条，不能总显示初始职业。"""
        from reference_pvf import Archive
        text=Archive.open(ROOT/'dnf-client/Script.pvf').read('character/swordman/swordman.chr').decode('cp949')
        section=re.search(r'\[growtype name\](.*?)\[width\]',text,re.S)[1]
        keys=re.findall(r'<0::([^>]+)>',section)
        language=dict(line.split('>',1) for line in (ROOT/'dnf-client/Strings/character.txt').read_text(encoding='gbk').splitlines() if '>' in line and not line.startswith('//'))
        self.assertEqual(len(keys),5)
        names=[]
        for growth,key in enumerate(keys):
            result=self.replay([],growth=growth)
            states=dict(zip(result['names'],result['ui']['states']))
            self.assertEqual(states['personal:job']['text'],f'[{language[key]}]')
            names.append(states['personal:job']['text'])
        self.assertEqual(len(set(names)),5)


if __name__ == "__main__":
    unittest.main()
