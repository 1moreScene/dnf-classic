"""用本机原始 6223F0 合并两侧出口，D7571C 的 +B8 和原 4905E0 判定鬼印珠通行。"""
import re
import struct
import subprocess
import unittest

from test_object_pass_list import Machine
from test_character_world import case
from test_pvf import Archive, ROOT, decode


def tile(a, path):
    """从原图块取十四列通行数字，保留每行和每列次序。"""
    body = decode(a.read(path))[1].split('[pass type]')[1]
    values = list(map(int, re.findall(r'\d+', body)))
    assert len(values) % 14 == 0
    return [values[i:i+14] for i in range(0, len(values), 14)]


class BeadRoomTests(unittest.TestCase):
    """把原虚表的边界开关与项目对越过整个房间的攻击 PTL 的处理分开验证。"""

    def test_lorien_doors(self):
        """两侧门区会阻挡 1×1 浮空投射物，越过整片 TIL 则依赖 +539。"""
        a = Archive.open(ROOT / 'dnf-client/Script.pvf')
        m = Machine()
        m.prepare()
        m.write_i(m.owner, 0xd7571c)
        self.assertEqual(m.read_i(0xd7571c + 0xb8), 0x4f81e0)
        sample = case([100, 210, 68], 1, 1, 0, tiles=[tile(a, 'map/lorien/tile/forestover.til')] * 5)
        sample['floating_height'] = 1
        m.install(sample)
        for i, (name, x, ox) in enumerate((('left', 16, 0), ('right', 1104, 13))):
            gate = tile(a, 'passiveobject/mapobject/pathgate/act1/tile/' + name + 'door.til')
            m.tiles(m.declaration + 0x80, [gate])
            m.write_i(m.member + 0x890, m.read_i(m.declaration + 0x84))
            m.write_i(m.member + 0x894, ox)
            m.write_i(m.member + 0x898, 19)
            m.write_i(m.member, m.actor_table)
            m.cpu.mem_write(m.member + 0x300, struct.pack('<iii', x, 216, 0))
            m.invoke(0x6223f0, m.member, m.map, i, count=500000)
        for bounded in [False, True]:
            m.write_i(m.owner + 0x539, int(bounded))
            for x in [-150, -20, -1, 0, 95, 96, 97, 1022, 1023, 1024, 1119, 1120, 1140]:
                expected = x in (96, 97, 1022) or (not bounded and x in (-150, -20, 1120, 1140))
                self.assertEqual(m.invoke(0x4f81e0, m.owner, x & 0xffffffff, 210, m.stack + 0x100),
                                 expected, (x, bounded))

    def test_runtime(self):
        """实际技能快捷键、粒子、房间碰撞、控制端注销和镜像收尾。"""
        subprocess.run(['cargo', 'test', '--locked', '-p', 'dnf-game', '--lib',
                        '--quiet', '--', 'bead_room_bounds', 'bead_move_collision'], cwd=ROOT, check=True)
