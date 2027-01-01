"""用 27106 原始 EQU、IMG 和 483750 的实际提交独立核对交易双方的封装状态。"""
from functools import cache
import json
import re

from reference_characters import Reference, region
from reference_item_move_exe import OriginalItemMove
from reference_npk import ROOT, filename_key, parse_img, read_index
from reference_pvf import Archive
from test_pvf import decode
from test_ui_runtime import png
from viewport import SIZE, WIDTH, HEIGHT


@cache
def trade_images():
    """从原始目录解析本用例的图标及角标，仅读取相应 IMG，避免初始化完整城镇。"""
    client = ROOT / "dnf-client"
    pvf = Archive.open(client / "Script.pvf")
    index = decode(pvf.read("equipment/equipment.lst"))[1]
    path = re.search(r"\b27106\s+`([^`]+)`", index)[1].replace("\\", "/").lower()
    text = decode(pvf.read("equipment/" + path))[1]
    assert re.search(r"\[attach type\]\s+`\[sealing\]`", text)
    assert int(re.search(r"\[minimum level\]\s+(\d+)", text)[1]) == 55
    sprites = []
    for tag in ("icon", "icon mark"):
        path, frame = re.search(r"\[" + tag + r"\]\s+`([^`]+)`\s+(\d+)", text).groups()
        sprites.append((path.lower(), int(frame)))
    needed = {"sprite/" + path for path, _ in sprites}
    needed.update(("sprite/interface/base.img", "sprite/interface/iteminventorywindow.img",
                   "sprite/interface/tradewindow.img", "sprite/item/attachicon.img"))
    images = {}
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    for name in ("game-ui-resources", "town-player-resources", "avatar-equipment-runtime",
                 "item-icon-resources", "exchange-resources"):
        for package in json.loads((client / (name + ".json")).read_bytes())["packages"]:
            paths = (entry if isinstance(entry, str) else entry["path"] for entry in package["entries"])
            if not any(path.lower() in needed for path in paths):
                continue
            pack = client / package["output"]
            with pack.open("rb") as stream:
                for entry in read_index(stream, pack.stat().st_size, key):
                    path = entry["path"].lower()
                    if path in needed:
                        stream.seek(entry["offset"])
                        raw = stream.read(entry["bytes"])
                        images[path] = (raw, parse_img(raw))
    assert needed == images.keys(), needed - images.keys()
    return images, sprites, OriginalItemMove().decoration(3, True, 0, True)


class TradeIcon(Reference):
    """直接交易和摊位的同一件封装短剑，人物等级均低于穿戴条件。"""

    def __init__(self):
        """保留原图及原版提交顺序，使用独立的宽屏 RGB 画布。"""
        self.images, self.sprites, self.calls = trade_images()

    def _icon(self, position, background, locked, result):
        """483750 叠加边框及角标，483CB5 随后画等级遮罩。9D158C 结果行只用原图。"""
        self.canvas = bytearray(background)
        x, y = position
        self.sprite(*self.sprites[0], position)
        if not result:
            for dx, dy, frame in self.calls:
                point = (x + dx - 10, y + dy - 20)
                if frame == 999:
                    self.sprite(*self.sprites[1], point)
                elif frame in (119, 118):
                    self.sprite("interface/base.img", frame, point, effect=2 if frame == 118 else 0)
                else:
                    self.sprite("item/attachicon.img", frame - 200, point)
            self.sprite("interface/iteminventorywindow.img", 4, position, alpha=0x4d)
            if locked:
                # 980B19 对方交易栏第 1 帧叠加；用交易栏原点推得左上位置。
                self.sprite("interface/tradewindow.img", 1, (x - 2, y - 28), effect=2)
        return region(self.canvas, (x, y, 28, 28))

    def assert_sealed(self, case, image, position, background=None, locked=False, result=False):
        """有同一空格底图时逐像素比较。无底图时用黑白两次合成，只取不依赖背景的完整像素。"""
        w, h, rows = png(image)
        case.assertEqual((w, h), SIZE)
        actual = region(b"".join(rows), (*position, 28, 28))
        if background is None:
            dark, light = [self._icon(position, bytes([v]) * (WIDTH * HEIGHT * 3), locked, result)
                           for v in (0, 255)]
        else:
            w, h, rows = png(background)
            case.assertEqual((w, h), SIZE)
            dark = light = self._icon(position, b"".join(rows), locked, result)
        known = [i for i in range(0, len(actual), 3) if dark[i:i+3] == light[i:i+3]]
        case.assertTrue(known, "原图没有可核对的像素")
        different = [(i // 3 % 28, i // 84, dark[i:i+3].hex(), actual[i:i+3].hex())
                     for i in known if dark[i:i+3] != actual[i:i+3]]
        case.assertEqual(len(different), 0,
                         f"{image.name} 中 {len(known)} 个像素有 {len(different)} 个不符，"
                         f"坐标、原版、实测 {different[:5]}")
