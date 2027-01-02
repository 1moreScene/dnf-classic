"""创建空白 MySQL 角色库，并为已有 MySQL 角色库提供增量升级。"""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import re
import secrets
import tempfile

from mysql_local import ADMIN, CONFIG, ROOT, connect, running

DDL = (ROOT / "crates/server/mysql.sql").read_text(encoding="utf-8")
TRADE_TABLES = {"auction_escrow": "seller", "auction_mail": "mail_id", "private_store_items": "character_id"}
# 版本 3 后增补的地下城表，新库与旧库使用同一份建表定义。
DUNGEON_TABLES = ("character_entry_usage", "tower_records", "tower_reward_runs", "character_daily_items")
# 按主表、子表顺序复用新库的建表语句，兼容只升级了其中一部分的角色库。
GUILD_TABLES = {"character_presence": "character_id", "guild_storage": "guild_id",
                "guild_storage_items": "slot", "guild_storage_log": "revision",
                "power_war_rounds": "channel", "power_war_members": "character_id",
                "power_war_hp": "hp_percent",
                "power_war_ranking": "channel", "power_war_messages": "place",
                "power_war_bonus": "channel",
                "character_power": "character_id", "power_war_guild_ranks": "guild_id",
                "power_war_ghosts": "revive_at", "character_power_status": "points_day"}
# 好友和黑名单相互解除，复用 blacklist_upgrade.sql 以便已存在黑名单的旧库也能补齐好友表。
BLACKLIST_TABLES = {"account_blacklist": "account_id", "character_blacklist_reputation": "character_id",
                    "character_friends": "character_id"}
# 师徒贡献关联已建立的师徒关系，补表时先建立关系表再建立贡献表。
MENTOR_TABLES = {"mentor_activity": "character_id", "mentor_relations": "student_id",
                 "mentor_contributions": "student_id", "mentor_daily_fatigue": "character_id",
                 "mentor_account_fatigue": "account_id"}
GUILD_COLUMNS = {"joined_at": "BIGINT NOT NULL DEFAULT 0", "memo": "VARCHAR(20) NOT NULL DEFAULT ''"}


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


def ensure_dungeon_schema(admin, config):
    """只给已登记的版本 3 角色库补加交易、副本、每日补发、宠物、账号权限、公会、势力战、好友、黑名单与师徒字段或表。"""
    with connect(config) as db, db.cursor() as cur:
        cur.execute("SELECT @@server_uuid,DATABASE(),version FROM schema_version")
        server, name, version = cur.fetchone()
        if version != 3 or cur.fetchone() is not None:
            raise ValueError("项目角色库版本不匹配")
        cur.execute("SELECT table_name,column_name FROM information_schema.columns "
                    "WHERE table_schema=DATABASE() AND table_name IN %s", (("accounts", "character_creatures", "creature_feed_effects", "guilds", "guild_members", *BLACKLIST_TABLES, *DUNGEON_TABLES, *TRADE_TABLES, *GUILD_TABLES, *MENTOR_TABLES),))
        columns = set(cur.fetchall())
    if ("accounts", "account_id") not in columns:
        raise ValueError("缺少账号表，未修改存档")
    account = ("accounts", "gm_enabled") not in columns
    missing = [table for table in DUNGEON_TABLES if (table, "character_id") not in columns]
    missing.extend(table for table, key in (TRADE_TABLES | GUILD_TABLES | MENTOR_TABLES).items() if (table, key) not in columns)
    if ("character_creatures", "creature_uid") not in columns:
        raise ValueError("缺少宠物实例表，未修改存档")
    nickname = ("character_creatures", "name") not in columns
    if ("creature_feed_effects", "creature_uid") not in columns:
        missing.append("creature_feed_effects")
    guild = [field for field in GUILD_COLUMNS if ("guild_members", field) not in columns]
    old_guild = ("guilds", "address") in columns
    blacklist = any((table, key) not in columns for table, key in BLACKLIST_TABLES.items())
    if not account and not missing and not nickname and not guild and not old_guild and not blacklist:
        return
    with connect(admin, database=name) as db, db.cursor() as cur:
        cur.execute("SELECT @@server_uuid,DATABASE(),version FROM schema_version")
        if cur.fetchall() != ((server, name, version),):
            raise ValueError("管理连接与存档不匹配，未修改存档")
        cur.execute("SET SESSION lock_wait_timeout=5")
        if account:
            cur.execute("ALTER TABLE accounts ADD COLUMN gm_enabled BIGINT NOT NULL DEFAULT 0 "
                        "CHECK(gm_enabled IN (0,1))")
        if nickname:
            cur.execute("ALTER TABLE character_creatures ADD COLUMN name VARCHAR(30) NOT NULL DEFAULT ''")
        if guild:
            cur.execute("ALTER TABLE guild_members " + ", ".join(
                f"ADD COLUMN {field} {GUILD_COLUMNS[field]} INVISIBLE" for field in guild))
        if old_guild:
            cur.execute((ROOT / "crates/server/guild_name_upgrade.sql").read_text(encoding="utf-8"))
        if blacklist:
            upgrade = (ROOT / "crates/server/blacklist_upgrade.sql").read_text(encoding="utf-8")
            for sql in upgrade.split(';'):
                if sql.strip():
                    cur.execute(sql)
        for table in missing:
            cur.execute(next(sql.strip() for sql in re.split(r"\n\n(?=CREATE )", DDL)
                             if sql.startswith(f"CREATE TABLE {table} ")))


def create_database(admin, name):
    """按正式建表脚本初始化新库，同名库由 MySQL 拒绝，绝不覆盖已有角色。"""
    with connect(admin, database=None) as db:
        initialize_database(db, name)


def initialize_database(db, name):
    """在已核验的同一管理连接上新建库、表和触发器，最后写入版本号。"""
    if not re.fullmatch(r"[a-z][a-z0-9_]{0,63}", name):
        raise ValueError("无效库名")
    with db.cursor() as cur:
        cur.execute(f"CREATE DATABASE {name} CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin")
        db.select_db(name)
        for sql in re.split(r"\n\n(?=CREATE )", DDL):
            cur.execute(sql.strip())
        cur.execute("INSERT INTO schema_version VALUES(3)")
        db.commit()


@contextmanager
def isolated_database():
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
        create_database(ADMIN, name)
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
    """命令行仅显式创建新库，已有库使用启动检查或独立升级脚本。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--admin", type=Path, default=ADMIN)
    parser.add_argument("--database", default="dnf_classic")
    parser.add_argument("--empty", action="store_true", required=True, help="创建空白 MySQL 角色库")
    args = parser.parse_args()
    create_database(args.admin, args.database)


if __name__ == "__main__":
    main()
