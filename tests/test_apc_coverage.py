"""在 Citris-60 原映像核对角色等级、装备增量和召唤物上限，再执行全表脚本回放。"""
import json
import os
import struct
import subprocess
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)

from test_monster_control import OriginalMaster

ROOT = Path(__file__).resolve().parents[1]


class NativeApc(unittest.TestCase):
    """使用实际职业虚表和 PE32 算式，只有外部读取、分配与属性保存用测试内存。"""

    def test_optional_fields(self):
        """89FC81 逐次比较胜点上下限，8A00E5 至 4D4473 保留原单精度参数。"""
        u = OriginalMaster()
        profile = 0x2060000
        c = u.cpu
        c.reg_write(UC_X86_REG_ESI, profile)
        for low, high, valid in [(4, 5, True), (3, 3, True), (5, 4, False), (0, -1, False)]:
            u.write(profile + 0x998, low)
            c.reg_write(UC_X86_REG_EAX, high & 0xffffffff)
            c.emu_start(0x89fc81, 0x89fc8d, count=2)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x89fc8d if valid else 0x8a0507)
        # 用 FLD 提供 899610 已经读完的实数。字段存储和紧凑记录复制都由原映像执行。
        c.mem_write(0x2070000, bytes.fromhex("d905 10000702"))
        c.mem_write(0x2070010, struct.pack("<f", 0.25))
        c.emu_start(0x2070000, 0x2070006, count=1)
        c.emu_start(0x8a00e5, 0x8a00eb, count=1)
        u.write(u.obj + 0x3114, profile)
        c.reg_write(UC_X86_REG_EBX, u.obj)
        c.reg_write(UC_X86_REG_EBP, u.stack)
        c.emu_start(0x4d445c, 0x4d4476, count=10)
        self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x4d4476)
        self.assertEqual(c.mem_read(u.stack - 0x31, 4), struct.pack("<f", 0.25))

    def test_auto_level(self):
        """4CFF50 先处理两个零值，再按登记次序应用含端点的等级区间。"""
        u = OriginalMaster()
        profile, skill, quick, learned, custom = (0x2060000 + i * 0x1000 for i in range(5))
        manager, first, second = 0x2066000, 0x2067000, 0x2068000
        u.write(0x1298bc8, manager, 0)
        u.write(manager + 0x44, first, second)
        u.write(u.obj + 0x3114, profile)
        u.write(profile + 0x2a4, quick, quick + 8)
        u.write(profile + 0x2b4, learned, learned + 8)
        u.write(quick, 1, 0)
        u.write(learned, 2, 0)
        u.write(u.table + 0x6a0, 0x2070000)
        u.write(u.table + 0x1dc, 0x2070020)
        u.cpu.mem_write(0x2070000, bytes.fromhex('8b442404 c1e00a 05') + struct.pack('<I', skill) + bytes.fromhex('c20400'))
        u.cpu.mem_write(0x2070020, bytes.fromhex('8b4104 c3'))
        for i, start, step in [(1, 1, 3), (2, 30, 2)]:
            u.write(skill + i * 1024 + 0x318, i)
            u.write(skill + i * 1024 + 0x38, start)
            u.write(skill + i * 1024 + 0x40, step)
        for level, expected in [(1, (1, 1)), (30, (10, 1)), (32, (11, 2)), (60, (20, 16))]:
            u.write(u.obj + 4, level)
            u.call(0x4cff50, u.obj)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)
            self.assertEqual(tuple(u.read(first + 4*i) ^ (first + 4*i) for i in (1, 2)), expected)
        u.write(profile + 0xaec, custom, custom + 32)
        u.write(custom, 2, 1, 1, 30, 2, 2, 31, 60)
        for level, expected in [(30, 1), (31, 2), (60, 2), (61, 16)]:
            u.write(u.obj + 4, level)
            u.call(0x4cff50, u.obj)
            self.assertEqual(u.read(first + 8) ^ (first + 8), expected)

    def test_level_equipment(self):
        """执行两张原系数表的构造器和 4CF8A0，保留实际分部位取整与职业分派。"""
        u = OriginalMaster()
        manager, first, second, profile, values = (0x2060000 + i*0x1000 for i in range(5))
        u.write(0x1298bc8, manager, 0)
        u.write(manager + 0x44, first, second)
        u.cpu.mem_write(0x404180, b'\xc3')
        u.cpu.mem_write(0xc5b4eb, bytes.fromhex('c21400'))
        for base, size, entry in [(0x1092260, 14, 0x4ce440), (0x10922d0, 16, 0x4ce740)]:
            for i in range(size):
                u.write(base + i*8 + 4, i)
            u.call(entry, base)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)
            for i in range(size):
                u.write(base + i*8, u.read(first + i*4) ^ (first + i*4))
        u.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        u.cpu.mem_write(0x40ff90, bytes.fromhex('8b442404 8b00 0101 c20400'))
        u.write(u.table + 0x34, 0x4cf280)
        u.write(u.table + 0x1dc, 0x2070000)
        u.cpu.mem_write(0x2070000, bytes.fromhex('8b4104 c3'))
        u.write(u.table + 0x5d4, 0x7a7cd0)
        u.write(u.obj + 0x3114, profile, 1)
        for flag, job, level, armor, expected in [
                (0, 3, 60, 2, [0, 0, 0, 0]),
                (1, 3, 60, 2, [452, 7200, 500, 9600]),
                (1, 4, 60, 2, [500, 7200, 452, 9600]),
                (1, 5, 1, 2, [28, 120, 27, 160]),
                (1, 0, 1, -1, [28, 0, 27, 160])]:
            u.write(u.obj + 4, level)
            u.write(u.obj + 0x2410, job)
            u.write(profile + 0xb00, flag)
            u.write(profile + 0xb08, armor)
            u.cpu.mem_write(values, bytes(0x300))
            u.call(0x4cf8a0, u.obj, values)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), u.stop)
            self.assertEqual([u.read(values + 0x2a8 + i*16) for i in range(4)], expected)

    def test_summon_hp(self):
        """4BFEC6 由两层创建者取到角色，4C42F0 只对 211 和 APC 的组合读取第一列。"""
        u = OriginalMaster()
        manager, first, second, profile, rates = (0x2060000 + i*0x1000 for i in range(5))
        parent, actor, table = 0x2020000, 0x2030000, 0x2070000
        u.write(0x1298bc8, manager, 0)
        u.write(manager + 0x44, first, second)
        u.write(u.table + 0x2bc, 0x7ae9d0)
        u.write(u.table + 0x37c, table + 0x700)
        u.cpu.mem_write(table + 0x700, bytes.fromhex('8b4104 c3'))
        u.write(u.obj + 4, parent)
        u.write(parent, u.table, actor)
        u.write(actor, table)
        u.write(table + 0x2bc, 0x7a7e30)
        u.write(table + 0x34, 0x4cf280)
        u.write(profile + 0xb9c, rates, rates + 8)
        u.cpu.mem_write(rates, struct.pack('<ff', 20., .12))
        u.write(u.obj + 0x1580, 0)
        for kind, enabled, expected in [(0x211, 1, 2460), (0x211, 0, 123), (0x111, 1, 123)]:
            u.write(u.obj + 12, kind)
            u.write(actor + 0x3114, profile, enabled)
            for address in (first, second):
                u.write(address, address ^ 123)
            u.cpu.reg_write(UC_X86_REG_ESP, u.stack)
            u.cpu.reg_write(UC_X86_REG_EBP, u.stack)
            u.cpu.reg_write(UC_X86_REG_ESI, u.obj)
            u.cpu.emu_start(0x4bfec6, 0x4bff24, count=1000)
            self.assertEqual(u.cpu.reg_read(UC_X86_REG_EIP), 0x4bff24)
            self.assertEqual([u.read(a) ^ a for a in (first, second)], [expected]*2)


def game_tests():
    """从 Cargo 的构建产物消息定位测试程序，不依赖本机的目录布局和文件名。"""
    if path := os.environ.get("DNF_APC_TEST_PROGRAM"):
        return Path(path).resolve()
    result = subprocess.run(
        ["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib",
         "--no-run", "--message-format=json-render-diagnostics"],
        cwd=ROOT, capture_output=False, stdout=subprocess.PIPE, text=True, check=True)
    return next(Path(row["executable"]) for row in map(json.loads, result.stdout.splitlines())
                if row.get("executable") and row["target"]["name"] == "dnf_game")


class ApcReplay(unittest.TestCase):
    """全档与运行时分开验收。动作选择和事件选择的返回集合按 APC 编号去重。"""

    def test_all_registered(self):
        """四档决策树、每个实存的登记键和普通难度自主战斗都从原始模板开始。"""
        program = game_tests()
        output = ROOT / "artifacts/apc-audit"
        output.mkdir(parents=True, exist_ok=True)
        workers = int(os.environ.get("APC_WORKERS", "4"))
        self.assertGreater(workers, 0)

        def run(part):
            """每个进程只读取一次共用表，分片不复用角色、冷却或地图对象。"""
            path = output / f"batch{part}.jsonl"
            env = dict(os.environ, APC_BATCH=f"{part}/{workers}", APC_REPORT=str(path),
                       RUST_MIN_STACK="16777216")
            with path.with_suffix(".log").open("w") as log:
                result = subprocess.run([program, "apc_archive_playback", "--ignored", "--nocapture"],
                                        cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, env=env)
            self.assertEqual(result.returncode, 0, path.with_suffix(".log"))
            return [json.loads(line) for line in path.read_text().splitlines()]

        with ThreadPoolExecutor(workers) as pool:
            rows = sorted((row for batch in pool.map(run, range(workers)) for row in batch),
                          key=lambda row: row["id"])
        (output / "coverage.json").write_text(json.dumps(rows, ensure_ascii=False, indent=2) + "\n")
        self.assertEqual(len(rows), 202)
        self.assertEqual(len({r["id"] for r in rows}), 202)
        self.assertEqual({r["job"] for r in rows}, set(range(6)))
        self.assertEqual(sum(len(r["keys"]) for r in rows), 2194)
        self.assertEqual([(r["id"], n) for r in rows for n in r["candidates"]
                          if n >= len(r["keys"])], [(15205, 17), (20606, 19)])
        self.assertEqual({r["id"]: len(r["diagnostics"]) for r in rows if r["diagnostics"]},
                         {613: 1, 10405: 1, 10407: 1, 15403: 1, 20605: 16})
        for row in rows:
            with self.subTest(apc=row["id"]):
                self.assertEqual(len(row["slots"]), 4)
                for slots in row["slots"]:
                    self.assertEqual(len(slots), 4)
                    self.assertTrue(all((s is None) == (row["id"] == 20605) for s in slots))
                runs = row["runs"]
                self.assertFalse([r for r in runs if "load_error" in r or "error" in r])
                expected = 0 if row["id"] == 20605 else len(row["keys"])
                self.assertEqual([r["key"] for r in runs], [None, *range(expected)])
                learned = dict(row["learned"])
                for skill, declared in row["quick"] + row["skills"]:
                    if declared == 0:
                        self.assertGreater(learned[skill], 0)
        by_id = {r["id"]: r for r in rows}
        for actor, key, skill in [(15401, 0, 11), (20404, 0, 1), (15604, 0, 82)]:
            self.assertIn(skill, by_id[actor]["runs"][key + 1]["used"])
        # 791459 的暗天波动眼依赖波动刻印。独立按键应受限，实际决策先施放 52 后可以发动。
        for actor in (202, 418):
            runs = by_id[actor]["runs"]
            self.assertNotIn(88, runs[10]["used"])
            self.assertTrue({52, 88}.issubset(runs[0]["used"]))
            self.assertIn(9, runs[0]["started"])
        # 20301 的三种俯冲追击也不能从站立直接发动，连续决策可以进入俯冲再出拳。
        monk = by_id[20301]["runs"]
        for key, skill in [(3, 57), (4, 58), (5, 56)]:
            self.assertNotIn(skill, monk[key + 1]["used"])
            self.assertIn(skill, monk[0]["used"])
        active = [r for row in rows for r in row["runs"][1:]]
        self.assertEqual(len(active), 2178)
        self.assertEqual(sum(n < len(row["keys"]) for row in rows for n in row["candidates"]), 1359)
        unfinished = [(row["id"], r["key"]) for row in rows for r in row["runs"][1:] if r["playing"]]
        self.assertEqual(unfinished, [(10407, 13)])
        self.assertNotIn(13, by_id[10407]["candidates"])
        print(f"APC {len(rows)}, KEY {len(active)}, 使用技能 {sum(bool(r['used']) for r in active)}, "
              f"未结束 {unfinished}")


if __name__ == "__main__":
    unittest.main()
