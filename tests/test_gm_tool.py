"""用独立 Python HTTP、游戏协议、SQLite 和离屏浏览器验证本地 GM Tool。"""
from contextlib import closing
import http.client
import json
import queue
import sqlite3
import struct
import subprocess
import threading
import unittest
from urllib.parse import urlsplit, parse_qs

import test_characters as characters
import test_party as parties
import test_town_presence as town
from test_ui_runtime import png


class GmTool(unittest.TestCase):
    """每项独占临时数据库与随机端口，不接触运行目录中的用户账号。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    player = parties.PartyTests.player
    select = town.TownPresence.select
    gate = parties.PartyTests.gate
    command = parties.PartyTests.command
    read = parties.PartyTests.read

    @classmethod
    def setUpClass(cls):
        """普通 workspace 不启用本地管理时跳过，专项验证要求先构建前后端。"""
        help_text = subprocess.check_output([str(characters.SERVER), '--help'], text=True, encoding='utf8')
        if '--gm-api-listen' not in help_text:
            raise unittest.SkipTest('build dnf-server --features gm-api first')

    def start(self):
        """后台收集启动日志，超时和初始化失败不会堵塞测试进程。"""
        self.lines = queue.Queue()
        self.errors = self.root/'server.log'
        self.error_stream = self.errors.open('w', encoding='utf8')
        self.process = subprocess.Popen([str(characters.SERVER), '--listen', '127.0.0.1:0',
            '--database', str(self.root/'characters.sqlite'), '--gm-api-listen', '127.0.0.1:0'],
            cwd=characters.ROOT, stdout=subprocess.PIPE, stderr=self.error_stream,
            text=True, encoding='utf8')

        def collect():
            """只读取本测试进程的管道，避免监听或终止其他开发实例。"""
            for line in self.process.stdout:
                self.lines.put(line)
            self.lines.put(None)
        self.reader = threading.Thread(target=collect, daemon=True)
        self.reader.start()
        gm = ready = None
        while not (gm and ready):
            line = self.lines.get(timeout=60)
            if line is None:
                self.fail(self.errors.read_text('utf8'))
            value = json.loads(line)
            gm = value.get('gm_api', gm)
            ready = value.get('listening', ready)
        host, port = ready.rsplit(':', 1)
        self.address = host, int(port)
        self.url = gm
        target = urlsplit(gm)
        self.http_address = target.hostname, target.port
        self.origin = f'{target.scheme}://{target.netloc}'
        self.token = parse_qs(target.fragment)['token'][0]

    def stop(self):
        """先回收频道和日志线程，再释放临时数据库文件。"""
        if self.process:
            characters.CharacterTests.stop(self)
            self.reader.join(timeout=5)
        if hasattr(self, 'error_stream'):
            self.error_stream.close()

    def http(self, path, body=None, token=True, method='POST', headers=None):
        """独立构造请求；返回完整状态、头与正文，测试不会自动重试写入。"""
        fields = {'Content-Type': 'application/json'}
        if token:
            fields['X-GM-Token'] = self.token
        fields.update(headers or {})
        connection = http.client.HTTPConnection(*self.http_address, timeout=30)
        try:
            connection.request(method, path, None if body is None else json.dumps(body, ensure_ascii=False).encode('utf8'), fields)
            response = connection.getresponse()
            return response.status, dict(response.getheaders()), response.read()
        finally:
            connection.close()

    def api(self, name, body, status=200):
        """所有业务 API 都必须返回 JSON，错误状态也不能改成成功正文。"""
        code, _, raw = self.http('/api/'+name, body)
        self.assertEqual(code, status, raw.decode('utf8', 'replace'))
        return json.loads(raw)

    def rows(self):
        """读取本实例当前全部少量角色，返回实际主键而不猜测账号自增值。"""
        return self.api('characters', {})['rows']

    def award(self, character, kind, status=200, **values):
        """发放绑定主键，不能以重名或列表索引替代角色身份。"""
        return self.api('award', dict(character_id=character, action=dict(kind=kind, **values)), status)

    def test_queries_and_http_boundary(self):
        """账号分页、字符搜索、口令不泄漏、令牌、同源、Host 与静态路径边界。"""
        self.player('管理查询甲', enter=False)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            for index in range(55):
                db.execute('INSERT INTO accounts(account_name,password) VALUES(?,?)', (f'查询{index:02}', 'query-only'))
        page = self.api('accounts', dict(q='查询'))
        self.assertEqual((page['total'], len(page['rows'])), (55, 50))
        self.assertEqual(len(self.api('accounts', dict(q='查询', page=1))['rows']), 5)
        self.assertEqual(set(page['rows'][0]), {'id', 'name', 'characters'})
        self.assertEqual(self.api('accounts', dict(q="%' OR 1=1"))['total'], 0)
        row, = self.rows()
        self.assertEqual(self.api('characters', dict(account_id=row['account_id']))['rows'][0]['name'], '管理查询甲')
        self.assertEqual(self.api('characters', dict(account_id=999999))['total'], 0)
        self.assertEqual(self.http('/api/accounts', {}, token=False)[0], 401)
        self.assertEqual(self.http('/api/accounts', {}, headers={'Host': 'untrusted.local'})[0], 403)
        self.assertEqual(self.http('/api/accounts', {}, headers={'Origin': 'http://untrusted.local'})[0], 400)
        self.assertEqual(self.http('/api/accounts', {}, headers={'Content-Type': 'text/plain'})[0], 400)
        self.assertEqual(self.http('/../Cargo.toml', method='GET')[0], 404)
        code, headers, body = self.http('/', method='GET')
        self.assertEqual(code, 404)
        self.assertNotIn(b'<html', body)
        self.assertIn("frame-ancestors 'none'", headers['Content-Security-Policy'])

    def test_offline_progress_and_initial_skills(self):
        """首次选角前发放不会吞掉 CHR 初始技能，Lv 仍走经验表与 SP 奖励。"""
        account = self.player('管理离线甲', enter=False)
        row, = self.rows()
        self.award(row['id'], 'experience', amount=999)
        row, = self.rows()
        self.assertEqual((row['level'], row['experience'], row['skill_points']), (1, 999, 0))
        self.award(row['id'], 'experience', amount=1)
        self.award(row['id'], 'skill_points', amount=17)
        self.award(row['id'], 'level', level=3)
        row, = self.rows()
        self.assertEqual((row['level'], row['experience'], row['skill_points']), (3, 2653, 78))
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            skills = db.execute('SELECT skill_id,level FROM character_skills WHERE character_id=? ORDER BY skill_id', [row['id']]).fetchall()
            self.assertTrue(skills)
            before = db.execute('SELECT * FROM character_progress').fetchall()
            self.award(row['id'], 'skill_points', amount=65535, status=400)
            self.award(row['id'], 'level', level=61, status=400)
            self.award(row['id'], 'level', level=2, status=400)
            self.award(row['id'], 'experience', amount=-1, status=400)
            self.assertEqual(db.execute('SELECT * FROM character_progress').fetchall(), before)
        peer = self.peer(False)
        peer.send(0)
        peer.send(1, bytes(2)+characters.wire_string(account)+characters.wire_string(characters.FIXTURE_PASSWORD))
        self.assertEqual(peer.receive()[2][0], 1)
        peer.roster()
        self.select(peer, 0)
        self.assertTrue(self.rows()[0]['online'])

    def test_online_notifications_and_state(self):
        """在线通过角色线程同步 NOTI37、身份和 NOTI14，选图时拒绝变更。"""
        peer = self.player('管理在线甲')
        row, = self.rows()
        self.award(row['id'], 'experience', amount=1000)
        self.assertEqual(peer.receive(), (0, 37, struct.pack('<BIIIHII', 2, 1000, 0, 0, 30, 0, 0)))
        self.assertEqual(peer.receive()[:2], (0, 2))
        self.assertEqual(peer.receive()[:2], (0, 2))
        self.award(row['id'], 'skill_points', amount=9)
        self.assertEqual(peer.receive(), (0, 37, struct.pack('<BIIIHII', 2, 1000, 0, 0, 39, 0, 0)))
        self.award(row['id'], 'item', id=1110, amount=7)
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, body[:3]), (0, 14, b'\0\1\0'))
        self.assertEqual(struct.unpack_from('<HII', body, 3), (41, 1110, 7))
        self.gate(peer)
        self.command(peer, 15)
        # 原 CMD15 的成功结果由 command 消费，后续无地图选择前不能提交本地奖励。
        result = self.award(row['id'], 'skill_points', amount=1, status=400)
        self.assertIn('角色不在城镇', result['error'])

    def test_items_atomicity_and_expiration(self):
        """普通物品按原栈上限拆分，装备满容量回滚，装扮选择和到期时间被保留。"""
        self.player('管理背包甲', enter=False)
        row, = self.rows()
        self.award(row['id'], 'item', id=1110, amount=999)
        self.award(row['id'], 'item', id=1110, amount=5)
        self.award(row['id'], 'item', id=27900, amount=1, seed=123)
        self.award(row['id'], 'item', id=39000, amount=1, selection=1)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            stacks = db.execute('SELECT slot,additional FROM character_items WHERE item_id=1110 ORDER BY slot').fetchall()
            self.assertEqual(sum(n for _, n in stacks), 1004)
            self.assertEqual(db.execute('SELECT space,slot,additional FROM character_items WHERE item_id=27900').fetchone(), (0, 9, 123))
            self.assertEqual(db.execute('SELECT space,slot,durability FROM character_items WHERE item_id=39000').fetchone(), (1, 0, 1))
            before = db.execute('SELECT * FROM character_items ORDER BY space,slot').fetchall()
            self.award(row['id'], 'item', id=27900, amount=32, status=400)
            self.award(row['id'], 'item', id=39000, amount=1, selection=65535, status=400)
            self.award(row['id'], 'item', id=0xffffffff, amount=1, status=400)
            self.assertEqual(db.execute('SELECT * FROM character_items ORDER BY space,slot').fetchall(), before)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,expires_at,acquired_at) VALUES(?,1,1,39000,1,1)', [row['id']])
        self.award(row['id'], 'item', id=39000, amount=1)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT slot FROM character_items WHERE space=1 ORDER BY slot').fetchall(), [(0,),(1,),(2,)])
            self.assertEqual(db.execute('SELECT expires_at FROM character_items WHERE space=1 AND slot=1').fetchone(), (1,))

    def test_online_stale_growth_rollback(self):
        """未同步的转职变更必须先走现有成长同步，不能由 SP 通知覆盖旧会话身份。"""
        self.player('管理成长甲')
        row, = self.rows()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET grow_type=1 WHERE character_id=?', [row['id']])
        result = self.award(row['id'], 'skill_points', amount=5, status=400)
        self.assertIn('角色资料正在变更', result['error'])
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT skill_points FROM character_progress WHERE character_id=?', [row['id']]).fetchone(), (0,))

    def test_catalog_and_native_preview(self):
        """检索真实 PVF，图标和物品说明由原字体绘制器生成完整 PNG。"""
        self.player('管理详情甲', enter=False)
        character = self.rows()[0]['id']
        result = self.api('items', dict(q='27900'))
        item = next(row for row in result['rows'] if row['id'] == 27900)
        self.assertTrue(item['name'])
        self.assertEqual(item['kind'], '[weapon]')
        self.assertTrue(item['grantable'])
        dimensions = []
        for name in ('icon', 'item-info'):
            code, headers, raw = self.http('/api/'+name, dict(id=27900, character_id=character))
            self.assertEqual(code, 200, raw.decode('utf8', 'replace'))
            self.assertEqual(headers['Content-Type'], 'image/png')
            path = self.root/(name+'.png')
            path.write_bytes(raw)
            width, height, rows = png(path)
            dimensions.append((width, height))
            colors = {line[i:i+3] for line in rows for i in range(0, len(line), 3)}
            self.assertGreater(len(colors), 1)
        self.assertEqual(dimensions[0], (28, 28))
        self.assertGreaterEqual(dimensions[1][0], 180)
        self.assertGreater(dimensions[1][1], 100)

    def test_item_type_filter_and_pagination(self):
        """类型与关键词在分页前共同过滤，完整类型目录在空结果时仍然返回。"""
        all_items = self.api('items', {})
        kinds = all_items['kinds']
        self.assertEqual(kinds, sorted(set(kinds)))
        self.assertIn('[weapon]', kinds)
        self.assertIn('[material]', kinds)
        first = self.api('items', dict(kind='[weapon]'))
        second = self.api('items', dict(kind='[weapon]', page=1))
        self.assertGreater(first['total'], first['page_size'])
        self.assertEqual(first['total'], second['total'])
        for page in (first, second):
            self.assertTrue(page['rows'])
            self.assertTrue(all(row['kind'] == '[weapon]' for row in page['rows']))
            self.assertEqual(page['kinds'], kinds)
        self.assertFalse({row['id'] for row in first['rows']} & {row['id'] for row in second['rows']})
        exact = self.api('items', dict(q='27900', kind='[weapon]'))
        self.assertEqual([row['id'] for row in exact['rows']], [27900])
        empty = self.api('items', dict(q='27900', kind='[material]'))
        self.assertEqual((empty['rows'], empty['total'], empty['kinds']), ([], 0, kinds))
        self.assertEqual(self.api('items', dict(kind='unknown'))['total'], 0)
        self.assertEqual(self.api('items', dict(kind=''))['total'], all_items['total'])

    def test_material_expiration_and_split(self):
        """逐页核对材料类型和发放资格，历史活动物品保留预览，实际发放拒绝过期编号。"""
        self.player('管理材料甲', enter=False)
        character = self.rows()[0]['id']
        for kind, count, expired in [('[material]', 376, 30), ('[material expert job]', 142, 0),
                                     ('[quest]', 395, 0)]:
            first = self.api('items', dict(kind=kind))
            self.assertEqual(first['total'], count)
            rows = list(first['rows'])
            for page in range(1, (count + first['page_size'] - 1) // first['page_size']):
                rows.extend(self.api('items', dict(kind=kind, page=page))['rows'])
            self.assertEqual(len({row['id'] for row in rows}), count)
            self.assertEqual(sum(not row['grantable'] for row in rows), expired)
        for name in ('icon', 'item-info'):
            code, _, raw = self.http('/api/' + name, dict(id=7441, character_id=character))
            self.assertEqual(code, 200)
            self.assertTrue(raw.startswith(b'\x89PNG'))
        self.award(character, 'item', id=7441, amount=1, status=400)
        self.award(character, 'item', id=7454, amount=99)
        self.award(character, 'item', id=7454, amount=3)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items ORDER BY slot')
                             .fetchall(), [(73, 7454, 100), (74, 7454, 2)])

    def test_all_supported_inventory_groups(self):
        """逐项从真实 PVF 选取材料、任务、徽章、宠物消耗品及宠物装备核对分栏。"""
        self.player('管理分栏甲', enter=False)
        character = self.rows()[0]['id']
        expected = [('[material]',0,73,True), ('[material expert job]',0,137,True),
                    ('[quest]',0,105,True), ('[avatar jewel]',0,169,True),
                    ('[feed]',7,189,True), ('[artifact red]',7,140,False)]
        for kind, space, slot, stackable in expected:
            rows = self.api('items', dict(q=kind))['rows']
            item = next(row for row in rows if row['kind'] == kind and row['grantable']
                        and row['path'].startswith('stackable/') == stackable)
            self.award(character, 'item', id=item['id'], amount=1)
            with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
                self.assertEqual(db.execute('SELECT space,slot FROM character_items WHERE item_id=?', [item['id']]).fetchone(), (space,slot), kind)
        # 补充已有快捷物品堆叠；新增物品仍分配到物品页，不自动占用快捷栏。
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(?,0,3,1110,997)', [character])
        self.award(character, 'item', id=1110, amount=5)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT slot,additional FROM character_items WHERE item_id=1110 ORDER BY slot').fetchall(), [(3,1000),(41,2)])


if __name__ == '__main__':
    unittest.main()
