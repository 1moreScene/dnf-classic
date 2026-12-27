"""为 Windows 交叉编译选择本地鸿蒙 SDK，缺省时按官方目录及固定摘要准备公开版。"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from urllib.parse import urlsplit
from zipfile import ZipFile

from package_windows import ROOT, digest

WORK = ROOT / "artifacts/ohos"
HVIGOR = "6.20.0"
# 来自 SDK Manager 的 Windows x64 OpenHarmony 6.0.0.47 发布清单，Hvigor 会检查全部五项。
CHECKSUMS = {
    "ets": "0e26a24430e1457488351a0a240522762a36c83db7c334d7af6824123e325b6d",
    "js": "0a46911796bc75df13e588f9d34e5f0c4348371fefaa892fcb4ed607f2b443f6",
    "native": "d6b86c8305f2e1d6daeeb5c5c0ee63d378bd57429a61ad1fcc2e7c19c4720fa5",
    "previewer": "18661ec9242742e1dbeee780e9b1540e64482786def05207f24b7ef6ff40125d",
    "toolchains": "425b32010a837517c0888a337437d4bb5053de39c7ead5dd43cd90b3fff61bde",
}


def catalog():
    """查询华为 SDK Manager 的组件地址，拒绝版本漂移和不一致的发布摘要。"""
    body = dict(osType="windows", osArch="x64", supportVersion="6.0-ohos-single-3")
    raw = subprocess.check_output(["curl.exe", "-fsSL", "--proto", "=https", "--retry", "3",
        "-H", "Content-Type: application/json", "-d", json.dumps(body),
        "https://repo.harmonyos.com/sdkmanager/v5/ohos/getSdkList"])
    records = {i["path"]: i["archive"] for i in json.loads(raw)
               if i["apiVersion"] == "20" and i["version"] == "6.0.0.47"}
    for key, expected in CHECKSUMS.items():
        info = records.get(key, {})
        if info.get("checksum") != expected or urlsplit(info["url"]).scheme != "https":
            raise ValueError(f"SDK 目录内 {key} 版本或摘要不匹配，请用 --sdk 指定本地 SDK")
    return records


def public_sdk():
    """首次构建时将 SDK 解压到忽略目录，只在完成摘要验证后启用组件。"""
    sdk = WORK / "sdk/20"
    sdk.mkdir(parents=True, exist_ok=True)
    records = None
    for item, expected in CHECKSUMS.items():
        if (sdk / item / "oh-uni-package.json").is_file():
            continue
        if records is None:
            records = catalog()
        with tempfile.TemporaryDirectory(dir=WORK) as tmp:
            archive = Path(tmp) / (item + ".zip")
            print(f"下载 OpenHarmony API 20 {item}", flush=True)
            subprocess.run(["curl.exe", "-fSL", "--proto", "=https", "--retry", "3",
                            "--retry-all-errors", records[item]["url"], "-o", archive], check=True)
            if digest(archive) != expected:
                raise ValueError(f"SDK {item} SHA-256 不匹配")
            with ZipFile(archive) as package:
                package.extractall(tmp)
            (Path(tmp) / item).rename(sdk / item)
    return sdk


def builder():
    """安装固定版本的 Hvigor 到独立目录，不改动用户全局 npm 设置。"""
    root = WORK / "builder"
    modules = root / "node_modules/@ohos"
    packages = ["hvigor", "hvigor-ohos-plugin"]
    executable = modules / "hvigor/bin/hvigor.js"
    if not executable.exists() or not all((modules / name / "package.json").is_file() and
            json.loads((modules / name / "package.json").read_bytes())["version"] == HVIGOR
            for name in packages):
        root.mkdir(parents=True, exist_ok=True)
        dependencies = {"@ohos/" + p: HVIGOR for p in packages}
        (root / "package.json").write_text(json.dumps(dict(private=True, dependencies=dependencies)), "utf8")
        subprocess.run(["npm.cmd", "install", "--no-fund", "--no-audit", "--ignore-scripts",
                        "--registry=https://repo.harmonyos.com/npm/"], cwd=root, check=True)
    return executable


def sdk_directory(path):
    """识别华为工具的 sdk/default/openharmony 和独立 OpenHarmony 的版本目录。"""
    root = path.expanduser().resolve()
    for base in (root, root / "sdk"):
        native = base / "default/openharmony"
        if (native / "native/llvm/bin/clang.exe").is_file():
            return native, True
    for base in (root, root / "20"):
        if (base / "native/llvm/bin/clang.exe").is_file():
            return base, False
    raise FileNotFoundError(f"找不到鸿蒙 Windows SDK 目录 {root}")


def get_sdk(selected):
    """显式路径优先，其次使用已配置的 SDK，最后准备独立公开工具链。"""
    for exe in ("java", "node", "cargo", "rustup"):
        if not shutil.which(exe):
            raise FileNotFoundError(f"请先安装 {exe} 并加入 PATH")
    directory = selected or os.getenv("DEVECO_SDK_HOME") or os.getenv("OHOS_BASE_SDK_HOME")
    sdk, huawei = sdk_directory(Path(directory)) if directory else (public_sdk(), False)
    api = int(json.loads((sdk / "ets/oh-uni-package.json").read_bytes())["apiVersion"])
    if api != 20:
        raise ValueError(f"当前项目使用 API 20 的构建工具，所选 SDK 为 API {api}")
    print(f"{'HarmonyOS' if huawei else 'OpenHarmony'} API {api}  {sdk}", flush=True)
    return sdk, huawei, builder()
