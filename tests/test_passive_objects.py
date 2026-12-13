"""对工作区实际归档执行全量解析和独立对象回放，不操作窗口。"""
import json
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


def run_probe(package, name):
    """编译当前树的探针，避免读取先前构建留下的统计。"""
    proc = subprocess.run(['cargo', 'run', '--locked', '-p', package, '--example', name],
                          cwd=ROOT, capture_output=True, timeout=180)
    if proc.returncode:
        raise RuntimeError(proc.stderr.decode())
    return json.loads(proc.stdout)


class PassiveObjects(unittest.TestCase):
    """声明覆盖、运行结果和逐文件阻塞清单各自核对。"""

    def test_current_archive(self):
        """标签总数变化和新增异常文件都要求重新检查。"""
        archive = run_probe('dnf-tools', 'object_inventory')
        self.assertEqual(archive['files'], dict(act=7568, obj=4044, ptl=2321))
        self.assertEqual({k:len(v) for k,v in archive['tags'].items()}, dict(act=373,obj=74,ptl=56))
        self.assertEqual(archive['tags']['obj']['[basic action]'],2167)
        self.assertEqual(archive['tags']['obj']['[homing]'],119)
        self.assertEqual(archive['tags']['obj']['[add particles]'],29)
        self.assertFalse(any('unrecognized' in issue or 'unknown PTL' in issue
                             for issues in archive['diagnostics'].values() for issue in issues))
        self.assertEqual(len(archive['diagnostics']),6)

    def test_actual_objects(self):
        """验证实例状态隔离、攻击历史、计时边界和跨脚本创建。"""
        data = run_probe('dnf-game', 'object_runtime')
        self.assertEqual(data['survivors'],[[8752,[250,0,0]]])
        self.assertEqual(data['timer'],[1,0])
        self.assertTrue(data['spawned'])
        self.assertTrue(data['animated'])
        self.assertGreaterEqual(data['programs'],5198)
        self.assertGreaterEqual(data['advanced'],3147)
        self.assertEqual(len(data['no_basic_motion']),400)
        errors={p:v for p,v in data['errors'].items() if p.endswith('.obj')}
        self.assertEqual(data['advanced']+len(errors),4044)
        report=json.loads((ROOT/'docs/pvf-script/generated/object-gaps.json').read_text(encoding='utf-8'))
        self.assertEqual(set(errors),set(report['first_error']))
        self.assertFalse(any('character/gunner/upbulletrevolver.obj' in key for key in errors))
