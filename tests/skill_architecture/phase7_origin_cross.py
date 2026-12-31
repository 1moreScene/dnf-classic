"""交叉改变登录启动间隔，进图后的代理刷新统一采用原有的 flush 验证条件。"""
import subprocess
from pathlib import Path
from unittest.mock import patch
import phase7_origin_start as start
import phase7_flush as flush
from phase7_origin_start import party,phase7,run,town


def collect(version,case,folder):
    """先保留全部登录、UDP 和正式采集记录。"""
    flush.capture(version,case,folder)
    phase7.write(folder/(case+'.cross.json'),dict(driver=run.digest(Path(__file__)),
        start=run.digest(Path(start.__file__)),flush=run.digest(Path(flush.__file__))))


if __name__=='__main__':
    flush.interval.real_capture=start.collect
    with (patch.object(subprocess,'Popen',start.stagger),patch.object(party,'Capture',flush.interval.Interval),
          patch.object(party,'time',flush.Flush),patch.object(town.o.c,'capture',collect)):
        town.main()
