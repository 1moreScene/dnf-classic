"""并行开发期间只在隔离目录从碰撞复核副本重建第六阶段归档。"""
import runpy
import shutil
import sys
from unittest.mock import patch

import phase6_contact as contact
import phase6_followup as pair
import run

BASE = pair.P / 'controlled/b6f'
original = pair.sources


def sources(tag):
    """移除临时测试入口后，必须完全符合第六阶段验收清单。"""
    if tag == 'before':
        return original(tag)
    assert tag == 'after'
    record = run.compare.read(pair.P / 'b6f/check.json')['sources']
    assert run.manifest(BASE, pair.CODE) == record
    return BASE, record


def recover():
    """保留来源原件，只去掉精确匹配的追加文本。"""
    root = pair.P / 'live/contact-2/after/source'
    BASE.mkdir()
    shutil.copytree(root / 'crates', BASE / 'crates')
    for f in ('Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml'):
        shutil.copy2(root / f, BASE / f)
    path = BASE / contact.ENTRY
    suffix = contact.register(['contact'])[contact.ENTRY].encode()
    assert path.read_bytes().endswith(suffix)
    path.write_bytes(path.read_bytes()[:-len(suffix)])
    print(BASE, len(sources('after')[1]))


if __name__ == '__main__':
    if len(sys.argv) == 1:
        recover()
    else:
        name = sys.argv.pop(1)
        assert name in ('phase6_h_damage','phase6_contact') and '--check' in sys.argv
        with patch.object(pair, 'sources', sources):
            runpy.run_module(name, run_name='__main__')
