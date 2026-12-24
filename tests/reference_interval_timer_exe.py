"""执行普通周期计时器四个完整原函数，不替换算术或触发判断。"""
import hashlib
import json
from pathlib import Path
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_EIP
ROOT=Path(__file__).resolve().parents[1]


def evidence():
    """零间隔、有限/无限上限、两种起点和两种迟到处理均记录逐次实际输出。"""
    m=OriginalGameWindows()
    timer=m.manager
    def call(entry,*args):
        """完整计时器函数必须真正返回，不把指令预算耗尽视为成功。"""
        result=m.call(entry,timer,*args)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop,hex(entry)
        return result
    rows=[]
    for interval in (0,1,100):
        for limit in (-1,0,1,3):
            for reset_from_check in (False,True):
                for immediate in (False,True):
                    for explicit in (False,True):
                        call(0xB2FA40,interval,limit,int(reset_from_check),int(immediate))
                        call(0xB2FA60)
                        if explicit:call(0xB2FA70,0)
                        samples=[]
                        for now in (0,0,1,20,99,100,250,500,501,502):
                            trigger=bool(call(0xB2FAA0,now)&255)
                            samples.append(dict(now=now,trigger=trigger,count=m.read(timer+0x10)))
                        rows.append(dict(interval=interval,limit=limit,reset_from_check=reset_from_check,
                            immediate=immediate,explicit=explicit,samples=samples))
    assert len(rows)==96 and any(s['trigger'] for row in rows for s in row['samples'])
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='B2FA40/60/70/A0 完整原机器码；无时钟、算术或条件替身。未运行来源客户端。',rows=rows)


if __name__=='__main__':
    print(json.dumps(evidence(),indent=2,ensure_ascii=False))
