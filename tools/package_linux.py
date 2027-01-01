"""按明确清单打包 Ubuntu 服务端，保留 Linux 文件名大小写和执行权限，不读取运行目录。"""
import argparse
import hashlib
import io
from pathlib import Path
import struct
import tarfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
TARGET = 'x86_64-unknown-linux-musl'


def check_binary(binary):
    """核对 x86-64 ELF，并拒绝需要外部解释器或共享库的交叉编译产物。"""
    data = binary.read_bytes()
    if data[:6] != b'\x7fELF\x02\x01' or struct.unpack_from('<H', data, 18)[0] != 62:
        raise ValueError('需要 Linux x86-64 ELF')
    offset = struct.unpack_from('<Q', data, 32)[0]
    size, count = struct.unpack_from('<HH', data, 54)
    for i in range(count):
        kind, _, start, _, _, length = struct.unpack_from('<IIQQQQ', data, offset + size*i)
        if kind == 3:
            raise ValueError('存在动态解释器')
        if kind == 2:
            for tag, _ in struct.iter_unpack('<QQ', data[start:start+length]):
                if tag == 1:
                    raise ValueError('存在动态库依赖')


def build(output):
    """只写入运行资源、空库初始化工具、说明和配置样例，逐项记录哈希。"""
    binary = ROOT/'target'/TARGET/'release/dnf-server'
    check_binary(binary)
    files = {'dnf-server': binary, 'LICENSE': ROOT/'LICENSE'}
    for name in ['Script.pvf', 'Strings/etc.txt', 'Strings/quest.txt', 'Strings/stackable.txt']:
        files['data/'+name] = ROOT/'dnf-client'/name
    for name in ['network.example.json', 'network.nat.example.json', 'dnf-server.service', 'README.md', 'install.py']:
        files[name] = ROOT/'deploy/ubuntu'/name
    for name in ['tools/mysql_local.py', 'tools/migrate_mysql.py', 'crates/server/mysql.sql',
                 'crates/server/guild_name_upgrade.sql', 'crates/server/blacklist_upgrade.sql',
                 'crates/server/guild_presence_upgrade.sql', 'crates/server/guild_storage_upgrade.sql',
                 'crates/server/power_war_upgrade.sql', 'crates/server/mentor_upgrade.sql']:
        files[name] = ROOT/name
    checksums = []
    output.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(output, 'x:gz', compresslevel=3) as archive:
        for name, path in files.items():
            data = path.read_bytes()
            if name != 'dnf-server' and not name.startswith('data/'):
                data = data.replace(b'\r\n', b'\n')
            checksums.append(f'{hashlib.sha256(data).hexdigest()}  {name}\n')
            info = tarfile.TarInfo('dnf-classic/'+name)
            info.mode = 0o755 if name == 'dnf-server' else 0o644
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))
        contents = ''.join(checksums).encode()
        info = tarfile.TarInfo('dnf-classic/SHA256SUMS')
        info.size = len(contents)
        archive.addfile(info, io.BytesIO(contents))
    with tarfile.open(output) as archive:
        for line in checksums:
            expected, name = line.rstrip().split('  ', 1)
            with archive.extractfile('dnf-classic/'+name) as stream:
                if hashlib.file_digest(stream, 'sha256').hexdigest() != expected:
                    raise ValueError(f'压缩包校验失败 {name}')
    installer = output.with_suffix('').with_suffix('.pyz')
    if installer == output:
        raise ValueError('部署包输出路径需要使用 .tar.gz 扩展名')
    with tarfile.open(output) as tar, zipfile.ZipFile(installer, 'x', zipfile.ZIP_DEFLATED, compresslevel=3) as archive:
        for item in tar:
            name = item.name.removeprefix('dnf-classic/')
            data = tar.extractfile(item).read()
            archive.writestr(name, data)
            if name == 'install.py':
                archive.writestr('__main__.py', data)
    with zipfile.ZipFile(installer) as archive:
        if archive.testzip() or archive.read('__main__.py') != archive.read('install.py'):
            raise ValueError('单文件安装器校验失败')
    for path in (output, installer):
        with path.open('rb') as stream:
            print(hashlib.file_digest(stream, 'sha256').hexdigest(), path)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=ROOT/'artifacts/dnf-server-linux-x86_64.tar.gz')
    build(parser.parse_args().output)
