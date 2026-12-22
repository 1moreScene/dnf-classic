"""只从 Citris-60 的 sprite_interface.NPK 重封契约横幅，保留 IMG 内全部原始帧。"""
import argparse
import json

from audio_resources import ROOT, load_sources, npk


def build(client, output, check=False):
    """校验原包目录，按 IMG 路径选择并复核重封前后正文。"""
    source = 'ImagePacks2/sprite_interface.NPK'
    target = 'ImagePacks2/premium_sprite_interface.npk'
    image = 'sprite/interface/premiumservice.img'
    key = npk.filename_key(ROOT / 'raw-exe/DNF.exe')
    raw = npk.read_bytes(client / source)
    packed, _ = npk.rebuild(raw, key, include={image})
    entries, _ = npk.parse(packed, key)
    if len(entries) != 1 or entries[0]['sha256'] != '055825b9ef804228a7bc5ea754786a4e6ef1d22b02a8681b3bcb6ad51a8b68d0':
        raise ValueError('契约横幅 IMG 与 Citris-60 来源不符')
    package = dict(source=source, source_sha256=npk.digest(raw), output=target,
                   sha256=npk.digest(packed), image=image, image_sha256=entries[0]['sha256'])
    manifest = dict(schema_version=1, packages=[package], files=[])
    for name, data in [(target, packed), ('premium-resources.json', (json.dumps(manifest, indent=2)+'\n').encode())]:
        dest = output / name
        if not check and not dest.exists():
            npk.write_new(dest, data)
        if dest.read_bytes() != data:
            raise ValueError(f'契约资源不匹配 {name}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    build(load_sources()['client'], ROOT / 'dnf-client', parser.parse_args().check)
