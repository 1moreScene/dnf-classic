"""对前两轮命中的全部原始报文交叉复核，保留第二次抽取不同的场次。"""
from unittest.mock import patch
import phase6_h_damage as damage
import phase6_h_frozen as frozen
import phase6_followup as pair
import run

NAMES = (*damage.NAMES,'controlled/wire')
TEST = damage.SUITE + 'controlled/wire_test.rs'


def registration(names):
    """复用实录解码器和 EQU 安装夹具。"""
    assert names == list(NAMES)
    entry, = damage.registration(list(damage.NAMES)).items()
    path, text = entry
    assert text.endswith('}\n')
    return {path:text[:-2] + f'    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../{TEST}"));\n}}\n'}


def inputs(names):
    """确保两条时钟分支的八场报文都来自封存采集。"""
    assert names == list(NAMES)
    paths = [TEST,'tests/skill_architecture/phase6_h_wire.py','tests/skill_architecture/phase6_h_frozen.py']
    for folder, prefix in [('net-2',''),('net-3','all-')]:
        for seed in ('before','after'):
            for version in ('before','after'):
                d = pair.P/'controlled'/folder/f'{prefix}{seed}-before-{version}'
                assert run.digest(d/'session.json') == run.compare.read(d/'hashes.json')['session.json']
                paths.extend(str((d/name).relative_to(run.ROOT)) for name in ('session.json','hashes.json'))
    return {**damage.inputs(list(damage.NAMES)), **run.manifest(run.ROOT,paths)}


if __name__ == '__main__':
    with (patch.object(pair,'sources',frozen.sources),patch.object(pair,'TESTS',NAMES),
          patch.object(pair,'SUITE',damage.SUITE),patch.object(pair,'register',registration),
          patch.object(pair,'inputs',inputs)):
        pair.main()
