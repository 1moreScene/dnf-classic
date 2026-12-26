"""61459 的原指令和本机参考服审计。Rust 读取回归在 dnf-game 的 event2_tests 中。"""
import json
import re
from pathlib import Path
import sys
import unittest

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
from noirpera_event2_evidence import collect,Archive,registry


class NoirperaEvent2(unittest.TestCase):
    """只断言已核实的原读取和本机来源边界，不把负检索结果当作全局不存在。"""

    def test_sources_and_native(self):
        """重新读取原包与原EXE并重放两个读取分支，核对专题证据没有依赖手写期待值。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-event2.json').read_text(encoding='utf-8'))
        self.assertEqual(collect(),stored)
        server=stored['server_package']
        self.assertEqual(len(server['files']),227)
        self.assertEqual(server['decoded_text_files'],211)
        self.assertFalse(any(f['managed_candidate'] for f in server['files']))
        self.assertFalse(server['hits']['event_monster2'])
        self.assertFalse(server['hits']['monster_61459'])
        self.assertEqual(len(server['hits']['event_monster']),6)
        self.assertFalse(stored['automatic_creation_verified'])
        # 公共读取门改变前核对所有原DGN声明，避免把原本有效的另一副本标签误拒绝。
        pvf=Archive.open(ROOT/'dnf-client/Script.pvf');counts={1:0,2:0}
        for path in registry(pvf,'dungeon').values():
            text=pvf.read(path).decode('cp949')
            for kind in (1,2):
                tag='event monster'+('2' if kind==2 else '')
                for body in re.findall(r'\['+tag+r'\](.*?)\[/'+tag+r'\]',text,re.S):
                    values=list(map(int,body.split()));counts[kind]+=1
                    self.assertGreaterEqual(len(values),2,path)
                    self.assertEqual((len(values)-2)%5,0,path)
                    self.assertTrue(values[0]==0 or len(values)>2,path)
        self.assertEqual(counts,{1:54,2:54})

    def test_original_parser_contract(self):
        """原分支允许次数零空表、拒绝非零空表，并在重复段追加行且覆盖头。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-event2.json').read_text(encoding='utf-8'))
        rows=stored['original_readers'];self.assertEqual(len(rows),16)
        for kind in (1,2):
            selected=[row for row in rows if row['kind']==kind]
            self.assertEqual([r['stages'][0]['accepted'] for r in selected],[True,True,False,False,False,False,True,True])
            self.assertEqual(selected[6]['stages'][1]['header'],[2,5000])
            self.assertEqual(selected[6]['stages'][1]['total_weight'],400)
            self.assertEqual(selected[6]['stages'][1]['entries'],[[61459,1,300,1,1],[61459,2,100,3,4]])
            self.assertEqual(selected[7]['stages'][1]['entries'],[[61459,1,300,1,1]])


if __name__=='__main__':unittest.main()
