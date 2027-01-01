"""用原版角色菜单和独立的正式客户端回放验证社区与城镇的交叉操作。"""
from contextlib import closing
import os
from pathlib import Path
import struct
import unittest
from unittest.mock import patch

import mysql_database
import test_characters as chars
from test_chat_input import key, text, balloons
from test_chatting import ENTER, lines
import test_party as party
import test_town_presence as town
from test_pvp import until


class NativeMenu(unittest.TestCase):
    """只运行菜单条件、按钮选择和命令登记，不替换分支条件。"""

    def test_chat_actions(self):
        """原指令从已分词的编辑框读取中英文命令，核对动作号和拉黑时的独立分支。"""
        from reference_game_windows_exe import OriginalGameWindows, ROOT
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                       UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
        vm = OriginalGameWindows()
        terms = {}
        for row in (ROOT/'dnf-client/native/ui-numbered-zh.str').read_bytes().splitlines():
            key, _, value = row.partition(b'>')
            if key.isdigit():
                terms[int(key)] = value
        words, verb, name, result, label = 0x2020000, 0x2020100, 0x2020200, 0x2020300, 0x2020400

        def string_lookup(cpu, address, size, user):
            """替换词条存储，40E870、C5BBED 均执行原始 UTF-16 比较。"""
            number = vm.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            cpu.mem_write(label, (terms[number].decode('gb18030') + '\0').encode('utf-16le'))
            cpu.reg_write(UC_X86_REG_EAX, label)

        vm.cpu.hook_add(UC_HOOK_CODE, string_lookup, begin=0xB2EB90, end=0xB2EB90)
        vm.cpu.mem_write(0xB2EB90, b'\xc3')
        vm.cpu.mem_write(0xB30C10, bytes.fromhex('8b01 c3'))
        # 在普通城镇场景跳过 290 对应的分支，自己不在目标角色中。拦截提示窗创建。
        for addr in (0x404470, 0x402180):
            vm.cpu.mem_write(addr, bytes.fromhex('31c0 c3'))
        vm.write(0x10DC134, 0)
        vm.cpu.mem_write(0x951100, bytes.fromhex('c20c00'))
        # 在 572970 边界给出名单下标，不替换调用端的判断和动作写入。
        vm.cpu.mem_write(0x572970, b'\xa1' + struct.pack('<I', result+4) + bytes.fromhex('c20400'))
        vm.write(words, verb, name)
        vm.cpu.mem_write(name, '角色甲\0'.encode('utf-16le'))
        for cmds, action, stop in [
            (['/j', '/J', '/参与', '/加入', '/邀请'], 3, 0xA5AF02),
            (['/out', '/OUT', '/退出'], 4, 0xA5AFE2),
            (['/TR', '/tr', '/交易'], 6, 0xA5B175),
            (['/target', '/目标'], 9, 0xA5B2F8),
            (['/info', '/查看'], 10, 0xA5B48D),
            (['/ignore', '/禁止'], 11, 0xA5B42B),
            (['/Out', '/Tr', '/Target', '/INFO', '/IGNORE'], 8, 0xA5B4D2),
            (['/j'], 12, 0xA5AF64), (['/交易'], 12, 0xA5B1D7),
        ]:
            vm.write(result+4, 0 if action == 12 else -1)
            for cmd in cmds:
                count = 1 if cmd in ('/out', '/OUT', '/退出', '/Out') else 2
                vm.cpu.mem_write(verb, (cmd+'\0').encode('utf-16le'))
                vm.write(vm.stack - 0x18, words, words + count * 4)
                vm.write(vm.stack + 8, result)
                vm.write(result, 0)
                for reg, value in [(UC_X86_REG_EBP, vm.stack), (UC_X86_REG_ESP, vm.stack - 256),
                                   (UC_X86_REG_ESI, count), (UC_X86_REG_EBX, 0)]:
                    vm.cpu.reg_write(reg, value)
                vm.cpu.emu_start(0xA5AF8C if count == 1 else 0xA5AE3D, stop, count=1200)
                self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), stop, cmd)
                self.assertEqual(vm.read(result), action, cmd)
                if action in (3, 6, 9, 10, 11):
                    self.assertEqual(vm.read(vm.cpu.reg_read(UC_X86_REG_ESP)), name, cmd)

    def test_menu_actions(self):
        """运行 A73959 选择好友操作及 A740BD 选择拉黑或解除，核对按钮位置和动作号。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
                                       UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
        vm = OriginalGameWindows()
        menu, btn, vtable = 0x2020000, 0x2030000, 0x2040000
        vm.write(menu + 0x58, btn)
        vm.write(btn, vtable)
        vm.write(vtable + 0x10, 0x2050000)
        for fn, pop in [(0x43FDE0, 0), (0xBC9630, 8), (0x2050000, 4), (0x407070, 4)]:
            vm.cpu.mem_write(fn, b'\xc2' + struct.pack('<H', pop))
        for start, end, friend, guild, block, slot, action in [
            (0xA73959, 0xA73A06, -1, -1, -1, 0x78, 7),
            (0xA73959, 0xA73A06, 0, -1, -1, 0x7C, 8),
            (0xA73959, 0xA73A06, 1, 0, -1, 0x7C, 8),
            (0xA73959, 0xA73A06, -1, 0, -1, None, -1),
            (0xA740BD, 0xA7415A, -1, -1, -1, 0x94, 14),
            (0xA740BD, 0xA7415A, -1, -1, 0, 0x98, 15),
        ]:
            for offset in [0x78, 0x7C, 0x94, 0x98]:
                vm.write(menu + offset, btn if offset == slot else 0)
            vm.write(vm.stack - 16, friend, 0, 0, guild)
            for reg, value in [(UC_X86_REG_EBP, vm.stack), (UC_X86_REG_ESP, vm.stack - 256),
                               (UC_X86_REG_ESI, menu), (UC_X86_REG_EDI, menu + 0x15C),
                               (UC_X86_REG_EAX, block)]:
                vm.cpu.reg_write(reg, value)
            vm.cpu.emu_start(start, end, count=128)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual(vm.read(vm.stack - 16), action & 0xFFFFFFFF)
        for cmd, handler in [(6, 0xA6DE57), (7, 0xA6DE96), (8, 0xA6DEB5),
                             (14, 0xA6DF28), (15, 0xA6DF41)]:
            self.assertEqual(vm.read(0xA6E4A8 + 4*cmd), handler)


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '使用独占临时 MySQL 库')
class SocialMenu(unittest.TestCase):
    """只操作在随机端口和临时角色库内创建的会话。"""
    start, stop = chars.CharacterTests.start, chars.CharacterTests.stop
    peer, ui = chars.CharacterTests.peer, chars.CharacterTests.ui
    setUp, tearDown = chars.CharacterTests.setUp, chars.CharacterTests.tearDown
    select, cross = town.TownPresence.select, town.TownPresence.cross
    player = party.PartyTests.player

    def test_street_and_community(self):
        """从角色菜单加人，社区行发信，拉黑后重开角色菜单，核对解除确认和真实投递。"""
        owner = self.peer()
        owner.roster()
        self.assertEqual(owner.create('街道甲')[0], b'\1')
        owner.close()
        peer = self.player('街道乙')
        self.cross(peer, town.position(474, 326, 2), 0, 785, 158)
        config = self.root / 'characters.json'
        with closing(mysql_database.Session(config)) as db:
            cid, = db.execute("SELECT character_id FROM characters WHERE name='街道乙'").fetchone()

        def click(control):
            """从实际命中范围的中心派发鼠标按下与松开。"""
            return dict(type='click', control=control)

        def shot(name):
            """只保存实际宽屏回放，测试结束默认清理临时文件。"""
            dest = Path(os.getenv('DNF_SOCIAL_FRAMES', self.root))
            return dict(type='checkpoint', name=name, screenshot=str(dest/(name+'.png')))

        def command(body):
            """聊天指令统一走正常按键和正文入口。"""
            return [key(), text(body), key()]

        page = 'game-window:community:'
        wait = dict(type='wait_server')
        menu = command('/target 街道乙')
        events = ENTER + town.enter_street() + [dict(type='wait_status', town_player='街道乙')]
        events += menu + [shot('street-menu'), click('party-friend-add'), wait, key('L'),
                          shot('online-list'), click(page + f'row:{cid}'), shot('online-menu'),
                          click('party-whisper'), shot('whisper-editor'), text('只给你'), key(),
                          shot('sent'), click(page+'close')]
        events += menu + [shot('already-added'), click('party-block'), wait]
        events += menu + [shot('blocked-menu'), click('party-unblock'), shot('unblock-confirm'),
                          key('Escape')]
        for verb, step in [('/j', 'blocked-invite'), ('/交易', 'blocked-trade')]:
            events += command(verb+' 街道乙') + [shot(step), key()]
        events += command('/目标 街道乙') + [shot('still-blocked'), click('party-unblock'), key(), wait]
        events += menu + [shot('restored-menu'), key('Escape')]
        events += command('/info 街道乙') + [dict(type='wait_status', inspecting='街道乙'), shot('info')]
        report, _ = self.ui(events, 'menu')
        cp = report['checkpoints']
        for step in ['street-menu', 'restored-menu']:
            self.assertTrue({'party-whisper', 'party-friend-add', 'party-block', 'party-request',
                             'party-trade'} <= set(cp[step]['control_names']))
        self.assertIn('party-friend-remove', cp['already-added']['control_names'])
        self.assertNotIn('party-friend-add', cp['already-added']['control_names'])
        self.assertTrue({'party-whisper', 'party-trade', 'party-request', 'party-inspect',
                         'party-friend-remove'} <= set(cp['online-menu']['control_names']))
        self.assertIn('chat:input:recipient', cp['whisper-editor']['control_names'])
        self.assertIn('给[街道乙] : 只给你', lines(cp['sent']))
        self.assertEqual(balloons(cp['sent']), ['只给你'])
        self.assertEqual(until(peer, 0, 65), b'\1\0' + chars.wire_string('街道甲') + chars.wire_string('只给你'))
        for step in ['blocked-menu', 'still-blocked']:
            controls = set(cp[step]['control_names'])
            self.assertIn('party-unblock', controls)
            self.assertFalse({'party-whisper', 'party-block', 'party-request', 'party-trade',
                              'party-friend-remove'} & controls)
        self.assertIn('blacklist:accept', cp['unblock-confirm']['control_names'])
        for step in ('blocked-invite', 'blocked-trade'):
            self.assertIn('dialog-ok', cp[step]['control_names'])
            self.assertIn('对方在黑名单中', cp[step]['flow']['modal']['message'])
        with closing(mysql_database.Session(config)) as db:
            for table in ('character_friends', 'account_blacklist'):
                self.assertEqual(db.execute('SELECT COUNT(*) FROM '+table).fetchone(), (0,))

    def test_invite_leave(self):
        """两名客户端实际组队和退队，确认命令没有变成公开发言。"""
        names = [self.player(n, False) for n in ['伙伴甲', '伙伴乙']]
        start = ENTER + town.enter_street() + [dict(type='wait_status', town_players=1)]
        pair = dict(type='wait_status', party_size=2)
        sync = dict(type='wait_server')
        a = start + [key(), text('/j 伙伴乙'), key(), sync, pair, key(), text('/退出'), key(),
                     sync, dict(type='wait_status', party_size=0), dict(type='checkpoint', name='end')]
        b = start + [dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'),
                     sync, pair, dict(type='wait_status', party_size=1), dict(type='checkpoint', name='end')]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            results = party.PartyTests.clients(self, names, [a, b], output='social')
        for result in results:
            self.assertFalse(any('/j' in line or '/退出' in line for line in lines(result['end'])))


if __name__ == '__main__':
    unittest.main()
