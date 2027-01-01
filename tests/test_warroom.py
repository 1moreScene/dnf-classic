"""战场原客户端、协议、菜单及场景回归。桌面和触屏可分别指定 warroom_eight.py 的实测记录。"""
import json
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from warroom_evidence import verify
from test_ui_runtime import png
from reference_font import BitmapFont
from reference_npk import decode_pixels, filename_key, parse_img, read_index


class WarRoom(unittest.TestCase):
    """仅复核本地的原映像与项目宽屏资源。"""

    def test_native(self):
        """七组输入覆盖指定加入、换队、退席、空操作、死亡和快速加入。"""
        result = verify()
        self.assertEqual(len(result["writes"]), 7)
        self.assertEqual(len(result["notifications"]), 10)
        self.assertEqual(len(result["phases"]), 7)
        self.assertEqual(result["control"], [1, 7])
        self.assertEqual(result["groups"], [10, 0, 1, 2, 2])
        self.assertEqual(result["points"], [21, 35])

    def test_room(self):
        """协议和渲染均使用正式实现，串行运行避免多个案例争用同一资源。"""
        env = dict(os.environ)
        env.setdefault("RUST_MIN_STACK", str(32 * 1024 * 1024))
        for key in ("DNF_WARROOM_TRACE", "DNF_WARROOM_TOUCH_TRACE"):
            if key in env:
                env[key] = str(Path(env[key]).resolve(strict=True))
        if "DNF_WARROOM_FRAMES" not in env:
            temp = tempfile.TemporaryDirectory(prefix="dnf-warroom-")
            self.addCleanup(temp.cleanup)
            env["DNF_WARROOM_FRAMES"] = temp.name
        folder = Path(env["DNF_WARROOM_FRAMES"]).resolve()
        folder.mkdir(parents=True, exist_ok=True)
        # Canvas::save 用 create_new 保护已有画面。复测时另建目录，避免覆盖用户留存的对照帧。
        if any(folder.glob("*.png")):
            folder = Path(tempfile.mkdtemp(prefix="warroom-", dir=folder))
            print(f"本次战场截图保存在 {folder}", flush=True)
        env["DNF_WARROOM_FRAMES"] = str(folder)
        for package in ("protocol", "client"):
            binary = env.get(f"DNF_WARROOM_{package.upper()}_TESTS")
            command = [binary] if binary else [
                "cargo", "test", "--offline", "--locked", "-p", f"dnf-{package}", "--lib", "--"
            ]
            completed = subprocess.run(command + ["warroom", "--test-threads=1"],
                                       cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
            print(completed.stdout, end="")
            completed.check_returncode()
            self.assertIn("warroom", completed.stdout)
            self.assertNotIn("running 0 tests", completed.stdout)
        for page in ("menu", "level", "area", "list", "detail", "wait", "wait-other-limit",
                     "invite", "lock", "scores", "progress-0", "progress-45", "first-end",
                     "last-start", "pending-result", "result-19500",
                     "leave-hover", "leave-pressed",
                     "battle-start", "pause", "rank", "after", "war-map-45000", "war-map-45001",
                     "war-map-45002"):
            with self.subTest(page=page):
                with (folder / f"{page}.png").open("rb") as stream:
                    header = stream.read(24)
                self.assertEqual(header[:8], b"\x89PNG\r\n\x1a\n")
                self.assertEqual(struct.unpack_from(">II", header, 16), (854, 480))
        for first, second in (("level", "area"), ("list", "detail"), ("wait", "lock"),
                              ("wait", "leave-hover"), ("leave-hover", "leave-pressed"),
                              ("progress-0", "progress-45"), ("battle-start", "pause"), ("before", "rank")):
            self.assertFalse((folder / f"{first}.png").read_bytes() ==
                             (folder / f"{second}.png").read_bytes(), (first, second))
        self.check_leave(folder)
        self.check_limit(folder)
        self.check_progress(folder)
        self.check_eight(folder, "DNF_WARROOM_TRACE" in env)
        self.check_touch(folder, "DNF_WARROOM_TOUCH_TRACE" in env)
        self.check_seat_panels(folder, env.get("DNF_WARROOM_TRACE"))

    def check_touch(self, folder, recorded):
        """逐席检查十波、休战与结算，另验双指操作、跨帧按压和复活覆盖层。"""
        self.check_eight(folder, recorded, "mobile")
        pages = ["touch-level", "touch-area", "touch-list", "touch-detail", "touch-invites",
                 "touch-lock", "war-touch-revival-use", "war-touch-revival-buy",
                 "war-touch-revival-seven"]
        pages.extend(f"mobile-7-{page}" for page in (
            "town-menu", "navigation", "contents", "levels", "waiting-menu",
            "scores", "folded", "inventory", "truce-talk", "wide", "wide-scores",
            "narrow-ready", "narrow-menu"))
        for seat in range(8) if recorded else (7,):
            pages.append(f"mobile-{seat}-truce")
            if recorded:
                pages.extend(f"mobile-{seat}-death-{n}" for n in range(1, 5))
        if recorded:
            pages.append("mobile-1-custom-revive")
        for page in pages:
            with self.subTest(touch_page=page):
                with (folder / f"{page}.png").open("rb") as stream:
                    header = stream.read(24)
                self.assertEqual(header[:8], b"\x89PNG\r\n\x1a\n")
                layout = page.removeprefix("mobile-7-").partition("-")[0]
                width = {"wide": 1067, "narrow": 768}.get(layout, 854)
                self.assertEqual(struct.unpack_from(">II", header, 16), (width, 480))
        for a, b in (("folded", "scores"), ("wide", "wide-scores"), ("truce", "truce-talk")):
            self.assertFalse((folder / f"mobile-7-{a}.png").read_bytes() ==
                             (folder / f"mobile-7-{b}.png").read_bytes(), (a, b))

    def check_seat_panels(self, folder, trace):
        """从各席收包复算倒计时、总经验，用 IMG 原帧检查画面中的队别和读数。"""
        # 固定回放中末席晚到 20 秒。实测中以各自收到首个准备通知 88 的时刻为准。
        clocks = {7: 30_000 - 20_000}
        totals = {}
        if trace:
            starts, clocks = {}, {}
            for row in Path(trace).read_text(encoding="ascii").splitlines():
                at, peer, kind, op, raw = row.split("\t")
                if kind != "0":
                    continue
                seat = int(peer)
                if op == "88" and bytes.fromhex(raw) == struct.pack("<HHB", 1, 1, 1):
                    starts.setdefault(seat, int(at))
                elif op == "89" and bytes.fromhex(raw).startswith(struct.pack("<HBBB", 1, 1, 7, 2)):
                    clocks.setdefault(seat, 30_000 - (int(at) - starts[seat]))
                elif op == "92":
                    self.assertNotIn(seat, totals)
                    totals[seat] = sum(struct.unpack("<B6I", bytes.fromhex(raw))[2:])
            self.assertEqual(set(clocks), set(range(8)))
            self.assertEqual(set(totals), set(clocks))

        client = ROOT / "dnf-client"
        pack, = json.loads((client / "warroom-resources.json").read_bytes())["packages"]
        path = client / pack["output"]
        with path.open("rb") as stream:
            entries = read_index(stream, path.stat().st_size, filename_key(ROOT / "raw-exe/DNF.exe"))
            entry, = [e for e in entries if e["path"].lower().endswith("battledungeon_result.img")]
            stream.seek(entry["offset"])
            data = stream.read(entry["bytes"])
        image = parse_img(data)

        def compare(rows, frame, left, top):
            """头像边框取 1555 实色像素。倒计时和总经验取 4444 字身，避开后一个数字的描边。"""
            width = image["frames"][frame]["width"]
            _, raw = decode_pixels(data, image, frame)
            checked = 0
            for index, (word,) in enumerate(struct.iter_unpack("<H", raw)):
                y, x = divmod(index, width)
                if frame in (74, 75):
                    if word < 0x8000:
                        continue
                    rgb = [((word >> shift) & 31) * 255 // 31 for shift in (10, 5, 0)]
                elif 23 <= frame <= 32:
                    if word != 0xffff or x >= width - 5:
                        continue
                    rgb = [255] * 3
                else:
                    if word < 0xff00 or x >= 518 - 504:
                        continue
                    rgb = [((word >> shift) & 15) * 17 for shift in (8, 4, 0)]
                pos = (left + x) * 3
                actual = rows[top + y][pos:pos + 3]
                self.assertLessEqual(max(abs(a - b) for a, b in zip(rgb, actual)), 1, (frame, x, y))
                checked += 1
            self.assertGreater(checked, 0)

        for seat, remaining in clocks.items():
            with self.subTest(ready_seat=seat):
                width, _, rows = png(folder / f"eight-{seat}-ready.png")
                offset = width - 640
                for i in range(8):
                    compare(rows, 74 + i % 2, offset + 365 + 30, 149 + 22 * i)
                self.assertTrue(0 < remaining <= 30_000)
                for x, digit in zip((504, 518, 544, 558), f"{remaining // 10:04d}"):
                    if (x == 504 and remaining < 10_000) or (x == 518 and remaining < 1000):
                        continue
                    compare(rows, 43 + int(digit), offset + x, 118)
        for seat, total in totals.items():
            with self.subTest(result_seat=seat):
                width, _, rows = png(folder / f"eight-{seat}-result.png")
                # A7FEA1…A7FED2 合计五项经验。个人 FP 与 SP 都不能加进总数。
                left = (width - 640) // 2 + 273
                for digit in str(total):
                    frame = 23 + int(digit)
                    compare(rows, frame, left, 352)
                    left += image["frames"][frame]["canvas_width"] - 5

    def check_progress(self, folder):
        """A4456C 的蓝色字身须在第 60 帧左金边内，双位数分子、分母后仍有完整的“只”。"""
        client = ROOT / "dnf-client"
        source = json.loads((client / "ui-font.json").read_bytes())["faces"][0]
        font = BitmapFont(client / source["path"], source["face_index"], source["pixel_size"])
        glyph = font.glyph("只")
        for page in ("progress-0", "progress-45"):
            width, _, rows = png(folder / f"{page}.png")
            panel = width - (640 - 446)
            ink = {(x, y) for y in range(241, 257) for x in range(panel, width)
                   if rows[y][3*x:3*x+3] == b"\x00\xb1\xff"}
            self.assertTrue(ink, page)
            self.assertGreater(min(x for x, _ in ink), panel + 26, page)
            last = width - 1 - glyph["advance"]
            expected = {(last + i, 241 + j) for j, row in enumerate(glyph["mask"])
                        for i, bit in enumerate(row) if bit}
            self.assertEqual({p for p in ink if p[0] >= last}, expected, page)

    def check_eight(self, folder, recorded, prefix="eight"):
        """每席十波均要从同一个正式场景绘制，逐页核实宽屏尺寸、结算和回城。"""
        for seat in range(8) if recorded else (7,):
            seen = set()
            for page in ("ready", *(f"wave-{i:02}" for i in range(1, 11)), "result", "town"):
                path = folder / f"{prefix}-{seat}-{page}.png"
                image = path.read_bytes()
                self.assertEqual(image[:8], b"\x89PNG\r\n\x1a\n", path.name)
                self.assertEqual(struct.unpack_from(">II", image, 16), (854, 480), path.name)
                digest = hashlib.sha256(image).digest()
                self.assertNotIn(digest, seen, path.name)
                seen.add(digest)

    def check_limit(self, folder):
        """只改变测试地图下限时，等待面板仅对应的数字字形可以变化。"""
        width, height, idle = png(folder / "wait.png")
        w, h, other = png(folder / "wait-other-limit.png")
        self.assertEqual((width, height), (w, h))
        changed = [(i // 3, j) for j, (before, after) in enumerate(zip(idle, other))
                   for i, (a, b) in enumerate(zip(before, after)) if a != b]
        self.assertTrue(changed)
        left = width - 640 + 365 + 22
        self.assertTrue(all(left <= x < left + 58 and 83 <= y < 97 for x, y in changed))

    def check_leave(self, folder):
        """独立读取随包宋体点阵，四态都要匹配返回城镇笔画、颜色和按下偏移。"""
        width, height, idle = png(folder / "wait.png")
        # A7F9A1、A7F9AC 为面板内偏移。屏幕右对齐后换算到整幅图像的列号。
        x, y = width - 640 + 365 + 86, 388
        client = ROOT / "dnf-client"
        source = json.loads((client / "ui-font.json").read_bytes())["faces"][0]
        self.assertEqual((source["family"], source["pixel_size"]), ("SimSun", 12))
        font = BitmapFont(client / source["path"], source["face_index"], source["pixel_size"])
        glyphs = [font.glyph(c) for c in "返回城镇"]
        pen = (104 - sum(g["ink_width"] + 1 for g in glyphs)) // 2 + 1
        baseline = (26 - font.height) // 2 + font.baseline
        ink = set()
        for glyph in glyphs:
            ink.update((pen + i - glyph["ink_left"], baseline - glyph["top"] + j)
                       for j, row in enumerate(glyph["mask"]) for i, bit in enumerate(row) if bit)
            pen += glyph["ink_width"] + 1
        samples = {}
        for name, color in (("wait", b"\xdd\xc5\x8d"), ("leave-hover", b"\xff\xff\xb8"),
                            ("leave-pressed", b"\xff\xff\xb8"), ("lock", b"\x8c\x8c\x8c")):
            w, h, rows = png(folder / f"{name}.png")
            self.assertEqual((w, h), (width, height))
            if name.startswith("leave-"):
                for j, (before, current) in enumerate(zip(idle, rows)):
                    if y <= j < y + 26:
                        self.assertEqual(before[:x*3], current[:x*3])
                        self.assertEqual(before[(x+104)*3:], current[(x+104)*3:])
                    else:
                        self.assertEqual(before, current)
            shift = int(name == "leave-pressed")
            actual = {(i - shift, j - shift) for j in range(26) for i in range(104)
                      if rows[y+j][(x+i)*3:(x+i+1)*3] == color}
            self.assertSetEqual(actual, ink, name)
            left, top = x + 16 + shift, y + 7 + shift
            samples[name] = tuple(row[left*3:(left+70)*3] for row in rows[top:top+13])
        self.assertEqual(samples["leave-hover"], samples["leave-pressed"])
        self.assertEqual(len(set(samples.values())), 3)


if __name__ == "__main__":
    unittest.main()
