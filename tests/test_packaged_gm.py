"""通过 DNF_TEST_SERVER 指定发行版频道，在隔离库验证账号授权和在线撤权。"""
from contextlib import closing
import os
import unittest

import mysql_database
import test_chat_gm


@unittest.skipUnless(os.environ.get('DNF_TEST_PACKAGED_GM') == '1' and os.environ.get('DNF_TEST_SERVER'),
                     '需要显式指定已打包的服务端')
class PackagedGM(unittest.TestCase):
    """沿用真实登录和聊天协议，回环地址也必须经过发行版授权。"""
    for method in ('start', 'stop', 'setUp', 'tearDown', 'peer', 'player', 'select',
                   'query', 'send_gm', 'sync', 'ui', 'create'):
        locals()[method] = getattr(test_chat_gm.ChatGM, method)

    @unittest.skipUnless(os.environ.get('DNF_TEST_CLIENT'), '需要显式指定发行版客户端')
    def test_chat_input(self):
        """使用发行版输入框、聊天回显和数据库验证指令传递。"""
        from test_chat_input import ENTER, key, text, wait_echo
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute("UPDATE accounts SET gm_enabled=1 WHERE account_name='test'")
        self.ui(ENTER + [key(), text('//level 42'), key(), key(), text('收到'), key(),
                         wait_echo('收到')], 'packaged-gm')
        self.assertEqual(self.query('SELECT level FROM characters'), (42,))

    def test_account(self):
        """在同一连接上切换权限，伪造发送者编号和替换命令前缀均不能越权。"""
        first = self.player('授权甲')
        second = self.player('授权乙')
        status = ('SELECT level,gold FROM characters JOIN character_progress USING(character_id) '
                  'WHERE name="授权甲"')
        initial = self.query(status)
        self.sync(first, '//level 42', '/gm gold 7')
        self.assertEqual(self.query(status), initial)
        toggle = ('UPDATE accounts SET gm_enabled=? WHERE account_id='
                  '(SELECT account_id FROM characters WHERE name="授权甲")')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute(toggle, (1,))
        self.sync(first, '//level 42', '!gm gold 7')
        self.assertEqual(self.query(status), (42, initial[1] + 7))
        self.sync(second, '/gm level 42')
        self.assertEqual(self.query('SELECT level FROM characters WHERE name="授权乙"'), (1,))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute(toggle, (0,))
        self.sync(first, '//level 45', '//gold 7')
        self.assertEqual(self.query(status), (42, initial[1] + 7))


if __name__ == '__main__':
    unittest.main()
