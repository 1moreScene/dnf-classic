"""第七阶段第三批才有三态接口。复核该批与装置职责收拢之后的返回值。"""
import sys
from unittest.mock import patch
import phase7
import probe_paths as probes
import run

if __name__ == '__main__':
    names = {'device_source': probes.DEVICES}
    with patch.dict(phase7.MODULES,names):
        phase7.probe(sys.argv[1],'after',list(names))
    if len(sys.argv)==3:
        old,new=[phase7.P/name for name in [sys.argv[2],sys.argv[1]]]
        a,b=[run.compare.read(root/'identity.json') for root in [old,new]]
        assert a['inputs']==b['inputs'] and a['names']==b['names']
        assert a['program']==run.digest(old/'game-tests') and b['program']==run.digest(new/'game-tests')
        assert (old/'events.json').read_bytes()==(new/'events.json').read_bytes()
        print('三态逐项一致')
