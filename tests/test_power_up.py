"""本地客户端强化入口、场次时钟、队伍胜率及属性时效。"""
import struct
import time
import unittest
from unittest.mock import patch


class NativePowerUp(unittest.TestCase):
    """执行原 580EA0 的读取、数值转换、虚调用和两个类别的附着。"""

    def test_random_buff(self):
        """执行 57F4D0、434999 的处理函数和 5C0570，核对八行四档的实际能力与附加参数。"""
        from pathlib import Path
        from reference_skill_exe import OriginalSkills
        from reference_pvf import Archive
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = OriginalSkills()
        raw = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf').read('etc/power.etc')
        values = list(map(int, raw.split(b'[random buff info]')[1].split(b'[/random buff info]')[0].split()))
        self.assertEqual(len(values), 8 * 6)
        self.assertEqual(m.read_i(0x438438 + 4 * 120), 0x434349)
        self.assertEqual(m.read_i(0x438438 + 4 * 69), 0x4310e7)
        name = 'ENUM_NOTIPACKET_EVENT_INFO\0'.encode('utf-16le')
        self.assertEqual(m.cpu.mem_read(m.read_i(0xfb1880 + 4 * 120), len(name)), name)
        m.write_i(0x10DCE54, m.owner)
        m.write_i(m.owner, m.table)
        m.write_i(m.table + 0xac, m.vector)
        m.write_i(m.table + 0xb0, m.vector + 8 * 28)
        m.write_i(0x10DC134, m.actor)
        for i in range(8):
            m.cpu.mem_write(m.vector + i * 28, struct.pack('<ii4f4x', *values[i * 6:i * 6 + 6]))
        for winner in (0, 1, 2):
            m.write_i(0x10DCE58, winner)
            for side in range(5):
                self.assertEqual(m.call(0x57F4D0, [side]) & 255, winner == side and side in (1, 2))
        change = m.obj + 0x1000
        m.write_i(change, m.owner_table)
        m.write_i(m.actor + 0x2ff0, change)
        add, bind = m.code + 0xe00, m.code + 0xe40
        m.write_i(m.owner_table + 0x98, add)
        m.write_i(m.owner_table + 0x50, bind)
        for ip, code in ((0x401E80, b'\xb8' + struct.pack('<I', change) + b'\xc3'),
                         (0x4F5920, bytes.fromhex('8bc1c20800')),
                         (bind, bytes.fromhex('c21c00')), (add, bytes.fromhex('c20c00'))):
            m.cpu.mem_write(ip, code)
        rows, attachments = [], []

        def capture(cpu, address, size, data):
            """记录能力编号、百分比、值以及挂到本人的类别与期限。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == add:
                rows.append(struct.unpack('<iif', cpu.mem_read(args, 12)))
            else:
                attachments.append(struct.unpack('<7i', cpu.mem_read(args, 28)))

        for ip in (add, bind):
            m.cpu.hook_add(UC_HOOK_CODE, capture, begin=ip, end=ip)
        groups = [[(49, 180)], [(0, 82), (1, 84)], [(15, 137), (16, 136)],
                  [(10, 91), (12, 133), (11, 90)], [(46, 185)], [(33, 80), (27, 144)],
                  [(24, 79)], [(26, 81)]]
        for kind, group in enumerate(groups):
            for grade in range(1, 5):
                m.call(0x4e36b0, [44, kind, grade], m.actor)
                self.assertEqual((m.read_i(0xfe2158), m.read_i(0xfe215c)), (kind, grade))
                rows.clear()
                attachments.clear()
                m.call(0x5c0570, [kind, grade], change)
                value = values[kind * 6 + grade + 1]
                self.assertEqual(rows, [(j, values[kind * 6 + 1], value * (-.1 if j == 33 else 1.))
                                        for j, _ in group])
                self.assertEqual(attachments, [(m.actor, 0, 1, 0, category, -1, 0) for _, category in group])

    def test_original_attachments(self):
        """记录原始类型、是否百分数、浮点值、生命魔法上限和目标。"""
        from reference_skill_exe import OriginalSkills
        from reference_pvf import Archive
        from pathlib import Path
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
        m = OriginalSkills()
        raw = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf').read('etc/power.etc')
        values = list(map(int, raw.split(b'[power up bonus]')[1].split(b'[/power up bonus]')[0].split()))
        self.assertEqual(len(values), 10)
        m.write_i(0x10DCE54, m.owner)
        m.write_i(m.owner, m.table)
        m.write_i(m.table + 0x40, m.vector)
        m.cpu.mem_write(m.vector, struct.pack('<10i', *values))
        change, maximum = m.obj + 0x1000, m.obj + 0x2000
        m.write_i(change, m.owner_table)
        m.write_i(maximum, m.owner_table)
        add, bind = m.code + 0xe00, m.code + 0xe40
        m.write_i(m.owner_table + 0x98, add)
        m.write_i(m.owner_table + 0x50, bind)
        for ip, code in ((0x401E80, b'\xb8' + struct.pack('<I', change) + b'\xc3'),
                         (0x4F5920, bytes.fromhex('8bc1c20800')),
                         (0x581520, b'\xb8' + struct.pack('<I', maximum) + bytes.fromhex('c20800')),
                         (bind, bytes.fromhex('c21c00')), (add, bytes.fromhex('c20c00'))):
            m.cpu.mem_write(ip, code)
        rows, limits, attachments = [], [], []

        def capture(cpu, address, size, data):
            """仅替换分配、构造和挂接边界。原函数仍自行按规则向量逐列取值。"""
            params = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == add:
                rows.append(struct.unpack('<iif', cpu.mem_read(params, 12)))
            elif address == 0x581520:
                limits.append(struct.unpack('<ii', cpu.mem_read(params, 8)))
            else:
                attachments.append((cpu.reg_read(UC_X86_REG_ECX), struct.unpack('<7i', cpu.mem_read(params, 28))))

        for ip in (add, bind, 0x581520):
            m.cpu.hook_add(UC_HOOK_CODE, capture, begin=ip, end=ip)
        m.write_i(m.table + 0x44, m.vector + 36)
        m.call(0x580EA0, [m.actor])
        self.assertFalse(attachments)
        m.write_i(m.table + 0x44, m.vector + 40)
        m.call(0x580EA0, [m.actor])
        self.assertEqual(rows, [(kind, 0, float(n)) for kind, n in zip((0, 5, 1, 32, 10, 12, 11), values[1:8])])
        self.assertEqual(limits, [tuple(values[8:])])
        self.assertEqual(attachments, [(obj, (m.actor, 0, 0, 0, category, -1, 0))
                                       for obj, category in ((change, 0xb2), (maximum, 0xb3))])


class PowerUpChannel(unittest.TestCase):
    """通过临时库恢复进行中的场次，两队按实际突袭结算生成胜率。"""

    def test_distribution(self):
        """打完两局，等待第一次七分钟分配，核对对方可见性、迟到快照与停战撤销。"""
        import mysql_database
        from mysql_fixture import isolated, connect
        from test_channel_mysql import b
        from test_pvp import request, until
        from test_town_presence import position

        setup = mysql_database.setup

        def ongoing(*args, **kwargs):
            """仅改变隔离库的开战时刻，正式计时线程依旧按真实秒数执行。"""
            config, database = setup(*args, **kwargs)
            with connect(config, autocommit=True) as db, db.cursor() as cur:
                cur.execute('INSERT INTO power_war_rounds(channel,starts_at,ends_at,phase) '
                            'VALUES(1,UNIX_TIMESTAMP()-180,UNIX_TIMESTAMP()+360,1)')
            return config, database

        def enter(p):
            """进入私人房间时另有正在进行中的势力战通知。"""
            data = request(p, 4, b'\0')
            self.assertEqual(data[0], 1)
            p.actor = struct.unpack_from('<H', data, 9)[0]
            p.read_player_sync()
            p.send(37, position(474, 234, speed=0))

        def change(p, area, x, y):
            """检查真实通路换区，地图号固定为战区。"""
            self.assertEqual(request(p, 38, struct.pack('<BBHHB', 7, area, x, y, 5)), bytes(2))
            until(p, 0, 24)

        with patch.object(mysql_database, 'setup', ongoing), isolated(console=True) as t, \
                connect(t.config, autocommit=True) as db, db.cursor() as cur:
            # 服务器冷启动耗时随构建方式变化。尽量在首轮分配前 130 秒才建连，
            # 给两次真实突袭和中间的 30 秒复活留足时间，也避免提前建连后长期空闲。
            cur.execute('SELECT starts_at+420-UNIX_TIMESTAMP() FROM power_war_rounds WHERE channel=1')
            time.sleep(max(0, cur.fetchone()[0] - 130))
            b.t = t
            b.register(1)
            a, other = b.authenticate(0), b.authenticate(1)
            for i, p in enumerate((a, other), 1):
                p.sock.settimeout(150)
                p.roster()
                self.assertEqual(p.create('突袭' + '甲乙'[i-1])[0], b'\1')
                cur.execute('UPDATE characters SET level=40 WHERE character_id=%s', (i,))
                enter(p)
                until(p, 0, 24)
                cur.execute('INSERT INTO guilds(guild_id,name) VALUES(%s,%s)', (i, '会' + str(i)))
                cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(%s,%s,5)', (i, i))
                cur.execute('INSERT INTO guild_members VALUES(%s,%s,1)', (i, i))
                cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(%s,%s)', (i, i))
                self.assertEqual(request(p, 205, b'\1'), b'\1\1')
            change(a, 0, 597, 400)
            change(other, 4, 313, 384)
            for p, gate, dest in [(a, (870, 200), (1, 16, 257)), (a, (1100, 200), (2, 11, 291)),
                                  (other, (11, 200), (5, 873, 262)), (other, (10, 200), (3, 873, 262)),
                                  (other, (10, 200), (2, 883, 215))]:
                p.send(37, position(*gate))
                change(p, *dest)
            a.send(37, position(420, 240))
            other.send(37, position(430, 240))
            teams = []
            for p in (a, other):
                self.assertEqual(request(p, 12, b'\1\4'), b'\1')
                teams.append(struct.unpack_from('<H', until(p, 0, 9), 2)[0])
            self.assertNotEqual(*teams)
            time.sleep(10.1)
            for attempt in range(2):
                if attempt:
                    # 突袭的 5 秒保护早于幽灵复活结束，双方收到 145 后才能再次交战。
                    for p in (a, other):
                        self.assertEqual(until(p, 0, 145), struct.pack('<H', other.actor))
                self.assertEqual(request(a, 10, struct.pack('<HBI', other.actor, 5, 0)), b'\1')
                for p in (a, other):
                    until(p, 0, 140)
                    p.send(155)
                for p in (a, other):
                    until(p, 0, 45)
                self.assertEqual(request(other, 157, b'\0'), b'\1')
                until(a, 0, 214)
                # 两次阵亡分别建表，不延长第二次的 30 秒。
                cur.execute("SELECT revive_at-UNIX_TIMESTAMP() FROM power_war_ghosts WHERE character_id=2")
                remaining, = cur.fetchone()
                self.assertGreater(remaining, 0)
                self.assertLessEqual(remaining, 30)
            enabled = struct.pack('<HHBB', 1, teams[1], 5, 1)
            for p in (a, other):
                seconds, = struct.unpack('<I', until(p, 0, 233))
                self.assertGreater(seconds, 0)
                self.assertLessEqual(seconds, 120)
                self.assertEqual(until(p, 0, 9), enabled)
                self.assertEqual(until(p, 0, 234), struct.pack('<II', 0, 1))
            b.register(2)
            observer = b.authenticate(2)
            observer.roster()
            self.assertEqual(observer.create('旁观者')[0], b'\1')
            enter(observer)
            for _ in range(2):
                self.assertEqual(until(observer, 0, 9)[4], 0)
            self.assertEqual(until(observer, 0, 9), enabled)
            t.process.stdin.write("power stop 1\n")
            t.process.stdin.flush()
            self.assertEqual(t.process.stdout.readline().strip(), 'stopped=1')
            for p in (a, other, observer):
                self.assertEqual(until(p, 0, 9), enabled[:-1] + b'\0')
                until(p, 0, 172)
            cur.execute("SELECT kind,grade FROM power_war_bonus WHERE channel=1")
            kind, grade = cur.fetchone()
            self.assertIn(kind, range(8))
            self.assertIn(grade, range(1, 5))
            bonus = struct.pack('<HHBHHH', 1, 44, 1, 44, kind, grade)
            for p in (a, other, observer):
                self.assertEqual(until(p, 0, 120), bonus)
            # 随机增益独立于参战组队，后进入的本频道角色应得到同一奖励参数。
            b.register(3)
            later = b.authenticate(3)
            later.roster()
            self.assertEqual(later.create('新来者')[0], b'\1')
            enter(later)
            self.assertEqual(until(later, 0, 202), b'\1')
            self.assertEqual(until(later, 0, 120), bonus)
            t.process.stdin.write("power start 1 10\n")
            t.process.stdin.flush()
            self.assertTrue(t.process.stdout.readline().startswith('channel=1 '))
            cur.execute("SELECT kind,grade FROM power_war_bonus WHERE channel=1")
            self.assertEqual(cur.fetchone(), (kind, grade))
            t.process.stdin.write("power stop 1\n")
            t.process.stdin.flush()
            self.assertEqual(t.process.stdout.readline().strip(), 'stopped=1')
            self.assertEqual(until(later, 0, 120), bytes(3))
            cur.execute("SELECT COUNT(*) FROM power_war_bonus")
            self.assertEqual(cur.fetchone(), (0,))
