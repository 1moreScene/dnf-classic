"""固定 H 组实录的两版属性试验。只向临时源码副本附加独立 Rust 测试。"""
from unittest.mock import patch

import phase6_contact as contact
import phase6_followup as paired
import run

SUITE = contact.SUITE
TEST = SUITE + 'controlled/equipment_test.rs'
NAMES = ('contact', 'controlled/equipment')


def registration(names):
    """复用首轮 13h、15h 与原角色夹具，另登记本次逐项比对。"""
    assert names == list(NAMES)
    return {contact.ENTRY: '''
#[cfg(test)]
mod phase6_h_damage {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/skill_architecture/phase6/contact_test.rs"));
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/skill_architecture/phase6/controlled/equipment_test.rs"));
}
'''}


def inputs(names):
    """原碰撞复核输入和本次脚本分别登记。"""
    assert names == list(NAMES)
    fixed = contact.inputs(['contact'])
    fixed.update(run.manifest(run.ROOT, [TEST, 'tests/skill_architecture/phase6_h_damage.py']))
    return fixed


if __name__ == '__main__':
    with (patch.object(paired, 'TESTS', NAMES), patch.object(paired, 'SUITE', SUITE),
          patch.object(paired, 'register', registration), patch.object(paired, 'inputs', inputs)):
        paired.main()
