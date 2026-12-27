"""Windows 上构建 ARM64 鸿蒙 Stage 应用。打包前校验原生库，打包后逐个复核资源。"""
import argparse
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import shutil
import ssl
import subprocess
import tempfile
from zipfile import ZipFile

from package_desktop import ROOT, VERSION, stage_resources
from package_windows import digest
from ohos_sdk import WORK, get_sdk

SOURCE = ROOT / "deploy/ohos"
TARGET = "aarch64-unknown-linux-ohos"
LIB = "libdnf_client.so"
LIB_ENTRY = "libs/arm64-v8a/" + LIB
ASSETS = "resources/resfile/dnf-client/"
OUTPUT = ROOT / "artifacts/release" / VERSION / "ohos-arm64"


def connection(source):
    """只接受现有发行客户端的 IPv4 入口和公开 DER 证书，拒绝模拟器映射及额外字段。"""
    if not source.is_file():
        raise FileNotFoundError(f"缺少 {source}，请用 --connection 指定已发布客户端的 native/connection.json")
    config = json.loads(source.read_bytes())
    if set(config) != {"address", "ca_der"}:
        raise ValueError("只允许发布配置 address 和 ca_der")
    ip, port = config["address"].rsplit(":", 1)
    if ipaddress.IPv4Address(ip).is_unspecified or not port.isdecimal() or not 0 < int(port) <= 65535:
        raise ValueError("频道地址无效")
    cert = bytes(config["ca_der"])
    if not cert:
        raise ValueError("缺少频道公开证书")
    ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT).load_verify_locations(cadata=cert)
    return json.dumps(config, separators=(",", ":"))


def build_native(sdk, lib):
    """只向鸿蒙目标传入 Clang 和 sysroot，主机工具及构建脚本仍用 Windows 工具链。"""
    ndk = sdk / "native"
    tools = ndk / "llvm/bin"
    triple = TARGET.replace("-", "_")
    cargo = "CARGO_TARGET_" + triple.upper()
    env = os.environ.copy()
    for var, name in [("CC", "clang"), ("CXX", "clang++"), ("AR", "llvm-ar")]:
        env[f"{var}_{triple}"] = str(tools / f"{name}.exe")
    flags = ["--target=aarch64-linux-ohos", "--sysroot=" + (ndk / "sysroot").as_posix()]
    if " " in flags[1]:
        # DevEco Studio 常装在 Program Files，cc-rs 必须把带引号的 sysroot 视为同一参数。
        env["CC_SHELL_ESCAPED_FLAGS"] = "1"
    env[f"CFLAGS_{triple}"] = env[f"CXXFLAGS_{triple}"] = subprocess.list2cmdline([*flags, "-D__MUSL__"])
    env[cargo + "_LINKER"] = env[f"CC_{triple}"]
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join("-Clink-arg=" + arg for arg in
        [*flags, "-Wl,--no-undefined", "-Wl,-soname," + LIB])
    env["CARGO_TARGET_DIR"] = str(ROOT / "target")
    installed = subprocess.check_output(["rustup", "target", "list", "--installed"], cwd=ROOT, text=True)
    if TARGET not in installed.splitlines():
        subprocess.run(["rustup", "target", "add", TARGET], cwd=ROOT, check=True)
    subprocess.run(["cargo", "rustc", "--release", "--locked", "-p", "dnf-client", "--lib",
                    "--target", TARGET, "--crate-type=cdylib", "--features", "packaged"],
                   cwd=ROOT, env=env, check=True)
    lib.parent.mkdir(parents=True, exist_ok=True)
    # 与 Hvigor 的 DoNativeStrip 一致，否则最后的逐字节核对会遇到两次不同的裁剪结果。
    subprocess.run([tools / "llvm-strip.exe", "--strip-all", "-o", lib,
                    ROOT / "target" / TARGET / "release" / LIB], check=True)
    verify_native(tools, lib)


def verify_native(tools, lib):
    """校验目标架构、模块构造函数和真实窗口、音频、N-API 动态依赖。"""
    elf = subprocess.check_output([tools / "llvm-readelf.exe", "-Whd", "--dyn-syms", lib], text=True)
    for item in ["AArch64", "INIT_ARRAY", "dnf_register_module", "napi_module_register",
                 "libace_napi.z.so", "libEGL.so", "libnative_window.so", "libohaudio.so"]:
        if item not in elf:
            raise ValueError(f"鸿蒙原生库缺少 {item}")
    if any(item in elf for item in ["libandroid.so", "libasound.so", "libX11.so", "libc.so.6"]):
        raise ValueError("鸿蒙库混入其他平台依赖")


def write_json(path, data):
    """临时工程使用 JSON 子集，避免工具链重新解释路径中的特殊字符。"""
    path.write_text(json.dumps(data, indent=2) + "\n", "utf8")


def project(folder, huawei):
    """准备独立 Stage 工程，SDK 类型决定产品版本和手机设备标识。"""
    shutil.copytree(SOURCE, folder, ignore=shutil.ignore_patterns(
        "build", ".hvigor", ".idea", "oh_modules", "node_modules", "local.properties", "libs"))
    app = folder / "AppScope/app.json5"
    metadata = json.loads(app.read_bytes())
    metadata["app"]["versionName"] = VERSION
    write_json(app, metadata)
    icon = folder / "AppScope/resources/base/media/app_icon.png"
    icon.parent.mkdir(exist_ok=True)
    shutil.copyfile(ROOT / "dnf-client/native/touch-pad/swordman-normal.png", icon)
    entry = folder / "entry"
    shutil.copytree(entry / "src/main/cpp/types/libdnf_client", entry / "oh_modules" / LIB)
    if huawei:
        profile = folder / "build-profile.json5"
        data = json.loads(profile.read_bytes())
        data["app"]["products"][0].update(runtimeOS="HarmonyOS", compileSdkVersion="6.0.0(20)",
            compatibleSdkVersion="5.0.0(12)", targetSdkVersion="6.0.0(20)")
        write_json(profile, data)
        module = entry / "src/main/module.json5"
        data = json.loads(module.read_bytes())
        data["module"]["deviceTypes"] = ["phone", "tablet"]
        write_json(module, data)
    return entry


def assemble(folder, sdk, huawei, hvigor, config):
    """在干净目录内生成 HAP，使用与桌面和安卓完全相同的资源发布白名单。"""
    entry = project(folder, huawei)
    lib = entry / LIB_ENTRY
    assets = entry / "src/main" / ASSETS
    stage_resources(assets, False)
    (assets / "native/connection.json").write_text(config, "utf8")
    build_native(sdk, lib)
    env = os.environ.copy()
    env["JAVA_HOME"] = str(Path(shutil.which("java")).resolve().parents[1])
    env["NODE_PATH"] = str(hvigor.parents[3])
    env["DEVECO_SDK_HOME" if huawei else "OHOS_BASE_SDK_HOME"] = str(
        sdk.parents[1] if huawei else sdk.parent)
    subprocess.run(["node", hvigor, "--mode", "module", "-p", "module=entry@default",
                    "-p", "product=default", "-p", "buildMode=release", "assembleHap",
                    "--no-daemon", "--offline"], cwd=folder, env=env, check=True)
    return entry / "build/default/outputs/default/entry-default-unsigned.hap", assets, lib


def verify(hap, assets, lib):
    """打开实际产物，检查入口、平台和每个文件的字节内容，不依赖构建退出码。"""
    files = {ASSETS + p.relative_to(assets).as_posix(): p for p in assets.rglob("*") if p.is_file()}
    files[LIB_ENTRY] = lib
    with ZipFile(hap) as archive:
        names = archive.namelist()
        if len(set(names)) != len(names):
            raise ValueError("HAP 内出现重名文件")
        module = json.loads(archive.read("module.json"))
        if (module["app"]["bundleName"] != "org.dnfclassic.client"
                or module["module"]["mainElement"] != "EntryAbility"
                or not archive.getinfo("ets/modules.abc").file_size
                or not archive.getinfo("resources.index").file_size):
            raise ValueError("鸿蒙应用入口或资源索引不完整")
        actual = {n for n in names if n.startswith((ASSETS, "libs/")) and not n.endswith("/")}
        if actual != files.keys():
            raise ValueError(f"HAP 归档差异 {sorted(actual ^ files.keys())[:10]}")
        for name, path in files.items():
            with archive.open(name) as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != digest(path):
                    raise ValueError(f"HAP 内容差异 {name}")
    print(f"已核对 {len(files)} 个文件，{module['app']['compileSdkType']} ARM64", flush=True)


def signing_material(path):
    """配置只保存文件路径和别名，密码由启动脚本的进程环境提供。"""
    values = json.loads(path.read_bytes())
    required = {"keyAlias", "keystoreFile", "appCertFile", "profileFile"}
    if set(values) != required or not all(isinstance(v, str) and v for v in values.values()):
        raise ValueError("签名配置必须包含 keyAlias、keystoreFile、appCertFile 和 profileFile")
    for name in required - {"keyAlias"}:
        values[name] = str((path.parent / values[name]).resolve(strict=True))
    values["keystorePwd"] = os.environ["DNF_OHOS_STORE_PASSWORD"]
    values["keyPwd"] = os.environ.get("DNF_OHOS_KEY_PASSWORD", values["keystorePwd"])
    return values


def sign(sdk, hap, material, folder):
    """使用 SDK 官方签名与验签工具，避免密码出现在进程命令行或构建日志里。"""
    tool = sdk / "toolchains/lib/hap-sign-tool.jar"
    signed = folder / "signed.hap"
    args = ["-Xmx4g", "-jar", str(tool), "sign-app", "-mode", "localSign",
            "-signAlg", "SHA256withECDSA", "-compatibleVersion", "12", "-signCode", "1",
            "-inFile", str(hap), "-outFile", str(signed)]
    for key, value in material.items():
        args.extend(["-" + key, value])
    # JDK 启动器在进入 main 前展开参数文件。仅放在当前用户临时目录，不写入工程。
    with tempfile.TemporaryDirectory() as private:
        argfile = Path(private) / "sign.args"
        argfile.write_text("\n".join(json.dumps(a, ensure_ascii=False) for a in args), "utf8")
        result = subprocess.run(["java", "@" + str(argfile)], capture_output=True)
        if result.returncode or not signed.is_file():
            raise RuntimeError("HAP 签名失败，请核对证书、密钥别名、密码和调试 Profile")
    subprocess.run(["java", "-Xmx4g", "-jar", tool, "verify-app", "-inFile", signed,
                    "-outCertChain", folder / "chain.cer", "-outProfile", folder / "profile.p7b"],
                   check=True)
    if digest(folder / "profile.p7b") != digest(Path(material["profileFile"])):
        raise ValueError("签名后提取的 Profile 与指定文件不同")
    return signed


def main():
    """未配置签名时明确导出 unsigned，签名失败不能沿用旧包报告成功。"""
    parser = argparse.ArgumentParser(description=__doc__)
    bundled = ROOT / "dnf-client/native/connection.json"
    parser.add_argument("--connection", type=Path,
                        default=bundled if bundled.is_file() else WORK / "connection.json")
    parser.add_argument("--sdk", type=Path, help="DevEco Studio 的 sdk 目录或 OpenHarmony API 20 目录")
    parser.add_argument("--sign-config", type=Path, default=os.getenv("DNF_OHOS_SIGN_CONFIG"),
                        help="私有调试签名配置路径")
    parser.add_argument("--out", type=Path, default=OUTPUT)
    args = parser.parse_args()
    if args.sign_config:
        material = signing_material(args.sign_config)
        # 构建插件及第三方编译脚本无需访问签名口令。
        os.environ.pop("DNF_OHOS_STORE_PASSWORD", None)
        os.environ.pop("DNF_OHOS_KEY_PASSWORD", None)
    config = connection(args.connection)
    sdk, huawei, hvigor = get_sdk(args.sdk)
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=hvigor.parents[4]) as tmp:
        folder = Path(tmp)
        hap, assets, lib = assemble(folder / "project", sdk, huawei, hvigor, config)
        variant = "unsigned"
        if args.sign_config:
            hap = sign(sdk, hap, material, folder)
            variant = "signed"
        verify(hap, assets, lib)
        filename = f"dnf-classic-{VERSION}-arm64-{variant}.hap"
        final = args.out / filename
        with tempfile.TemporaryDirectory(dir=args.out) as staging:
            dest = Path(staging) / filename
            shutil.copyfile(hap, dest)
            checksum = digest(dest)
            if digest(hap) != checksum:
                raise ValueError("HAP 复制校验失败")
            os.replace(dest, final)
        print(f"{final.resolve()}  {final.stat().st_size} bytes  SHA256={checksum}")


if __name__ == "__main__":
    main()
