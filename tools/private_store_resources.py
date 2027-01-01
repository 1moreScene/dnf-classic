"""个人商店窗口、摊位及驴子从本机 Citris-60 增量重封。"""
import sys
from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive


def main():
    """49DFCF 的 Store.img 沿用分解商店已装入的同一原图，不重复打包。"""
    client = load_sources()['client']
    pvf = Archive.open(client / 'Script.pvf')
    scripts = []
    for ani in ['store', 'donkey_stay', 'donkey_eat', 'donkey_bite', 'donkey_walk', 'donkey_run']:
        path = 'character/common/privatestore/donkey/' + ani + '.ani'
        raw = pvf.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
    build(client, ROOT / 'dnf-client', {
        'sprite/interface/privatestorewindow2.img',
        'sprite/character/common/privatestore/donkey/donkey_stay.img',
        'sprite/character/common/privatestore/donkey/donkey_eat.img',
        'sprite/character/common/privatestore/donkey/donkey_bite.img',
        # Donkey_Run.ani 与 Walk.ani 共享同一图集。
        'sprite/character/common/privatestore/donkey/donkey_walk.img',
    }, 'private-store-resources.json', scripts, prefix='private_store')


if __name__ == '__main__':
    main()
