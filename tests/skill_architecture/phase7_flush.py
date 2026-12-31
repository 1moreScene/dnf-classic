"""在 NUDP 聚合发送周期之后完整交付，保留 40 毫秒客户端输入和正式收包器。"""
from pathlib import Path
import re
import time
from unittest.mock import patch
import phase7_interval as interval
from phase7_interval import control, party, run, phase7


class Flush:
    """发送前等过 FLUSH_MS 和至少一次后台轮询。交付后再让两席后台线程读取。"""

    @staticmethod
    def sleep(seconds):
        """不改应用时钟和聚合内容。发送等待覆盖两次刷新周期，接收留三个轮询周期。"""
        assert seconds == party.STEP_MS / 1000
        time.sleep(0.140)
        interval.Interval.active.release()
        time.sleep(0.060)


def capture(tag, case, dest):
    """确认真实聚合周期和使用的驱动，不覆盖前两次观察。"""
    transport = run.ROOT / 'crates/protocol/src/nudp.rs'
    assert re.search(r'FLUSH_MS:\s*u32\s*=\s*60;', transport.read_text())
    interval.capture(tag, case, dest)
    phase7.write(dest / (case + '.flush.json'), dict(driver=run.digest(Path(__file__)),
                 transport=run.digest(transport), wait_ms=[140,60]))


def main():
    """仅在独立代理控制到达时点，使用控制构建的完整输入核查。"""
    interval.real_capture = control.capture
    with (patch.object(party,'Capture',interval.Interval), patch.object(party,'time',Flush),
          patch.object(control,'capture',capture)):
        control.main()


if __name__ == '__main__':
    main()
