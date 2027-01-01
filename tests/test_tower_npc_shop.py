"""用隔离 MySQL 和测试频道复核两塔 NPC 的出售、加载限制及真实货架。"""
from contextlib import closing
import struct
import unittest

import mysql_database
import test_tower_discard as discard
from reference_dungeon_exe import loading_data


class TowerShop(unittest.TestCase):
    """沿用原塔内库存和选图夹具，以独立账号和随机端口执行交易。"""

    base = discard.TowerDiscard
    setUp, tearDown = base.setUp, base.tearDown
    start, stop = base.start, base.stop
    player, login = base.player, base.login
    invite, update = base.invite, base.update
    command, notice, read = base.command, base.notice, base.read
    gate, enter, select_tower = base.gate, base.enter, base.select_tower
    inventory = base.inventory

    def peer(self, login=True):
        """并行构建时给每个连接留出载入资源的时间。"""
        p = self.base.peer(self, login)
        p.sock.settimeout(120)
        return p

    def with_goods(self, name):
        """首次选角前准备西海岸入口、两张票和七件可出售的材料。"""
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60 WHERE name=?', (name,))
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters WHERE name=?',
                       (name,))
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters WHERE name=?',
                           [(73, 3175, 7, name), (105, 4183, 2, name)])
        return self.login(account)

    def exercise(self, dungeon, names):
        """加载前拒绝，加载后按 24 号回复核对数量与余额，不能买到其他店的货物。"""
        users = [self.with_goods(name) for name in names]
        seller, name = users[-1], names[-1]
        self.enter(users, dungeon)
        for player in users:
            self.assertEqual(struct.unpack_from('<H', self.notice(player, 155, (37, 14)))[0], 1)
        sale = struct.pack('<BHHI', 0, 73, 3, 76)
        self.command(seller, 24, sale, bytes([0, 17]))
        for player, actor in zip(users, names, strict=True):
            rows, loading = self.inventory(actor)
            self.assertIn((73, 3175, 7), rows)
            player.send(40, loading)
        for player in users:
            self.notice(player, 30, (37, 14))
        self.command(users[0], 169, b'\1')
        for shop in (2, 1000, 1001):
            self.command(seller, 21, struct.pack('<III', 1016, 1, shop), bytes([0, 17]))
        before = loading_data(self.root, name)[0][0]
        seller.send(24, sale)
        self.assertEqual(self.read(seller, 24, 1), struct.pack('<BIBHH', 1, before + 6, 0, 73, 3))
        self.read(seller, 14)
        self.assertEqual(loading_data(self.root, name)[0][0], before + 6)
        self.assertIn((73, 3175, 4), self.inventory(name)[0])
        if len(users) > 1:
            self.assertIn((73, 3175, 7), self.inventory(names[0])[0])

    def test_death_solo(self):
        """死亡之塔由单人完成加载并出售。"""
        self.exercise(11000, ['塔店甲'])

    def test_illusion_party(self):
        """迷妄之塔由队员出售，队长的材料数量保持不变。"""
        self.exercise(11001, ['塔店乙', '塔店丙'])


if __name__ == '__main__':
    unittest.main()
