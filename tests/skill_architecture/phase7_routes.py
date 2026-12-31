"""新增的三态接口仅在改后版存在，原动作同输入的改前改后对比由 phase7.py 独立负责。"""
from unittest.mock import patch
import sys
import phase7

if __name__=='__main__':
    with patch.dict(phase7.MODULES, routes=phase7.MODULES['gseries']):
        phase7.probe(sys.argv[1],'after',['routes'])
