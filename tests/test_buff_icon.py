"""以 Citris-60 的 IRDAppendage 复核头顶图标的开始、占位和结束时机。"""
import subprocess
import unittest

from unicorn import UC_HOOK_CODE

from reference_super_armor_lifecycle_exe import LifecycleOracle, ROOT


START, END = 0x579160, 0x579400


def trace(duration, times, *, icon=True, refresh=None):
    """执行 578F40、579E40 和 578EA0，记录实际图标入口和每次更新后的 +58。"""
    oracle = LifecycleOracle()
    m = oracle.m
    app = m.manager + 0xA000
    m.write(app, 0xD1FDAC)
    m.write(app + 0x58, -1)
    oracle.duration[app + 0x40] = duration
    # 沿用原夹具的时钟、数值读取和容器边界。图像仅作非空标识，受体 +60
    # 返回空场景，保留原选位和写回，不创建 ANI、播放声音或启动图形设备。
    m.write(oracle.table + 0x60, m.stop + 0x400)
    m.cpu.mem_write(m.stop + 0x400, b"\x31\xc0\xc3")
    calls, slots = [], []

    def record(cpu, address, size, user):
        """只记录进入起始和结束函数的时刻，不替换两个函数。"""
        calls.append((oracle.now, address))

    for entry in (START, END):
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=entry, end=entry)
    for now in times:
        if now == 0 or now == refresh:
            oracle.now = now
            oracle.call(0x578F40, app, oracle.actor, oracle.actor, 1,
                        m.manager if icon else 0, 0, -1, 0)
        oracle.tick(now)
        slots.append(m.read(app + 0x58))
    return calls, slots


class BuffIconExe(unittest.TestCase):
    """原指令的时序与图标是否登记分别检查。"""

    def test_start_and_end(self):
        """开始占位一秒，进入最后 1200 毫秒时重占位置，只生成一次结束动画。"""
        calls, slots = trace(10000, [0, 999, 1000, 8799, 8800, 8801, 10000])
        self.assertEqual(calls, [(0, START), (8800, END)])
        self.assertEqual(slots, [0, 0, 0xFFFFFFFF, 0xFFFFFFFF, 0, 0, 0])

    def test_short_duration(self):
        """进入临期分支后不再释放起始位置，2201 毫秒才可能有一帧用于释放。"""
        for duration in (600, 1200, 2200):
            with self.subTest(duration=duration):
                times = [t for t in (0, 1, 599, 999, 1000, 1001, 2199) if t < duration]
                self.assertEqual(trace(duration, times + [duration])[0], [(0, START)])
        self.assertEqual(trace(2201, [0, 1000, 1001])[0], [(0, START), (1001, END)])

    def test_skipped_updates(self):
        """跳过释放窗口时保持占位，已释放者即使下一次更新正好到期也会进入结束函数。"""
        self.assertEqual(trace(10000, [0, 999, 8800, 9999, 10000])[0], [(0, START)])
        self.assertEqual(trace(10000, [0, 1000, 10000])[0], [(0, START), (10000, END)])

    def test_refresh(self):
        """旧附加已进入临期时复用同一实例，重挂后按新的时钟再次占位。"""
        times = [0, 1000, 8800, 9200, 9201, 10200, 17999, 18000]
        calls, _ = trace(10000, times, refresh=9200)
        self.assertEqual(calls, [(0, START), (8800, END), (9200, START), (18000, END)])

    def test_missing_icon_and_permanent(self):
        """未登记图像时没有起止动画，零期限只播放开始动画。"""
        times = [0, 1000, 8800, 10000]
        self.assertEqual(trace(10000, times, icon=False)[0], [])
        self.assertEqual(trace(0, times)[0], [(0, START)])


class BuffIconRuntime(unittest.TestCase):
    """原指令之外单独运行项目的角色、受体和客户端离屏测试。"""

    def test_runtime(self):
        """在工作区的 Cargo 构建配置下验证公共图标时钟和暗月降临。"""
        subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "-p", "dnf-client",
             "--lib", "--", "buff_icon_", "dark_moon", "fighter_striker_status_shift"],
            cwd=ROOT, check=True,
        )


if __name__ == "__main__":
    unittest.main()
