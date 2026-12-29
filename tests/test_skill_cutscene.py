"""使用临时频道、原始 IMG 和离屏输入验证技能插图。"""
from contextlib import closing
import io
import json
import os
from pathlib import Path
import shutil
import mysql_database
import subprocess
import tempfile
import unittest

import test_characters as characters
from test_dungeon_session import gate_events
from test_options import click, key, tap
from test_ui_runtime import NPK, png
from reference_ani import parse
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive
from version_manifest import load_sources
from viewport import WIDTH, HEIGHT, SIZE

ROOT = characters.ROOT
OUTPUT = ROOT / "artifacts/skill-cutscene"


class SkillCutSceneSession(unittest.TestCase):
    """角色、库存和账号选项只写入测试临时目录。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def cast(self, enabled):
        """剑圣从赛利亚房间走到洛兰，按 Q 施放极鬼剑术暴风式。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create("插图验证")[0], b"\1")
        peer.close()
        with closing(mysql_database.Session(self.root / "characters.json")) as db, db:
            db.execute("UPDATE characters SET level=60,grow_type=17")
            db.execute("INSERT INTO character_skills SELECT character_id,86,1 FROM characters")
            db.execute("INSERT INTO character_skill_slots SELECT character_id,86,216 FROM characters")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) "
                       "SELECT character_id,0,74,3037,5,0 FROM characters")
        events = gate_events()
        if not enabled:
            events[3:3] = [tap("KeyO"), click("option:check:13"), click("option:save")]
        OUTPUT.mkdir(parents=True, exist_ok=True)
        events += [click("worldmap-start"), dict(type="wait_server"), dict(type="pointer_leave"),
                   dict(type="tick", milliseconds=1000), dict(type="wait_server"),
                   dict(type="tick", milliseconds=2400), dict(type="tick", milliseconds=32),
                   dict(type="checkpoint", name="before"), key("KeyQ", True),
                   dict(type="tick", milliseconds=16), key("KeyQ", False)]
        events += [dict(type="tick", milliseconds=16) for _ in range(10)]
        events += [dict(type="checkpoint", name="cast", screenshot=str(self.root/"battle.png")),
                   dict(type="tick", milliseconds=1501), dict(type="checkpoint", name="after")]
        states = self.ui(events)[0]["checkpoints"]
        shutil.copyfile(self.root/"battle.png", OUTPUT/f"battle-{int(enabled)}.png")
        self.assertEqual(states["cast"]["game_ui"]["options"]["current"]["game"][13], int(enabled))
        self.assertLess(states["cast"]["dungeon"]["mp"], states["before"]["dungeon"]["mp"])
        for label in ("before", "cast", "after"):
            self.assertEqual(states[label]["control_names"].count("skill-cutscene"), int(enabled and label == "cast"))

    def test_enabled(self):
        """开启时只有施放阶段显示一道插图。"""
        self.cast(True)

    def test_disabled(self):
        """在设置窗口关闭后仍能正常发动技能。"""
        self.cast(False)


def entries(raw):
    """独立读取 NPK 目录，保留每个 IMG 的实际正文。"""
    index = read_index(io.BytesIO(raw), len(raw), filename_key(ROOT/"raw-exe/DNF.exe"))
    return {e["path"].lower(): raw[e["offset"]:e["offset"] + e["bytes"]] for e in index}


def reference(body, offset, x, mirror):
    """按首帧裁剪宽整除二的旋转中心合成完整桌面宽屏画面，独立处理 BGRA 和屏幕裁剪。"""
    image = parse_img(body)
    frame = image["frames"][0]
    _, pixels = decode_pixels(body, image, 0)
    width = frame["width"]
    background = (39, 35, 43)
    rgb = bytearray(bytes(background) * (WIDTH * HEIGHT))
    for i in range(width * frame["height"]):
        sy, sx = divmod(i, width)
        dx = x + offset[0] + frame["trim_x"] + sx
        if mirror:
            dx = WIDTH - width - x + offset[0] + 2 * (width // 2) - sx - 1
        dy = HEIGHT + offset[1] + frame["trim_y"] + sy
        if 0 <= dx < WIDTH and 0 <= dy < HEIGHT:
            b, g, r, a = pixels[4*i:4*i+4]
            at = 3 * (dy * WIDTH + dx)
            for j, c in enumerate((r, g, b)):
                rgb[at+j] = (c*a + background[j]*(255-a) + 127) // 255
    return bytes(rgb)


class SkillCutSceneResources(unittest.TestCase):
    """从原版 NPK 到离屏局部重绘，核对两个朝向的可见像素。"""

    def test_pixels(self):
        """检查选取的 IMG 正文，运行快捷键与组队回放，对比入场、停留、退场及销毁帧。"""
        root = ROOT / "dnf-client"
        package, = json.loads((root/"skill-cutscene-resources.json").read_bytes())["packages"]
        packed = root / package["output"]
        source = entries((load_sources()["client"]/package["source"]).read_bytes())
        selected = entries(packed.read_bytes())
        self.assertEqual(len(selected), 23)
        self.assertCountEqual(selected, [e["path"].lower() for e in json.loads(
            subprocess.check_output([NPK, "list", packed]))])
        for path, body in selected.items():
            self.assertTrue(body == source[path], path)
        ani = parse(Archive.open(root/"Script.pvf").read("etc/ultimateskillani/ghost_weapon.ani"))
        body = source["sprite/" + ani["image_paths"][0]["text"].lower()]
        offset = ani["frames"][0]["image_position"]
        with tempfile.TemporaryDirectory() as folder:
            subprocess.run(["cargo", "test", "--locked", "-p", "dnf-client", "--lib", "skill_cutscene"],
                           cwd=ROOT, env=dict(os.environ, DNF_SKILL_CUTSCENE_FRAMES=folder), check=True)
            for facing in ("Left", "Right"):
                for ms, x in [(40, -200), (144, -5), (1009, -193), (1501, -400)]:
                    width, height, rows = png(Path(folder)/f"{facing}-{ms}.png")
                    self.assertEqual((width, height), SIZE)
                    expected = reference(body, offset, x, facing == "Left")
                    self.assertTrue(b"".join(rows) == expected, (ms, facing))
