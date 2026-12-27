"""按本地固定 EXE 的调用点验证页签示例布局，不把示例坐标冒充通用分组规则。"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_ui_runtime import CLIENT, ROOT, png
from viewport import INSET, SIZE


class NativeTabLayoutTests(unittest.TestCase):
    """核对相邻页签的 59 像素步进及真实截图模式下的切页。"""

    def test_constructor_evidence_and_adjacent_example_headers(self):
        """调用点坐标、完整按钮命中范围与切页后的像素使用同一相邻布局。"""
        evidence = json.loads((ROOT / 'docs/pvf-script/evidence/ui-native-exe.json').read_text(encoding='utf-8'))
        instructions = {i['va']: (i['mnemonic'], i['operands'])
                        for block in evidence['ranges'] for i in block['instructions']}
        self.assertEqual(instructions['0x00963F1D'], ('add', 'eax, 2'))
        self.assertEqual(instructions['0x00963FCE'], ('add', 'eax, 0x3d'))
        self.assertEqual(instructions['0x00963FD4'], ('call', '0xbc9630'))
        executable = CLIENT.parent / 'examples' / ('native_tabs.exe' if os.name == 'nt' else 'native_tabs')
        if not executable.exists() or not (ROOT / 'dnf-client/ui-resources.json').exists():
            self.skipTest('build native_tabs and its local assets first')
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder) / 'tabs.png'
            result = subprocess.run([str(executable), str(output)], cwd=ROOT, capture_output=True, check=True, timeout=30)
            report = json.loads(result.stdout)
            for phase in ('before', 'after'):
                headers = [hit['rect'] for hit in report[phase]['hits'] if hit['control'] in (0, 1)]
                self.assertEqual(headers, [[30, 50, 60, 21], [89, 50, 60, 21]])
                self.assertEqual(headers[0][0] + headers[0][2] - headers[1][0], 1)
            self.assertEqual(report['after']['tab_groups'][0]['selection'], 1)
            width, height, rows = png(output)
            self.assertEqual((width, height), SIZE)
            # x=100 原来位于人为留下的空隙，现为第二页签顶部的实际有色边框。
            self.assertNotEqual(rows[52][(INSET + 100)*3:(INSET + 101)*3], bytes([39, 35, 43]))


if __name__ == '__main__':
    unittest.main(verbosity=2)
