"""由 Python 驱动真实离屏预览，核对缓存释放与像素稳定性。"""
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


class PreviewCache(unittest.TestCase):
    """缓存回归通过公共预览入口运行，不启动或操作用户窗口。"""

    def test_preview_text_cache_lifetime(self):
        """切换物品后只保留当前文字，并与全新字体生成的画面比较。"""
        result = subprocess.run(
            ['cargo', 'test', '-p', 'dnf-client', '--lib', '-j', '2',
             'font::preview_tests::preview_rendering_releases_unused_text', '--', '--exact',
             '--nocapture'], cwd=ROOT, capture_output=True, timeout=600)
        self.assertEqual(result.returncode, 0, result.stdout.decode('utf8', 'replace')
                         + result.stderr.decode('utf8', 'replace'))
        self.assertIn(b'1 passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
