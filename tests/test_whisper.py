"""固定 60 版悄悄话的通知入口、跨频道投递和账号黑名单。"""
import os
import struct
import time
import unittest

from mysql_fixture import isolated, connect
from test_channel_mysql import guild_players, text
from test_pvp import request, until


class NativeWhisper(unittest.TestCase):
    """只执行悄悄话相关的原始分支，不访问原版在线服务。"""

    def test_megaphone_priority(self):
        """实际切到两种喇叭，核对保留收件人时的类型和清空收件人后恢复的公开类型。"""
        from test_chat_exe import OriginalChat
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_EIP, UC_X86_REG_ESI

        m = OriginalChat()
        # A63B1E 复制角色名和 A63B36 查地图对象不参与类型选择，截到未找到目标的分支。
        m.cpu.mem_write(0x4032f0, bytes.fromhex('c2 0c 00'))
        m.cpu.mem_write(0x56e200, bytes.fromhex('31 c0 c2 04 00'))
        for channel, public in [(4, 13), (5, 14)]:
            for name in ('甲', ''):
                m.cpu.mem_write(m.base + 0x1e0, name.encode('utf-16le') + bytes(2))
                m.write_i(m.base + 0x1f0, len(name))
                m.write_i(m.base + 0x1f4, 7)
                m.call(0xa593a0, [channel], receiver=m.base)
                self.assertEqual(m.read_i(m.base + 0x1d8), channel)
                m.setup_frame(0)
                m.cpu.reg_write(UC_X86_REG_ESI, m.base)
                m.cpu.emu_start(0xa6398b, 0xa63b4f, count=500)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xa63b4f)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EBX), 1 if name else public)

    def test_recipient_trailer(self):
        """运行 A632AE 到提交边界，替换写包和字符转换调用，核对发送目标与姓名尾部。"""
        from test_chat_exe import OriginalChat
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_EIP, UC_X86_REG_ESP

        m = OriginalChat()
        target = m.actor + 0x6000
        calls = []

        def observe(cpu, address, size, user):
            """观察原版写入参数，区分变长文本指针与定长的零值字段。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            value = m.read_i(sp + 4)
            if address == 0xb3cb00:
                calls.append(bytes(cpu.mem_read(value, m.read_i(sp + 8))))
            else:
                calls.append((address, value))

        for addr, count in [(0xb3ca20, 4), (0xb3cb00, 8), (0x43f6b0, 4), (0x43f640, 4)]:
            m.cpu.mem_write(addr, bytes([0xc2, count, 0]))
            m.cpu.hook_add(UC_HOOK_CODE, observe, begin=addr, end=addr)
        m.cpu.mem_write(0xb71110, bytes.fromhex('8b442404 c3'))
        for kind, name in [(1, target), (7, target), (1, 0), (3, 0)]:
            m.setup_frame(0)
            m.cpu.reg_write(UC_X86_REG_EBX, kind)
            m.write_i(m.bp + 0x10, 65535)
            m.write_i(m.bp + 0x14, name)
            calls.clear()
            m.cpu.emu_start(0xa632ae, 0xa633e6, count=150)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0xa633e6)
            expected = [(0xb3ca20, 17), bytes([kind]), b'\xff\xff', bytes(4), (0x43f6b0, m.bp - 0x24c)]
            if kind in (1, 7):
                expected.append((0x43f640, name) if name else bytes(4))
            self.assertEqual(calls, expected)

    def test_status(self):
        """原样执行错误分派。替换词条、排版与历史入队，核对参数和分类。"""
        from test_chat_exe import OriginalChat
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

        m = OriginalChat()
        m.write_i(0x108c6f0, m.actor)
        m.write_i(m.actor + 0x50, m.base)
        ids = []

        def get_string(cpu, address, size, user):
            """记录 CStringManager::getStr 的实参。"""
            ids.append(m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4))

        m.cpu.hook_add(UC_HOOK_CODE, get_string, begin=0xb2eb90, end=0xb2eb90)
        for address in [0xb2eb90, 0x401cd0]:
            m.cpu.mem_write(address, b'\xc3')
        for status, expected in [(1, [328]), (77, [328]), (90, [6424]), (0, [])]:
            ids.clear()
            m.setup_frame(0)
            m.cpu.reg_write(UC_X86_REG_EAX, 1)
            m.cpu.mem_write(m.bp - 0xa1, bytes([status]))
            end = 0xA5BD20 if status else 0xA62A60
            m.cpu.emu_start(0x427656, end, count=150)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(ids, expected)
            if status:
                self.assertEqual(m.read_i(sp + 12), 27)
            else:
                self.assertEqual([m.read_i(sp + offset) for offset in (8, 12, 16)],
                                 [1, 0, m.bp - 0xf7c])
                # 保留通知 65 的原栈并继续到声音入口。只替换未读状态、历史排版和入队。
                m.cpu.mem_write(m.bp - 0x4544, '发来一条消息'.encode('utf-16le') + bytes(2))
                m.cpu.mem_write(m.bp - 0xf7c, '发言甲'.encode('utf-16le') + bytes(2))
                m.protect(0x10dc180, 5)
                m.cpu.mem_write(0xa66e50, b'\xc3')
                m.cpu.mem_write(0xa5bd20, bytes.fromhex('c2 14 00'))
                m.cpu.emu_start(end, 0x4498c0, count=4000)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4498c0)
                stack = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual([m.read_i(stack + offset) for offset in (4, 8, 12, 16)],
                                 [0xebc46c, -1, 0, 0])
                self.assertEqual(bytes(m.cpu.mem_read(0xebc46c, 26)), 'CHAT_MESSAGE\0'.encode('utf-16le'))


def whisper(p, name, message, actor=65535, kind=1):
    """等待公共发言间隔，再按命令 17 直接发送，独立编排字段。"""
    time.sleep(.13)
    p.send(17, struct.pack('<BHI', kind, actor, 0) + text(message) + text(name))


def no_chat(peer):
    """以同连接命令 130 的应答为界，检查其前没有发给旁观者的私聊、公开聊天或气泡。"""
    peer.send(130)
    for _ in range(128):
        kind, op, body = peer.receive()
        if (kind, op) == (1, 130):
            return
        if kind == 0 and op in (12, 65, 126, 130):
            raise AssertionError((kind, op, body))
    raise AssertionError('missing blacklist response')


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '使用项目的独立 MySQL 测试库')
class WhisperNetwork(unittest.TestCase):
    """使用本机受限回环实例、随机库和三名真实角色。"""

    def test_cross_channel(self):
        """跨频道按名投递，同频道空名按 UID 投递，命令体中的伪造编号不能改写身份。"""
        with isolated() as t:
            a, b, c = guild_players(t, 1, 10, 1)
            whisper(a, b.name, '跨频道', c.actor)
            self.assertEqual(until(b, 0, 65), b'\1\0' + text(a.name) + text('跨频道'))
            no_chat(a)
            no_chat(c)
            whisper(a, '', '同频道', c.actor, 7)
            self.assertEqual(until(c, 0, 65), b'\1\0' + text(a.name) + text('同频道'))
            whisper(a, '', '不能跨频道查编号', b.actor)
            self.assertEqual(until(a, 0, 65), b'\1\1' + text('') + text('不能跨频道查编号'))
            no_chat(b)
            whisper(a, '不存在', '找不到', c.actor)
            self.assertEqual(until(a, 0, 65), b'\1\1' + text('不存在') + text('找不到'))
            no_chat(c)
            # 私聊内容不能交给普通频道的解散命令或管理指令。
            whisper(b, a.name, '/guilddisband')
            self.assertEqual(until(a, 0, 65), b'\1\0' + text(b.name) + text('/guilddisband'))
            no_chat(b)
            no_chat(c)

    def test_block_unblock(self):
        """只需任意一边拉黑，发送和接收都受阻。被拉黑账号改为 GM 后走原版例外。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, b = guild_players(t, 1, 10)
            self.assertEqual(request(a, 128, text(b.name)), b'\1' + text(b.name))
            for sender, recipient in [(a, b), (b, a)]:
                whisper(sender, recipient.name, '屏蔽')
                self.assertEqual(until(sender, 0, 65), b'\1\x4d' + text(recipient.name) + text('屏蔽'))
                no_chat(recipient)
            cur.execute('UPDATE accounts SET gm_enabled=1 WHERE account_id='
                        '(SELECT account_id FROM characters WHERE name=%s)', (b.name,))
            whisper(b, a.name, '可送达')
            self.assertEqual(until(a, 0, 65), b'\1\0' + text(b.name) + text('可送达'))
            cur.execute('UPDATE accounts SET gm_enabled=0 WHERE account_id='
                        '(SELECT account_id FROM characters WHERE name=%s)', (b.name,))
            self.assertEqual(request(a, 129, text(b.name)), b'\1' + text(b.name))
            whisper(b, a.name, '已解除')
            self.assertEqual(until(a, 0, 65), b'\1\0' + text(b.name) + text('已解除'))
            self.assertEqual(request(a, 7), b'\1\0')
            whisper(b, a.name, '已下线')
            self.assertEqual(until(b, 0, 65), b'\1\1' + text(a.name) + text('已下线'))


if __name__ == '__main__':
    unittest.main()
