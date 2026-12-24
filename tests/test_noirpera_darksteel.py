"""重跑Citris-60隔离CPU并比对正式记录，不启动用户桌面或原客户端。"""
import json
import sys
import unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
import noirpera_darksteel_evidence


class DarkSteelEvidence(unittest.TestCase):
    """固定来源与非空生产输出一起核验，防止stub缓存失效留下假通过。"""
    def test_original_outputs(self):
        """完整重建各条原输出，与落盘证据逐字段一致，新增消费者亦须非空。"""
        expected=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-darksteel.json').read_text())
        actual=json.loads(json.dumps(noirpera_darksteel_evidence.build()));self.assertEqual(actual,expected)
        self.assertEqual(len(actual['producers']),960);self.assertEqual(len(actual['cloud_updates']),1024)
        self.assertTrue(any(sum(e['kind']=='create' for e in r['output'])==8 for r in actual['producers']))
        self.assertTrue(any(sum(e['kind']=='warning' for e in r['events'])==8 for r in actual['cloud_updates']))
        self.assertEqual(actual['weight_configuration']['duration'],10000)
        self.assertEqual(len(actual['countdown_queries']),1152);self.assertEqual(len(actual['steel_landing']),24)
        self.assertEqual(len(actual['cloud_targets']),50);self.assertEqual(len(actual['cloud_added']),8)
        self.assertTrue(all(r['before']==r['after'] and set(r['sources'])=={2} for r in actual['object_time_source']))
        landed=[r for r in actual['steel_landing'] if not r['landed'] and r['height']<=0]
        self.assertTrue(all((r['source'],r['elapsed'],r['later'])==(2,25,65) and r['again']==[{'kind':'base'}] for r in landed))
        self.assertTrue(any(r['motions']==[2] for r in actual['cloud_added']))
        self.assertTrue(any(e[0]=='play' and e[1]=='M_HELLMONSTER' for sequence in actual['bgm_priority'] for step in sequence for e in step['events']))


if __name__=='__main__':unittest.main()
