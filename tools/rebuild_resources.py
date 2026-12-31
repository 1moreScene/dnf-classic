"""用原始 Citris-60 和仓库配方重建开发目录，发布前核对全量清单与客户端调用。"""
from __future__ import annotations

import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from resource_inventory import Asset, FONT_NAMES, fingerprint, inventory, verify_tree
from version_manifest import ROOT, load_sources

DEFAULT_OUTPUT = ROOT / "dnf-client"


def prepare_python() -> None:
    """优先复用已有解释器和仓库虚拟环境。全新克隆仅安装重建需要的固定依赖。"""
    if sys.version_info >= (3, 11) and all(importlib.util.find_spec(name) for name in ("cryptography", "capstone", "cffi")):
        return
    venv = ROOT / ".venv"
    python = venv / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    if not python.is_file():
        if sys.version_info < (3, 11):
            raise ValueError("资源重建需要 Python 3.11 或更高版本，请用该版本运行本命令")
        if venv.exists():
            raise ValueError("已有 .venv 不含当前平台的 Python，请检查虚拟环境")
        subprocess.run([sys.executable, "-m", "venv", str(venv)], check=True)
    check = [str(python), "-c", "import sys; sys.exit(int(sys.version_info < (3, 11)))"]
    if subprocess.run(check).returncode:
        raise ValueError("仓库 .venv 需要 Python 3.11 或更高版本")
    if subprocess.run([str(python), "-c", "import cryptography, capstone, cffi"],
                      stderr=subprocess.DEVNULL).returncode:
        print("在仓库 .venv 安装 requirements-resources.txt 指定的依赖", flush=True)
        subprocess.run([str(python), "-m", "pip", "install", "-r", str(ROOT / "requirements-resources.txt")], check=True)
    raise SystemExit(subprocess.call([str(python), "-X", "utf8", str(Path(__file__).resolve()), *sys.argv[1:]]))


def paths(client: Path | None, output: Path) -> tuple[Path, Path]:
    """接受原版目录或它的外层目录，不允许在原安装目录中创建临时文件或写入结果。"""
    client = client.expanduser().resolve(strict=True) if client else load_sources()["client"]
    if not (client / "Script.pvf").is_file() and (client / "Citris-60").is_dir():
        client = (client / "Citris-60").resolve()
    if not all((client / name).exists() for name in ("Script.pvf", "ChannelScript.pvf", "ImagePacks2", "SoundPacks")):
        raise ValueError("请用 --client 指定原始 Citris-60 目录")
    output = output.expanduser()
    if output.is_symlink() or (output.exists() and not output.is_dir()):
        raise ValueError(f"目标必须是普通目录 {output}")
    output = output.resolve()
    if output.is_relative_to(client) or client.is_relative_to(output):
        raise ValueError("输出目录与原始客户端目录不能重叠")
    if ROOT.is_relative_to(output) or (output != DEFAULT_OUTPUT and output.is_relative_to(DEFAULT_OUTPUT)):
        raise ValueError("输出目录不能包含仓库或位于现有 dnf-client 内部")
    return client, output


def copy_tracked(stage: Path, records: dict[str, Asset]) -> None:
    """只读取总表指明的 Git 文件，绝不从当前开发目录补取忽略的产物。"""
    for name, asset in records.items():
        if asset.producer != "git":
            continue
        source = DEFAULT_OUTPUT / name
        if source.is_symlink() or not source.resolve().is_relative_to(DEFAULT_OUTPUT) or fingerprint(name, source) != asset[1:]:
            raise ValueError(f"仓库资源已改变 {name}")
        path = stage / name
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, path)


def existing_files(output: Path, records: dict[str, Asset]) -> set[str]:
    """合并前一次性排查同名冲突，保留个人配置、额外文件和用户编辑的 PVF。"""
    present = set()
    listings = {}
    if output.is_dir():
        # 发布校验会枚举根目录的所有 JSON，旧清单也会引入额外依赖。
        extra = sorted(p.name for p in output.iterdir() if p.suffix.lower() == ".json" and p.name not in records)
        if extra:
            raise ValueError(f"目标存在总表外的 JSON，保留原文件 {extra}，请用 --output 指定空目录")
    for name, asset in records.items():
        path = output
        for part in name.split("/"):
            # Windows 和默认 macOS 卷允许按错误大小写打开文件，必须核对实际目录项。
            if path not in listings:
                listings[path] = ({p.name.casefold(): p.name for p in path.iterdir()}
                                  if path.is_dir() else {})
            actual = listings[path].get(part.casefold())
            if actual is not None and actual != part:
                raise ValueError(f"目标资源大小写不一致 {path / actual}，预期 {part}")
            path = path / part
            if path.is_symlink() or path.resolve() != path:
                raise ValueError(f"目标资源不允许经过符号链接 {path}")
        if path.exists():
            if not path.is_file() or fingerprint(name, path) != asset[1:]:
                raise ValueError(f"已有文件与基线不同，保留原文件 {path}，请用 --output 指定空目录")
            present.add(name)
    return present


def publish(stage: Path, output: Path, present: set[str], names: set[str],
            previous_profile: bytes | None = None) -> None:
    """空目标整体移入。合并已有目录时独占创建，遇到错误只回滚本轮新增文件。"""
    if not output.exists():
        stage.rename(output)
        return
    created = []
    try:
        for name in sorted(names - present):
            source, dest = stage / name, output / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            if dest.parent.resolve() != dest.parent:
                raise ValueError(f"目标目录已发生变化 {dest.parent}")
            try:
                os.link(source, dest)
            except FileExistsError:
                raise
            except OSError:
                # 不支持硬链接的文件系统也不能覆盖已有文件。
                with source.open("rb") as reader, dest.open("xb") as writer:
                    created.append(dest)
                    shutil.copyfileobj(reader, writer)
            else:
                created.append(dest)
        # 缺少宋体的首次重建仅生成无来源路径的配置，补齐后同步记录本机来源。
        if "ui-font.json" in present and "Fonts/SimSun.ttc" in names - present:
            profile = output / "ui-font.json"
            if profile.is_symlink() or profile.read_bytes() != previous_profile:
                raise ValueError("重建期间 ui-font.json 已修改，保留现有配置")
            (stage / "ui-font.json").replace(profile)
    except BaseException:
        for dest in reversed(created):
            dest.unlink(missing_ok=True)
        raise


def rebuild(client: Path, output: Path, directories: list[Path], auto: bool) -> dict:
    """始终在空白临时目录重放全部配方。缺失的外部字体单列，普通资源失败时不发布。"""
    import npk_regression
    import rebuild_files
    import rebuild_fonts
    import rebuild_manifests
    import rebuild_packs
    import rebuild_pvf
    from verify_client_resources import verify

    client, output = paths(client, output)
    records = inventory()
    present = existing_files(output, records)
    profile = (output / "ui-font.json").read_bytes() if "ui-font.json" in present else None
    if not npk_regression.MANIFEST.is_file():
        raise ValueError("仓库缺少回归素材清单")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".rebuild-", dir=output.parent) as folder:
        stage = Path(folder) / "dnf-client"
        stage.mkdir()
        copy_tracked(stage, records)
        print("1/5 校验原版 PVF，重放城镇和副本宽屏修改", flush=True)
        rebuild_pvf.rebuild(client, stage)
        print("2/5 重封图像包、音频包和回归素材", flush=True)
        rebuild_packs.rebuild(client, stage)
        npk_regression.build(client / npk_regression.RELATIVE, stage)
        print("3/5 生成原生数据，恢复原版音乐、视频、文本和字体", flush=True)
        rebuild_files.rebuild(client, stage)
        print("4/5 从两版 PVF 和实际 NPK 重算清单，按摘要查找额外字体", flush=True)
        rebuild_manifests.rebuild(client, stage)
        found = rebuild_fonts.install(stage, directories, auto=auto)
        # 允许在已完成过重建的目标目录继续工作。只复用已逐字节核验的两份外部字体。
        for name in (present & FONT_NAMES.keys()) - found.keys():
            shutil.copyfile(output / name, stage / name)
            found[name] = output / name
        missing = FONT_NAMES.keys() - found.keys()
        print("5/5 比对资源总表，核查已挂载图像、内嵌补图和地下城依赖", flush=True)
        verify_tree(stage, records, missing)
        packages = verify(stage, windows=True, embedded=True, missing_fonts=missing)
        names = records.keys() - missing
        if output.exists() and existing_files(output, records) != present:
            raise ValueError("重建期间目标文件发生变化，请检查后重新运行")
        publish(stage, output, present, names, profile)
    if output == DEFAULT_OUTPUT and not (ROOT / "config/sources.local.json").exists():
        from configure_sources import configure
        configure(client)
    return dict(complete=not missing, expected=len(records), verified=len(names),
                added=len(names - present), image_packages=len(packages),
                missing_fonts={name: records[name].digest for name in sorted(missing)})


def main() -> int:
    """统一入口。成功返回 0，资源错误返回 1，仅缺外部字体时返回 2。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path, help="原始 Citris-60 目录，默认读取本机来源配置")
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT, help="默认写入仓库 dnf-client")
    parser.add_argument("--font-dir", action="append", default=[], type=Path, help="额外字体目录，可重复指定")
    parser.add_argument("--no-system-fonts", action="store_true", help="只检查指定目录和目标已有的额外字体")
    args = parser.parse_args()
    client, output = paths(args.client, args.output)
    prepare_python()
    report = rebuild(client, output, args.font_dir, not args.no_system_fonts)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    if not report["complete"]:
        print("除所列字体外其他资源已重建。可用 --font-dir 指定含匹配字体的目录再次运行。", file=sys.stderr)
        return 2
    print(f"资源重建完成 {output}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, OSError, subprocess.CalledProcessError, ImportError) as error:
        print(f"重建失败，{error}", file=sys.stderr)
        raise SystemExit(1)
