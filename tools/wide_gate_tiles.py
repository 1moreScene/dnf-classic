"""为宽屏改动过的通道保留 Citris-60 原通行表，供房外入射的怪物投射物使用。"""
import argparse
import hashlib
import json
import struct

from town_area_resources import Archive, ROOT, load_sources
from reference_pvf import CITRIS_SHA256, WIDE_SHA256


def cells(data):
    """只读通道 TIL 的通行格。不得从补丁推测原版内容或补全残行。"""
    values = list(map(int, data.split(b'[pass type]', 1)[1].split(b'[', 1)[0].split()))
    return [values[i:i + 14] for i in range(0, len(values), 14)]


def key(rows):
    """使用 Rust 实际读取的十四列有符号整数，以小端序计算通行表摘要。"""
    return hashlib.sha256(b''.join(struct.pack(f'<{len(row)}i', *row) for row in rows)).hexdigest()


def build():
    """对照两份归档和已审核的修改范围，禁止将原档或其它未改表识别成宽屏补丁。"""
    original = Archive.open(load_sources()['client'] / 'Script.pvf')
    wide = Archive.open(ROOT / 'dnf-client/Script.pvf')
    if (hashlib.sha256(original.data).hexdigest(), hashlib.sha256(wide.data).hexdigest()) != (
            CITRIS_SHA256, WIDE_SHA256):
        raise ValueError('请使用 Citris-60 原版和项目宽屏归档')
    edits = json.loads((ROOT / 'tools/wide_audit/scene_changes.json').read_bytes())
    selected = {p for p in edits if p.startswith('passiveobject/mapobject/pathgate/') and p.endswith('.til')}
    records, unchanged = {}, set()
    for p in sorted(original.by_path):
        if not p.startswith('passiveobject/mapobject/pathgate/') or not p.endswith('.til'):
            continue
        old, new = original.read(p), wide.read(p)
        if (old != new) != (p in selected):
            raise ValueError(f'宽屏改动范围不符 {p}')
        unchanged.add(key(cells(old)))
        if p in selected:
            if any(len(row) != 14 for raw in (old, new) for row in cells(raw)):
                raise ValueError(f'修改的通道 TIL 不足一整行 {p}')
            identifier = key(cells(new))
            if identifier in records:
                raise ValueError(f'宽屏通行表不能唯一识别 {p}')
            records[identifier] = dict(path=p, original=cells(old))
    if unchanged.intersection(records) or len(records) != len(selected):
        raise ValueError('通道通行表有歧义或缺项')
    return records


def main():
    """默认逐字节验证，指定 --write 才更新嵌入文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    output = ROOT / 'dnf-client/native/wide-gate-tiles.json'
    records = build()
    body = (json.dumps(records, separators=(', ', ': ')).replace('}, "', '},\n "') + '\n').encode()
    if args.write:
        output.write_bytes(body)
    elif body != output.read_bytes():
        raise ValueError('通道表与原档不符')
    print(f'{len(records)} 个通道 TIL，{len(body)} 字节，SHA-256 {hashlib.sha256(body).hexdigest()}')


if __name__ == '__main__':
    main()
