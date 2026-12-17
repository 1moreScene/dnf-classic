"""两个独立客户端、真实频道和 NUDP 回环，客端只通过网络接收 APC 状态。"""
import os
import unittest

import test_active_status_party as party
from test_active_status_party import build_test_program, return_to_selection


class ApcParty(unittest.TestCase):
    """沿用状态测试的临时证书、端口、数据库和入场事件。"""

    setUp = party.ActiveStatusParty.setUp
    start = party.ActiveStatusParty.start
    stop = party.ActiveStatusParty.stop
    tearDown = party.ActiveStatusParty.tearDown
    peer = party.ActiveStatusParty.peer
    player = party.ActiveStatusParty.player
    room = party.ActiveStatusParty.room
    run_room = party.ActiveStatusParty.run_room
    run_actor = party.ActiveStatusParty.run_actor

    @classmethod
    def setUpClass(cls):
        """预建客户端，允许复用本轮 Cargo 输出的测试程序。"""
        cls.program = os.environ.get("DNF_APC_TEST_PROGRAM") or build_test_program()

    def test_apc_status(self):
        """双方按 1301 的地图行装载，队长施加和解除，队员通过自身状态逐步应答。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        mount = dict(type="fixture_apc", index=1301)
        tick = dict(type="tick", milliseconds=16)
        host += [mount, wait(member_status="[haste]"), dict(status(1), apc=True, level=50),
                 tick, sync, shot("active"), wait(member_status="[bless]"),
                 dict(status(1, True), apc=True), tick, shot("clear"),
                 dict(status(7), apc=True, level=50), tick, wait(member_status="[confuse]"),
                 # 原档 50 级石化换算后的时长为 13824 毫秒。到期后另发祝福作为收包屏障。
                 dict(type="tick", milliseconds=13824), tick, shot("stone"),
                 status(13), wait(member_status="[slow]"), *return_to_selection()]
        guest += [mount, shot("before"), status(12), wait(apc_status="[freeze]"),
                  shot("active"), status(13), wait(apc_status="[freeze]", present=False),
                  shot("clear"), wait(apc_status="[stone]"), status(15),
                  wait(member_status_object=48011, member_status="[bless]"),
                  shot("stone"), dict(type="tick", milliseconds=13824), status(0),
                  wait(party_size=1), tick, shot("handover")]
        a, b = self.run_room(self.program, accounts, host, guest)

        def actor(log, key):
            """从同一检查点读取唯一的地图角色。"""
            rows = log[key]["dungeon"]["apcs"]
            self.assertEqual(len(rows), 1)
            return rows[0]

        self.assertNotIn("[freeze]", actor(b, "before")["statuses"])
        left, right = actor(a, "active"), actor(b, "active")
        self.assertTrue(left["controlling"])
        self.assertFalse(right["controlling"])
        self.assertEqual(left["identity"], [0x111, 10000])
        self.assertIsNotNone(left["master"])
        for key in ("identity", "index", "master"):
            self.assertEqual(left[key], right[key])
        for log in (a, b):
            self.assertNotIn("[freeze]", actor(log, "clear")["statuses"])
        local, remote = (r["statuses"]["[freeze]"][0] for r in (left, right))
        self.assertEqual(remote["source"]["identity"], left["identity"])
        for field in ("level", "duration", "parameters", "source"):
            self.assertEqual(local[field], remote[field], field)
        self.assertEqual(actor(a, "stone")["hp"], actor(b, "stone")["hp"])
        self.assertLess(actor(a, "stone")["hp"], left["hp"])
        successor = actor(b, "handover")
        self.assertTrue(successor["controlling"])
        self.assertNotEqual(successor["master"], left["master"])
        self.assertEqual(successor["identity"], left["identity"])
        self.assertNotIn("[stone]", successor["statuses"])
        self.assertEqual(successor["hp"], actor(a, "stone")["hp"])


if __name__ == "__main__":
    unittest.main()
