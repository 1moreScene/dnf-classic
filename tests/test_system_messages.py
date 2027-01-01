"""用隔离频道、本地管理输入、独立协议连接及正式离屏客户端验证系统消息。"""
from concurrent.futures import ThreadPoolExecutor
import json
import os
import queue
import struct
import subprocess
import threading
import time
import unittest
from unittest.mock import patch

import test_characters as characters
import test_party as parties
from test_chatting import ENTER, lines


class SystemMessages(unittest.TestCase):
    """每项测试独占一个进程和临时数据库。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    player = parties.PartyTests.player
    select = parties.PartyTests.select
    command = parties.PartyTests.command
    read = parties.PartyTests.read
    invite = parties.PartyTests.invite
    update = parties.PartyTests.update
    gate = parties.PartyTests.gate
    loading = parties.PartyTests.loading

    def start(self):
        """启动回环频道，以管道独占该实例的控制台。"""
        self.process = subprocess.Popen(
            [str(characters.SERVER), '--console', '--listen', '127.0.0.1:0',
             '--database', str(self.root/'characters.json')],
            cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True, encoding='utf-8')
        self.responses = queue.Queue()

        def collect():
            """将管理响应放入有超时的测试读取路径。"""
            for line in self.process.stdout:
                self.responses.put(line.rstrip())

        self.reader = threading.Thread(target=collect, daemon=True)
        self.reader.start()
        timeout = max(10, float(os.environ.get('DNF_TEST_PEER_TIMEOUT', '10')))
        host, port = json.loads(self.responses.get(timeout=timeout))['listening'].rsplit(':', 1)
        self.address = host, int(port)

    def stop(self):
        """先关闭控制台输入，再回收测试进程和读取线程。"""
        if self.process:
            self.process.stdin.close()
            characters.CharacterTests.stop(self)
            self.reader.join(timeout=5)
            self.assertFalse(self.reader.is_alive())

    def console(self, command, expected):
        """逐行核验命令结果，成功时要求全部目标均已入队。"""
        print(command, file=self.process.stdin, flush=True)
        response = self.responses.get(timeout=5)
        if isinstance(expected, int):
            self.assertEqual(response, f'queued={expected} recipients={expected}')
        else:
            self.assertTrue(response.startswith('error='), response)
            self.assertIn(expected, response)

    def messages(self, peer, *texts):
        """按顺序检查通知 12 的类型、零 UID、长度和正文，不能跳过多发的消息。"""
        for text in texts:
            self.assertEqual(self.read(peer, 12), bytes(3) + characters.wire_string(text))

    def test_recipients(self):
        """以频道消息标记各轮结束，验证独发、按编号或队员发送及在线状态变化。"""
        self.peer().roster()
        users = a, b, c = [self.player('收件' + suffix) for suffix in '甲乙丙']
        self.invite(a, b)
        self.update(users, 0, bytes([0, 4]) + parties.seats(0, a, b))
        self.console('player 收件乙 单人  消息', 1)
        self.console('party 1 按编号', 2)
        self.console('party-of 收件乙 按队员', 2)
        self.console('channel 全频道', 3)
        self.messages(a, '按编号', '按队员', '全频道')
        self.messages(b, '单人  消息', '按编号', '按队员', '全频道')
        self.messages(c, '全频道')

        self.command(b, 13)
        self.update(users, 2, parties.seats(0, a))
        self.console('party-of 收件乙 已退队', '角色未组队')
        self.console('party 1 剩余成员', 1)
        self.console('channel 退队后', 3)
        self.messages(a, '剩余成员', '退队后')
        self.messages(b, '退队后')
        self.messages(c, '退队后')
        self.command(a, 13)
        self.update(users, 3, b'')
        self.command(b, 7, expect=b'\1\0')
        self.console('party 1 已解散', '队伍不存在')
        self.console('player 收件乙 已返回选角', '角色不在线')
        self.console('channel 仍在线', 2)
        self.messages(a, '仍在线')
        self.messages(c, '仍在线')

    def test_limits(self):
        """检查编码后的边界、无效命令与标准输入关闭后的正常游戏响应。"""
        self.console('channel 空频道', 0)
        player = self.player('边界甲')
        self.console('channel   ', '不能为空')
        self.console('channel 错误\0字符', '控制字符')
        self.console('party 65536 越界', '队伍编号无效')
        self.console('channel ' + '字' * 128, '255')
        self.console('channel \ufeff通知', 1)
        self.messages(player, '通知')
        limit = '字' * 127 + 'A'
        self.console('channel ' + limit, 1)
        self.messages(player, limit)
        self.process.stdin.close()
        self.command(player, 12, bytes([1, 4]))

    def test_dungeon(self):
        """加载及进入副本后仍能推送，队长断线后按最新席位投递。"""
        users, bodies = self.loading(2)
        a, b = users
        self.console('party-of 同图乙 加载中', 2)
        for peer, body in zip(users, bodies, strict=True):
            self.messages(peer, '加载中')
            peer.send(40, body)
        for peer in users:
            self.assertEqual(self.read(peer, 30), b'')
        self.console('channel 副本内', 2)
        for peer in users:
            self.messages(peer, '副本内')
        a.close()
        self.update((b,), 2, parties.seats(1, None, b))
        # 队伍成员变化后还要确认副本控制席已移给乙，再验证新队长的系统消息。
        self.assertEqual(self.read(b, 26), bytes([1]))
        self.console('player 同图甲 已掉线', '角色不在线')
        self.console('party 1 新队长', 1)
        self.messages(b, '新队长')

    def test_solo_dungeon(self):
        """单人进图仍接收系统消息，但不能在副本里建队，返回选角才注销频道名册。"""
        peer = self.player('独行甲')
        self.gate(peer)
        self.command(peer, 15)
        self.read(peer, 27)
        self.command(peer, 16, struct.pack('<HBB', 1, 0, 0))
        self.read(peer, 28)
        self.read(peer, 29)
        self.command(peer, 12, bytes([0, 4]), expect=bytes([0, 19]))
        self.console('player 独行甲 个人通知', 1)
        self.console('channel 频道通知', 1)
        self.messages(peer, '个人通知', '频道通知')
        self.command(peer, 7, expect=b'\1\0')
        self.console('channel 已返回选角', 0)

    def test_client(self):
        """等待实际客户端入场后主动推送，以随后创建的队伍通知确认收包顺序。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('接收甲')[0], b'\1')
        peer.close()
        host = self.player('旁观甲')
        ready = self.root/'ready.png'
        events = ENTER + [dict(type='checkpoint', name='ready', screenshot=str(ready)),
                          dict(type='wait_status', party_count=1)]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)), ThreadPoolExecutor(1) as pool:
            future = pool.submit(self.ui, events, 'actual')
            deadline = time.monotonic() + 20
            while not ready.exists() and not future.done() and time.monotonic() < deadline:
                time.sleep(.02)
            if future.done():
                future.result()
            self.assertTrue(ready.exists())
            self.console('player 接收甲 个人通知', 1)
            self.console('channel 频道通知', 2)
            self.messages(host, '频道通知')
            self.command(host, 12, bytes([1, 4]))
            report, _ = future.result()
        welcome = lines(report['checkpoints']['ready'])
        self.assertEqual(''.join(welcome), characters.WELCOME)
        self.assertEqual(lines(report), welcome + ['个人通知', '频道通知'])


if __name__ == '__main__':
    unittest.main()
