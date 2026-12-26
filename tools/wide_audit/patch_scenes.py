"""将审查过的 MAP、TIL、ANI 和 DGN 坐标修订写入本地 Citris-60 的副本。"""
import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/'tests'))
from reference_pvf import Archive

ORIGINAL = '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'


def verify_scope(archive, revised, paths):
    """核对目录顺序、编号及每个未修改条目的原始存储字节，防止改到怪物或其他脚本。"""
    changed = set()
    if len(archive.entries) != len(revised.entries):
        raise ValueError('归档条目数变化')
    for old, new in zip(archive.entries, revised.entries):
        if (old['number'], old['path']) != (new['number'], new['path']):
            raise ValueError(old['path'])
        start = archive.body + old['offset']
        end = revised.body + new['offset']
        size = (old['length'] + 3) & ~3
        if (old['length'] != new['length'] or old['crc32'] != new['crc32']
                or archive.data[start:start+size] != revised.data[end:end+size]):
            changed.add(old['path'].lower().replace('\\', '/'))
    if changed != set(paths):
        raise ValueError(changed ^ set(paths))


def apply(source, output):
    """按原行号从后向前核对并替换，不解码或重写脚本中的本地化字符串。"""
    assert source.resolve() != output.resolve() and not output.exists()
    archive = Archive.open(source)
    if hashlib.sha256(archive.data).hexdigest() != ORIGINAL:
        raise ValueError('需要未修订的 Citris-60 Script.pvf')
    patch = json.loads(Path(__file__).with_name('scene_changes.json').read_bytes())
    town = json.loads(Path(__file__).with_name('town_changes.json').read_bytes())
    if patch.keys() & town.keys():
        raise ValueError('城镇与副本修改了同一脚本')
    patch.update(town)
    with tempfile.TemporaryDirectory() as folder:
        stage = Path(folder)
        (stage/'files.txt').write_text('\n'.join(patch), encoding='utf8')
        for i, (path, edits) in enumerate(patch.items()):
            assert path.endswith(('.map', '.dgn', '.til', '.ani'))
            lines = archive.read(path).split(b'\r\n')
            for pos, before, after in reversed(edits):
                stop = pos + len(before)
                if lines[pos:stop] != [s.encode('latin1') for s in before]:
                    raise ValueError((path, pos))
                lines[pos:stop] = [s.encode('latin1') for s in after]
            (stage/str(i)).write_bytes(b'\r\n'.join(lines))
        subprocess.run(['cargo','run','--locked','--offline','-p','dnf-pvf','--example',
                        'replace_scripts','--',source.resolve(),stage,output.resolve()],cwd=ROOT,check=True)
        revised = Archive.open(output)
        verify_scope(archive, revised, patch)
        for i, path in enumerate(patch):
            assert revised.read(path) == (stage/str(i)).read_bytes(), path
        print(len(patch), hashlib.sha256(revised.data).hexdigest())


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('source',type=Path)
    cli.add_argument('output',type=Path)
    args = cli.parse_args()
    apply(args.source,args.output)
