"""用本地脚本独立推导职业路线，在临时频道逐项交付，并由第二条连接核对公开身份。"""
from collections import Counter
from contextlib import closing
from functools import cache
import re
import json
import os
import mysql_database
import struct
import sys
import unittest

import test_characters as characters
import test_party as party
import test_town_presence as presence

sys.path.insert(0, str(characters.ROOT / 'tools'))
import quest_audit


@cache
def source():
    """直接解析当前 PVF，不读取上次审计产物。"""
    pvf = quest_audit.Archive((characters.ROOT/'dnf-client/Script.pvf').read_bytes())
    rows = quest_audit.catalog(pvf)
    paths = quest_audit.routes(rows)
    routes = {tuple(paths[k]['actor']): paths[k]['order'] for k, q in rows.items()
              if 'profiles' in q and q['reward_type'] == 'awakening type'}
    assert len(routes) == 23
    assert {k for k, q in rows.items() if 'profiles' in q and q['change'] in (1, 2)} == (
        {k for order in routes.values() for k in order} | {5337})
    stk = {int(i): 'stackable/' + path.lower() for i, path in re.findall(
        r'(\d+)\s+`([^`]+)`', pvf.read('stackable/stackable.lst').decode('utf-8-sig'))}
    exp = list(map(int, pvf.read('character/exptable.tbl').split()))
    return pvf, rows, routes, stk, exp


def identity(body):
    """从公开 USERINFO0 的变长角色名之后取职业、成长和等级。"""
    assert body[:3] == bytes([0, 1, 0])
    return struct.unpack_from('<BBB', body, 9 + struct.unpack_from('<I', body, 5)[0])


@cache
def declaration(job):
    """按客户端职业表选择对应的角色脚本。"""
    pvf = source()[0]
    paths = re.findall(r'`([^`]+)`', pvf.read('character/character.lst').decode('ascii'))
    return list(quest_audit.fields(pvf.read('character/'+paths[job].lower()).decode('cp949')))


def title(job, growth):
    """独立读 CHR 和中文表，觉醒取对应成长组的第一列。"""
    tags = declaration(job)
    if growth & 16:
        value = [v for k, v in tags if k == 'awakening name'][(growth & 15)-1][0]
    else:
        value = dict(tags)['growtype name'][growth]
    names = dict(line.split('>', 1) for line in
                 (characters.ROOT/'dnf-client/Strings/character.txt').read_text('gbk').splitlines() if '>' in line)
    return names[value.split('::')[1][:-1]]


def skills(job, growth):
    """从初始表、目标转职表和第一觉醒表独立合并赠送技能。"""
    result = {}
    group = awakening = 0
    for tag, values in declaration(job):
        if re.fullmatch(r'growtype \d+', tag):
            group = int(tag.split()[1])
            awakening = 0
        if tag in ('awakening 1', 'awakening 2'):
            awakening = int(tag.split()[1])
        if group not in (0, 1 + (growth & 15)):
            continue
        if tag == 'skill':
            result.update(quest_audit.pairs(list(map(int, values))))
        if tag == 'awakening skill' and awakening == 1 and growth & 16:
            for skill, level in quest_audit.pairs(list(map(int, values))):
                result[skill] = max(level, result.get(skill, 0))
    return {k: v for k, v in result.items() if v}


class CareerChains(unittest.TestCase):
    """每个基础职业一个独立频道，每条路线使用新角色。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    select = presence.TownPresence.select
    cross = presence.TownPresence.cross
    read = party.PartyTests.read
    command = party.PartyTests.command
    invite = party.PartyTests.invite

    def prepare(self, db, cid, level, keys):
        """只准备等级和外部物资，保留真实职业、技能、任务进度和已经领取的物品。"""
        pvf, rows, _, stk, exp = source()
        items = Counter()
        given = Counter()
        for k in keys:
            q = rows[k]
            for item, count in q['supply']:
                given[item] = max(given[item], count)
            if q['kind'] == 'seeking':
                for item, count in quest_audit.pairs(q['data']):
                    items[item] += max(0, count - given[item])
                    given[item] = max(0, given[item] - count)
            if q['reward_type'] == 'item':
                given.update(dict(quest_audit.pairs(q['reward'])))
        with db:
            db.execute('UPDATE characters SET level=? WHERE character_id=?', (level, cid))
            self.assertEqual(items.pop(2, 0), 700 if level == 48 else 0)
            self.assertEqual(db.execute('SELECT win_points FROM character_progress WHERE character_id=?',
                                        (cid,)).fetchone(), (10000,))
            db.execute('UPDATE character_progress SET experience=?,sp_awarded_level=? WHERE character_id=?',
                       (exp[level-2], level, cid))
            occupied = {x for x, in db.execute('SELECT slot FROM character_items WHERE character_id=? AND space=0', (cid,))}
            for item, n in (+items).items():
                kind = dict(quest_audit.fields(pvf.read(stk[item]).decode('cp949')))['stackable type'][0][2:-2]
                base = {'material': 73, 'quest': 105}[kind]
                slot = next(s for s in range(base, base+32) if s not in occupied)
                occupied.add(slot)
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(?,0,?,?,?)',
                           (cid, slot, item, n))

    def stage(self, db, cid, slot, job, growth, level, keys):
        """真实接取和交付，战斗目标先验证不能提前完成，再模拟战斗事务达到目标。"""
        _, rows, _, _, _ = source()
        self.prepare(db, cid, level, keys)
        p, watcher = self.player, self.watcher
        p.roster()
        self.select(p, slot)
        self.assertEqual(identity(p.identity), (job, growth if level == 48 else 0, level))
        self.cross(p, self.gate, 0, 785, 158, [(watcher, self.street)])
        self.invite(watcher, p)
        for peer in (watcher, p):
            self.assertTrue(self.read(peer, 9).endswith(party.seats(0, watcher, p)))

        def request(op, key, tail=b'', ok=True):
            """检查每条协议回复的状态和任务编号。"""
            p.send(op, struct.pack('<H', key) + tail)
            kind, code, data = p.receive()
            self.assertEqual((kind, code, data[0]), (1, op, int(ok)), (job, growth, key, data))
            if ok:
                self.assertEqual(struct.unpack_from('<H', data, 1)[0], key)

        finish = struct.pack('<HH', 0, 1)
        request(33, keys[-1], ok=False)
        expected = growth if level == 18 else growth | 16
        for index, key in enumerate(keys):
            q = rows[key]
            request(33, key)
            for other in q['collision']:
                if other in rows and 'profiles' in rows[other] and key in rows[other]['collision']:
                    request(33, other, ok=False)
            if q['kind'] not in ('meet npc', 'seeking'):
                request(36, key, finish, False)
                with db:
                    self.assertEqual(db.execute('UPDATE character_quests SET progress=0 WHERE character_id=? AND quest_id=?',
                                                (cid, key)).rowcount, 1)
            request(35, key, bytes(1))
            request(36, key, finish)
            codes = []
            while True:
                kind, code, body = p.receive()
                self.assertEqual(kind, 0)
                codes.append(code)
                if code == 19:
                    learned = {skill: n for _, skill, n in struct.iter_unpack('<BBB', body[3:3+3*body[2]])}
                    self.assertEqual(learned, skills(job, expected))
                if code == 2 and body[0] == 0:
                    self.assertEqual(watcher.receive(), (0, 2, body))
                    self.assertEqual(watcher.receive(), (0, 3, p.activity))
                    p.identity = body
                if code == 21:
                    available = {v for v, in struct.iter_unpack('<H', body[3:])}
                    if index+1 < len(keys):
                        self.assertIn(keys[index+1], available)
                    break
            if q['reward_type'] != 'item':
                self.assertTrue({2, 19, 37} <= set(codes))
                request(36, key, finish, False)
        self.assertEqual(dict(db.execute('SELECT skill_id,level FROM character_skills WHERE character_id=?', (cid,))),
                         skills(job, expected))
        self.assertEqual(identity(p.identity)[:2], (job, expected))
        self.assertEqual(db.execute('SELECT grow_type FROM characters WHERE character_id=?', (cid,)).fetchone(), (expected,))
        self.assertEqual(db.execute('SELECT win_points FROM character_progress WHERE character_id=?',
                                    (cid,)).fetchone(), (9300 if level == 48 else 10000,))
        for member in (p, watcher):
            self.command(member, 13)
            for peer in (watcher, p):
                self.read(peer, 9)
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, bytes([1, 0])))
        self.assertEqual(watcher.receive(), (0, 6, struct.pack('<H', p.actor)))

    def panels(self, job, slots, mask):
        """同一客户端依次切换当前职业的各个分支，核对选角与个人信息。"""
        events = [dict(type='wait_server'), dict(type='checkpoint', name='roster')]
        for index, (slot, growth) in enumerate(slots):
            if index:
                events.extend([dict(type='key', key='Escape'), dict(type='key', key='Escape'),
                               dict(type='click', control='system:character'), dict(type='wait_server')])
            events.extend([dict(type='click', control=f'character-{slot}'), dict(type='key', key='Enter'),
                           dict(type='wait_server'), dict(type='tick', milliseconds=20),
                           dict(type='tick', milliseconds=500), dict(type='key', key='M'),
                           dict(type='checkpoint', name=str(slot), screenshot=str(self.root/f'{slot}-{mask}.png'))])
        report, _ = self.ui(events, f'panel-{job}-{mask}')
        roster = report['checkpoints']['roster']
        labels = dict(zip(roster['control_names'], roster['ui']['states']))
        for slot, growth in slots:
            self.assertEqual(labels[f'character-level-{slot}']['text'], title(job, growth | mask))
            self.check_panel(job, growth | mask, report['checkpoints'][str(slot)], self.root/f'{slot}-{mask}.png')

    def check_panel(self, job, growth, panel, screenshot):
        """检查城镇角色和个人信息首帧。"""
        expected = title(job, growth)
        states = dict(zip(panel['control_names'], panel['ui']['states']))
        self.assertEqual(states['personal:job']['text'], f'[{expected}]')
        self.assertEqual(panel['active_character']['status']['attributes']['grow_type'], growth & 15)
        paths = {name: p['parameters'].get('path', '') for name, p in
                 zip(panel['control_names'], panel['ui']['parameters']) if isinstance(p['parameters'], dict)}
        portrait = [p for n,p in paths.items() if n.startswith('personal:appearance:') and '/growtype/' in p]
        town = [p for n,p in paths.items() if n.startswith('appearance-') and '/growtype/' in p]
        key = job, growth & 15
        effects = {(0,2): 'soulbringer', (1,1): 'nenmaster', (3,1): 'elementalmaster',
                   (2,3): 'mechanicstay', (5,3): 'mechanicstay', (4,1): 'crusader', (4,3): 'exorcist/'}
        if key in effects:
            self.assertFalse(portrait)
            self.assertTrue(any(effects[key] in p.lower() for p in paths.values()), (key, expected))
        else:
            self.assertTrue(portrait, key)
            self.assertEqual([p.split('/growtype/')[1].split('/')[0] for p in portrait],
                             [p.split('/growtype/')[1].split('/')[0] for p in town])
        if os.environ.get('DNF_CAREER_REPORT'):
            folder = characters.ROOT/'artifacts/career'
            folder.mkdir(parents=True, exist_ok=True)
            stem = f'{job}-{growth}'
            (folder/(stem+'.png')).write_bytes(screenshot.read_bytes())
            (folder/(stem+'.json')).write_text(json.dumps(dict(name=expected, portrait=portrait, town=town),
                                                          ensure_ascii=False, indent=2), 'utf8')

    def run_job(self, job):
        """同一角色从空记录推进到觉醒，检查持久化完成集及重选身份。"""
        _, rows, routes, _, _ = source()
        self.player = self.peer()
        self.player.roster()
        self.watcher = party.PartyTests.player(self, '旁观者')
        self.gate = presence.position(474, 326, 2)
        self.street = self.cross(self.watcher, self.gate, 0, 785, 158)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            cases = []
            for growth in range(1, 5):
                if (job, growth) not in routes:
                    continue
                order = routes[job, growth]
                split = next(i+1 for i, k in enumerate(order) if rows[k]['reward_type'] == 'grow type')
                self.assertEqual(rows[order[split-1]]['reward'], [growth])
                self.assertEqual(rows[order[0]]['levels'][0], 18)
                self.assertEqual(rows[order[split]]['levels'][0], 48)
                self.assertEqual(sum(rows[k]['kind'] == 'seeking' and rows[k]['data'] == [2, 700]
                                     for k in order[split:]), 1)
                name = '路线' + '甲乙丙丁'[growth-1]
                self.assertEqual(self.player.create(name, job)[0], bytes([1]))
                cid, slot = db.execute('SELECT character_id,slot_index FROM characters WHERE name=?', (name,)).fetchone()
                cases.append((cid, slot, growth, order, split))
            slots = [(slot, growth) for _, slot, growth, _, _ in cases]
            for cid, slot, growth, order, split in cases:
                self.stage(db, cid, slot, job, growth, 18, order[:split])
            self.panels(job, slots, 0)
            for cid, slot, growth, order, split in cases:
                keys = order[split:]
                # 5337 为女枪炮师的可重复补做任务。完成一次后仍可按 5336 觉醒。
                if keys[-1] == 5336:
                    keys = (*keys[:-1], 5337, keys[-1])
                self.stage(db, cid, slot, job, growth, 48, keys)
                self.assertEqual({k for k, in db.execute('SELECT quest_id FROM character_completed_quests WHERE character_id=?',
                                                         (cid,))}, set(order))
                self.player.roster()
            self.panels(job, slots, 16)
            self.assertEqual(db.execute('SELECT win_points FROM character_progress JOIN characters USING(character_id) '
                                        'WHERE name LIKE ?', ('路线%',)).fetchall(), [(9300,)] * len(slots))

    def test_mentor_above_recommended_level(self):
        """34 级未转职鬼剑士从赫顿玛尔走到 G.S.D，核对账号筛选并从列表接取。"""
        from test_npc import ENTER, click
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('导师核对')[0], b'\1')
        p.close()
        path = self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=34')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')
            db.execute('INSERT INTO character_area SELECT character_id,2,2,846,271,5 FROM characters')
            db.execute('INSERT INTO character_quests SELECT character_id,501,1 FROM characters')
        walk = ENTER + presence.enter_street() + presence.walk('Down', 550) + presence.walk('Right', 2700)
        walk += [dict(type='tick', milliseconds=300)]
        menu = walk + click(440, 286) + [dict(type='click', control='npc:quest')]
        toggle = dict(type='click', control='quest:all')
        config = self.root/'DNF.cfg'
        config.write_text('[ID other]\nSHOW ALL QUEST=0\n', encoding='utf-16')

        def check(point, checked):
            """核对头顶图标、勾选状态及四条不同职业的可点击行。"""
            states = dict(zip(point['control_names'], point['ui']['states']))
            self.assertTrue(any(n.startswith('npc-mark:7:') and n.endswith(':face:7') for n in states))
            self.assertEqual(states['quest:all']['checked'], checked)
            for key in (801, 804, 807, 832):
                self.assertEqual(f'quest:row:{key}' in states, checked)

        # 第一次从紫色转职标志进入，关闭转职教学。重登后通过导师主体菜单检查同一列表。
        icon = walk + click(448, 194) + [dict(type='key', key='Escape'), dict(type='key', key='Enter'),
                                       dict(type='wait_server')]
        wait = dict(type='wait_server')
        first, _ = self.ui(icon + [dict(type='checkpoint', name='opened'), toggle, wait], 'mentor-filter')
        check(first['checkpoints']['opened'], True)
        check(first, False)
        self.assertIn('SHOW ALL QUEST=0', config.read_text('utf-16').split('[ID test]')[1])
        # 清除临时目录内本账号的本地设置，复查通知 187 能独立恢复勾选值。
        with closing(mysql_database.Session(path)) as db:
            before = db.execute('SELECT settings FROM game_options WHERE settings IS NOT NULL').fetchone()[0]
            self.assertEqual(struct.unpack_from('<I', before, 68)[0], 0)
        config.write_text('[ID other]\nSHOW ALL QUEST=0\n', encoding='utf-16')
        second, _ = self.ui(menu + [dict(type='checkpoint', name='restored'), toggle, wait], 'mentor-all')
        check(second['checkpoints']['restored'], False)
        check(second, True)
        self.assertIn('[ID other]\nSHOW ALL QUEST=0', config.read_text('utf-16'))
        with closing(mysql_database.Session(path)) as db:
            after = db.execute('SELECT settings FROM game_options WHERE settings IS NOT NULL').fetchone()[0]
            self.assertEqual(after, before[:68] + struct.pack('<I', 1) + before[72:])
        events = menu + [dict(type='checkpoint', name='offers', screenshot=str(self.root/'offers.png')),
                         dict(type='click', control='quest:row:804'), dict(type='key', key='Escape'),
                         dict(type='click', control='quest:accept'), dict(type='wait_server')]
        result, picture = self.ui(events, 'mentor-accepted')
        check(result['checkpoints']['offers'], True)
        self.assertIn('game-window:active:row:804', result['control_names'])
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual({k for k, in db.execute('SELECT quest_id FROM character_quests')}, {501, 804})
        if os.environ.get('DNF_CAREER_REPORT'):
            folder = characters.ROOT/'artifacts/career'
            folder.mkdir(parents=True, exist_ok=True)
            (folder/'mentor-after.png').write_bytes((self.root/'offers.png').read_bytes())
            (folder/'mentor-accepted.png').write_bytes(picture.read_bytes())

    def test_win_points_boundary(self):
        """单独用漫游枪手觉醒首任务验证不足 700 时拒绝，恰好 700 时扣至零。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('胜点核对', 2)[0], b'\1')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('UPDATE characters SET level=48,grow_type=1')
                db.execute('UPDATE character_progress SET win_points=699')
            self.select(p, 0)
            key = struct.pack('<H', 929)
            p.send(33, key)
            self.assertEqual(p.receive()[2][:3], b'\1' + key)
            finish = key + struct.pack('<HH', 0, 1)
            p.send(36, finish)
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[0]), (1, 36, 0))
            # 频道持有选角时的背包快照，退出角色后再准备恰好够交付的余额。
            p.send(7)
            self.assertEqual(p.receive(), (1, 7, b'\1\0'))
            with db:
                self.assertEqual(db.execute('UPDATE character_progress SET win_points=700 WHERE win_points=699').rowcount, 1)
            p.roster()
            self.select(p, 0)
            for op, data in [(35, key + bytes(1)), (36, finish)]:
                p.send(op, data)
                kind, code, body = p.receive()
                self.assertEqual((kind, code, body[:3]), (1, op, b'\1' + key))
            self.assertEqual(db.execute('SELECT win_points FROM character_progress').fetchone(), (0,))


    def test_swordman(self):
        """鬼剑士四条路线。"""
        self.run_job(0)

    def test_fighter(self):
        """格斗家四条路线。"""
        self.run_job(1)

    def test_gunner(self):
        """男枪手四条路线。"""
        self.run_job(2)

    def test_mage(self):
        """魔法师四条路线。"""
        self.run_job(3)

    def test_priest(self):
        """圣职者三条路线。"""
        self.run_job(4)

    def test_at_gunner(self):
        """女枪手四条路线。"""
        self.run_job(5)
