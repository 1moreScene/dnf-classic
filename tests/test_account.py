"""在隔离的 MySQL 和随机端口上验证注册、登录、注销及角色归属。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import base64
import hashlib
import json
import os
from pathlib import Path
import mysql_database
import struct
import subprocess
import tempfile
import unittest

import test_characters as characters

REGISTER = 0xffff
LOGIN = 1
SECRET = '验证#Pass-2048'
WAIT = dict(type='wait_server')
ENTER = dict(type='key', key='Enter')
TAB = dict(type='key', key='Tab')


def credentials(name, password):
    """独立构造与 LOGIN 相同的两段 UTF-8 字节串。"""
    body = bytearray(2)
    for value in (name, password):
        raw = value.encode('utf8')
        body.extend(struct.pack('<I', len(raw)))
        body.extend(raw)
    return bytes(body)


def click(name):
    """让客户端通过实际控件命中区域点击。"""
    return dict(type='click', control=name)


def text(value):
    """通过输入法提交完整文本。"""
    return dict(type='commit', text=value)


def mark(name):
    """记录页面状态用于核对，不向业务注入响应。"""
    return dict(type='checkpoint', name=name)


class AccountTests(unittest.TestCase):
    """不安装角色测试的预置数据，检查空库和已有库。"""
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer

    def setUp(self):
        """为每个用例分别创建全新数据库。"""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.process = None
        self.peers = []
        try:
            mysql_database.setup(self)
            self.start()
        except BaseException:
            self.tearDown()
            raise

    def accounts(self):
        """只读本用例的库，核对持久化账号和哈希。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            return dict(db.execute('SELECT account_name,password FROM accounts'))

    def request(self, opcode, name, password):
        """从独立连接提交一个请求，按原包头读取回应。"""
        with closing(characters.Peer(self.address, False)) as peer:
            peer.send(0)
            peer.send(opcode, credentials(name, password))
            kind, reply, body = peer.receive()
            self.assertEqual((kind, reply), (1, opcode))
            return body

    def replay(self, events):
        """执行真实 Rust 页面并检查诊断输出没有保存密码。"""
        path = self.root / 'events.json'
        path.write_text(json.dumps(events), encoding='utf8')
        result = subprocess.run([str(characters.CLIENT), '--characters', '--server',
            f'{self.address[0]}:{self.address[1]}', '--events', str(path), '--inspect'],
            cwd=characters.ROOT, capture_output=True, timeout=45,
            env=dict(os.environ, DNF_PASSWORD=SECRET, DNF_CONFIG_DIR=str(self.root)))
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf8', 'replace'))
        self.assertNotIn(SECRET.encode(), result.stdout + result.stderr)
        return json.loads(result.stdout)

    def test_register_is_not_login(self):
        """不存在的账号、未握手、未登录的注册连接都不能取得角色列表。"""
        self.assertEqual(self.accounts(), {})
        self.assertEqual(self.request(LOGIN, 'test', 'test'), bytes([0, 3]))
        self.assertEqual(self.accounts(), {})
        peer = self.peer(False)
        peer.send(REGISTER, credentials('nobody', SECRET))
        with self.assertRaises((EOFError, ConnectionError)):
            peer.receive()
        peer = self.peer(False)
        peer.send(0)
        peer.send(REGISTER, credentials('用户甲', SECRET))
        self.assertEqual(peer.receive(), (1, REGISTER, bytes([1])))
        peer.send(8, bytes([0, 0, 2]))
        with self.assertRaises((EOFError, ConnectionError)):
            peer.receive()
        saved = self.accounts()
        self.assertEqual(list(saved), ['用户甲'])
        self.assertTrue(saved['用户甲'].startswith('$pbkdf2-sha256$'))
        self.assertNotIn(SECRET, saved['用户甲'])
        self.assertEqual(self.request(REGISTER, '用户甲', 'different'), bytes([1]))
        self.assertEqual(self.request(LOGIN, '用户甲', 'different'), bytes([0, 3]))
        self.assertEqual(self.accounts(), saved)
        self.stop()
        self.start()
        self.assertEqual(self.request(LOGIN, '用户甲', SECRET)[0], 1)
        self.assertEqual(self.accounts(), saved)

    def test_validation_and_concurrent_create(self):
        """按字节检查边界，并发同名仅创建一行且响应一致。"""
        for name, password in [('', SECRET), ('a b', SECRET), ('零'*22, SECRET),
                               ('bad', ' '), ('bad', ''), ('bad', 'x'*129), ('nul', 'a\0b')]:
            self.assertEqual(self.request(REGISTER, name, password), bytes([0, 1]))
        self.assertEqual(self.accounts(), {})
        name, password = 'n'*64, 'p'*128
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = [pool.submit(self.request, REGISTER, name, password) for _ in range(2)]
            self.assertEqual([r.result() for r in results], [bytes([1]), bytes([1])])
        self.assertEqual(list(self.accounts()), [name])
        self.assertEqual(self.request(REGISTER, 'other', password), bytes([1]))
        self.assertEqual(len(set(self.accounts().values())), 2)
        self.assertEqual(self.request(LOGIN, name, password)[0], 1)

    def test_forms_retry_and_switch(self):
        """窗口共用的真实输入路径，覆盖重输、密码掩码、注册后登录、选角、入城和切换。"""
        self.assertEqual(self.request(REGISTER, 'second', SECRET), bytes([1]))
        result = self.replay([
            mark('start'), click('open-register'), mark('register'), text('用户甲'), ENTER,
            text(SECRET), ENTER, text('wrong'), ENTER, mark('mismatch'), click('dialog-ok'),
            text(SECRET), TAB, text(SECRET), mark('masked'), click('register'), WAIT,
            mark('registered'), text('incorrect'), ENTER, WAIT,
            mark('rejected'), ENTER, text(SECRET), click('login'), WAIT, mark('channels'), ENTER, WAIT, mark('first'),
            click('create-character'), click('confirm-job'), text('账号测试'), ENTER, WAIT,
            # 空库新角色先进入教学首房。按开场测试的时序跳过漫画，并从正式菜单回城后再换角色。
            ENTER, WAIT, dict(type='tick', milliseconds=1050), WAIT, dict(type='tick', milliseconds=2450),
            dict(type='key', key='Escape'), ENTER, dict(type='tick', milliseconds=600),
            click('npc-dialog:skip'), click('tutorial:accept'), dict(type='tick', milliseconds=200),
            dict(type='key', key='Escape'), click('system:town'), WAIT,
            mark('town'), dict(type='key', key='Escape'), click('system:character'), WAIT,
            mark('roster'), dict(type='key', key='Escape'), mark('out'),
            text('second'), TAB, text(SECRET), ENTER, WAIT, ENTER, WAIT])
        points = result['checkpoints']
        self.assertEqual(points['start']['flow']['page'], 'login')
        self.assertFalse(points['start']['flow']['pending'])
        self.assertEqual(points['register']['flow']['page'], 'register')
        self.assertEqual(points['mismatch']['flow']['modal']['message'], '两次输入的密码不一致')
        for control in ['password', 'confirm-password']:
            masked = points['masked']
            editor = masked['ui']['states'][masked['control_names'].index(control)]['editor']
            self.assertEqual(editor['text'], '*' * len(SECRET))
        self.assertIsNone(points['registered']['flow']['modal'])
        self.assertFalse(points['registered']['flow']['connected'])
        ready = points['registered']
        self.assertEqual(ready['flow']['page'], 'login')
        self.assertEqual(ready['ui']['states'][ready['control_names'].index('password')]['editor']['text'], '')
        self.assertEqual(points['rejected']['flow']['modal']['message'], '账号或密码错误')
        self.assertEqual(points['channels']['flow']['page'], 'channel')
        self.assertEqual(points['first']['flow']['page'], 'select')
        self.assertEqual(points['town']['flow']['page'], 'town')
        roster = points['roster']
        self.assertEqual(roster['flow']['page'], 'select')
        self.assertNotIn('logout', roster['control_names'])
        # 原按钮中央不得保留透明点击区域。
        for hit in roster['ui']['hits']:
            x, y, width, height = hit['rect']
            self.assertFalse(x <= 95 < x + width and y <= 20 < y + height)
        self.assertEqual(points['out']['flow']['page'], 'login')
        self.assertFalse(points['out']['flow']['connected'])
        self.assertIsNone(points['out']['active_character'])
        self.assertEqual(points['out']['flow']['characters'], [])
        self.assertEqual(result['flow']['page'], 'select')
        self.assertEqual(result['flow']['characters'], [])
        self.assertEqual(set(self.accounts()), {'用户甲', 'second'})

    def test_input_limits_and_password_characters(self):
        """超限粘贴不能截断注册；缺字的密码也必须原样校验。"""
        password = SECRET + '🧩'
        result = self.replay([
            click('login'), mark('empty'), ENTER, click('open-register'),
            text('account01'), TAB, text('p'*129), TAB, text('p'*129), ENTER,
            mark('over'), ENTER, text(password), TAB, text(password), ENTER, WAIT])
        self.assertEqual(result['checkpoints']['empty']['flow']['modal']['message'], '请输入账号')
        self.assertEqual(result['checkpoints']['over']['flow']['modal']['message'], '密码过长')
        self.assertIsNone(result['flow']['modal'])
        self.assertEqual(result['flow']['page'], 'login')
        self.assertEqual(self.request(LOGIN, 'account01', password)[0], 1)
        self.assertEqual(self.request(LOGIN, 'account01', SECRET), bytes([0, 3]))

    def test_duplicate_and_cancel(self):
        """新建与重名返回相同页面，重复注册不改动口令，取消后密码清空。"""
        def submit(value):
            """对同一个账号重复执行一次完整注册。"""
            return self.replay([click('open-register'), text('existing'), TAB, text(value),
                                TAB, text(value), ENTER, WAIT])
        first = submit(SECRET)
        stored = self.accounts()
        self.assertEqual(list(stored), ['existing'])
        second = submit('different')
        self.assertEqual(first['flow'], second['flow'])
        self.assertEqual(first['ui']['states'], second['ui']['states'])
        self.assertEqual(self.accounts(), stored)
        self.assertEqual(second['flow']['page'], 'login')
        self.assertIsNone(second['flow']['modal'])
        self.assertFalse(second['flow']['connected'])
        result = self.replay([click('open-register'), text('existing'), TAB, text(SECRET),
                              click('back-login')])
        self.assertEqual(result['flow']['page'], 'login')
        self.assertEqual(result['ui']['states'][result['control_names'].index('password')]['editor']['text'], '')

    def test_registration_minimum_and_legacy_login(self):
        """注册按 Unicode 标量检查 7/8 边界，旧库的短密码仍能在真实客户端登录。"""
        short = '密' * 6 + '🧩'
        valid = short + '码'
        self.assertEqual(self.request(REGISTER, 'Short', short), bytes([0, 1]))
        result = self.replay([click('open-register'), text('New'), TAB, text(short),
                              TAB, text(short), ENTER, mark('short'), ENTER,
                              text(valid), TAB, text(valid), ENTER, WAIT])
        rejected = result['checkpoints']['short']['flow']
        self.assertFalse(rejected['pending'])
        self.assertEqual(rejected['modal']['message'], '账号或密码格式不正确')
        self.assertEqual(list(self.accounts()), ['New'])
        self.assertEqual(self.request(LOGIN, 'New', valid)[0], 1)
        # 仅在临时库独立构造旧 PHC 记录，生产注册路径不留短密码例外。
        salt = os.urandom(16)
        digest = hashlib.pbkdf2_hmac('sha256', b'old', salt, 600000)
        encoded = '$pbkdf2-sha256$i=600000,l=32$' + '$'.join(
            base64.b64encode(part).decode().rstrip('=') for part in (salt, digest))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('INSERT INTO accounts(account_name,password) VALUES(?,?)', ('Legacy', encoded))
        result = self.replay([text('Legacy'), TAB, text('old'), ENTER, WAIT, ENTER, WAIT])
        self.assertEqual(result['flow']['page'], 'select')
        self.assertEqual(self.accounts()['Legacy'], encoded)

    def test_reject_lossy_inputs(self):
        """注册、确认密码与登录都必须阻止缺字、控制字符或越界输入被改写后提交。"""
        for name, value, confirm, error in [
            ('Name🧩', SECRET, SECRET, '账号含有无效字符'),
            ('Name', 'c'*128 + '🧩', 'c'*128, '密码过长'),
            ('Name', 'demo\ttest', 'demotest', '密码含有无效字符'),
            ('Name', 'demotest', 'demo\ttest', '密码含有无效字符'),
            ('Name', 'c'*128, 'c'*128 + '🧩', '密码过长'),
        ]:
            with self.subTest(error=error, length=len(value)):
                result = self.replay([click('open-register'), text(name), TAB,
                                      text(value), TAB, text(confirm), ENTER, WAIT])
                self.assertEqual(result['flow']['modal']['message'], error)
                self.assertEqual(result['flow']['page'], 'register')
                self.assertFalse(result['flow']['pending'])
                self.assertEqual(self.accounts(), {})
        self.assertEqual(self.request(REGISTER, 'Name', 'c'*128), bytes([1]))
        result = self.replay([text('Name'), text('🧩'), TAB, text('c'*128), ENTER,
                              mark('name'), ENTER, text('Name'), TAB, text('c'*128),
                              text('🧩'), ENTER, mark('over'), ENTER, text('c'*128),
                              text('\t'), ENTER, mark('control'), ENTER,
                              text('c'*128), text('🧩'), dict(type='key', key='SelectAll'),
                              text('c'*128), ENTER, WAIT, ENTER, WAIT])
        for key, error in [('name', '账号含有无效字符'), ('over', '密码过长'),
                           ('control', '密码含有无效字符')]:
            flow = result['checkpoints'][key]['flow']
            self.assertFalse(flow['pending'])
            self.assertEqual(flow['modal']['message'], error)
        self.assertEqual(result['flow']['page'], 'select')


if __name__ == '__main__':
    unittest.main()
