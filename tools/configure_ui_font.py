"""按用户授权登记额外宋体来源并保存本地副本，运行时不依赖系统字体目录。"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]


def families(raw: bytes, index: int = 0) -> list[str]:
    """读取选定 TTF/TTC 字面的 Unicode 家族名，避免仅凭文件名认定宋体。"""
    start = 0
    if raw[:4] == b'ttcf':
        count = struct.unpack_from('>I', raw, 8)[0]
        if not 0 <= index < count:
            raise ValueError('TTC face index out of range')
        start = struct.unpack_from('>I', raw, 12 + index * 4)[0]
    elif index != 0:
        raise ValueError('single TTF only has face zero')
    count = struct.unpack_from('>H', raw, start + 4)[0]
    for number in range(count):
        tag, _, at, size = struct.unpack_from('>4sIII', raw, start + 12 + number * 16)
        if tag != b'name':
            continue
        _, count, strings = struct.unpack_from('>HHH', raw, at)
        names = set()
        for i in range(count):
            platform, _, _, kind, length, offset = struct.unpack_from('>6H', raw, at + 6 + 12 * i)
            if platform in (0, 3) and kind in (1, 16):
                names.add(raw[at + strings + offset:at + strings + offset + length].decode('utf-16be'))
        return sorted(names)
    raise ValueError('font name table missing')


def system_simsun() -> Path:
    """从本机 Windows 已登记字体取得宋体位置，不下载或安装字体。"""
    if os.name != 'nt':
        raise ValueError('specify --source on this platform')
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE,
                        r'SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts') as key:
        for i in range(winreg.QueryInfoKey(key)[1]):
            name, value, _ = winreg.EnumValue(key, i)
            if name == 'SimSun & NSimSun (TrueType)':
                path = Path(value)
                return path if path.is_absolute() else Path(os.environ['WINDIR']) / 'Fonts' / path
    raise ValueError('registered SimSun was not found')


def write_exact(path: Path, raw: bytes):
    """新文件独占创建，重复登记只接受相同内容，避免覆盖已修改的本地素材。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        if path.read_bytes() != raw:
            raise ValueError(f'existing output differs: {path}')
    else:
        with path.open('xb') as out:
            out.write(raw)


def configure(source: Path, output: Path, update_profile: bool = False) -> dict:
    """核对宋体家族、保存字节副本，并登记原包 ASCII 范围和缺字备用字体。"""
    source = source.resolve(strict=True)
    raw = source.read_bytes()
    names = families(raw)
    if 'SimSun' not in names or '宋体' not in names:
        raise ValueError('source face zero is not SimSun / 宋体')
    manifest = json.loads((output / 'ui-resources.json').read_text(encoding='utf-8'))
    fallback = next(f for f in manifest['fonts'] if f['path'] == 'Fonts/Dotum_Win7.ttf')
    profile = dict(schema_version=1, monochrome=True, faces=[
        dict(path='Fonts/SimSun.ttc', sha256=hashlib.sha256(raw).hexdigest(), family='SimSun',
             face_index=0, pixel_size=12, source_kind='additional-local-font', source_path=source.as_posix()),
        dict(path=fallback['path'], sha256=fallback['sha256'], family='Dotum_Win7',
             face_index=0, pixel_size=11, source_kind='Citris-60', preferred_ranges=[[0, 127]])])
    encoded = (json.dumps(profile, ensure_ascii=False, indent=2) + '\n').encode('utf-8')
    destination = output / 'ui-font.json'
    if destination.exists() and destination.read_bytes() != encoded and not update_profile:
        raise ValueError(f'existing UI font configuration differs: {destination}')
    write_exact(output / 'Fonts/SimSun.ttc', raw)
    if update_profile:
        destination.write_bytes(encoded)
    else:
        write_exact(destination, encoded)
    return profile


def main():
    """显式接收额外字体来源；不修改原客户端、注册表或系统字体。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path)
    parser.add_argument('--output', type=Path, default=ROOT / 'dnf-client')
    parser.add_argument('--update-profile', action='store_true', help='显式更新已有字体配置，不覆盖字体正文')
    args = parser.parse_args()
    print(json.dumps(configure(args.source or system_simsun(), args.output, args.update_profile), ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
