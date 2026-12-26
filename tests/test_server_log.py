"""隔离日志目录，验证服务启动、版本拒绝、轮转、认证与原标准输出。"""
from contextlib import closing
from datetime import datetime
import hmac
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import test_characters as game


class ServerLog(unittest.TestCase):
    """所有日志和账号都属于当前临时实例。"""
    start = game.CharacterTests.start
    stop = game.CharacterTests.stop

    def setUp(self):
        """独立覆盖当前进程的日志路径，结束时先回收测试服。"""
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.log = self.root/'logs/server.log'
        self.enterContext(patch.dict(os.environ, DNF_SERVER_LOG_DIR=str(self.log.parent)))
        self.process = None
        self.addCleanup(self.stop)

    def test_restart_and_pvf(self):
        """原票据、文件摘要和口令不进日志，重新启动仅追加记录。"""
        self.start()
        with game.tls_connect(self.address) as sock:
            challenge = game.tls_exact(sock, 32)
            proof = hmac.digest(bytes(32), challenge, 'sha256')
            sock.sendall(proof)
            self.assertEqual(game.tls_exact(sock, 1), b'\x00')
            self.assertEqual(sock.recv(1), b'')
        game.register_fixture(self.address)
        with closing(game.Peer(self.address)) as peer:
            ticket = peer.ticket
            peer.roster()
        self.stop()
        old = self.log.read_bytes()
        self.start()
        current = self.log.read_bytes()
        self.assertTrue(current.startswith(old))
        self.assertNotIn(game.FIXTURE_PASSWORD.encode(), current)
        for data in (ticket, challenge, proof, game.pvf_digest()):
            self.assertNotIn(data.hex().encode(), current.lower())
            self.assertNotIn(str(list(data)).encode(), current)
        rows = [json.loads(line) for line in current.splitlines()]
        self.assertTrue(all(datetime.fromisoformat(r['time']).utcoffset().total_seconds() == 0 for r in rows))
        messages = [r['message'] for r in rows]
        self.assertEqual(sum('监听就绪' in line for line in messages), 2)
        for event in ('Script.pvf 版本不一致', '注册请求通过', '登录请求通过'):
            self.assertTrue(any(event in line for line in messages), event)
        if os.name != 'nt':
            self.assertEqual(self.log.stat().st_mode & 0o777, 0o600)

    def test_rotation_and_config_failure(self):
        """写入阈值前保留原文，编号 5 被替换，非服务日志保持原状。"""
        self.log.parent.mkdir()
        with self.log.open('wb') as file:
            file.write(b'old')
            file.truncate(10 * 1024 * 1024)
        for i in range(1, 6):
            self.log.with_suffix(f'.log.{i}').write_text(str(i))
        other = self.log.parent/'other.log'
        other.write_bytes(b'keep')
        path = self.root/'bad.json'
        path.write_text('{}')
        result = subprocess.run([game.SERVER, '--network', path, '--check-network'],
                                cwd=game.ROOT, capture_output=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('解析网络配置', self.log.read_text(encoding='utf8'))
        with self.log.with_suffix('.log.1').open('rb') as file:
            self.assertEqual(file.read(3), b'old')
        self.assertEqual(self.log.with_suffix('.log.5').read_text(), '4')
        self.assertFalse(self.log.with_suffix('.log.6').exists())
        self.assertEqual(other.read_bytes(), b'keep')


if __name__ == '__main__':
    unittest.main()
