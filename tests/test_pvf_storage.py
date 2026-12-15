"""由 Python 驱动原 EXE 文件映射证据、不可变快照与运行注册保留策略的验证。"""
import json
import os
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


class PvfStorage(unittest.TestCase):
    """仅操作隔离指令及测试文件，不启动或操作官方客户端窗口。"""

    def test_original_mapping_evidence(self):
        """重新读取固定 EXE 并执行原映射与释放辅助函数，证据必须逐项一致。"""
        import sys
        subprocess.run([sys.executable, '-X', 'utf8', 'tools/pvf_storage_evidence.py', '--check'],
                       cwd=ROOT, check=True, capture_output=True, timeout=30)

    def test_runtime_catalog_retains_all_consumed_fields(self):
        """全部注册装备的字段按需重读后，必须与完整保留策略逐字段一致。"""
        probe = ROOT / 'target/debug/examples' / ('catalog_cache_probe.exe' if os.name == 'nt' else 'catalog_cache_probe')
        result = subprocess.run([str(probe)], cwd=ROOT, capture_output=True, timeout=120)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        report = json.loads(result.stdout)
        self.assertTrue(report['passed'] and report['all_fields_compared'])
        self.assertGreater(report['equipment'], 0)
