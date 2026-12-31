"""保留 40 毫秒游戏帧，在真实后台轮询前后各留三个 20 毫秒周期。"""
from pathlib import Path
import time
from unittest.mock import patch
import phase7_interval as interval
from phase7_interval import control, party, run, phase7


class Paced:
    """仅控制两个主线程读写之间的现实时间，后台照常收发、确认和重传。"""

    @staticmethod
    def sleep(seconds):
        """characters.rs 的频道轮询上限为 20 毫秒，首轮各留一个周期会跨帧。"""
        assert seconds == party.STEP_MS / 1000
        time.sleep(0.060)
        interval.Interval.active.release()
        time.sleep(0.060)


def capture(tag, case, dest):
    """分别保留原代理与本轮等待策略指纹，原数据报不可编辑。"""
    interval.capture(tag, case, dest)
    phase7.write(dest / (case + '.paced.json'), dict(driver=run.digest(Path(__file__)), wait_ms=[60,60]))


if __name__ == '__main__':
    interval.real_capture = control.capture
    with (patch.object(party,'Capture',interval.Interval), patch.object(party,'time',Paced),
          patch.object(control,'capture',capture)):
        control.main()
