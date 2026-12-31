"""从 Citris-60 和仓库固定 EXE 重建选定的独立资源，不读取现有 dnf-client。"""
from __future__ import annotations

import csv
import hashlib
import json
from pathlib import Path
import re

from cash_shop_language import language
from client_language import produce as numbered_zh
from option_resources import key_names
from ui_resources import ROOT, native_strings, write_exact


RECIPE = ROOT / 'docs/resources/rebuild/files/files.tsv'
DIRECT = {'Fonts': '.ttf', 'Music': '.ogg', 'Strings': '.txt', 'Video': '.avi'}


def native_files(client: Path) -> dict[str, bytes]:
    """沿用已核对的资源编号、按键表和原始编码，保留两种 JSON 各自的末尾换行约定。"""
    shop, _ = language(client)
    chinese, _ = numbered_zh(client)
    return {
        'native/ui-numbered.str': native_strings(ROOT / 'raw-exe/DNF.exe'),
        'native/ui-numbered-zh.str': chinese,
        'native/keyboard.json': (json.dumps(key_names(), ensure_ascii=False, indent=2) + '\n').encode(),
        'native/cash-shop-zh.json': json.dumps(shop, ensure_ascii=False, indent=2).encode(),
    }


def recipe(native: dict[str, bytes]) -> dict[str, str]:
    """只接受指定目录的一层文件，拒绝重名、越界路径和个人配置。"""
    entries = {}
    with RECIPE.open(encoding='utf-8', newline='') as stream:
        rows = csv.reader(stream, delimiter='\t')
        if next(rows, None) != ['path', 'sha256']:
            raise ValueError(f'重建清单表头错误 {RECIPE}')
        for name, digest in rows:
            folder, _, filename = name.partition('/')
            if name not in native and name != 'audio.xml' and not (
                folder in DIRECT and filename.endswith(DIRECT[folder])
                and not any(c in filename for c in '/\\:')
            ):
                raise ValueError(f'不允许重建的路径 {name}')
            if name in entries or not re.fullmatch('[0-9a-f]{64}', digest):
                raise ValueError(f'路径重复或 SHA-256 格式错误 {name}')
            entries[name] = digest
    if missing := native.keys() - entries.keys():
        raise ValueError(f'重建清单缺少原生资源 {sorted(missing)}')
    return entries


def rebuild(client: Path, output: Path) -> int:
    """按清单逐件核对并独占写入，保留文件名中的空格和文本原始字节。"""
    client = client.resolve(strict=True)
    output = output.resolve()
    if output.is_relative_to(client) or client.is_relative_to(output):
        raise ValueError('输出目录与 Citris-60 目录不能重叠')
    native = native_files(client)
    entries = recipe(native)
    for name, expected in entries.items():
        dest = output / name
        if not dest.resolve().is_relative_to(output):
            raise ValueError(f'输出路径超出目标目录 {name}')
        if name in native:
            data = native[name]
        else:
            source = client / name
            if not source.resolve().is_relative_to(client):
                raise ValueError(f'素材路径超出 Citris-60 目录 {name}')
            data = source.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f'重建资源 SHA-256 不符 {name}')
        write_exact(dest, data)
    return len(entries)
