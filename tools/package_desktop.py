"""在 Apple Silicon 上封装已编译的双端 Release，核验安装包后发布。"""
import argparse
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile

from package_windows import ROOT, TARGET, VERSION, digest, verify_session
from verify_client_resources import verify as verify_resources

OUTPUT = ROOT / "artifacts/release" / VERSION
RESOURCES = ROOT / "dnf-client"
APP = "DNF Classic.app"
MAC = "macos-arm64"
WIN = "windows-x64"
PATTERNS = ["*.json", "Script.pvf", "ChannelScript.pvf", "audio.xml", "native/*.str",
            "native/*.json", "Strings/*.txt", "Fonts/*.ttf", "Fonts/*.ttc",
            "ImagePacks2/*.npk", "SoundPacks/*.npk", "Music/*.ogg"]


def stage_resources(dest, windows):
    """只复制游戏资源，排除本机字体路径、账号、锁、回归素材与旧包。"""
    verify_resources(RESOURCES, windows=windows)
    paths = {p for pattern in PATTERNS for p in RESOURCES.glob(pattern)}
    dialog = RESOURCES / "npc-dialog-font.json"
    if windows:
        profile = json.loads(dialog.read_bytes())
        font = RESOURCES / profile["path"]
        if font.parent != RESOURCES / "Fonts" or digest(font) != profile["sha256"]:
            raise ValueError("NPC 字体未通过校验")
        paths.add(font)
    else:
        paths.discard(dialog)
    manifests = [json.loads(p.read_bytes()) for p in paths if p.suffix == ".json"]
    packages = {Path(entry["output"]).name for data in manifests if isinstance(data, dict)
                for entry in data.get("packages", []) if "output" in entry}
    entries = (p.name for p in (RESOURCES / "ImagePacks2").glob("dungeon_entry_*.npk"))
    for name in ("dungeon_breakable_v3.npk", "dungeon_sealed.npk", *entries):
        if name not in packages:
            paths.discard(RESOURCES / "ImagePacks2" / name)
    for src in sorted(paths):
        destfile = dest / src.relative_to(RESOURCES)
        destfile.parent.mkdir(parents=True, exist_ok=True)
        if src.name == "ui-font.json":
            profile = json.loads(src.read_bytes())
            for face in profile["faces"]:
                face.pop("source_path", None)
            destfile.write_text(json.dumps(profile, indent=2) + "\n", "utf8")
        else:
            shutil.copyfile(src, destfile)
        destfile.chmod(0o644)


def verify_files(source, installed):
    """解包后逐个核对相对路径与 SHA-256。"""
    expected = {p.relative_to(source) for p in source.rglob("*") if p.is_file()}
    actual = {p.relative_to(installed) for p in installed.rglob("*") if p.is_file()}
    if expected != actual:
        raise ValueError(f"文件差异 {expected ^ actual}")
    for path in sorted(expected):
        if digest(source / path) != digest(installed / path):
            raise ValueError(f"文件内容差异 {path}")
    print(f"已核对 {len(expected)} 个文件", flush=True)


def macos(work, output):
    """只封装 Apple Silicon 程序，安装至固定目录，签名和回环检查均针对解包结果。"""
    stage = work / "stage"
    app = stage / APP
    client = app / "Contents/MacOS/dnf-client"
    client.parent.mkdir(parents=True)
    server = stage / "dnf-server"
    for target in (server, client):
        shutil.copyfile(ROOT / "target/release" / target.name, target)
        target.chmod(0o755)
        if subprocess.check_output(["lipo", "-archs", target]).strip() != b"arm64":
            raise ValueError(f"只允许 Apple Silicon 架构 {target.name}")
    metadata = dict(CFBundleExecutable=client.name, CFBundleIdentifier="org.dnf-classic.client",
                    CFBundleName="DNF Classic", CFBundlePackageType="APPL",
                    CFBundleShortVersionString=VERSION, CFBundleVersion=VERSION,
                    NSHighResolutionCapable=True)
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps(metadata))
    stage_resources(app / "Contents/Resources/dnf-client", False)
    shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
    launcher = stage / "DNF Classic Server.command"
    launcher.write_text('#!/bin/sh\nexec "$(dirname "$0")/dnf-server" "$@"\n', "utf8")
    launcher.chmod(0o755)
    for target in (server, app):
        subprocess.run(["codesign", "--force", "--sign", "-", target], check=True)
    components = work / "components.plist"
    subprocess.run(["pkgbuild", "--analyze", "--root", stage, components], check=True)
    items = plistlib.loads(components.read_bytes())
    for item in items:
        item.update(BundleIsRelocatable=False, BundleOverwriteAction="upgrade")
    components.write_bytes(plistlib.dumps(items))
    subprocess.run(["pkgbuild", "--root", stage, "--component-plist", components,
                    "--identifier", "org.dnf-classic.desktop", "--version", VERSION,
                    "--install-location", "/Applications/DNF Classic", output], check=True)
    expanded = work / "expanded"
    subprocess.run(["pkgutil", "--expand-full", output, expanded], check=True)
    payload = expanded / "Payload"
    verify_files(stage, payload)
    for target in (payload / APP, payload / server.name):
        subprocess.run(["codesign", "--verify", "--strict", "--all-architectures", target], check=True)
    for target in (payload / server.name, payload / client.relative_to(stage)):
        arch = subprocess.check_output(["lipo", "-archs", target]).decode().strip()
        if arch != "arm64":
            raise ValueError(f"安装包中架构不符 {target.name} {arch}")
        print(target.name, arch, flush=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith("DNF_")}
    env["HOME"] = str(work / "profile")
    database = Path(env["HOME"]) / "Library/Application Support/dnf-classic/runtime/characters.sqlite"
    verify_session(work, payload / client.relative_to(stage), payload / launcher.name, env, database)


def windows(work, output):
    """制作简体中文的当前用户安装程序，并核对两端程序与所有资源。"""
    stage = work / "stage"
    binary = ROOT / "target" / TARGET / "release"
    stage_resources(stage / "dnf-client", True)
    shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
    instructions = []
    for file in sorted(stage.rglob("*"), reverse=True):
        rel = str(file.relative_to(stage)).replace("/", "\\").replace("$", "$$")
        command = "RMDir" if file.is_dir() else "Delete"
        if rel != "LICENSE":
            instructions.append(f'{command} "$INSTDIR\\{rel}"')
    (stage / "uninstall.nsh").write_text("\n".join(instructions) + "\n", "utf-8-sig")
    subprocess.run(["makensis", "-V2", f"-DOUTPUT={output}", f"-DBIN={binary}",
                    f"-DSTAGE={stage}", f"-DVERSION={VERSION}", ROOT / "tools/windows/desktop.nsi"],
                   check=True)
    dest = work / "expanded"
    subprocess.run(["7zz", "x", "-bso0", f"-o{dest}", output], check=True)
    verify_files(stage / "dnf-client", dest / "dnf-client")
    for name in ("dnf-client.exe", "dnf-server.exe", "LICENSE"):
        source = (stage if name == "LICENSE" else binary) / name
        if digest(source) != digest(dest / name):
            raise ValueError(f"封包内容不符 {name}")


def main():
    """使用独立临时目录，只有校验完成的安装包才进入发布目录。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=(MAC, WIN))
    platform = parser.parse_args().platform
    folder = OUTPUT / platform
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUTPUT) as tmp:
        work = Path(tmp)
        suffix = ".pkg" if platform == MAC else "-setup.exe"
        package = work / f"dnf-classic-{VERSION}-{platform}{suffix}"
        (macos if platform == MAC else windows)(work, package)
        checksum = digest(package)
        package.replace(folder / package.name)
        (folder / "SHA256SUMS.txt").write_text(f"{checksum}  {package.name}\n", "ascii")
        print(folder / package.name)


if __name__ == "__main__":
    main()
