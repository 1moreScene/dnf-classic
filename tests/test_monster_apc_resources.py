"""用生产挂载表验证移机资源检查，临时目录只复制 XML 与清单。"""
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from monster_apc_resources import ROOT, TABLE, mounted_names, records, validate


class MonsterApcResources(unittest.TestCase):
    """原档缺叶只能放行原缺项，不能令同组其它可用声音漏挂。"""

    def setUp(self):
        """保留全部挂载清单，避免用户机器上的其他 JSON 帮助补齐测试。"""
        stage = tempfile.TemporaryDirectory()
        self.addCleanup(stage.cleanup)
        self.root = Path(stage.name)
        for name in ('audio.xml', *mounted_names()):
            shutil.copyfile(ROOT / 'dnf-client' / name, self.root / name)
        self.group = self.root / 'monster-apc-audio.json'

    def test_all_roots(self):
        """重建配方和统一清单逐路径对照，根和复用别组 WAV 的标签都必须登记。"""
        errors = []
        validate(self.root, errors)
        self.assertEqual(errors, [])
        data = json.loads(self.group.read_bytes())
        new = [r for r in records(TABLE) if r['状态'] == '已补齐']
        self.assertFalse(set(data['roots']) - {r['根标签'] for r in new})
        paths = {(p['path'], e) for p in data['packages'] for e in p['entries']}
        self.assertEqual(len(paths), 314)
        self.assertFalse(paths - {(r['挂载包'], r['声音文件']) for r in new})
        self.assertEqual({r['APC编号'] for r in records(TABLE) if r['状态'] == '原表缺词'},
                         {'10202', '10203', '10602'})

    def test_missing_child(self):
        """原 XML 缺 LOOGER_03，但丢失 01 必须精确报告，不能将同组 02 误报。"""
        data = json.loads(self.group.read_bytes())
        path = 'sounds/mon/act5/b_looger_01.wav'
        pack = next(p for p in data['packages'] if path in p['entries'])
        pack['entries'].remove(path)
        self.group.write_text(json.dumps(data), encoding='utf-8')
        errors = []
        validate(self.root, errors)
        self.assertTrue(any('R_LOOGER → LOOGER_01' in s and pack['path'] in s for s in errors))
        self.assertFalse(any('LOOGER_02' in s or 'LOOGER_03' in s for s in errors))

    def test_unmounted_manifest(self):
        """清单改名后内容虽在，客户端不再加载，校验必须失败。"""
        self.group.rename(self.root / 'unused-audio.json')
        errors = []
        validate(self.root, errors)
        self.assertIn('声音数据库缺少 monster-apc-audio.json', errors)
        self.assertTrue(any('MYOJIN_WHISTLE' in e for e in errors))


if __name__ == '__main__':
    unittest.main()
