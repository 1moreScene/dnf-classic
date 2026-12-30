"""从 SQLite 3 版存档的一致快照建立新库。拒绝覆盖、合并或删除已有库。"""
import argparse
from collections import Counter
from datetime import datetime
import json
from pathlib import Path
import re
import sqlite3

from contextlib import closing, contextmanager
import secrets
import tempfile

from mysql_local import ADMIN, CONFIG, ROOT, connect, restrict_access, running

DDL = (ROOT / "crates/server/mysql.sql").read_text(encoding="utf-8")
TABLES = re.findall(r"^CREATE TABLE (\w+)", DDL, re.M)
ROW_IDS = {"character_quests", "character_items", "character_pending_returns"}


def snapshot(path):
    """用备份 API 同时读取 WAL，避免只复制主文件漏掉已提交数据。"""
    folder = ROOT / "runtime/backups"
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    prefix = f"before-mysql-{datetime.now():%Y%m%d-%H%M%S-%f}-"
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)) as source:
        # 先独占创建并收紧空文件权限，之后才写入账号和角色数据。
        with tempfile.NamedTemporaryFile(dir=folder, prefix=prefix, suffix=".sqlite", delete=False) as output:
            backup = Path(output.name)
        restrict_access(backup)
        with closing(sqlite3.connect(backup)) as copy:
            source.backup(copy)
    print("SQLite backup", backup, flush=True)
    return backup


def check_source(db):
    """只迁移已完成项目升级的存档，未知表和损坏记录都中止。"""
    if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)] or db.execute(
            "PRAGMA foreign_key_check").fetchone():
        raise ValueError("SQLite 完整性检查失败")
    if db.execute("SELECT version FROM schema_version").fetchall() != [(3,)]:
        raise ValueError("请先用旧版服务端升级存档到版本 3")
    names = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    missing = set(TABLES) - names - {"gm_repeat_rewards", "character_entry_usage"}
    extra = names - set(TABLES) - {"sqlite_sequence"}
    if missing or extra:
        raise ValueError(f"缺少表 {missing} 或出现未知表 {extra}")
    return names


def transfer(source, cur, *, verify_only=False):
    """按外键顺序整批入库，提交前逐字段比对，包括重复行、空值、顺序键和 BLOB。"""
    names = check_source(source)
    counts = {}
    for table in TABLES:
        cur.execute(f"SELECT * FROM {table} LIMIT 0")
        columns = [v[0] for v in cur.description]
        ordinary_accounts = False
        if table in names:
            original = [v[1] for v in source.execute(f"PRAGMA table_info({table})")]
            if table == "accounts" and "gm_enabled" not in original:
                ordinary_accounts = True
                original.append("gm_enabled")
            if set(original) != set(columns):
                raise ValueError(f"{table} 字段不一致 {set(original) ^ set(columns)}")
        if table in ROW_IDS:
            columns.append("rowid")
        fields = ",".join(f"\x60{c}\x60" for c in columns)
        query = f"SELECT {fields} FROM {table}"
        read = query.replace("`gm_enabled`", "0 AS `gm_enabled`") if ordinary_accounts else query
        rows = source.execute(read).fetchall() if table in names else []
        if rows and not verify_only:
            values = ",".join(["%s"] * len(columns))
            cur.executemany(f"INSERT INTO {table} ({fields}) VALUES ({values})", rows)
        cur.execute(query)
        if Counter(rows) != Counter(cur.fetchall()):
            raise ValueError(f"{table} 校验失败")
        counts[table] = len(rows)
    print(json.dumps(counts), flush=True)
    print(f"Verified {len(counts)} tables, {sum(counts.values())} rows")


def expand_character_slots(admin, config):
    """仅放宽项目原有的十六槽检查。保留角色主键、外键、名称、职业及其他限制。"""
    with connect(config) as db, db.cursor() as cur:
        cur.execute("SELECT @@server_uuid,DATABASE(),version FROM schema_version")
        server, name, version = cur.fetchone()
        if version != 3 or cur.fetchone() is not None:
            raise ValueError("项目角色库版本不匹配")
    with connect(admin, database=name) as db, db.cursor() as cur:
        cur.execute("SELECT @@server_uuid,DATABASE(),version FROM schema_version")
        if cur.fetchall() != ((server, name, version),):
            raise ValueError("管理连接与存档不匹配，未修改存档")
        cur.execute("SELECT t.constraint_name,c.check_clause FROM information_schema.table_constraints t "
                    "JOIN information_schema.check_constraints c USING (constraint_schema,constraint_name) "
                    "WHERE t.table_schema=DATABASE() AND t.table_name='characters' AND t.constraint_type='CHECK'")
        slots = [(key, re.sub(r'[`\s()]', '', clause.lower())) for key, clause in cur.fetchall()
                 if 'slot_index' in clause.lower()]
        if len(slots) != 1 or not re.fullmatch(r'[a-zA-Z0-9_]+', slots[0][0]):
            raise ValueError("无法识别角色栏约束，未修改存档")
        key, bounds = slots[0]
        if bounds == 'slot_indexbetween0and19':
            return
        if bounds != 'slot_indexbetween0and15':
            raise ValueError("非项目原始角色栏约束，未修改存档")
        cur.execute("SET SESSION lock_wait_timeout=5")
        cur.execute(f"ALTER TABLE characters DROP CHECK `{key}`, "
                    "ADD CONSTRAINT characters_slot_capacity CHECK(slot_index BETWEEN 0 AND 19)")


def ensure_dimension_schema(admin, config):
    """只给已登记的同一台版本 3 MySQL 补加异界表和默认普通权限，不重写历史记录。"""
    with connect(config) as db, db.cursor() as cur:
        cur.execute("SELECT @@server_uuid,DATABASE(),version FROM schema_version")
        server, name, version = cur.fetchone()
        if version != 3 or cur.fetchone() is not None:
            raise ValueError("项目角色库版本不匹配")
        cur.execute("SELECT table_name,column_name FROM information_schema.columns "
                    "WHERE table_schema=DATABASE() AND table_name IN ('accounts','character_entry_usage')")
        columns = set(cur.fetchall())
    if ("accounts", "account_id") not in columns:
        raise ValueError("缺少账号表，未修改存档")
    account = ("accounts", "gm_enabled") not in columns
    usage = ("character_entry_usage", "character_id") not in columns
    if not account and not usage:
        return
    with connect(admin, database=name) as db, db.cursor() as cur:
        cur.execute("SELECT @@server_uuid,DATABASE(),version FROM schema_version")
        if cur.fetchall() != ((server, name, version),):
            raise ValueError("管理连接与存档不匹配，未修改存档")
        if account:
            cur.execute("ALTER TABLE accounts ADD COLUMN gm_enabled BIGINT NOT NULL DEFAULT 0 "
                        "CHECK(gm_enabled IN (0,1))")
        if usage:
            cur.execute(next(sql.strip() for sql in re.split(r"\n\n(?=CREATE )", DDL)
                             if sql.startswith("CREATE TABLE character_entry_usage ")))


@contextmanager
def source_database(path, verify_only):
    """连接目标库前检查只读快照，成功和异常退出都要释放 SQLite 文件。"""
    if not path:
        yield None
        return
    saved = path if verify_only else snapshot(path)
    with closing(sqlite3.connect(saved.resolve().as_uri() + "?mode=ro", uri=True)) as source:
        check_source(source)
        yield source


def migrate(admin, name, path=None, verify_only=False):
    """DDL 单独完成，建库时恢复历史自增上限。业务数据只提交一次。"""
    if not re.fullmatch(r"[a-z][a-z0-9_]{0,63}", name):
        raise ValueError("无效库名")
    with source_database(path, verify_only) as source, connect(admin, database=None) as db, db.cursor() as cur:
        if not verify_only:
            cur.execute(f"CREATE DATABASE {name} CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin")
        db.select_db(name)
        if not verify_only:
            for sql in re.split(r"\n\n(?=CREATE )", DDL):
                cur.execute(sql.strip())
            if source:
                for table, seq in source.execute("SELECT name,seq FROM sqlite_sequence"):
                    if table not in TABLES or seq < 0:
                        raise ValueError("无效自增序列")
                    cur.execute(f"ALTER TABLE {table} AUTO_INCREMENT={seq+1}")
        db.begin()
        if source:
            transfer(source, cur, verify_only=verify_only)
        elif not verify_only:
            cur.execute("INSERT INTO schema_version VALUES(3)")
        db.commit()
        if source:
            db.begin()
            transfer(source, cur, verify_only=True)
            cur.execute("SET SESSION information_schema_stats_expiry=0")
            cur.execute("SELECT table_name,auto_increment FROM information_schema.tables "
                        "WHERE table_schema=DATABASE() AND auto_increment IS NOT NULL")
            counters = dict(cur.fetchall())
            for table, seq in source.execute("SELECT name,seq FROM sqlite_sequence"):
                if counters.get(table, 0) <= seq:
                    raise ValueError(f"{table} 自增序号错误")
            print("AUTO_INCREMENT", counters)


@contextmanager
def isolated_database(source=None):
    """只在本项目的回环实例上建立临时测试库。凭据和授权随测试结束清理。"""
    if not running():
        raise RuntimeError("请先启动项目的 3308 实例")
    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    if (config["user"], config["host"], config["port"]) != ("dnf_game", "127.0.0.1", 3308):
        raise RuntimeError("测试仅使用本机项目专用账号")
    name = "dnf_test_" + secrets.token_hex(8)
    with tempfile.TemporaryDirectory(dir=ADMIN.parent) as folder, connect() as db, db.cursor() as cur:
        path = Path(folder) / "test.json"
        path.write_text(json.dumps(config | {"database": name}), encoding="utf-8")
        migrate(ADMIN, name, source)
        try:
            cur.execute("GRANT SELECT,INSERT,UPDATE,DELETE,CREATE TEMPORARY TABLES "
                        f"ON {name}.* TO 'dnf_game'@'127.0.0.1'")
            try:
                yield path, name
            finally:
                cur.execute(f"REVOKE ALL PRIVILEGES ON {name}.* FROM 'dnf_game'@'127.0.0.1'")
        finally:
            cur.execute(f"DROP DATABASE {name}")


def main():
    """支持空库安装、停服迁移和从备份独立复核。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--admin", type=Path, default=ADMIN)
    parser.add_argument("--database", default="dnf_classic")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--empty", action="store_true")
    group.add_argument("--source", type=Path)
    group.add_argument("--verify", type=Path)
    args = parser.parse_args()
    migrate(args.admin, args.database, args.source or args.verify, bool(args.verify))


if __name__ == "__main__":
    main()
