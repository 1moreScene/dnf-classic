"""在独立频道上区分正常退出、帧内关闭和没有 TLS 关闭通知的断开。"""
import json
import subprocess
import tempfile
import time
import unittest
import mysql_database
from contextlib import closing
from pathlib import Path

import test_characters as characters


class ChannelClose(unittest.TestCase):
    """只使用临时账号、数据库和回环连接。"""

    ui = characters.CharacterTests.ui

    def setUp(self):
        """捕获当前服务进程的错误输出，不使用开发数据库。"""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.log = self.root / 'server.log'
        self.enterContext(mysql_database.database(self.root / 'characters.json'))
        with self.log.open('wb') as output:
            self.server = subprocess.Popen(
                [characters.SERVER, '--listen', '127.0.0.1:0', '--database', self.root / 'characters.json'],
                cwd=characters.ROOT, stdout=subprocess.PIPE, stderr=output)
        self.addCleanup(self.stop)
        host, port = json.loads(self.server.stdout.readline())['listening'].rsplit(':', 1)
        self.address = host, int(port)

    def stop(self):
        """结束测试服务并回收管道。"""
        self.server.terminate()
        self.server.wait(timeout=10)
        self.server.stdout.close()

    def test_exit(self):
        """注册、选角前退出和进入城镇后退出都应完整关闭频道。"""
        with closing(characters.Peer(self.address, False)) as peer:
            # 调试构建下注册还要完成口令派生，按服务端认证前的截止时间等待。
            peer.sock.settimeout(10)
            peer.send(0)
            peer.send(0xffff, bytes(2) + characters.wire_string('test')
                      + characters.wire_string(characters.FIXTURE_PASSWORD))
            self.assertEqual(peer.receive(), (1, 0xffff, bytes([1])))
            peer.sock.unwrap().close()
        with closing(characters.Peer(self.address)) as peer:
            peer.roster()
            self.assertEqual(peer.create('测试退出')[0], bytes([1]))
            peer.sock.unwrap().close()
        wait = dict(type='wait_server')
        report, _ = self.ui([wait, dict(type='key', key='Enter'), wait], 'town')
        self.assertTrue(report['flow']['character_session'])
        report, _ = self.ui([wait], 'roster')
        self.assertTrue(report['flow']['connected'])
        self.assertNotIn('角色会话结束', self.log.read_text(encoding='utf8'))

    def test_truncated(self):
        """原始断开与仅发送首字节后发送关闭通知均要被报告。"""
        with closing(characters.Peer(self.address, False)):
            pass
        with closing(characters.Peer(self.address, False)) as peer:
            peer.sock.sendall(bytes([1]))
            with self.assertRaises(OSError):
                peer.sock.unwrap()
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            errors = self.log.read_text(encoding='utf8')
            if errors.count('角色会话结束') == 2:
                break
            time.sleep(0.02)
        self.assertEqual(errors.count('角色会话结束'), 2, errors)
        self.assertIn('close_notify', errors)


if __name__ == '__main__':
    unittest.main()
