"""独立频道客户与隔离 MySQL 验证师徒经验、贡献、返还和历史数据隔离。"""
from contextlib import closing
from ctypes import c_float
import json
import os
from pathlib import Path
import struct
import subprocess
import time
import unittest

import mysql_database
import test_characters as characters
import test_dungeon_battle as battle
import test_dungeon_session as dungeon
import test_party as party
import test_party_combat as combat
from viewport import check_frame


class MentorRewards(unittest.TestCase):
    """双连接复用常规登记、选图、击杀、过门、报分和发牌命令，不用 GM 修改战斗。"""

    # 与 PartyCombat 的 55 级席位共用称号和相同加载校验。
    title = 26116
    base = party.PartyTests
    setUp, tearDown = base.setUp, base.tearDown
    start, stop, peer, select = base.start, base.stop, base.peer, base.select
    player, loading, gate = base.player, base.loading, base.gate
    read, command, update = base.read, base.command, base.update
    ready, progress = combat.PartyCombat.ready, combat.PartyCombat.progress

    def history(self, points):
        """沿用 CharacterStore.Core.cs 的旧表和非零历史值，额外保留可能存在的角色列。"""
        path = self.root / 'characters.json'
        mysql_database.ddl(path, 'CREATE TABLE character_cof (character_id BIGINT PRIMARY KEY,'
                                 'points BIGINT NOT NULL DEFAULT 0 CHECK(points BETWEEN 0 AND 4294967295),'
                                 'FOREIGN KEY (character_id) REFERENCES characters(character_id) ON DELETE CASCADE)')
        mysql_database.ddl(path, f'ALTER TABLE characters ADD COLUMN cof BIGINT NOT NULL DEFAULT {points}')
        mysql_database.ddl(path, 'CREATE TRIGGER fixture_mentor_history AFTER INSERT ON characters '
                                 f'FOR EACH ROW INSERT INTO character_cof VALUES(NEW.character_id,{points})')

    def check_history(self, db, points):
        """通关、下线或返还后逐个角色核对历史数据，没有增加、减免或清零。"""
        rows = db.execute('SELECT points,cof FROM character_cof JOIN characters USING(character_id)').fetchall()
        self.assertEqual(rows, [(points, points)] * 2)

    def join(self, student, master, name):
        """用原生拜师命令完成关系，再把亲密经验移动到末级，避免等待数百次在线脉搏。"""
        target = characters.wire_string(name)
        student.send(79, target)
        self.assertEqual(student.receive(), (1, 79, b'\1' + target))
        self.assertEqual(master.receive()[:2], (0, 73))
        master.send(80, b'\1')
        self.assertEqual(master.receive()[:2], (1, 80))
        self.assertEqual(student.receive(), (0, 74, bytes([1, 1, 55]) + target))
        for user in (student, master):
            self.assertEqual(user.receive()[:2], (1, 82))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('UPDATE mentor_relations SET experience=880').rowcount, 1)

    def invite(self, student, master):
        """首房前登记，确保组队扣第一点时已有关系。"""
        self.join(student, master, '同图乙')
        self.base.invite(self, student, master)

    def test_party_reward_zero(self):
        """零值存档，按原表独立计算低等级徒弟每次击杀、通关经验和师父返还。"""
        self.party_rewards(0)

    def test_party_reward_history(self):
        """历史值为无符号上界时执行完全相同的断言。"""
        self.party_rewards(0xffffffff)

    def party_rewards(self, points):
        """55 级师父与 1 级徒弟进洛兰。师徒、组队、频道加成分别截断，翻牌只记实领金额。"""
        self.history(points)
        users, masks = self.loading(2, summon_title=self.title)
        student, master = users
        self.ready(users, masks)
        info, room = self.first_map
        boss = tuple(info[4:6])
        steps = ([(0, 0)] if room[0] else []) + [(0, 1), (0, 2)] + ([boss] if boss[0] else [])
        count = total = picked = 0
        master_total = self.progress()[1][0]
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT gold,fatigue FROM mentor_contributions').fetchone(), (0, 1))
            # 第一扇门仅验证活动期间不产生师徒疲劳贡献，随后关闭活动。
            db.execute('INSERT INTO dnf_event_log(event_type) VALUES(1)')
            charged = 1
            while True:
                rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11+11*room[10]]))
                for _, _, uid, _, level, role, *_ in rows:
                    self.assertEqual(level, 1)
                    student.send(42, struct.pack('<HH25x', uid, student.actor))
                    died = self.read(student, 38)
                    self.assertEqual(self.read(master, 38), died)
                    if role == 1:
                        self.assertEqual(self.read(student, 50), self.read(master, 50))
                    count += 1
                    raw = int(15 * 1.5 * [1, 2, 2, 4][role])
                    gain = raw // 2
                    mentor = gain // 10
                    total += gain + mentor
                    self.assertEqual(struct.unpack_from('<BIII', self.read(student, 37)),
                                     (1, total, gain-int(gain/1.5), mentor))
                    # 等级差使用原表的 5% 衰减。普通怪取整为零，领主仍会收到 37。
                    if reduced := int(raw * .05 / 2):
                        master_total += reduced
                        self.assertEqual(struct.unpack_from('<BIII', self.read(master, 37)),
                                         (55, master_total, reduced-int(reduced/1.5), 0))
                    for i in range(died[2]):
                        drop, item, amount = struct.unpack_from('<HII', died, 3+17*i)
                        if item != 0:
                            continue
                        request = struct.pack('<H14x', drop)
                        self.command(student, 46, request)
                        picked += (amount + 1) // 2
                        for seat, peer in enumerate(users):
                            self.read(peer, 39)
                            self.read(peer, 14)
                            currency, _ = party.loading_data(self.root, '同图' + '甲乙'[seat])
                            worn = [(10, self.title, 1, 0, 0)] if seat == 1 else []
                            checksum = party.DungeonMachine().inventory(currency, worn, [], 0x5566)
                            masks[seat] = struct.pack('<I', checksum) + masks[seat][4:]
                        self.command(student, 46, request, b'\0\x15')
                if tuple(room[:2]) == boss:
                    break
                student.send(48, struct.pack('<BBII28x', *steps.pop(0), 400, 200))
                room = self.read(student, 29)
                self.assertEqual(self.read(master, 29), room)
                self.ready(users, masks)
                if not db.execute('DELETE FROM dnf_event_log WHERE event_type=1').rowcount:
                    charged += 1
                self.assertEqual(db.execute('SELECT gold,fatigue FROM mentor_contributions').fetchone(),
                                 (picked, charged))
            boss_uid = next(row[2] for row in rows if row[5] == 3)
            student.send(127, struct.pack('<HH', student.actor, boss_uid) + masks[0][4:])
            for user in users:
                self.read(user, 127)
                self.read(user, 31)
            self.assertEqual(self.read(student, 221), self.read(master, 221))
            student.send(49, bytes(28))
            self.read(student, 34)
            progress = self.read(student, 37)
            self.read(student, 5)
            reward = self.read(student, 35)
            base = int(count * 15 * 1.5) // 2
            channel = max(1, base // 10)
            mentor = max(1, base // 10)
            total += base + channel + mentor
            self.assertEqual(struct.unpack_from('<BIII', progress), (1, total, 0, 0))
            self.assertEqual(struct.unpack_from('<III', reward, 1), (base, 0, base-int(base/1.5)))
            self.assertEqual(struct.unpack_from('<III', reward, 34), (channel, mentor, 0))
            self.assertEqual(self.progress()[0][0], total)
            # 师父仍可获得自己的频道加成，没有反向徒弟加成。
            self.read(master, 34)
            reduced = int(int(count * 15 * 1.5) * .05 / 2)
            master_total += reduced + max(1, reduced // 10)
            self.assertEqual(struct.unpack_from('<BIII', self.read(master, 37)), (55, master_total, 0, 0))
            self.read(master, 5)
            self.assertEqual(struct.unpack_from('<I', self.read(master, 35), 38)[0], 0)
            self.assertEqual(self.progress()[1][0], master_total)
            quantity, item, coins = struct.unpack_from('<BII', reward, 47)
            self.assertEqual(item, 0)
            student.send(49, bytes(28))
            for opcode in (72, 73):
                for peer in users:
                    peer.send(opcode)
                for peer in users:
                    self.read(peer, opcode, 1)
            student.send(74, bytes(2))
            table = self.read(student, 74, 1)
            self.assertEqual(self.read(master, 74, 1), table)
            for _ in range(quantity):
                self.read(student, 14)
            self.command(student, 74, bytes(2), table)
            self.assertEqual(db.execute('SELECT gold,fatigue FROM mentor_contributions').fetchall(),
                             [(picked + coins, charged)])
            self.assertEqual(self.progress()[0][0], total)
            self.check_history(db, points)

    def test_cross_channel_logout_zero(self):
        """未受历史值影响的跨频道返还基准。"""
        self.cross_channel_logout(0)

    def test_cross_channel_logout_history(self):
        """历史字段最大值与零值使用完全相同的返还计算及报文断言。"""
        self.cross_channel_logout(0xffffffff)

    def cross_channel_logout(self, points):
        """师父跨频道在线、离线和重登依次改变徒弟击杀分项。退出时对照单精度返还和真实余额。"""
        self.history(points)
        student, values = dungeon.DungeonSession.loading_peer(self, channel=10)
        student.send(40, values)
        self.assertEqual(student.receive(), (0, 30, b''))
        master = self.player('异服师父', title=self.title)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.join(student, master, '异服师父')
            total = 0
            rows = self.first_room[1]
            self.assertGreaterEqual(len(rows), 2)
            for n, row in enumerate(rows[:2]):
                if n:
                    master.send(7)
                    self.assertEqual(master.receive(), (1, 7, b'\1\0'))
                    self.assertEqual(student.receive(), (0, 72, bytes([0, 1, 1])+characters.wire_string('异服师父')))
                student.send(42, struct.pack('<HH25x', row[2], self.dungeon_actor))
                self.read(student, 38)
                gain = 15 * [1, 2, 2, 4][row[5]]
                mentor = 0 if n else gain // 10
                total += gain + mentor
                self.assertEqual(struct.unpack_from('<BIII', self.read(student, 37)), (1, total, 0, mentor))
            master.roster()
            self.select(master, 0)
            self.assertEqual(student.receive(), (0, 72, bytes([1, 1, 1])+characters.wire_string('异服师父')))
            # 直接置入以前几次副本已累计的贡献，使用退出触发正式的结算路径。
            db.execute('INSERT INTO mentor_contributions SELECT student_id,mentor_id,1000,200 FROM mentor_relations')
            db.execute("UPDATE characters SET used_fatigue=50,cumulative_fatigue=70 WHERE name='异服师父'")
            before = self.progress()[1][1]
            student.close()
            frames = [master.receive() for _ in range(4)]
            self.assertCountEqual([row[:2] for row in frames], [(0, 76), (0, 72), (0, 14), (0, 36)])
            packets = {op: body for _, op, body in frames}
            self.assertEqual(packets[72], bytes([0, 10, 2])+characters.wire_string('加载校验'))
            ratio = c_float(c_float(10*c_float(.01).value).value + c_float(c_float(1/10).value*c_float(.05).value).value).value
            gold = int(1000*ratio)
            self.assertEqual(gold, 104)
            self.assertEqual(packets[76], struct.pack('<IH', gold, 10)+characters.wire_string('加载校验'))
            self.assertEqual(struct.unpack_from('<BHHII', packets[14]), (0, 1, 0, 0, before+gold))
            self.assertEqual(struct.unpack('<4H', packets[36]), (40, 156, 70, 0))
            self.assertEqual(self.progress()[1][1], before+gold)
            self.assertEqual(db.execute('SELECT amount FROM mentor_daily_fatigue').fetchall(), [(10,)])
            self.assertEqual(db.execute('SELECT amount FROM mentor_account_fatigue').fetchall(), [(10,)])
            self.assertEqual(db.execute('SELECT count(*) FROM mentor_contributions').fetchone(), (0,))
            self.check_history(db, points)

    def test_offscreen_result(self):
        """徒弟正式离屏客户端跑洛兰，核对击杀聊天与通关界面的师徒上浮数字。"""
        self.history(0xffffffff)
        dungeon.DungeonSession.create(self)
        master = self.player('回放师父', title=self.title)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            db.execute("INSERT INTO mentor_relations(student_id,mentor_id,experience) "
                       "SELECT s.character_id,m.character_id,880 FROM characters s,characters m "
                       "WHERE s.name='洛兰验证' AND m.name='回放师父'")
        actions = dungeon.gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='stream_inputs')]
        events = self.root / 'mentor-rewards.json'
        events.write_text(json.dumps(actions), encoding='utf-8')
        args = [str(characters.CLIENT), '--characters', '--account', 'test', '--server',
                '%s:%d' % self.address, '--events', str(events), '--inspect']
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root))
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              encoding='utf-8', cwd=characters.ROOT, env=env) as client:
            try:
                self.render_reward(client, master)
            finally:
                if client.poll() is None:
                    client.kill()
                    client.wait()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.check_history(db, 0xffffffff)
        master.close()

    def render_reward(self, client, master):
        """以实际键盘逐帧驱动，用同一截图入口采集 37 提示和 35 的 mem 分项。"""
        class Cleared(Exception):
            """领主结算到达后结束走图。"""

        # 离屏战斗受宿主机负载影响。师父每半分钟查询一次名册，避免因长时间无操作被频道注销。
        self.assertEqual(master.receive(), (0, 72, bytes([1, 1, 2])+characters.wire_string('洛兰验证')))
        refresh_at = time.monotonic() + 30

        def frame(step):
            """只提交当前帧输入和毫秒数，读回客户端场景。"""
            nonlocal refresh_at
            if time.monotonic() >= refresh_at:
                master.send(82)
                self.assertIn(characters.wire_string('洛兰验证'), self.read(master, 82, 1))
                refresh_at = time.monotonic() + 30
            client.stdin.write(json.dumps(step) + '\n')
            client.stdin.flush()
            line = client.stdout.readline()
            self.assertTrue(line, '回放进程提前退出')
            return json.loads(line)

        kill = self.root / 'mentor-kill.png'
        clear = self.root / 'mentor-clear.png'
        step_count = 0

        def drive(step):
            """从聊天栏末行取 37 生成的 A4CA 分项，不改角色状态。"""
            nonlocal step_count
            state = frame(step)
            step_count += 1
            if state['battle']['reward']:
                raise Cleared()
            if not kill.exists() and step_count % 10 == 0:
                ui = frame(dict(ms=0, inspect_waiting=True))
                if ui['chat_last'] == '获得16(基础:15+师徒:1)点经验值。':
                    frame(dict(ms=0, screenshot=str(kill)))
            return state

        with self.assertRaises(Cleared):
            battle.DungeonBattle.fight(self, client, 1, pair=drive)
        current = frame(dict(ms=0))['battle']
        base, rank, _ = current['reward']
        mentor = max(1, base // 10)
        self.assertEqual(current['mentor_exp'], mentor)
        # AA1570 在首个千毫秒后显示有金额的分项。单人时如有评级，顺延一个分项。
        sample = (10600 + 1000 * bool(rank)) * 4 // 5
        for _ in range(100):
            if current['result_ms'] >= sample:
                break
            current = frame(dict(ms=min(160, sample-current['result_ms'])))['battle']
        self.assertEqual(current['result_ms'], sample)
        self.assertEqual(current['result_stage'], 'experience')
        # 点击开始按钮后指针仍在频道帮助区，先移出，保留完整分项。
        frame(dict(ms=0, click=[60, 90], down=False, screenshot=str(clear)))
        output, _ = client.communicate('null\n', timeout=30)
        self.assertEqual(client.returncode, 0)
        report = json.loads(output)
        label = report['control_names'].index('result-bonus')
        self.assertEqual(report['ui']['states'][label]['value'], mentor)
        for image in (kill, clear):
            check_frame(image)
            if root := os.environ.get('DNF_MENTOR_FRAMES'):
                Path(root).mkdir(parents=True, exist_ok=True)
                (Path(root)/image.name).write_bytes(image.read_bytes())


class NativeMentorExperience(unittest.TestCase):
    """在隔离 x86 环境执行本版 37 的字段读取和分项显示路径。"""

    def test_progress_fields(self):
        """保留原版相减、分支、词条和格式串，只替换流读取和字符串库。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP, UC_X86_REG_ESP

        machine = OriginalGameWindows()
        cpu, bp = machine.cpu, machine.stack

        def intercept(_, pc, size, user):
            """按原调用约定供给字节和词条编号，原段内格式化实参逐次取出。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if pc == 0xB2EB90:
                cpu.reg_write(UC_X86_REG_EAX, machine.read(sp + 4))
            elif pc == 0x401CD0:
                fmt, label, value = struct.unpack('<IIi', cpu.mem_read(sp+12, 12))
                fields.append((fmt, label, value))
            else:
                n = {0xBC8210: 1, 0xBC8250: 2, 0xBC82A0: 4}[pc]
                cpu.mem_write(machine.read(sp+4), bytes(packet[:n]))
                del packet[:n]

        for address in (0xBC8210, 0xBC8250, 0xBC82A0, 0xB2EB90, 0x401CD0):
            cpu.mem_write(address, b'\xc3')
            cpu.hook_add(UC_HOOK_CODE, intercept, begin=address, end=address)
        cpu.mem_write(0x402570, b'\xc2\x0c\x00')
        self.assertEqual(cpu.mem_read(0xD1660C, 14).decode('utf-16le'), '(%s:%d+')
        self.assertEqual(cpu.mem_read(0xD16600, 10).decode('utf-16le'), '%s:%d')
        for gain, base in [(20, 13), (1, -6)]:
            packet = bytearray(struct.pack('<BIIIHII', 60, 211790101, 5, 2, 3481, 10000, 0))
            fields = []
            cpu.reg_write(UC_X86_REG_EBP, bp)
            cpu.reg_write(UC_X86_REG_EBX, 0)
            cpu.reg_write(UC_X86_REG_ESP, bp-0x7800)
            cpu.emu_start(0x42C484, 0x42C4F2, count=100)
            cpu.emu_start(0x42C5C0, 0x42C5D2, count=20)
            self.assertFalse(packet)
            cpu.reg_write(UC_X86_REG_EAX, 211790101-gain)
            cpu.emu_start(0x42C71C, 0x42C886, count=1000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x42C886)
            self.assertEqual(machine.read(bp+8), gain)
            self.assertEqual(fields, [(0xD1660C, 0xA4C8, base), (0xD16600, 0xA4C9, 5), (0xD16600, 0xA4CA, 2)])


if __name__ == '__main__':
    unittest.main()
