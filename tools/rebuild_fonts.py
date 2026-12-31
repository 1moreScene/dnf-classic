"""只安装本机与配置 SHA-256 完全一致的额外字体，不替换原版字形。"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import sys
from typing import Iterator

from configure_ui_font import write_exact


def system_directories() -> Iterator[tuple[Path, bool]]:
    """优先本机用户字体和下载目录顶层，系统路径只遍历各平台专用字体目录。"""
    home = Path.home()
    if sys.platform == 'darwin':
        yield home / 'Library/Fonts', True
    elif os.name == 'nt':
        if local := os.environ.get('LOCALAPPDATA'):
            yield Path(local) / 'Microsoft/Windows/Fonts', True
    else:
        yield home / '.fonts', True
        yield Path(os.environ.get('XDG_DATA_HOME') or home / '.local/share') / 'fonts', True
    yield home / 'Downloads', False
    if sys.platform == 'darwin':
        yield Path('/Library/Fonts'), True
        yield Path('/System/Library/Fonts'), True
    elif os.name == 'nt':
        if windows := os.environ.get('WINDIR'):
            yield Path(windows) / 'Fonts', True
    else:
        yield Path('/usr/local/share/fonts'), True
        yield Path('/usr/share/fonts'), True


def candidates(output: Path, directories: list[Path], auto: bool) -> Iterator[Path]:
    """指定目录允许改名文件，自动查找只检查字体后缀，跳过构建目录和符号链接子树。"""
    roots = [(p, True, True) for p in directories]
    if auto:
        roots.extend((p, recursive, False) for p, recursive in system_directories())
    seen = set()
    for root, recursive, explicit in roots:
        for folder, children, files in os.walk(root.expanduser()):
            here = Path(folder).resolve()
            if here.is_relative_to(output):
                children.clear()
                continue
            children[:] = sorted(c for c in children if recursive and not c.startswith('.'))
            for name in sorted(files):
                if not explicit and Path(name).suffix.lower() not in {'.ttf', '.ttc', '.otf', '.otc'}:
                    continue
                try:
                    path = (here / name).resolve(strict=True)
                    if path not in seen and not path.is_relative_to(output) and path.is_file():
                        seen.add(path)
                        yield path
                except (OSError, RuntimeError):
                    continue


def install(output: Path, directories: list[Path], *, auto=True) -> dict[str, Path]:
    """按两份配置的内容哈希定位来源，缺失时保留配置并由上层统一汇报。"""
    output = output.resolve()
    profile = output / 'ui-font.json'
    ui = json.loads(profile.read_bytes())
    dialog = json.loads((output / 'npc-dialog-font.json').read_bytes())
    faces = [face for face in ui['faces'] if face.get('source_kind') == 'additional-local-font']
    wanted = {}
    for font in [*faces, dialog]:
        name, digest = font['path'], font['sha256'].lower()
        if not re.fullmatch(r'Fonts/[^/\\:]+\.(?:tt[cf]|ot[cf])', name, re.I) or not (
            (output / name).resolve().is_relative_to(output)
        ):
            raise ValueError(f'字体目标路径不合法 {name}')
        if not re.fullmatch('[a-f0-9]{64}', digest):
            raise ValueError(f'字体 SHA-256 格式错误 {name}')
        wanted.setdefault(digest, set()).add(name)

    found = {}
    for path in candidates(output, directories, auto):
        try:
            with path.open('rb') as stream:
                digest = hashlib.file_digest(stream, 'sha256').hexdigest()
                if digest not in wanted:
                    continue
                stream.seek(0)
                data = stream.read()
        except OSError:
            continue
        if hashlib.sha256(data).hexdigest() != digest:
            continue
        for name in wanted.pop(digest):
            write_exact(output / name, data)
            found[name] = path
        if not wanted:
            break

    if any(face['path'] in found for face in faces):
        for face in faces:
            if face['path'] in found:
                face.pop('source_path', None)
                face['source_path'] = found[face['path']].as_posix()
        profile.write_bytes((json.dumps(ui, ensure_ascii=False, indent=2) + '\n').encode())
    return found
