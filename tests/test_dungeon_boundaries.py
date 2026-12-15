"""用隔离频道检查选角、房间与通关之间的状态边界。"""
import unittest

import test_characters as characters


class DungeonBoundaries(unittest.TestCase):
    """只使用本次创建的角色和临时数据库。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer

    def test_before_town_registration(self):
        """选角后尚未发送首次位置时，副本请求不能破坏本连接或其他人的名册。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('尚未入场')[0], b'\1')
        p.send(4, b'\0')
        self.assertEqual(p.receive()[:2], (1, 4))
        p.read_player_sync()
        for opcode, size in [(48, 38), (46, 16), (43, 4), (42, 29), (127, 8), (49, 28), (74, 2)]:
            p.send(opcode, bytes(size))
            self.assertEqual(p.receive(), (1, opcode, b'\0\x13'))
        self.assertEqual(self.peer().roster()[0]['name'], '尚未入场')
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
