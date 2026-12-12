"""独立核对完整 LAY 标签、装备外观字段和异常脚本的失败边界。"""
import json
import re
import tempfile
import unittest
from pathlib import Path
from reference_pvf import Archive, fixture
from test_pvf import ROOT, call


class CharacterScriptTests(unittest.TestCase):
    """仅声明实际实现的脚本字段，不把完整词法扫描计为完整 EQU 语义。"""
    @classmethod
    def setUpClass(cls):
        """读取当前完整归档和打包时记录的外观依赖。"""
        cls.path=ROOT/'dnf-client/Script.pvf'
        cls.archive=Archive(cls.path.read_bytes())

    def test_all_six_original_lay_files(self):
        """独立抽取每个来源 LAY 的标签与路径，逐项比较六份完整解析结果。"""
        names=[n for n in self.archive.by_path if n.endswith('.lay')]
        self.assertEqual(len(names),6)
        for name in names:
            text=self.archive.read(name).decode('cp949')
            layer=int(re.search(r'\[LAYER\]\s+(-?\d+)',text)[1])
            motions={}
            for tag,body in re.findall(r'(\[[^\]]+\])([^\[]*)',text):
                if tag.lower()=='[layer]' or tag.startswith('[/'):
                    continue
                motions[tag.lower()]=re.findall(r'`([^`]*)`',body)
            actual=json.loads(call('lay',self.path,name).stdout)
            self.assertEqual(actual,dict(layer=layer,motions=motions),name)

    def test_equipment_variations_and_layer_includes(self):
        """独立提取默认六件装备的双参数变化和每个层 include。"""
        manifest=json.loads((ROOT/'dnf-client/appearance-resources.json').read_text(encoding='utf-8'))
        names=[v['path'] for v in manifest['scripts'] if v['path'].endswith('.equ')]
        self.assertEqual(len(names),6)
        for name in names:
            text=self.archive.read(name).decode('cp949')
            variation=list(map(int,re.search(r'\[variation\]\s+(\d+)\s+(\d+)',text).groups()))
            layers=[dict(priority=int(priority),folder=folder,include=include.lower()) for priority,folder,include in re.findall(r'\[layer variation\]\s+(-?\d+)\s+`([^`]+)`\s+<include>\s+`([^`]+)`',text)]
            self.assertEqual(json.loads(call('equipment-appearance',self.path,name).stdout),dict(variation=variation,layers=layers),name)

    def test_unknown_duplicate_and_unclosed_lay_fail(self):
        """未知标签、重复声明、空动作、未闭合列表和多余参数均必须报错。"""
        bodies=['[LAYER] 0 [unknown] `a`','[LAYER] 0 [LAYER] 1','[LAYER] 0 [waiting motion]','[LAYER] 0 [attack motion] `a`','[LAYER] 0 [waiting motion] `a` `b`']
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)/'invalid.pvf'
            for text in bodies:
                path.write_bytes(fixture([('test.lay',text.encode('ascii'))]))
                call('lay',path,'test.lay',ok=False)


if __name__=='__main__':
    unittest.main()
