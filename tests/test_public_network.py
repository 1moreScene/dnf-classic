"""在两张回环地址间转发实际 TLS 和 UDP，验证服务端固定端口与外部端口转换。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing, contextmanager
import json
from pathlib import Path
import select
import socket
import struct
import sys
import subprocess
import tempfile
import unittest
import mysql_database

import test_characters as game
from test_channels import directory
from test_peer_services import exact, packet, relay_endpoint

# macOS 默认只绑定一个回环地址，仍为内外两侧分配独立的 TCP、UDP 端口。
INSIDE = '127.0.0.1' if sys.platform == 'darwin' else '127.0.0.2'
OUTSIDE = '127.0.0.1'
EXAMPLES = game.ROOT / 'deploy/ubuntu'


def forward(listener, port):
    """单连接原样透传加密字节，不终止 TLS，不解析票据。"""
    with listener.accept()[0] as client, socket.create_connection((INSIDE, port), 5) as server:
        ends = {client: server, server: client}
        while True:
            ready = select.select(list(ends), [], [], 10)[0]
            if not ready:
                raise TimeoutError('映射连接空闲超时')
            for sock in ready:
                try:
                    data = sock.recv(65536)
                    if not data:
                        return
                    ends[sock].sendall(data)
                except ConnectionResetError:
                    return


@contextmanager
def mapping(listener, port):
    """只给本次连接启动转发，退出时检查转发线程是否报错。"""
    with ThreadPoolExecutor(1) as pool:
        task = pool.submit(forward, listener, port)
        yield
        task.result(timeout=12)


class PublicNetwork(unittest.TestCase):
    """临时端口在生成配置时由操作系统分配，避免使用正在运行的频道。"""

    def setUp(self):
        """将临时配置和角色库限定在本次目录内。"""
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        root = Path(self.stack.enter_context(tempfile.TemporaryDirectory()))
        self.config = root/'network.json'
        self.db = root/'game.json'
        self.cmd = [game.SERVER, '--network', self.config, '--database', self.db]

    def check(self, config, *args):
        """配置检查模式不应触发数据库或网络初始化。"""
        self.config.write_text(json.dumps(config), encoding='utf8')
        result = subprocess.run([*self.cmd, '--check-network', *args], cwd=game.ROOT,
                                capture_output=True, timeout=10)
        self.assertFalse(self.db.exists())
        return result

    def test_examples_and_errors(self):
        """验证同端口、不同端口和各侧冲突，以及配置字段拼写错误。"""
        for name, offset in [('network.example.json', 0), ('network.nat.example.json', 10000)]:
            config = json.loads((EXAMPLES/name).read_text(encoding='utf8'))
            result = self.check(config)
            self.assertEqual(result.returncode, 0, result.stderr)
            summary = json.loads(result.stdout)
            self.assertEqual(summary['public'], f"203.0.113.10:{18002 + offset}")
            for row in summary['channels']:
                self.assertEqual(row['public_relay'], row['relay'] + offset)
                self.assertEqual(row['public_nat'], [port + offset for port in row['nat']])
        first, *others = config['channels']
        for bad in [dict(public_ip='0.0.0.0'), dict(public_ip='::1'), dict(public_port=0),
                    dict(public_port=28003), dict(listen='127.0.0.1:18003'),
                    dict(channels=others), dict(channels=[first, *others, first]), dict(pub_ip=OUTSIDE)]:
            self.assertNotEqual(self.check(config | bad).returncode, 0, bad)
        for bad in [dict(id=9), dict(relay=0), dict(nat=[1, 1]), dict(nat=[1]),
                    dict(public_nat=[28010, 28011]), dict(public_relay=28004), dict(relay=65536)]:
            self.assertNotEqual(self.check(config | dict(channels=[first | bad, *others])).returncode, 0, bad)
        self.assertNotEqual(self.check(config, '--listen', '127.0.0.1:0').returncode, 0)

    def reserve(self, host, kind):
        """保留回环套接字直到外部转发结束或内部服务准备绑定。"""
        sock = self.stack.enter_context(socket.socket(socket.AF_INET, kind))
        sock.bind((host, 0))
        sock.settimeout(5)
        if kind == socket.SOCK_STREAM:
            sock.listen()
        return sock

    def start(self):
        """启动配置指定的隔离实例并读取首行就绪信息。"""
        proc = subprocess.Popen(self.cmd, cwd=game.ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.stack.callback(self.stop, proc)
        line = proc.stdout.readline()
        if not line:
            self.fail(proc.stderr.read().decode('utf8', 'replace'))
        self.assertEqual(json.loads(line)['listening'], self.data['listen'])
        return proc

    @staticmethod
    def stop(proc):
        """仅回收本次独立测试启动的子进程。"""
        if proc.poll() is None:
            proc.terminate()
        proc.communicate(timeout=10)

    def configure(self):
        """独立分配内外端口，倒序写入以排除按行号选择频道的实现。"""
        self.stack.enter_context(mysql_database.database(self.db))
        tcp, udp = socket.SOCK_STREAM, socket.SOCK_DGRAM
        self.front = {}
        self.back = []

        def pair(kind):
            """返回同一协议的内外端口，记录真实套接字供转发使用。"""
            inner = self.reserve(INSIDE, kind)
            outer = self.reserve(OUTSIDE, kind)
            self.back.append(inner)
            self.front[kind, outer.getsockname()[1]] = outer
            return inner.getsockname()[1], outer.getsockname()[1]

        port, public = pair(tcp)
        self.data = dict(listen=f'{INSIDE}:{port}', public_ip=OUTSIDE, public_port=public, channels=[])
        for number in (53, 52, 51, 10, 1):
            relay, mapped = pair(tcp)
            nat, translated = zip(pair(udp), pair(udp))
            self.data['channels'].append(dict(id=number, relay=relay, public_relay=mapped,
                                              nat=nat, public_nat=translated))
        self.config.write_text(json.dumps(self.data), encoding='utf8')
        return self.front[tcp, public], port

    def test_occupied_port(self):
        """外部端口可达也不能掩盖内部端口冲突，禁止静默改用随机端口。"""
        self.configure()
        for sock in self.back[:-1]:
            sock.close()
        result = subprocess.run(self.cmd, cwd=game.ROOT, capture_output=True, timeout=40)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn(b'listening', result.stdout)
        self.assertIn(str(self.back[-1].getsockname()[1]).encode(), result.stderr)

    def check_udp(self, peer, row):
        """转发请求 1 和 5，将回包按真实来源端口映射，检查原端口与交叉端口。"""
        body = peer.channel_info
        at = 20 + struct.unpack_from('<I', body, 16)[0] + 14
        count, size = struct.unpack_from('<II', body, at)
        self.assertEqual((count, body[at+8:at+8+size]), (1, OUTSIDE.encode()))
        ports = struct.unpack_from('<II', body, at+8+size)
        self.assertEqual(ports, row['public_nat'])
        front = [self.front[socket.SOCK_DGRAM, port] for port in ports]
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as player:
            player.settimeout(3)
            for request in (1, 5):
                player.sendto(bytes([request]), (OUTSIDE, ports[0]))
                data, sender = front[0].recvfrom(64)
                front[0].sendto(data, (INSIDE, row['nat'][0]))
                reply, source = front[0].recvfrom(64)
                index = int(request == 5)
                self.assertEqual(source, (INSIDE, row['nat'][index]))
                self.assertEqual(reply, b'\x02' + struct.pack('<IH', 0x7f000001, ports[0]))
                front[index].sendto(reply, sender)
                self.assertEqual(player.recvfrom(64), (reply, (OUTSIDE, ports[index])))

    def test_mapped_login_directory_and_switch(self):
        """由公网侧连接注册、登录和目录，换线至全部频道并使用返回的中继和探测端口。"""
        entry, port = self.configure()
        for sock in self.back:
            sock.close()
        self.start()
        with mapping(entry, port):
            game.register_fixture(entry.getsockname())
        with mapping(entry, port), closing(game.Peer(entry.getsockname())) as peer:
            directory(peer)
            for row in reversed(self.data['channels']):
                if row['id'] != 1:
                    peer.change_channel(row['id'])
                user, address = relay_endpoint(peer.login_info)
                self.assertEqual(address, (OUTSIDE, row['public_relay']))
                relay = self.front[socket.SOCK_STREAM, address[1]]
                with mapping(relay, row['relay']), peer.relay(address) as conn:
                    conn.sendall(packet(0, user, user) + packet(1, user, user, b'map'))
                    self.assertEqual(exact(conn, 15), packet(3, user, user, b'map'))
                self.check_udp(peer, row)


if __name__ == '__main__':
    unittest.main()
