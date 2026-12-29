"""逐项对照 Citris-60 为女枪炮师收集职业层、FM-92 mk2 榴弹和远古粒子炮资源。"""
from __future__ import annotations

import argparse
import fcntl
import os
import json
import re
import struct
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from audio_resources import build as audio, hit_wav_tags
from character_resources import ROOT, EXE_HASH, filename_key, read_index, sha
from common_skill_resources import Archive, animation_sound_tags, character_paths, parse, registry
from dungeon_resources import collect_maps
from exe_disasm import load_pe
from pvf_paths import relative
from version_manifest import load_sources

GROUP = "at_launcher"
CHR = "character/gunner/atgunner.chr"
# 只扣除角色和战斗回放实际挂载的清单。未引用的旧增量不算可用资源。
SHARED = ("gunner-skill", "gunner-launcher", "ghost", "job", "skill-cutscene", "skill-quickslot",
          "grappler", "grappler-storm", "dungeon-monster-objects", "dungeon-monsters",
          "dungeon-monster-actions", "dungeon-death-actions", "equipment-effect")


def native():
    """按当前映像的指针取常量。不是字符串表中所有同名资源都属于 22270。"""
    data, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    if sha(data) != EXE_HASH:
        raise ValueError("DNF.exe 版本不同")

    def string(va):
        """读取直接 push 或 mov 指令给出的 UTF-16 字符串。"""
        at = offset(va)
        if data[at] not in (0x68, *range(0xB8, 0xC0)):
            raise ValueError(hex(va))
        pos = offset(struct.unpack_from("<I", data, at + 1)[0])
        return data[pos:pos + 520].decode("utf-16le", "replace").split("\0")[0]

    sounds = {string(va) for va in (
        0x70F650, 0x70FF46, 0x70FFA1, 0x710457, 0x717C5B, 0x71A069, 0x71B975, 0x71BF2F, 0x728BE9,
        0x70F9BC, 0x70FC2D, 0x6837E7, 0x6833CA, 0x683D8F,
        0x65C8B8, 0x65C8DF, 0x65C8F4, 0x65CDB2, 0x65D0D6,
        0x65D0EB, 0x65D257, 0x65E068, 0x65E06F,
    )}
    paths = {string(va).lower() for va in (
        0x65C1DB, 0x65C217, 0x65C24F, 0x65C287, 0x65C330, 0x65EA70, 0x65D6B8,
    )}
    # 65D641 清零 ESI，65D662 取 ESI+1，65D685 与 4 比较，三组发射器共用四份 PTL。
    paths.update(string(0x65D666).lower() % i for i in range(1, 5))
    paths.update(relative(CHR, string(va)) for va in (
        0x70704B, 0x70CFAC, 0x70FD09, 0x70FD5F, 0x70FDB5, 0x70FE0B, 0x70FE61, 0x710572,
        0x70F8F2, 0x70F93B, 0x70F981, 0x70FB7E,
    ))
    return paths, sounds, string


def dependencies(pvf):
    """保留各职业自己的 ANI 和 ATK，OBJ、PTL 的相对引用都从各自目录展开。"""
    paths, sounds, string = native()
    paths.update(character_paths(pvf, CHR, "etc motion", (17, 18, 19, 20, 21, 22, 37, 38, 39, 64, 65)))
    paths.update(character_paths(pvf, CHR, "etc attack info", (4,)))
    # 723556 申请施法动作 1，4E8AED 选择 CHR 的第二对投掷动作。
    for tag in ("throw motion 2-1", "throw motion 2-2"):
        paths.update(character_paths(pvf, CHR, tag, (0,)))
    # 70615B 拼接目录和 AT 后缀，武器两层随角色阶段切换。
    for folder, stem in (("steyrheavyrifle", "frontonce"), ("laserrifleeffect", "frontrapid"),
                         ("laserrifleeffect", "frontonce"), ("flamethrowerboost", "frontrapid"),
                         ("stinger", "uponce")):
        paths.update(f"character/gunner/effect/animation/subweapon/{folder}/at{stem}{suffix}.ani"
                     for suffix in ("1a", "1b", "2a", "2b"))
    equipped = "equipment/" + string(0x728B08).lower()
    paths.update((equipped, "equipment/character/atgunner.lay"))
    layer = re.search(rb"\[layer variation\]\s+\d+\s+`([^`]+)`", pvf.read(equipped))[1]
    prefix = relative(equipped, layer.decode("ascii")) + "/"
    paths.update(p for p in pvf.by_path if p.startswith(prefix) and p.endswith(".ani"))
    # 728B0F 走同一套临时穿戴逻辑。男枪的常驻眼光与 71A090 的一次性施法层分开。
    male = "equipment/" + string(0x728B0F).lower()
    paths.update((male, relative(male, layer.decode("ascii") + "/stay.ani")))
    ids = {22260, 22261, 22262, 22270}
    objects = {r["id"]: r["path"] for r in registry(pvf, "passiveobject/passiveobject.lst")
               if r["id"] in ids}
    paths.update(objects.values())
    paths.update(relative(objects[22270], string(va)) for va in (0x65E55E, 0x65E5E3, 0x65E73D, 0x65E7D2))
    paths.update(relative(objects[22260], string(va)) for va in
                 (0x683956, 0x6839CB, 0x683A47, 0x683AB9, 0x683D08, 0x683E46))
    table = "etc/ultimateskillcutscene.etc"
    for skill in (71, 97):
        pattern = rb"\[SKILL INDEX\]\s+5\s+" + str(skill).encode() + rb"\s+.*?\[ANI FILE\]\s+`([^`]+)`"
        paths.add(re.search(pattern, pvf.read(table), re.S)[1].decode("ascii").lower())
    skills = {17, 21, 34, 36, 39, 40, 41, 44, 45, 52, 62, 71, 73, 74, 75, 88, 89, 92, 93, 97}
    paths.update(r["path"] for r in registry(pvf, "skill/atgunnerskill.lst") if r["id"] in skills)
    paths.update((table, CHR, "skill/atgunnerskill.lst", "passiveobject/passiveobject.lst"))
    pending = list(paths)
    while pending:
        path = pending.pop()
        if not path.endswith((".obj", ".ptl")):
            continue
        for ref in re.findall(rb"`([^`]+\.(?:ani|atk|ptl))`", pvf.read(path), re.I):
            child = relative(path, ref.decode("ascii"))
            if child not in paths:
                paths.add(child)
                pending.append(child)
    # 62 的装备层只参与绘制。穿戴动画附带的其他职业语音不由该增益播放。
    sounds.update(animation_sound_tags(pvf, (p for p in paths if p.endswith(".ani")
                                             and not p.startswith("equipment/"))))
    sounds.update(hit_wav_tags(pvf, (p for p in paths if p.endswith(".atk"))))
    return sorted(paths), sounds


def collect(client, output):
    """核对原始脚本，按安装清单中的 IMG 路径复用同一图集，时装格式串仍由角色层解析。"""
    original = Archive.open(client / "Script.pvf")
    project = Archive.open(output / "Script.pvf")
    paths, sounds = dependencies(original)
    scripts, images = {}, set()
    for path in paths:
        raw = original.read(path)
        if raw != project.read(path):
            raise ValueError(f"PVF 条目不同 {path}")
        scripts[path] = sha(raw)
        if path.endswith(".ani"):
            for entry in parse(raw)["image_paths"]:
                name = entry["text"].lower().replace("\\", "/")
                if name and "%" not in name:
                    images.add(name if name.startswith("sprite/") else "sprite/" + name)
        elif path.endswith(".skl"):
            images.update("sprite/" + name.decode("ascii").lower() for name in
                          re.findall(rb"`([^`]+\.img)`", raw, re.I))
    for group in SHARED:
        manifest = json.loads((output / f"{group}-resources.json").read_bytes())
        for pack in manifest["packages"]:
            images.difference_update(entry["path"].lower() for entry in pack["entries"])
    avatars = json.loads((output / "avatar-equipment-runtime.json").read_bytes())
    for pack in avatars["packages"]:
        images.difference_update(pack["entries"])
    return images, sounds, scripts


def verify(root, manifest, sample=False):
    """独立读目录并检查正文。另以 Rust 读取器解析增量 IMG 和 WAV 的实际目录。"""
    key = filename_key(ROOT / "raw-exe/DNF.exe")
    for package in manifest["packages"]:
        path = root / package["path" if sample else "output"]
        if sha(path.read_bytes()) != package["sha256"]:
            raise ValueError(f"NPK 被更改 {path}")
        with path.open("rb") as handle:
            entries = read_index(handle, path.stat().st_size, key)
            indexed = {e["path"].lower(): e for e in entries}
            names = package["entries"] if sample else [entry["path"].lower() for entry in package["entries"]]
            if set(names) != indexed.keys():
                raise ValueError(f"清单与目录不一致 {path}")
            for name, entry in indexed.items():
                handle.seek(entry["offset"])
                raw = handle.read(entry["bytes"])
                if sample:
                    if not raw.startswith(b"RIFF"):
                        raise ValueError(name)
                elif sha(raw) != manifest["image_candidates"][name][0]["sha256"]:
                    raise ValueError(name)
        tool = ROOT / "target/debug/npk-tool"
        if tool.exists():
            rows = json.loads(subprocess.check_output([tool, "list", path]))
            if [e["path"].lower() for e in rows] != list(indexed):
                raise ValueError(f"Rust 目录不一致 {path}")
            if not sample:
                for name in indexed:
                    subprocess.run([tool, "img", path, name], check=True, stdout=subprocess.DEVNULL)


def inputs(output):
    """发布前核对参与增量去重的清单版本。只记录图包、时装和音频实际依赖。"""
    files = {output / f"{group}-resources.json" for group in SHARED}
    files.add(output / "avatar-equipment-runtime.json")
    files.update(output.glob("*audio*.json"))
    files.discard(output / f"{GROUP}-audio.json")
    # 先挂载男枪共用目录，再计算女枪独立增量。
    files.add(output / "gunner-launcher-audio.json")
    return {p.name: sha(p.read_bytes()) for p in files}


def publish(root, output, expected):
    """长时间的提取和校验在锁外完成。锁内重读清单，过期时撤销本轮临时输出并重新计算。"""
    # 共用的 audio.xml 仅核对，不从本职业覆盖。
    if (root / "audio.xml").read_bytes() != (output / "audio.xml").read_bytes():
        raise ValueError("客户端音效数据库与原始来源不一致")
    paths = sorted((p for p in root.rglob("*") if p.is_file() and p.name != "audio.xml"),
                   key=lambda p: p.suffix != ".npk")
    if any(not p.name.startswith(GROUP) for p in paths):
        raise ValueError("打包结果超出女枪炮师的清单范围")
    lock = ROOT / "artifacts/gunner-parallel.lock"
    lock.parent.mkdir(exist_ok=True)
    with lock.open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        if inputs(output) != expected:
            return False
        for path in paths:
            dest = output / path.relative_to(root)
            dest.parent.mkdir(exist_ok=True)
            if not dest.exists() or dest.read_bytes() != path.read_bytes():
                os.replace(path, dest)
    return True


def prepare(client, output, check=False):
    """在同盘独立目录按需重封。检查模式仅逐字节核对，发布时用单次锁合并。"""
    while True:
        expected = inputs(output)
        images, sounds, scripts = collect(client, output)
        with TemporaryDirectory(dir=output.parent) as temp:
            root = Path(temp)
            (root / "ImagePacks2").mkdir()
            collect_maps(client, root, images, scripts, package_name=GROUP, manifest_name=GROUP + "-resources.json")
            sound = audio(client, root, False, shared_root=output, breakables=sounds, breakable_group=GROUP)
            if sound.get("missing_roots") or sound.get("missing_children"):
                raise ValueError("原始音频资料缺失")
            manifest = json.loads((root / (GROUP + "-resources.json")).read_bytes())
            verify(root, manifest)
            verify(root, sound, sample=True)
            if check:
                if inputs(output) != expected:
                    continue
                for path in root.rglob("*"):
                    if path.is_file() and path.read_bytes() != (output / path.relative_to(root)).read_bytes():
                        raise ValueError(path)
            elif not publish(root, output, expected):
                continue
            break
    print(len(scripts), "份脚本", len(images), "份增量 IMG", len(sounds), "项声音",
          sum(len(p["entries"]) for p in sound["packages"]), "份增量 WAV")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    prepare(load_sources()["client"], ROOT / "dnf-client", parser.parse_args().check)
