"""核对同版势力战时间参数、空处理和本项目的独立判罚及扣点规则。"""
from pathlib import Path
import struct
import time
import unittest


class NativePowerPenalty(unittest.TestCase):
    """执行原始标签比较及字段写入，单独验证客户端接包边界。"""

    def test_parameters(self):
        """原 4048D0 比较实际宽串，899580 的整数读取由原表值替代。"""
        from reference_pvf import Archive
        from reference_skill_exe import OriginalSkills
        from unicorn.x86_const import (
            UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESP, UC_X86_REG_EIP,
        )
        raw = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf').read('etc/power.etc')
        m = OriginalSkills()
        m.cpu.mem_write(0x899580, b'\xa1' + struct.pack('<I', m.obj) + b'\xc3')
        for start, key, expected, offset in [
            (0x91440A, '[abuser ban time]', 15, 0x38),
            (0x91465E, '[decrease powerwar point per day]', 0, 0x98),
        ]:
            value = int(raw.split(key.encode())[1].split()[0])
            self.assertEqual(value, expected)
            m.cpu.mem_write(m.vector, (key + '\0').encode('utf-16le'))
            m.write_i(m.owner + 4, m.vector)
            m.write_i(m.owner + 0x14, len(key))
            m.write_i(m.owner + 0x18, len(key))
            m.write_i(m.table + offset, 12345)
            m.write_i(m.obj, value)
            for register, data in [
                (UC_X86_REG_EAX, m.owner), (UC_X86_REG_EDI, m.table),
                (UC_X86_REG_EBX, 0), (UC_X86_REG_ESP, 0x200F000),
            ]:
                m.cpu.reg_write(register, data)
            m.cpu.emu_start(start, 0x914893, count=3000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x914893)
            self.assertEqual(m.read_i(m.table + offset), expected)

    def test_packet_bounds(self):
        """239 和举报回执仅有枚举名，原分派表均跳向不读正文的公共出口。"""
        from reference_skill_exe import OriginalSkills
        m = OriginalSkills()
        for table, number, label in [
            (0xFB1880, 239, 'ENUM_NOTIPACKET_POWER_WAR_BAN_ABUSER'),
            (0xFB1C60, 257, 'ENUM_CMDPACKET_REPORT_ABUSE_USER'),
        ]:
            expected = (label + '\0').encode('utf-16le')
            self.assertEqual(m.cpu.mem_read(m.read_i(table + number * 4), len(expected)), expected)
        self.assertEqual(m.read_i(0x438438 + 4 * 239), 0x43841E)
        index = m.cpu.mem_read(0x4202B8 + 256, 1)[0]
        self.assertEqual(m.read_i(0x41FFF0 + 4 * index), 0x41FFD5)
        for address in (0x43841E, 0x41FFD5):
            self.assertEqual(m.cpu.mem_read(address, 24),
                             bytes.fromhex('8b4df45f5eb80100000064890d000000005b8be55dc20800'))


class ChannelPowerPenalty(unittest.TestCase):
    """只在临时频道和隔离角色库内判罚，手动提前已有计时的截止秒。"""

    def test_moderate(self):
        """处罚时同步退场，检查跨频道、离线、生效边界和主动退场冷却的独立性。"""
        from mysql_fixture import isolated, connect
        from test_channel_mysql import b
        from test_pvp import request, until
        from test_town_presence import position

        with isolated(console=True) as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            def console(command):
                """命令只写本次临时服务器的标准输入。"""
                t.process.stdin.write('power ' + command + '\n')
                t.process.stdin.flush()
                return t.process.stdout.readline().strip()

            def status():
                """检查两套截止秒和余额，避免判罚更新覆盖主动退出冷却或扣点日。"""
                cur.execute('SELECT points,banned_until,rejoin_at,points_day FROM character_power '
                            'JOIN character_power_status USING(character_id) WHERE character_id=1')
                return cur.fetchone()

            def move(peer, town, area, x, y):
                """入场和已退场的角色使用与原 57F930、57FA70 一致的目的地。"""
                self.assertEqual(request(peer, 38, struct.pack('<BBHHB', town, area, x, y, 5)), bytes(2))
                until(peer, 0, 24)

            def enter(peer):
                """重登在场频道时允许附加公会和开战通知。"""
                selected = request(peer, 4, b'\0')
                self.assertEqual(selected[0], 1)
                peer.actor = struct.unpack_from('<H', selected, 9)[0]
                # 有公会且达到赠礼等级。139、70 位于技能表和好感度表之间。
                until(peer, 0, 19)
                self.assertEqual(until(peer, 0, 139), b'\1')
                until(peer, 0, 70)
                until(peer, 0, 209)
                peer.send(37, position(474, 234, speed=0))
                until(peer, 0, 24)

            b.t = t
            p = b.authenticate(0)
            p.roster()
            self.assertEqual(p.create('参战甲')[0], b'\1')
            cur.execute('UPDATE characters SET level=40 WHERE character_id=1')
            t.select(p, 0)
            cur.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'参战公会')")
            cur.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5)")
            cur.execute("INSERT INTO guild_members VALUES(1,1,1)")
            cur.execute("INSERT INTO guild_power(guild_id,power,points) VALUES(1,1,52)")
            cur.execute("INSERT INTO character_power(character_id,points) VALUES(1,13)")
            today = (int(time.time()) + 8 * 3600) // 86400
            cur.execute("INSERT INTO character_power_status(character_id,points_day) VALUES(1,%s)", (today-3,))
            self.assertEqual(request(p, 243)[:7], struct.pack('<BHI', 1, 13, 52))
            self.assertEqual(status(), (13, 0, 0, today))
            self.assertTrue(console('ban 不存在').startswith('error='))
            self.assertTrue(console('start 1 5').startswith('channel=1 '))
            self.assertEqual(request(p, 205, b'\1'), b'\1\1')
            move(p, 7, 0, 597, 400)
            before = int(time.time())
            result = console('ban 参战甲')
            points, until_time, rejoin, recorded = status()
            self.assertEqual(result, f'character=1 banned_until={until_time}')
            self.assertLessEqual(before + 15 * 60, until_time)
            self.assertLessEqual(until_time, int(time.time()) + 15 * 60)
            self.assertEqual((points, rejoin, recorded), (13, 0, today))
            self.assertEqual(until(p, 0, 239), b'')
            self.assertEqual(until(p, 0, 244), bytes(8))
            move(p, 2, 0, 272, 272)
            self.assertEqual(request(p, 205, b'\1'), bytes([0, 19]))
            self.assertEqual(request(p, 7), b'\1\0')
            self.assertTrue(console('start 10 5').startswith('channel=10 '))
            q = b.authenticate(0)
            q.change_channel(10)
            q.roster()
            enter(q)
            self.assertEqual(request(q, 205, b'\1'), bytes([0, 19]))
            self.assertEqual(console('unban 参战甲'), 'character=1 banned_until=0')
            self.assertEqual(request(q, 205, b'\1'), b'\1\1')
            move(q, 7, 0, 597, 400)
            self.assertEqual(request(q, 205, b'\0'), b'\1\0')
            move(q, 2, 0, 272, 272)
            before = status()
            self.assertGreater(before[2], int(time.time()))
            self.assertEqual(request(q, 7), b'\1\0')
            self.assertTrue(console('ban 参战甲').startswith('character=1 banned_until='))
            self.assertEqual(console('unban 参战甲'), 'character=1 banned_until=0')
            self.assertEqual(status(), before)
            enter(q)
            self.assertEqual(request(q, 205, b'\1'), bytes([0, 130]))
            self.assertEqual(request(q, 7), b'\1\0')
            cur.execute('UPDATE character_power SET rejoin_at=0 WHERE character_id=1')
            cur.execute('INSERT INTO power_war_ghosts VALUES(1,10,UNIX_TIMESTAMP()+300)')
            enter(q)
            self.assertEqual(request(q, 158)[:2], bytes([0, 22]))
            self.assertTrue(console('ban 参战甲').startswith('character=1 banned_until='))
            self.assertEqual(until(q, 0, 145), struct.pack('<H', q.actor))
            self.assertEqual(request(q, 158), b'\1')
            self.assertEqual(request(q, 205, b'\1'), bytes([0, 19]))
            cur.execute('UPDATE character_power_status SET banned_until=UNIX_TIMESTAMP() WHERE character_id=1')
            self.assertEqual(request(q, 205, b'\1'), b'\1\1')
            cur.execute('UPDATE character_power_status SET points_day=points_day-1 WHERE character_id=1')
            cur.execute('UPDATE power_war_members SET kills=1 WHERE character_id=1 AND channel=10')
            self.assertEqual(console('stop 10'), 'stopped=10')
            self.assertEqual(status()[::3], (14, today))
            self.assertEqual(request(q, 243)[:3], struct.pack('<BH', 1, 14))
            self.assertEqual(console('stop 1'), 'stopped=1')
            self.assertEqual(status()[0], 14)


    def test_assault_interruption(self):
        """双方已进入突袭时判罚一人，检查中止、本人退场、对方留场和无新增击杀。"""
        from mysql_fixture import isolated, connect
        from test_channel_mysql import b
        from test_pvp import request, until
        from test_town_presence import position

        def cross(peer, area, x, y):
            """通过区域门进入中部会战区。"""
            self.assertEqual(request(peer, 38, struct.pack('<BBHHB', 7, area, x, y, 5)), bytes(2))
            until(peer, 0, 24)

        with isolated(console=True) as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            b.t = t
            b.register(1)
            a, other = b.authenticate(0), b.authenticate(1)
            for i, p in enumerate((a, other), 1):
                p.roster()
                self.assertEqual(p.create('突袭' + '甲乙'[i-1])[0], b'\1')
                cur.execute('UPDATE characters SET level=40 WHERE character_id=%s', (i,))
                t.select(p, 0)
                cur.execute('INSERT INTO guilds(guild_id,name) VALUES(%s,%s)', (i, '战团' + str(i)))
                cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(%s,%s,5)', (i, i))
                cur.execute('INSERT INTO guild_members VALUES(%s,%s,1)', (i, i))
                cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(%s,%s)', (i, i))
            t.process.stdin.write('power start 1 5\n')
            t.process.stdin.flush()
            self.assertTrue(t.process.stdout.readline().startswith('channel=1 '))
            for p in (a, other):
                self.assertEqual(request(p, 205, b'\1'), b'\1\1')
            cross(a, 0, 597, 400)
            cross(other, 4, 313, 384)
            for p, gate, dest in [(a, (870, 200), (1, 16, 257)), (a, (1100, 200), (2, 11, 291)),
                                  (other, (11, 200), (5, 873, 262)), (other, (10, 200), (3, 873, 262)),
                                  (other, (10, 200), (2, 883, 215))]:
                p.send(37, position(*gate))
                cross(p, *dest)
            a.send(37, position(420, 240))
            other.send(37, position(430, 240))
            self.assertEqual(request(a, 12, b'\1\4'), b'\1')
            until(a, 0, 9)
            time.sleep(10.1)
            self.assertEqual(request(a, 10, struct.pack('<HBI', other.actor, 5, 0)), b'\1')
            for p in (a, other):
                until(p, 0, 140)
                p.send(155)
            for p in (a, other):
                until(p, 0, 45)
            t.process.stdin.write('power ban 突袭甲\n')
            t.process.stdin.flush()
            self.assertTrue(t.process.stdout.readline().startswith('character=1 banned_until='))
            for p in (a, other):
                self.assertEqual(until(p, 0, 144), b'')
                self.assertEqual(until(p, 0, 41), bytes(2))
                if p is a:
                    self.assertEqual(until(p, 0, 9)[4], 3)
                    self.assertEqual(until(p, 0, 239), b'')
                self.assertEqual(until(p, 0, 244), struct.pack('<II', 0, 1))
                p.send(258)
                until(p, 0, 24)
            self.assertEqual(request(other, 157, b'\0'), bytes([0, 19]))
            self.assertEqual(request(a, 38, struct.pack('<BBHHB', 2, 0, 272, 272, 5)), bytes(2))
            self.assertEqual(request(a, 205, b'\1'), bytes([0, 19]))
            self.assertEqual(request(other, 205, b'\0'), b'\1\0')
            cur.execute('SELECT kills FROM power_war_members ORDER BY character_id')
            self.assertEqual(cur.fetchall(), ((0,), (0,)))


if __name__ == '__main__':
    unittest.main(verbosity=2)
