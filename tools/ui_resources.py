"""从固定 Citris 60 的 PVF、EXE 和 NPK 构建可复核的 UI 素材包。"""
from __future__ import annotations

import argparse
import collections
import hashlib
import importlib.util
import json
import os
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAINTENANCE_SCRIPT = ROOT / ".agents/skills/dnf-npk-maintenance/scripts/npk_maintenance.py"
sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive
from reference_ani import parse as parse_ani
from exe_disasm import load_pe, export
from npk_img_probe import read_index, filename_key

EXE_HASH = "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
NATIVE_IMAGES = ['sprite/interface/pvptimecount.img']


def sha(data):
    """计算精确正文的 SHA-256，不对素材做文字或像素转换。"""
    return hashlib.sha256(data).hexdigest()


def native_strings(exe):
    """按 0x00B2E6F0 的资源类型 FILE、编号 115 及异或 BD 提取编号词条。"""
    raw, base, _, offset = load_pe(exe)
    if sha(raw) != EXE_HASH:
        raise ValueError("EXE version mismatch")
    pe = struct.unpack_from("<I", raw, 0x3C)[0]
    rva, _ = struct.unpack_from("<II", raw, pe + 24 + 96 + 16)
    root = offset(base + rva)
    matches = []

    def visit(at, path, depth=0):
        """按有界 PE 资源目录访问类型、编号、语言和数据项。"""
        if depth > 3:
            raise ValueError("PE resource depth exceeds baseline")
        named, ids = struct.unpack_from("<HH", raw, root + at + 12)
        for index in range(named + ids):
            name, target = struct.unpack_from("<II", raw, root + at + 16 + index * 8)
            if name & 0x80000000:
                start = root + (name & 0x7FFFFFFF)
                length = struct.unpack_from("<H", raw, start)[0]
                name = raw[start + 2:start + 2 + length * 2].decode("utf-16le")
            current = path + [name]
            if target & 0x80000000:
                visit(target & 0x7FFFFFFF, current, depth + 1)
            elif current[:2] == ["FILE", 115]:
                address, length = struct.unpack_from("<II", raw, root + target)
                body = raw[offset(base + address):offset(base + address) + length]
                matches.append((current, bytes(byte ^ 0xBD for byte in body)))
    visit(0, [])
    if len(matches) != 1:
        raise ValueError("native numbered strings missing or ambiguous")
    return matches[0][1]


def font_names(raw):
    """读取本地 TTF 的 name 表，仅记录字体内部声明的家族、样式和完整名称。"""
    count = struct.unpack_from(">H", raw, 4)[0]
    for i in range(count):
        tag, _, start, length = struct.unpack_from(">4sIII", raw, 12 + i * 16)
        if tag != b"name":
            continue
        _, records, strings = struct.unpack_from(">3H", raw, start)
        names = []
        for j in range(records):
            platform, encoding, language, kind, size, position = struct.unpack_from(">6H", raw, start + 6 + j * 12)
            if kind not in (1, 2, 4, 6) or platform not in (0, 3):
                continue
            text = raw[start + strings + position:start + strings + position + size].decode("utf-16be")
            names.append(dict(platform=platform, encoding=encoding, language=language, name_id=kind, text=text))
        return names
    raise ValueError("TTF name table missing")


def image_path(path):
    """将脚本相对 Sprite 的 IMG 名称转换为 NPK 虚拟名称。"""
    path = path.replace("\\", "/").lower()
    return path if path.startswith("sprite/") else "sprite/" + path


def write_exact(path, raw):
    """独占创建素材，重复执行只接受与既有正文逐字节相同的结果。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        if path.read_bytes() != raw:
            raise ValueError(f"existing output differs: {path}")
        return
    with path.open("xb") as output:
        output.write(raw)


def build(client, output, maintenance):
    """解析全部 UI、闭合 ANI 依赖，并通过技能工具选择 IMG 重打包。"""
    exe = ROOT / "raw-exe/DNF.exe"
    key = filename_key(exe)
    pvf_raw = (client / "Script.pvf").read_bytes()
    archive = Archive(pvf_raw)
    tool = ROOT / "target/debug" / ("pvf-tool.exe" if os.name == "nt" else "pvf-tool")
    parsed = subprocess.run([str(tool), "ui-verify", str(client / "Script.pvf")],
                            capture_output=True, check=True, timeout=120)
    documents = json.loads(parsed.stdout)
    scripts = {}
    needed = set()
    for path, doc in documents.items():
        scripts[path] = archive.read(path)
        for control in doc["controls"]:
            kind, strings = control["kind"], control["strings"]
            if kind == "animation":
                ani_path = strings[0].replace("\\", "/").lower()
                raw = scripts.setdefault(ani_path, archive.read(ani_path))
                animation = parse_ani(raw)
                for name in animation["image_paths"]:
                    if name["text"] is None:
                        raise ValueError("UI ANI image path cannot be decoded")
                    needed.add(image_path(name["text"]))
            elif kind == "v_scroll":
                needed.update(image_path(p) for p in strings[:2] if p)
            elif kind in ("button", "image", "number_set", "edit_box", "check_box", "radio_button", "text_button", "time"):
                needed.add(image_path(strings[0]))
    # 原 EXE 的公共控件分别取预载图像 70、16 和 12；来源地址记在证据文档。
    needed.update(image_path(p) for p in ("interface/windowcommon.img", "interface/popup.img", "interface/skillbuywindow.img"))
    needed.update(NATIVE_IMAGES)
    owners = collections.defaultdict(list)
    enumeration = []
    # 保留来源文件系统枚举快照，按已核实的后插入覆盖规则确定本次包的明确素材版本。
    for item in os.scandir(client / "ImagePacks2"):
        if not item.is_file() or Path(item.name).suffix.lower() != ".npk":
            continue
        pack = Path(item.path)
        enumeration.append(pack.name)
        with pack.open("rb") as source:
            for entry in read_index(source, pack.stat().st_size, key):
                if entry["path"].lower() in needed:
                    owners[entry["path"].lower()].append((pack, entry))
    if needed - owners.keys():
        raise ValueError(f"missing UI images: {sorted(needed - owners.keys())}")
    spec = importlib.util.spec_from_file_location("citris_npk_maintenance", maintenance)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    groups = collections.defaultdict(list)
    for name, candidates in owners.items():
        groups[(candidates[-1][0], name in NATIVE_IMAGES)].append(name)
    report = dict(schema_version=1, exe_sha256=EXE_HASH, pvf_sha256=sha(pvf_raw),
                  source_enumeration=enumeration, duplicate_selection="last entry in captured source directory enumeration",
                  ui_files=len(documents), controls=sum(len(d["controls"]) for d in documents.values()),
                  scripts=[], fonts=[], packages=[], image_candidates={})
    pending = []
    for (pack, native), selection in sorted(groups.items(), key=lambda row: (row[0][1], str(row[0][0]))):
        raw = module.read_bytes(pack)
        packed, plan = module.rebuild(raw, key, include=selection)
        name = ("ui_native_numbers_" if native else "ui_") + pack.name.lower()
        pending.append((output / "ImagePacks2" / name, packed))
        report["packages"].append(dict(source="ImagePacks2/" + pack.name, output="ImagePacks2/" + name,
                                      source_sha256=sha(raw), sha256=sha(packed), bytes=len(packed),
                                      entries=[x["after"] for x in plan["retained"]], opaque_sha256=plan["opaque_sha256"]))
    for name, candidates in sorted(owners.items()):
        rows = []
        for pack, entry in candidates:
            with pack.open("rb") as source:
                source.seek(entry["offset"])
                raw = source.read(entry["bytes"])
            rows.append(dict(source="ImagePacks2/" + pack.name, sha256=sha(raw), bytes=len(raw)))
        report["image_candidates"][name] = rows
    # 用户要求保留完整来源 PVF，后续读写直接经过归档，不导出脚本镜像。
    pending.append((output / "Script.pvf", pvf_raw))
    for path, raw in sorted(scripts.items()):
        report["scripts"].append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
    for font in sorted((client / "Fonts").glob("*.ttf")):
        raw = font.read_bytes()
        pending.append((output / "Fonts" / font.name, raw))
        report["fonts"].append(dict(path="Fonts/" + font.name, bytes=len(raw), sha256=sha(raw), names=font_names(raw)))
    strings = native_strings(exe)
    pending.append((output / "native" / "ui-numbered.str", strings))
    report["native_strings"] = dict(path="native/ui-numbered.str", sha256=sha(strings), bytes=len(strings),
                                    resource_type="FILE", resource_id=115, xor_key=189)
    report['native_images'] = dict(images=NATIVE_IMAGES, purpose='Real digit/separator example; CNTab uses existing WindowCommon frames, obsolete InventoryTab excluded')
    # 写入之前先检查所有已有文件，避免重复运行覆盖用户修改。
    manifest = (json.dumps(report, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    existing_manifest = output / 'ui-resources.json'
    if existing_manifest.exists() and json.loads(existing_manifest.read_bytes()) == report:
        manifest = existing_manifest.read_bytes()
    pending.append((output / "ui-resources.json", manifest))
    for path, raw in pending:
        if path.exists() and path.read_bytes() != raw:
            raise ValueError(f"existing output differs: {path}")
    for path, raw in pending:
        write_exact(path, raw)
    return report


def main():
    """读取本地配置并构建素材，所有 NPK 写入通过指定技能脚本完成。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "dnf-client")
    parser.add_argument("--maintenance", type=Path, default=MAINTENANCE_SCRIPT)
    args = parser.parse_args()
    from version_manifest import load_sources
    client = args.client or load_sources()["client"]
    report = build(client, args.output, args.maintenance)
    print(json.dumps(dict(ui_files=report["ui_files"], controls=report["controls"], scripts=len(report["scripts"]),
                          packages=len(report["packages"]), images=sum(len(p["entries"]) for p in report["packages"]),
                          npk_bytes=sum(p["bytes"] for p in report["packages"])), indent=2))


if __name__ == "__main__":
    main()
