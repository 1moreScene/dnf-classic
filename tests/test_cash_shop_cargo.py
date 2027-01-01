"""用隔离频道和宽屏离屏回放核对商城金库工具、金库窗口入口与实际扣款。"""
from contextlib import closing
import struct
import unittest

import mysql_database
import test_cash_shop
import test_npc
from test_storage import open_storage, snapshot
import test_town_presence


# 按原版 NewCashShop.etc 和金库档位表依次列出货号、物品、点券、目标格数。
KITS = ((100063, 50, 200, 24), (100064, 57, 400, 40), (100065, 58, 800, 56),
        (100066, 59, 1600, 72), (100067, 60, 3200, 88), (100068, 61, 5000, 104),
        (100069, 62, 5000, 120))


def click(control):
    """由回放器点击当前可用控件。"""
    return dict(type='click', control=control)


def controls(frame):
    """按本次绘制的控件名读取文字和禁用状态。"""
    return dict(zip(frame['control_names'], frame['ui']['states']))


class CashShopCargo(unittest.TestCase):
    """仅复用建角、登录和交易夹具，避免重新发现商城的其他用例。"""
    for method in ('setUp', 'tearDown', 'start', 'stop', 'peer', 'seed', 'ui', 'prepare', 'buy'):
        locals()[method] = getattr(test_cash_shop.CashShop, method)

    def check_saved(self, capacity, balance):
        """分别读回选中角色的容量和账号点券，防止只更新了客户端。"""
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT cargo_capacity FROM character_progress '
                                        'WHERE character_id=1').fetchone(), (capacity,))
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (balance,))

    def test_item_page(self):
        """不重新进商城，七次单买后逐档刷新，满级不再列出金库工具。"""
        self.prepare().close()
        events = test_npc.ENTER + test_npc.click(370, 206) + [click('npc:cash')] + test_npc.click(96, 111)
        for tier in range(len(KITS)):
            events += [test_npc.pointer(225, 185), snapshot(f'offer{tier}')]
            if tier == 0:
                events += [click('cash:add:1'), click('cash:add:1'), snapshot('basket')]
            events += [click('cash:buy:1'), snapshot(f'bill{tier}'), click('cash:confirm'),
                       dict(type='wait_server'), snapshot(f'paid{tier}'), click('dialog-ok')]
        events.append(snapshot('full'))
        frames = self.ui(events, 'cargo-shop')[0]['checkpoints']
        basket = controls(frames['basket'])
        self.assertIn('cash:remove:0', basket)
        self.assertNotIn('cash:remove:1', basket)
        balance = 50000
        for tier, (goods, item, price, capacity) in enumerate(KITS):
            with self.subTest(goods=goods):
                offer = frames[f'offer{tier}']
                page = controls(offer)
                self.assertEqual([k for k, v in page.items() if k.startswith('cash:name:')
                                  and v['text'] == '金库升级工具'], ['cash:name:1'])
                self.assertEqual(offer['ui']['item_info']['id'], item)
                self.assertEqual(page['cash:cost:1']['text'], f'{price}点券')
                self.assertTrue(page['cash:give:1']['disabled'])
                bill = controls(frames[f'bill{tier}'])
                self.assertEqual(bill['cash:value:23072']['text'], f'{price} 点券')
                balance -= price
                self.assertEqual(bill['cash:value:23073']['text'], f'{balance} 点券')
                paid = frames[f'paid{tier}']
                self.assertEqual(paid['game_ui']['data']['inventory']['cargo_capacity'], capacity)
                self.assertEqual(controls(paid)['cash:cera']['text'], f'{balance}点券')
                self.assertNotIn('cash:remove:0', paid['control_names'])
        full = controls(frames['full'])
        self.assertIn('cash:name:1', full)
        self.assertNotIn('金库升级工具', [v['text'] for k, v in full.items() if k.startswith('cash:name:')])
        self.check_saved(120, balance)
        reopened = self.ui(open_storage(), 'cargo-full')[0]['checkpoints']['open']
        self.assertTrue(controls(reopened)['storage:upgrade']['disabled'])

    def test_storage_upgrade(self):
        """从已有 56 格的金库直达对应确认窗，确认前不得扣券或扩容。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET cargo_capacity=56 WHERE character_id=1')
        events = open_storage() + [click('storage:upgrade'), snapshot('bill'), click('cash:confirm'),
                                   dict(type='wait_server'), snapshot('paid'), click('dialog-ok'),
                                   dict(type='key', key='Escape'), snapshot('exit')]
        frames = self.ui(events, 'cargo-entry')[0]['checkpoints']
        bill = controls(frames['bill'])
        self.assertEqual(bill['cash:product:0']['text'], '金库升级工具')
        self.assertEqual(bill['cash:value:23071']['text'], '50000 点券')
        self.assertEqual(bill['cash:value:23072']['text'], '1600 点券')
        self.assertEqual(frames['bill']['game_ui']['data']['inventory']['cargo_capacity'], 56)
        self.assertEqual(frames['paid']['game_ui']['data']['inventory']['cargo_capacity'], 72)
        self.assertNotIn('cash:cera', frames['exit']['control_names'])
        self.assertNotIn('storage:upgrade', frames['exit']['control_names'])
        self.assertNotIn('inventory:slot:0', frames['exit']['control_names'])
        self.check_saved(72, 48400)

    def test_basket_refresh(self):
        """首行扩容后余额不足以买复活币，只保留失败的复活币行，目录改列下一档。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE account_currency SET cera=1400')
        events = test_npc.ENTER + test_npc.click(370, 206) + [click('npc:cash')]
        events += test_npc.click(96, 111) + [test_npc.pointer(225, 185), click('cash:add:1')]
        events += test_npc.click(40, 111) + [test_npc.pointer(32, 186), click('cash:add:0')]
        events += test_npc.click(96, 111) + [click('cash:all'), snapshot('bill'), click('cash:confirm'),
                                             dict(type='wait_server'), click('dialog-ok'),
                                             test_npc.pointer(430, 100), snapshot('left')]
        frames = self.ui(events, 'cargo-basket')[0]['checkpoints']
        self.assertEqual(controls(frames['bill'])['cash:value:23072']['text'], '1600 点券')
        remaining = frames['left']
        self.assertEqual(remaining['ui']['item_info']['id'], 1)
        self.assertNotIn('cash:remove:1', remaining['control_names'])
        self.assertEqual(controls(remaining)['cash:cost:1']['text'], '400点券')
        self.check_saved(24, 1200)

    def test_channel(self):
        """绕过目录直接发 67，越级与重复均返回错误 1，只有逐档购买才发 66 和 53。"""
        peer = self.prepare()
        test_town_presence.TownPresence.select(self, peer, 0)
        balance = 50000
        for tier, (goods, _, price, capacity) in enumerate(KITS):
            if tier + 1 < len(KITS):
                self.buy(peer, KITS[tier + 1][0], error=1)
            balance -= price
            self.assertEqual(self.buy(peer, goods), [(66, struct.pack('<HH', 7, capacity)),
                                                      (53, struct.pack('<BI', 1, balance))])
            self.buy(peer, goods, error=1)
            self.check_saved(capacity, balance)
        peer.close()


if __name__ == '__main__':
    unittest.main()
