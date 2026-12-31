"""按实际挂载点选择探针位置。封存记录中的文件名始终对应原源码。"""
from dataclasses import dataclass
import re


@dataclass(frozen=True)
class Module:
    """旧路径优先。只有测试已迁移时才访问当前挂载文件。"""
    original: str
    moved: str = ''

    def select(self, tree):
        """优先在原模块中查找，保留同名业务文件时以测试模块声明判定。"""
        for name in (self.original, self.moved):
            path = tree / 'crates/game/src' / name
            if not name or not path.is_file():
                continue
            if self == PEER and not _ANCHOR.search(path.read_text()):
                continue
            return path
        raise FileNotFoundError(f'{tree} 缺少探针挂载点 {self}')

    def append(self, tree, item):
        """将同级子模块写在原测试挂载点，禁止重复登记或误写同名业务文件。"""
        path = self.select(tree)
        data = path.read_text()
        assert item not in data, path
        if self == PEER:
            marker, = _ANCHOR.finditer(data)
            data = data[:marker.end()] + item + data[marker.end():]
        else:
            data += item
        path.write_text(data)


# 原 peer.rs 内嵌的 tests 已迁到 peer/peer_test.rs，两个文件仍同时存在。
_ANCHOR = re.compile(r'^[ \t]*mod[ \t]+skills_test[ \t]*;[ \t]*$', re.M)
PEER = Module('dungeon/battle/peer.rs', 'dungeon/battle/peer/peer_test.rs')
PLAYER = Module('jobs/player.rs')
AIR = Module('dungeon/battle/peer/tests/mechanic_air.rs', 'dungeon/battle/peer/tests/mechanic_air_test.rs')
G_SERIES = Module('jobs/gunner/mechanic/gseries/tests.rs', 'jobs/gunner/mechanic/gseries/gseries_test.rs')
ROBOT = Module('jobs/at_gunner/at_mechanic/tests.rs', 'jobs/at_gunner/mechanic/g0/g0_test.rs')
DANCE = Module('jobs/gunner/at_ranger_dance/tests.rs', 'jobs/gunner/ranger/dance/dance_test.rs')
STORM = Module('jobs/mage/storm/tests.rs', 'jobs/mage/elementalist/storm/storm_test.rs')
BAEKHO = Module('passive_object/exorcist_field/tests.rs', 'passive_object/exorcist_field/exorcist_field_test.rs')
BUFF = Module('jobs/mage/buffs/tests.rs', 'jobs/mage/common/buffs/buffs_test.rs')
DEVICES = Module('jobs/mage/witch/devices/tests.rs', 'jobs/mage/witch/devices/devices_test.rs')
KALLA = Module('jobs/swordman/techniques/ghost/kalla_air_tests.rs', 'jobs/swordman/soul_bender/skills/kalla_air_test.rs')
FUSION = Module('dungeon/battle/peer/tests/witch_fusion.rs', 'dungeon/battle/peer/tests/witch_fusion_test.rs')
APC = Module('dungeon/battle/peer/tests/noirpera_apc_objects.rs', 'dungeon/battle/peer/tests/noirpera_apc_objects_test.rs')
