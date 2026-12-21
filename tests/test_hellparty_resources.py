"""独立检查封印房间的脚本引用、图像帧、原包正文和开门声音。"""
from collections import defaultdict
from hashlib import sha256
import json
import os
from pathlib import Path
import posixpath
import re
import subprocess
import unittest
import xml.etree.ElementTree as ET

from reference_ani import parse
from reference_npk import decode_pixels, filename_key, parse_img, read_index
from reference_pvf import Archive
from version_manifest import ROOT, load_sources


DATA = ROOT / "dnf-client"
TOOL = Path(os.getenv("NPK_TOOL", ROOT / "target/debug" / ("npk-tool.exe" if os.name == "nt" else "npk-tool")))


def entries(path, key, selected=None):
    """以来源目录的偏移独立读取指定图像和声音，不复用合包器的选择结果。"""
    with path.open("rb") as stream:
        for row in read_index(stream, path.stat().st_size, key):
            name = row["path"].lower().replace("\\", "/")
            if selected is None or name in selected:
                stream.seek(row["offset"])
                yield name, stream.read(row["bytes"])


class HellPartyResources(unittest.TestCase):
    """从本地同版客户端复核每份派生清单。"""

    @classmethod
    def setUpClass(cls):
        """按原客户端路径读取素材目录。"""
        cls.source = load_sources()["client"]
        cls.key = filename_key(ROOT / "raw-exe/DNF.exe")
        cls.pvf = Archive.open(DATA / "Script.pvf")
        cls.manifest = json.loads((DATA / "dungeon-sealed-resources.json").read_bytes())

    def test_sealed_images(self):
        """检查守护者投掷物的主体和附层，复核整份增量包和 ANI 使用的帧。"""
        report = self.manifest
        scripts = report["scripts"]
        mob = "monster/skeleton/skeletonhellgatekeeper.mob"
        obj = "passiveobject/monster/skeleton/magicstick.obj"
        self.assertRegex(self.pvf.read(mob), rb"`\[passive object index\]`\s+30504\b")
        self.assertIn(obj, scripts)
        devices = json.loads((DATA / "dungeon-devices-resources.json").read_bytes())
        objects = self.pvf.read("passiveobject/passiveobject.lst")
        gates = {}
        for number in (30507, 30518, 30519, 30528):
            owner = "passiveobject/" + re.search(rb"(?m)^%d\s+`([^`]+)`" % number, objects)[1].decode("cp949").lower()
            gates[owner] = devices["scripts"][owner]
            for name in re.findall(rb"`([^`]+\.ani)`", self.pvf.read(owner), re.I):
                path = posixpath.join(posixpath.dirname(owner), name.decode("cp949").lower())
                gates[path] = devices["scripts"][path]
        refs, absent = defaultdict(set), set()
        for path, digest in (scripts | gates).items():
            raw = self.pvf.read(path)
            self.assertEqual(sha256(raw).hexdigest(), digest, path)
            if not path.endswith(".ani"):
                continue
            ani = parse(raw)
            for frame in ani["frames"]:
                index, number = frame["image_path_index"], frame["image_frame"]
                if index < 0 or number < 0:
                    continue
                name = ani["image_paths"][index]["text"].lower().replace("\\", "/")
                if not name:
                    continue
                if not name.startswith("sprite/"):
                    name = "sprite/" + name
                if name.endswith(".img"):
                    refs[name].add(number)
                else:
                    absent.add(name)
        self.assertEqual(absent, {"sprite/monster/cosmofiend/v"})
        self.assertEqual(sorted(absent), report["missing_ani_images"])
        self.assertEqual((len(refs), sum(map(len, refs.values()))), (112, 1556))
        package, = report["packages"]
        target = DATA / package["output"]
        self.assertEqual(sha256(target.read_bytes()).hexdigest(), package["sha256"])
        current = dict(entries(target, self.key))
        self.assertEqual(current.keys(), report["image_candidates"].keys())
        self.assertEqual(len(current), len(package["entries"]))
        needed = set(current) | absent
        found = set()
        for pack in (self.source / "ImagePacks2").iterdir():
            if pack.suffix.lower() == ".npk":
                for name, data in entries(pack, self.key, needed):
                    self.assertNotIn(name, absent)
                    self.assertEqual(sha256(data).digest(), sha256(current[name]).digest(), name)
                    found.add(name)
        self.assertEqual(found, current.keys())
        for name, raw in current.items():
            image = parse_img(raw)
            self.assertIn(name, refs)
            for number in refs[name]:
                decode_pixels(raw, image, number)
        # 只允许从进入地下城时确实挂载的清单复用，防止无关或废弃包掩盖缺图。
        pending = refs.keys() - current.keys()
        for group in ("dungeon-devices", "dungeon-monster-equipment", "dungeon-monster-actions",
                      "dungeon-monsters", "dungeon-vehicle", "equipment-object", "equipment-warning",
                      "job", "town-level-up", "bloodskills", "wavehop", "mastery", "vanekhazan"):
            shared = json.loads((DATA / f"{group}-resources.json").read_bytes())
            for pack in shared["packages"]:
                for name, raw in entries(DATA / pack["output"], self.key, pending):
                    image = parse_img(raw)
                    for number in refs[name]:
                        decode_pixels(raw, image, number)
                    pending.remove(name)
        self.assertFalse(pending)
        self.assertTrue({"sprite/monster/cosmofiend/" + prefix + "aura.img"
                         for prefix in ("cosmofiend", "overgrowth", "vapor")} <= current.keys())
        for suffix, count in (("stickonland", 2), ("stickeffectonland", 6)):
            name = "sprite/monster/skeleton/stick/" + suffix + ".img"
            self.assertEqual(refs[name], set(range(count)))
            raw = current[name]
            image = parse_img(raw)
            for number in refs[name]:
                pixels = decode_pixels(raw, image, number)[1]
                actual = json.loads(subprocess.check_output([TOOL, "frame", target, name, str(number)]))
                self.assertEqual(actual["pixel_sha256"], sha256(pixels).hexdigest())

    def test_apc_equipment(self):
        """从实际封印房间抽取可选 APC，确认装备均登记且外观清单没有缺图。"""
        groups = set()
        for name in self.manifest["scripts"]:
            if name.endswith(".map"):
                for block in re.findall(rb"`\[hellparty\]`(.*?)`\[/hellparty\]`", self.pvf.read(name), re.S):
                    groups.update(map(int, re.findall(rb"\d+", block)[::3]))
        rules = self.pvf.read("etc/hellparty.etc")
        members = {int(i) for group, block in re.findall(rb"\[group index\]\s*(\d+)\s*\[group\](.*?)\[/group\]", rules, re.S)
                   if int(group) in groups for i, apc in re.findall(rb"(\d+)\s+([01])\b", block) if apc == b"1"}
        paths = {int(i): "aicharacter/" + path.decode("cp949")
                 for i, path in re.findall(rb"(\d+)\s+`([^`]+)`", self.pvf.read("aicharacter/aicharacter.lst"))}
        equipped = {int(i) for member in members
                    for block in re.findall(rb"\[equipment\](.*?)\[/equipment\]", self.pvf.read(paths[member]), re.S)
                    for i in re.findall(rb"(\d+)\s+\d+\s+\d+", block)}
        self.assertEqual((len(groups), len(members), len(equipped)), (71, 52, 383))
        registered = set(map(int, re.findall(rb"(\d+)\s+`[^`]+`", self.pvf.read("equipment/equipment.lst"))))
        self.assertFalse(equipped - registered)
        for name in ("equipment-runtime", "avatar-equipment-runtime"):
            manifest = json.loads((DATA / (name + ".json")).read_bytes())
            for path, owners in manifest["unresolved_images"].items():
                self.assertFalse(equipped.intersection(owners), path)

    def test_sealed_sounds(self):
        """核对两个原版开门声音和每个新增样本，无声明时不按相似拼写替换。"""
        report = json.loads((DATA / "sealed-audio.json").read_bytes())
        self.assertTrue({"HELLGATE_OPEN", "HELLGATE_OPEN_01"} <= set(report["roots"]))
        xml = ET.fromstring((self.source / "audio.xml").read_bytes())
        declared = {node.attrib["ID"] for node in xml}
        self.assertFalse(set(report["missing_roots"]) & declared)
        actual = set()
        for pack in report["packages"]:
            path = DATA / pack["path"]
            source = self.source / "SoundPacks" / path.name.removeprefix("sealed_")
            self.assertEqual(sha256(path.read_bytes()).hexdigest(), pack["sha256"])
            files = dict(entries(path, self.key))
            self.assertEqual(set(pack["entries"]), files.keys())
            listed = json.loads(subprocess.check_output([TOOL, "list", path]))
            self.assertEqual({row["path"].lower().replace("\\", "/") for row in listed}, files.keys())
            self.assertEqual(files, dict(entries(source, self.key, files)))
            actual.update(files)
        self.assertTrue({"sounds/mon/hellmon/hellgate_open.wav", "sounds/mon/hellmon/hellgate_open_01.wav"} <= actual)


if __name__ == "__main__":
    unittest.main()
