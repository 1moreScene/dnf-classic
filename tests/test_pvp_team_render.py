"""原版席位与绘制调用、PVP 图像、最后一击与 Rust 组队战离屏画面。"""
from hashlib import sha256
import json
from pathlib import Path
import struct
import subprocess
import sys
import unittest

from reference_npk import decode_pixels, filename_key, parse_img, read_index, resolve

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from pvp_evidence import evidence


class PvpTeamRender(unittest.TestCase):
    """分别核对原版代码、图像数据及两队互换后的实际绘制。"""

    def test_exe(self):
        """从本地 EXE 重读组号、图像、投影和文字颜色分派。"""
        expected = json.loads((ROOT / "docs/pvf-script/evidence/pvp-exe.json").read_bytes())
        self.assertEqual(json.loads(json.dumps(evidence())), expected)

    def image_entry(self, manifest_name, name):
        """独立核对已挂载的包与 IMG 摘要，再按索引读取原始图像。"""
        root = ROOT / "dnf-client"
        manifest = json.loads((root / manifest_name).read_bytes())
        package, = [p for p in manifest["packages"] if any(
            e["path"].lower() == name for e in p["entries"])]
        path = root / package["output"]
        self.assertEqual(sha256(path.read_bytes()).hexdigest(), package["sha256"])
        expected, = [e for e in package["entries"] if e["path"].lower() == name]
        with path.open("rb") as stream:
            entries = read_index(stream, path.stat().st_size, filename_key(ROOT / "raw-exe/DNF.exe"))
            entry, = [e for e in entries if e["path"].lower() == name]
            stream.seek(entry["offset"])
            data = stream.read(entry["bytes"])
        self.assertEqual(sha256(data).hexdigest(), expected["sha256"])
        return data

    def test_images(self):
        """核对原图几何和可见像素的红蓝分量。"""
        data = self.image_entry("pvp-ui-resources.json", "sprite/interface/pvp.img")
        self.assertEqual(sha256(data).hexdigest(),
                         "dd4e3a0c85d93c91e9c8f943f0ec98fcf164e8af0bb01ef49ccd30c487e9bd6b")
        image = parse_img(data)
        for index, count, maxima in [(39, 978, [31, 0, 0]), (40, 957, [0, 12, 24])]:
            with self.subTest(index=index):
                _, frame = resolve(image, index)
                self.assertEqual((frame["width"], frame["height"], frame["color"]), (126, 42, 14))
                _, pixels = decode_pixels(data, image, index)
                values = [v for v, in struct.iter_unpack("<H", pixels) if v & 0x8000 and v & 0x7fff]
                self.assertEqual(len(values), count)
                self.assertEqual([max((v >> n) & 31 for v in values) for n in (10, 5, 0)], maxima)

    def test_practice_images(self):
        """练习纸页、开放标签、发光描边及八张头像均与 Citris-60 的 IMG 一致。"""
        manifest = 'pvp-practice-resources.json'
        panel = self.image_entry(manifest, 'sprite/interface/pvp/newpvp_practice.img')
        faces = self.image_entry(manifest, 'sprite/interface/pvp/pvp_practice_apc.img')
        self.assertEqual(sha256(panel).hexdigest(),
                         '95c54cb20ec56ef2686ac0d404053c047c358968c8198a8ff9619396fdf1ffd7')
        self.assertEqual(sha256(faces).hexdigest(),
                         'ef1019f8268afbd7123b8827426b16d1e3ef8b02754dca3f5f7d8165603ce40d')
        frames = parse_img(panel)['frames']
        self.assertEqual(len(frames), 16)
        self.assertEqual([(frames[i]['width'], frames[i]['height']) for i in (0, 1, 10, 15)],
                         [(300, 439), (11, 11), (25, 85), (54, 54)])
        self.assertEqual([(f['width'], f['height']) for f in parse_img(faces)['frames']],
                         [(54, 54)] * 8)

    def test_bar_images(self):
        """核对观察席号、两队外框及其高亮、擂台出战和候选标记。"""
        data = self.image_entry("pvp-bar-resources.json", "sprite/interface/pvp_ongamenet.img")
        self.assertEqual(sha256(data).hexdigest(),
                         "e647e93fc4ce74930cd09843cfce76841c31a161400b9162bc96ead924b450f6")
        team = parse_img(data)
        pvp = parse_img(self.image_entry("pvp-ui-resources.json", "sprite/interface/pvp.img"))
        for image, frames, size in [(team, range(8), (38, 13)), (team, range(22, 26), (159, 34)),
                                    (pvp, (116, 117), (123, 13)), (pvp, (122,), (11, 11))]:
            for index in frames:
                with self.subTest(index=index):
                    _, frame = resolve(image, index)
                    self.assertEqual((frame["width"], frame["height"]), size)

    def test_90cn_images(self):
        """核对保护文字与对战槽的两个目录项、原帧映射及全部像素，避免夹带人偶赛图像。"""
        name = "pvp-90cn-resources.json"
        manifest = json.loads((ROOT / "dnf-client" / name).read_bytes())
        package, = manifest["packages"]
        expected = {
            "pvp02/revision/revision.img": (
                list(range(10)), "375be7e41b2993332dedecc85c0cd5b62085d4593049eb6d2422453d729555b9"),
            "pvp/pvp_tournament02/pvp_tournament02.img": (
                [0, 1, 6, 7, 10, 11, 12, 13, 14, 17, 18, 19, 28, 29, 30, 31,
                 44, 45, 46, 47, 48, 49, 50, 51, 53, 54],
                "19376474f7cec1b315b439ae67d85eb4b05404b2c584ac11cb67aa5c4181eac6"),
        }
        path = ROOT / "dnf-client" / package["output"]
        with path.open("rb") as stream:
            entries = read_index(stream, path.stat().st_size, filename_key(ROOT / "raw-exe/DNF.exe"))
        self.assertEqual([e["path"] for e in entries], ["sprite/interface2/" + p for p in expected])
        for suffix, (frames, digest) in expected.items():
            with self.subTest(suffix=suffix):
                key = "sprite/interface2/" + suffix
                source, = manifest["image_candidates"][key]
                self.assertEqual(source["source_frames"], frames)
                data = self.image_entry(name, key)
                image = parse_img(data)
                self.assertEqual(len(image["frames"]), len(frames))
                pixels = b"".join(decode_pixels(data, image, i)[1] for i in range(len(frames)))
                self.assertEqual(sha256(pixels).hexdigest(), digest)

    def test_frame(self):
        """正式绘制路径下核对全部战场画幅、光圈、姓名、五种模式的血条、慢动作与最后一击。"""
        prefix = "dungeon::pvp::team_render::"
        result = subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-client", "--lib", "--",
             prefix, "dungeon::finale::", "--nocapture"],
            cwd=ROOT, stdout=subprocess.PIPE, encoding="utf8",
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        for name in ("final_clock", "repeated_final_clock"):
            self.assertIn(f"test dungeon::finale::tests::{name} ... ok", result.stdout)
        for name in ("wide_battle_maps", "team_circles_and_names", "battle_bars_by_mode", "final_strike_by_mode",
                     "protection_gauges", "practice_air_marker"):
            self.assertIn(f"test {prefix}{name} ... ok", result.stdout)


if __name__ == "__main__":
    unittest.main()
