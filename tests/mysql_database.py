"""频道与 Rust 回归共用正式 MySQL 建库脚本，每个用例独占一个随机库。"""
from contextlib import ExitStack, contextmanager
from pathlib import Path
import sys

import pymysql

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from migrate_mysql import isolated_database
import mysql_local


# 只允许访问本进程创建且尚未释放的临时配置，拒绝误传正式存档路径。
_active = {}


@contextmanager
def database(path):
    """把受限游戏账号的配置放在测试目录，以便频道重启和读取相邻配置。"""
    path = Path(path).resolve()
    with isolated_database() as (config, name):
        with path.open('xb') as output:
            mysql_local.restrict_access(path)
            output.write(config.read_bytes())
        _active[path] = (config, name)
        try:
            yield path
        finally:
            del _active[path]
            path.unlink(missing_ok=True)


def setup(case, *, tutorial_completed=False, daily_items_claimed=False):
    """普通测试和手动调用 setUp 的回放都通过 tearDown 回收独立库。"""
    case.mysql = ExitStack()
    path = case.mysql.enter_context(database(case.root / 'characters.json'))
    if tutorial_completed:
        ddl(path, "CREATE TRIGGER fixture_completed_tutorial BEFORE INSERT "
                  "ON characters FOR EACH ROW SET NEW.tutorial_completed=1")
    if daily_items_claimed:
        # 仅给需要固定初始背包的用例预置领取日，保留正式取时和选角检查。
        ddl(path, "CREATE TRIGGER fixture_claimed_tickets AFTER INSERT ON characters FOR EACH ROW "
                  "INSERT INTO character_daily_items(character_id,item_id,refresh_day) "
                  "VALUES(NEW.character_id,4183,(UNIX_TIMESTAMP()+7200) DIV 86400)")
    return path, _fixture(path)[1]


def _fixture(path):
    """校验测试库归属，连接始终使用夹具持有的原始配置。"""
    return _active[Path(path).resolve()]


def admin(path):
    """仅给建触发器和结构变更的夹具使用，频道始终以游戏账号运行。"""
    return mysql_local.connect(database=_fixture(path)[1], autocommit=True)


class Cursor(pymysql.cursors.Cursor):
    """统一多行断言类型，不对 MySQL 的字段值做转换。"""

    def fetchall(self):
        """以列表返回剩余的行。"""
        return list(super().fetchall())


class Session:
    """在独立连接上读取最新提交的结果，显式事务用于成组准备数据。"""

    def __init__(self, path):
        """与服务端保持相同的排序规则、时区和更新行数语义。"""
        config, _ = _fixture(path)
        self.db = mysql_local.connect(
            config, cursorclass=Cursor, autocommit=True, binary_prefix=True,
            client_flag=pymysql.constants.CLIENT.FOUND_ROWS,
            init_command="SET time_zone='+00:00',SESSION innodb_lock_wait_timeout=5",
            collation='utf8mb4_0900_bin',
        )

    def __enter__(self):
        """显式启动一次事务，事务外查询可观察到频道刚完成的提交。"""
        self.db.begin()
        return self

    def __exit__(self, kind, error, trace):
        """异常时撤销本批写入，连接由外层持有者关闭。"""
        if kind is None:
            self.commit()
        else:
            self.db.rollback()

    def commit(self):
        """允许需要在发送命令之前发布准备数据的夹具提前提交。"""
        self.db.commit()

    def close(self):
        """关闭当前观察连接。"""
        if self.db.open:
            self.db.close()

    def execute(self, sql, args=None):
        """调用驱动绑定测试参数，不重写业务 SQL 或吞掉 MySQL 错误。"""
        cursor = self.db.cursor()
        cursor.execute(sql if args is None else sql.replace('%', '%%').replace('?', '%s'), args)
        return cursor

    def executemany(self, sql, rows):
        """使用相同的参数绑定约定批量创建测试数据。"""
        cursor = self.db.cursor()
        cursor.executemany(sql.replace('%', '%%').replace('?', '%s'), list(rows))
        return cursor


def ddl(path, sql):
    """仅在当前用例的临时库执行结构变更，避免给游戏账号授予建表权限。"""
    with admin(path) as db, db.cursor() as cursor:
        cursor.execute(sql)


if __name__ == '__main__':
    # Rust 测试持有写端，测试退出或父进程意外关闭都会触发撤权和删库。
    with isolated_database() as (config, _):
        print(config, flush=True)
        sys.stdin.buffer.read()
