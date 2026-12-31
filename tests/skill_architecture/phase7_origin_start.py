"""只对指定客户端延迟进程启动，保留原事件文件、输入、账号顺序和所有游戏计时。"""
import os,subprocess
from pathlib import Path
from unittest.mock import patch
import phase7_origin_town as town
from phase7_control import party,phase7,run

start=subprocess.Popen
original=town.o.c.capture
delay=int(os.environ['P7_STAGGER_MS'])
assert -3000<=delay<=3000
events=[]


def stagger(args,*rest,**kwargs):
    """exec 保持实际子进程的 PID，账号和事件直接按各自命令行传递。"""
    if isinstance(args,list) and '--characters' in args and '--events' in args:
        path=Path(args[args.index('--events')+1])
        seat=int(path.stem.split('-')[-1])
        ms=abs(delay) if seat==int(delay>0) else 0
        events.append([seat,ms,run.digest(path)])
        if ms:
            args=['/bin/sh','-c','sleep "$1" && shift && exec "$@"','launch',str(ms/1000),*args]
    return start(args,*rest,**kwargs)


def collect(version,case,folder):
    """核对实际生成的两份事件文件。"""
    original(version,case,folder)
    assert [row[0] for row in events]==[0,1]
    phase7.write(folder/(case+'.start.json'),dict(events=events,driver=run.digest(Path(__file__))))


if __name__=='__main__':
    with patch.object(subprocess,'Popen',stagger),patch.object(town.o.c,'capture',collect):
        town.main()
