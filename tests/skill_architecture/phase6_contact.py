"""只在隔离副本接入洛兰光电鳗碰撞复核。两版共用改前、改后六组实录。"""
from unittest.mock import patch
import phase6_followup as paired
import run

SUITE = 'tests/skill_architecture/phase6/'
TEST = SUITE + 'contact_test.rs'
ENTRY = 'crates/game/src/dungeon/battle/peer/tests/mage_dark.rs'


def register(names):
    """接入同一地图测试夹具的父模块，不改正式模块及原测试。"""
    assert names == ['contact']
    return {ENTRY: '\n#[cfg(test)]\nmod phase6_contact {\n    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/skill_architecture/phase6/contact_test.rs"));\n}\n'}


def inputs(names):
    """将采样输入、真实报文及独立测试也纳入原双版驱动的验证范围。"""
    assert names == ['contact']
    fixed = previous_inputs([])
    paths = [TEST, 'tests/skill_architecture/phase6_contact.py']
    for case in 'adh':
        for tag in ('before', 'after'):
            key = f'artifacts/skill-architecture/phase6/live/{case}-{tag}/'
            paths.extend(key + suffix for suffix in ('session.json', 'hashes.json', 'stamp.json'))
            assert run.digest(run.ROOT / key / 'session.json') == run.compare.read(run.ROOT / key / 'hashes.json')['session.json']
    fixed.update(run.manifest(run.ROOT, paths))
    assert all(name in fixed for name in paths)
    return fixed


previous_inputs = paired.inputs
if __name__ == '__main__':
    with (patch.object(paired, 'TESTS', ('contact',)), patch.object(paired, 'SUITE', SUITE),
          patch.object(paired, 'register', register), patch.object(paired, 'inputs', inputs)):
        paired.main()
