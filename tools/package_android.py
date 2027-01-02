"""使用本机 NDK 和 Android SDK 打包 ARM64 和 x86_64 测试客户端。"""
import argparse
import hashlib
import json
import os
import shutil
import tempfile
from zipfile import ZipFile
from pathlib import Path
import subprocess
from package_desktop import ROOT, VERSION, stage_resources
from package_windows import digest

TARGETS = {'arm64-v8a': ('aarch64-linux-android', 'AArch64'),
           'x86_64': ('x86_64-linux-android', 'X86-64')}
WORK = ROOT / 'artifacts/android'
SRC = ROOT / 'deploy/android'
NDK = Path(os.environ.get('ANDROID_NDK_HOME', WORK / 'android-ndk-r27d'))
BIN = NDK / 'toolchains/llvm/prebuilt/windows-x86_64/bin'
SDK = Path(os.environ.get('ANDROID_HOME', r'C:\Program Files (x86)\Android\android-sdk'))
TOOLS = SDK / 'build-tools/37.0.0'


def build(target):
    """仅交叉编译客户端动态库，主机的构建脚本仍使用本机编译器。"""
    suffix = target.replace('-', '_')
    cargo = 'CARGO_TARGET_' + suffix.upper()
    env = os.environ.copy()
    for var, exe in [('CC', 'clang'), ('CXX', 'clang++'), ('AR', 'llvm-ar')]:
        env[f'{var}_{suffix}'] = str(BIN / f'{exe}.exe')
    env[f'CFLAGS_{suffix}'] = env[f'CXXFLAGS_{suffix}'] = f'--target={target}28'
    env[cargo + '_LINKER'] = str(BIN / 'clang.exe')
    env[cargo + '_RUSTFLAGS'] = (f'-C link-arg=--target={target}28 '
        '-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-undefined')
    subprocess.run(['cargo', 'rustc', '--locked', '--release', '-p', 'dnf-client',
                    '--target', target, '--lib', '--crate-type=cdylib', '--features', 'packaged',
                    '--', '-C', 'link-arg=-lc++abi'],
                   env=env, cwd=ROOT, check=True)


def platform(folder):
    """生成清单和 Dalvik 字节码，只引入平台启动所需的两个 Activity。"""
    jar = SDK / 'platforms/android-36/android.jar'
    classes = folder / 'classes'
    classes.mkdir()
    subprocess.run(['javac', '-encoding', 'UTF-8', '--release', '8', '-classpath', jar,
                    '-d', classes, SRC / 'Launcher.java', SRC / 'Game.java'], check=True)
    subprocess.run(['java', '-cp', TOOLS / 'lib/d8.jar', 'com.android.tools.r8.D8',
                    '--release', '--min-api', '28', '--lib', jar, '--output', folder,
                    *classes.rglob('*.class')], check=True)
    subprocess.run([TOOLS / 'aapt2.exe', 'link', '-I', jar, '--manifest', SRC / 'AndroidManifest.xml',
                    '--min-sdk-version', '28', '--target-sdk-version', '36',
                    '--version-code', '7', '--version-name', VERSION,
                    '-o', folder / 'unsigned.apk'], check=True)


def sign(folder, output):
    """使用用户目录中独立的 Android 测试证书签名，私钥不写入源码目录或输出目录。"""
    key = Path.home() / '.android/dnf-classic-test.keystore'
    key.parent.mkdir(exist_ok=True)
    if not key.exists():
        subprocess.run(['keytool', '-genkeypair', '-keystore', key, '-alias', 'androiddebugkey',
                        '-keyalg', 'RSA', '-keysize', '2048', '-validity', '10000',
                        '-dname', 'CN=Android Debug,O=Android,C=US',
                        '-storepass', 'android', '-keypass', 'android'], check=True)
    aligned = folder / 'aligned.apk'
    subprocess.run([TOOLS / 'zipalign.exe', '-P', '16', '4', folder / 'unsigned.apk', aligned],
                   check=True)
    signer = ['java', '-Xmx2g', '-jar', TOOLS / 'lib/apksigner.jar']
    subprocess.run([*signer, 'sign', '--ks', key, '--ks-pass', 'pass:android',
                    '--v4-signing-enabled', 'false', '--out', output, aligned], check=True)
    subprocess.run([*signer, 'verify', '--verbose', output], check=True)
    subprocess.run([TOOLS / 'zipalign.exe', '-c', '-P', '16', '4', output], check=True)


def assemble(folder, connection, dest, emulator_host=None):
    """模拟器使用宿主回环映射和本机公开证书，其他部署仍读取原发行配置。"""
    assets = folder / 'assets/dnf-client'
    stage_resources(assets, False)
    if emulator_host:
        from ipaddress import IPv4Address
        address = subprocess.check_output([ROOT / 'target/debug/dnf-server.exe',
                                           '--print-default-listen'], text=True).strip()
        config = dict(address=address, ca_der=list((ROOT / 'runtime/tls/server.der').read_bytes()),
                      emulator_host=str(IPv4Address(emulator_host)))
    else:
        config = json.loads(connection.read_bytes())
        if set(config) != {'address', 'ca_der'} or not config['ca_der']:
            raise ValueError('需要已发布客户端的 native/connection.json')
    (assets / 'native/connection.json').write_text(json.dumps(config), encoding='utf8')
    files = {'classes.dex': folder / 'classes.dex'}
    for abi, (target, machine) in TARGETS.items():
        lib = folder / abi / 'libdnf_client.so'
        lib.parent.mkdir()
        subprocess.run([BIN / 'llvm-strip.exe', '--strip-unneeded', '-o', lib,
                        ROOT / 'target' / target / 'release' / lib.name], check=True)
        elf = subprocess.check_output([BIN / 'llvm-readelf.exe', '-Whl', '--dyn-syms', lib], text=True)
        segments = [line.split()[-1] for line in elf.splitlines() if line.strip().startswith('LOAD ')]
        if (machine not in elf or 'ANativeActivity_onCreate' not in elf or not segments
                or any(int(align, 16) < 16384 for align in segments)):
            raise ValueError(f'{abi} 原生库架构、入口或页面对齐异常')
        files[f'lib/{abi}/libdnf_client.so'] = lib
    files.update({p.relative_to(folder).as_posix(): p for p in assets.rglob('*') if p.is_file()})
    with ZipFile(folder / 'unsigned.apk', 'a', allowZip64=False) as apk:
        for name, path in sorted(files.items()):
            apk.write(path, name)
    signed = folder / 'signed.apk'
    sign(folder, signed)
    with ZipFile(signed) as apk:
        if len(apk.namelist()) != len(set(apk.namelist())):
            raise ValueError('APK 含重名文件')
        for name, path in files.items():
            with apk.open(name) as stream:
                if hashlib.file_digest(stream, 'sha256').hexdigest() != digest(path):
                    raise ValueError(name)
    dest.mkdir(parents=True, exist_ok=True)
    variant = 'windows-local' if emulator_host else 'test'
    final = dest / f'dnf-classic-{VERSION}-{variant}.apk'
    if final.exists():
        raise FileExistsError(final)
    with signed.open('rb') as source, final.open('xb') as target:
        shutil.copyfileobj(source, target)
    if digest(final) != digest(signed):
        raise ValueError('APK 复制校验失败')
    print(f'{final}  {len(files)} files  SHA256={digest(final)}')


def main():
    """构建、校验并导出一个可独立安装的测试 APK。"""
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--connection', type=Path)
    mode.add_argument('--emulator-host', help='模拟器中指向宿主回环的 IPv4 地址')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        folder = Path(tmp)
        platform(folder)
        for target, _ in TARGETS.values():
            build(target)
        assemble(folder, args.connection, args.out, args.emulator_host)


if __name__ == '__main__':
    main()
