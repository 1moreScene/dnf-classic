"""使用独占临时 MySQL 库和受限账号，复用真实 TLS 和频道协议夹具。"""
from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import test_characters as chars
import test_party as party
sys.path.insert(0, str(chars.ROOT / "tools"))
from mysql_local import ADMIN, connect
from migrate_mysql import isolated_database


@contextmanager
def isolated(server=chars.SERVER, *, console=False):
    """只创建和删除本次随机命名的库，不向运行中的频道或存档库发送请求。"""
    with isolated_database() as (config, name):
        t = party.PartyTests()
        t.peers = []
        t.process = None
        t.temp = tempfile.TemporaryDirectory(dir=ADMIN.parent)
        t.root = Path(t.temp.name)
        t.config = config
        t.database = name
        with connect(database=name) as db, db.cursor() as cur:
            cur.execute("CREATE TRIGGER fixture_completed_tutorial BEFORE INSERT "
                        "ON characters FOR EACH ROW SET NEW.tutorial_completed=1")
        try:
            t.process = subprocess.Popen([str(server), "--listen", "127.0.0.1:0",
                                          "--database", str(t.config), *(["--console"] if console else [])],
                                         cwd=chars.ROOT, stdin=subprocess.PIPE if console else None,
                                         stdout=subprocess.PIPE, encoding="utf-8")
            host, port = json.loads(t.process.stdout.readline())["listening"].rsplit(":", 1)
            t.address = host, int(port)
            chars.register_fixture(t.address)
            yield t
        finally:
            if console and t.process and t.process.stdin:
                t.process.stdin.close()
            t.tearDown()


def loading_data(t, name):
    """读取指定账号对应的技能槽和货币，供原有加载校验夹具使用。"""
    with connect(t.config) as db, db.cursor() as cur:
        cur.execute("SELECT character_id,gold,revival_coins,win_points FROM character_progress "
                    "JOIN characters USING(character_id) WHERE name=%s", (name,))
        character, *currency = cur.fetchone()
        cur.execute("SELECT slot_index,skill_id,level FROM character_skills "
                    "JOIN character_skill_slots USING(character_id,skill_id) "
                    "WHERE character_id=%s AND level>0", (character,))
        return currency, list(cur.fetchall())
