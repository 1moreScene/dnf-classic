"""核对决斗场和地下城滚动背景的原始位移及离屏合成。"""
import json
import os
from pathlib import Path
from collections import defaultdict
import posixpath
import re
import subprocess
import sys
import tempfile
import unittest

from viewport import WIDTH, check_frame
from reference_ani import parse
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from dungeon_resources import collect_maps
from version_manifest import load_sources


class MapBackgroundTests(unittest.TestCase):
    """原始 ANI 由独立读取器解析，画面走正式客户端的场景重建及局部重绘。"""

    def test_motion(self):
        """四种雾共用同一画布，四段插值结束后正好移过一整列。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        for name in ("fog", "pfog", "fogmild", "fogsub"):
            with self.subTest(name=name):
                ani = parse(pvf.read(f"map/commonanimation/{name}.ani"))
                self.assertEqual(ani["image_paths"][0]["text"].lower(), "map/fog.img")
                frames = ani["frames"]
                self.assertEqual([f["image_position"][0] for f in frames],
                                 [0, -160, -320, -480, -640])
                for frame in frames[:-1]:
                    params = {p["tag"]: p["value"]["value"] for p in frame["parameters"]}
                    self.assertEqual(params["[INTERPOLATION]"], 1)
                    self.assertEqual(params["[DELAY]"], 10000)

    def test_pixels(self):
        """在真实地图上比较相机静止、移动及动画循环前后的整帧像素。"""
        with tempfile.TemporaryDirectory() as output:
            subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-client",
                            "--lib", "town::background_test::"], cwd=ROOT, check=True,
                           env=dict(os.environ, DNF_BACKGROUND_DIR=output))
            frames = list(Path(output).glob("*.png"))
            self.assertEqual(len(frames), 5 * 7)
            for frame in frames:
                check_frame(frame)

    def test_horizontal_strips(self):
        """独立检查逐行摆放的横移背景，首尾要覆盖镜头全程，间距应与 ANI 位移一致。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        strips, offsets = {}, {}
        for owner in pvf.by_path:
            if not owner.endswith(".map"):
                continue
            text = pvf.read(owner).decode("cp949", errors="replace").lower()
            groups = defaultdict(list)
            for section in re.findall(r"\[animation\](.*?)\[/animation\]", text, re.S):
                for path, layer, x, y, z in re.findall(
                        r"`([^`]+)`\s*`\[(distantback|middleback)\]`\s*(-?\d+)\s*(-?\d+)\s*(-?\d+)", section):
                    ani = posixpath.normpath(posixpath.join(posixpath.dirname(owner), path.replace("\\", "/")))
                    groups[ani, layer].append((int(x), int(y), int(z)))
            for (ani, layer), points in groups.items():
                if ani not in pvf.by_path:
                    continue
                frames = parse(pvf.read(ani))["frames"]
                if len(frames) != 2:
                    continue
                step = frames[0]["image_position"][0] - frames[1]["image_position"][0]
                if not step:
                    continue
                tag = "far" if layer == "distantback" else "middle"
                rate = re.search(r"\[" + tag + r" sight scroll\]\s+(\d+)", text)
                tiles = re.search(r"\[tile\](.*?)\[/tile\]", text, re.S)[1].count("`") // 2
                right = WIDTH + max(0, tiles * 224 - WIDTH) * (int(rate[1]) if rate else 100) // 100
                points.sort()
                x, y, z = points[0]
                self.assertLessEqual(x, 0, owner)
                self.assertGreaterEqual(points[-1][0], right, owner)
                strips[owner, ani, layer] = step
                for i, point in enumerate(points):
                    target = (x + i * step, y, z)
                    if point != target:
                        self.assertNotIn(owner, offsets)
                        offsets[owner] = point, target
        self.assertEqual(len(strips), 297)
        self.assertEqual(offsets, {
            "map/golemtower/(2,1)2008.map": ((255, 200, 0), (253, 201, 0)),
            "map/sepa/n2012.map": ((859, 198, 0), (910, 200, 0)),
            "map/sepa/hell_sepalow.map": ((859, 198, 0), (910, 200, 0)),
            "map/sepa/n2211.map": ((1557, 204, 0), (1550, 200, 0)),
        })

    def test_all_layers(self):
        """逐份扫描 MAP，等价的 ANI、图层、上下位置和滚动比例只需一次离屏对照。"""
        root = ROOT / "dnf-client"
        pvf = Archive.open(root / "Script.pvf")

        def paths(owner, suffix):
            """只跟随本版实际的 MAP 和 TWN 登记表。"""
            return re.findall(r'`([^`]+\.' + suffix + r')`', pvf.read(owner).decode("cp949").lower())

        registered = set(paths("map/map.lst", "map"))
        for town in paths("town/town.lst", "twn"):
            registered.update(paths("town/" + town, "map"))
        registered = {"map/" + p.replace("\\", "/") for p in registered}
        tags = {"[distantback]": "far", "[middleback]": "middle", "[close]": "near"}
        cases, missing, images = {}, set(), set()
        owners = [p for p in pvf.by_path if p.endswith(".map")]
        total = 0
        # 同配置优先使用登记图，未登记组优先使用普通 MAP，避免样例中的非正式通路字符。
        for owner in sorted(owners, key=lambda p: (p not in registered, "sample" in p, p)):
            text = pvf.read(owner).decode("cp949", errors="replace").lower()
            for section in re.findall(r"\[background animation\](.*?)\[/background animation\]", text, re.S):
                values = re.findall(r"`([^`]+)`", section)
                for path, layer, order in zip(values[::3], values[1::3], values[2::3], strict=True):
                    total += 1
                    ani = posixpath.normpath(posixpath.join(posixpath.dirname(owner), path.replace("\\", "/")))
                    if ani not in pvf.by_path:
                        self.assertNotIn(owner, registered, (owner, ani))
                        missing.add(owner)
                        continue
                    scroll = re.search(r"\[" + tags[layer] + r" sight scroll\]\s+(-?\d+)", text)
                    key = ani, layer, order == "[below]", int(scroll[1]) if scroll else 100
                    cases.setdefault(key, owner)
        for path in {key[0] for key in cases}:
            ani = parse(pvf.read(path))
            for frame in ani["frames"]:
                image = ani["image_paths"][frame["image_path_index"]]["text"]
                images.add("sprite/" + image.lower().replace("\\", "/"))
        # 项目的宽屏 PVF 已改写西海岸的两份天空地图，以当前实际登记的背景层为准。
        self.assertEqual((len(owners), total, len(missing), len(cases), len(images)),
                         (1908, 2966, 29, 159, 79))
        # 未开放地图所需的图像只打入临时测试包，不修改任何客户端清单。
        with tempfile.TemporaryDirectory(dir=root) as folder:
            directory = Path(folder)
            collect_maps(load_sources()["client"], directory, images, {}, group="background")
            manifest = directory / "dungeon-background-resources.json"
            data = json.loads(manifest.read_bytes())
            data["layers"] = [[owner, *key] for key, owner in sorted(cases.items())]
            for package in data["packages"]:
                package["output"] = directory.name + "/" + package["output"]
            manifest.write_text(json.dumps(data), encoding="utf8")
            subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-client",
                            "--lib", "town::background_test::all_background_layers", "--",
                            "--ignored", "--exact", "--nocapture"], cwd=ROOT, check=True,
                           env=dict(os.environ, DNF_BACKGROUND_MANIFEST=manifest.relative_to(root).as_posix()))


if __name__ == "__main__":
    unittest.main()
