"""核实好友页的原版指令、实际鼠标命中、黑名单互斥和重新进城。"""
import os
from pathlib import Path
import struct
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


class NativeFriends(unittest.TestCase):
    """用项目的固定版本 PE 夹具运行原指令，不启动原客户端。"""

    def test_requests(self):
        """调用好友及黑名单的名字检索和请求入口，替换外部 UI 与网络边界。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm = OriginalGameWindows()
        first, arg = 0x2020000, 0x2030000
        seen = []

        def record(cpu, addr, _size, _data):
            """取封包或错误词条首个参数。"""
            seen.append((addr, vm.read(cpu.reg_read(UC_X86_REG_ESP)+4)))

        for addr, pop in [(0xB2EB90, 0), (0x951100, 12), (0xB3CA20, 4),
                          (0x43F6B0, 4), (0xB3DB10, 0), (0xB71110, 0), (0x43F640, 4)]:
            vm.cpu.mem_write(addr, b'\xc2'+struct.pack('<H', pop))
            if addr in (0xB2EB90, 0xB3CA20):
                vm.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        friends = [
                (0x572550, 32, "新角色", 396), (0x572550, 31, "新角色", 63),
                (0x572550, 2, "角色0", 63), (0x572550, 2, "角色1", 397),
                (0x572550, 2, "不'允许", 143), (0x572610, 2, "角色0", 64),
                (0x572610, 2, "角色2", 398)]
        blacklist = [
                (0x572B30, 10, "新角色", 4759), (0x572B30, 9, "新角色", 128),
                (0x572B30, 2, "角色0", 128), (0x572B30, 2, "角色1", 4760),
                (0x572B30, 2, "不'允许", 143), (0x572BF0, 2, "角色0", 129),
                (0x572BF0, 2, "角色2", 4761)]
        for stride, size, cases in [(0x154, 32, friends), (0x28, 10, blacklist)]:
            for i in range(size):
                entry = first + i * stride
                vm.cpu.mem_write(entry+4, (f'角色{i}\0').encode('utf-16le'))
                vm.write(entry+0x18, 7)
            for fn, count, name, value in cases:
                seen.clear()
                vm.write(vm.manager+8, first, first+count*stride)
                vm.cpu.mem_write(arg, (name+'\0').encode('utf-16le'))
                vm.call(fn, vm.manager, arg)
                target = 0xB3CA20 if value in (63, 64, 128, 129) else 0xB2EB90
                self.assertEqual(seen, [(target, value)], name)

    def test_status(self):
        """54/55 更新频道及被屏蔽位。名字查找失败不改动已有角色，状态行按原指令排序。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_ESP

        vm = OriginalGameWindows()
        first, arg, window, scroll, table = (0x2020000 + n*0x1000 for n in range(5))
        vm.write(0x108C6D0, vm.manager)
        vm.write(vm.manager+8, first, first+10*0x154)
        for i in range(10):
            entry = first+i*0x154
            vm.cpu.mem_write(entry+4, (f'角色{i}\0').encode('utf-16le'))
            vm.write(entry+0x18, 7)
            vm.write(entry+0x30, -1)
        for i in [2, 4, 5, 7, 8]:
            entry = first+i*0x154
            vm.cpu.mem_write(arg, (f'角色{i}\0').encode('utf-16le'))
            vm.call(0x572A80, vm.manager, arg, 10, int(i in (5, 7)))
            self.assertEqual(vm.read(entry+0x30), 10)
            self.assertEqual(vm.read(entry+0x13C), int(i in (5, 7)))
            if i in (4, 5):
                vm.write(entry+0x38, vm.manager)
        vm.call(0x572AC0, vm.manager, arg, 0)
        vm.cpu.mem_write(arg, ("其他\0").encode('utf-16le'))
        vm.call(0x572A80, vm.manager, arg, 2, 1)
        self.assertEqual(vm.read(entry+0x30), 0xFFFFFFFF)
        vm.write(window+0x124, scroll)
        vm.write(scroll, table)
        vm.write(table+0x28, vm.stop)
        vm.call(0x9DF0A0, window)
        self.assertEqual(vm.read(vm.cpu.reg_read(UC_X86_REG_ESP)+4), 2)
        start, end = vm.read(window+0x134), vm.read(window+0x138)
        self.assertEqual([vm.read(addr) for addr in range(start, end, 4)],
                         [4, 2, 7, 0, 1, 3, 6, 8, 9, 5])


class ClientFriends(unittest.TestCase):
    """用本次构建的客户端测试程序重绘 854×480 画面。"""

    def test_windows(self):
        """包含好友、名册、公会成员和账号黑名单编辑与确认窗口。"""
        for test in ["game_ui::friends::tests::friends_presence",
                     "game_ui::friends::tests::friends_dialogs",
                     "game_ui::guild::tests::guild_social_menu",
                     "game_ui::quest::common_skill_town_panels",
                     "game_ui::guild_integration_test::guild_profile_and_community",
                     "game_ui::guild::tests::guild_ui_dialogs"]:
            binary = os.getenv("DNF_FRIENDS_CLIENT_TEST")
            cmd = [binary, test, "--exact"] if binary else [
                "cargo", "test", "-p", "dnf-client", "--lib", test, "--", "--exact"]
            result = subprocess.run(cmd, cwd=ROOT, text=True, stdout=subprocess.PIPE)
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertIn("1 passed", result.stdout)


@unittest.skipUnless(os.getenv("DNF_MYSQL_TEST") == "1", "仅在专用 MySQL 测试库回放")
class FriendsDesktop(unittest.TestCase):
    """从选角进城发出命令，重复登录后核对名册。"""

    from test_npc import NpcSession as _base
    setUp, tearDown = _base.setUp, _base.tearDown
    start, stop, peer, seed, ui = _base.start, _base.stop, _base.peer, _base.seed, _base.ui

    def test_friends(self):
        """真实点击添加、取消删除、拉黑、解除、再次添加和删除，不修改已有角色。"""
        from contextlib import closing
        import mysql_database
        import test_npc
        import test_town_move

        self.seed([]).close()
        config = self.root / 'characters.json'
        with closing(mysql_database.Session(config)) as db, db:
            db.execute("INSERT INTO characters(account_id,slot_index,name,job) "
                       "SELECT account_id,1,'离线乙',0 FROM characters WHERE character_id=1")
            friend_id, = db.execute("SELECT character_id FROM characters WHERE name='离线乙'").fetchone()

        def hit(name):
            """使用控件实际位置命中。"""
            return dict(type="click", control=name)

        def shot(name):
            """保存实际宽屏画面并由测试夹具检查尺寸。"""
            path = Path(os.getenv('DNF_SOCIAL_FRAMES', self.root))
            return dict(type='checkpoint', name=name, screenshot=str(path/(name+'.png')))

        page = 'game-window:community:'
        row = page+f'row:{friend_id}'
        wait = dict(type='wait_server')
        accept = hit('friends:accept')
        enter = test_npc.ENTER + [wait, hit('hud:navigation:1'), hit('community:friends'), wait]
        first = enter + [hit(page+'action:0'), hit('friends:name'), dict(type='text', text='离线乙'),
                         shot('input-name'), accept, wait, shot('added-friend'), hit(row),
                         shot('offline-menu')]
        # 实测 854×480 下居中 UI 的添加按钮中心和 test_town_move 的可行走落点。
        first += test_npc.click(298, 316) + [shot('closed-left'), hit(row)]
        first += test_town_move.click(490, 324) + [shot('closed-right'), hit(row)]
        first += [dict(type='key', key='Escape'), shot('closed-esc'), hit(row),
                  hit('friends:party-friend-remove'), shot('remove-confirm'),
                  hit('friends:cancel'), shot('cancelled-remove')]
        report, _ = self.ui(first, 'add-friend')
        for step in ['added-friend', 'closed-left', 'closed-right', 'closed-esc', 'cancelled-remove']:
            names = report['checkpoints'][step]['control_names']
            self.assertIn(row, names)
            self.assertNotIn(row+':channel', names)
            self.assertNotIn('friends:menu', names)
            self.assertNotIn('friends:name', names)
            self.assertNotIn('friends:accept', names)
            self.assertNotIn(test_town_move.MARK, names)
        self.assertNotIn('friends:party-whisper', report['checkpoints']['offline-menu']['control_names'])
        with closing(mysql_database.Session(config)) as db:
            self.assertEqual(db.execute('SELECT * FROM character_friends').fetchall(), [(1, friend_id)])

        second = enter + [shot('after-login'), hit(row), hit('friends:party-block'), wait,
                          shot('removed-by-block'), hit(page+'tab:3'), wait, shot('blocked'),
                          hit(page+'row:0'), hit('friends:party-friend-add'), wait, shot('unblocked'),
                          hit(page+'tab:0'), shot('restored'), hit(page+'action:1'), hit('friends:name'),
                          dict(type='text', text='离线乙'), accept, accept, wait, shot('deleted')]
        report, _ = self.ui(second, 'remove-friend')
        cp = report['checkpoints']
        for step in ('after-login', 'restored'):
            self.assertIn(row, cp[step]['control_names'])
        for step in ('removed-by-block', 'deleted'):
            self.assertNotIn(row, cp[step]['control_names'])
        self.assertIn(page+'row:0:date', cp['blocked']['control_names'])
        self.assertNotIn(page+'row:0', cp['unblocked']['control_names'])
        with closing(mysql_database.Session(config)) as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_friends').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM account_blacklist').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT black_point FROM character_blacklist_reputation '
                                        'WHERE character_id=?', (friend_id,)).fetchone(), (0,))


if __name__ == "__main__":
    unittest.main()
