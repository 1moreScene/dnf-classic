"""用临时目录的独立字节验证字体匹配、优先级和缺失处理。"""
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import rebuild_fonts as fonts


class RebuildFonts(unittest.TestCase):
    """不依赖系统是否安装授权字体。"""

    def setUp(self):
        """构造普通界面、原版备用字体和单独的对话框配置。"""
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.base = Path(work.name)
        self.output = self.base / 'dnf-client'
        self.output.mkdir()
        self.manual = self.base / 'manual'
        self.manual.mkdir()
        self.auto = self.base / 'Downloads'
        self.auto.mkdir()
        self.face = {'path': 'Fonts/SimSun.ttc', 'sha256': hashlib.sha256(b'ui').hexdigest(),
                     'source_kind': 'additional-local-font'}
        self.dialog = {'path': 'Fonts/MSungPRC-Xbold.otf', 'sha256': hashlib.sha256(b'npc').hexdigest()}
        self.ui = {'faces': [self.face, {'source_kind': 'Citris-60'}]}
        self.profile = self.output / 'ui-font.json'
        self.profile.write_text(json.dumps(self.ui), encoding='utf-8')
        self.npc = self.output / 'npc-dialog-font.json'
        self.npc.write_text(json.dumps(self.dialog), encoding='utf-8')

    def test_precedence(self):
        """同名错误文件不能遮挡改名文件，指定目录优先于系统目录，原版字体不改。"""
        (self.manual / 'SimSun.ttc').write_bytes(b'wrong')
        renamed = self.manual / '字体' / 'backup.bin'
        renamed.parent.mkdir()
        renamed.write_bytes(b'ui')
        (self.auto / 'simsun.ttc').write_bytes(b'ui')
        npc = self.auto / 'renamed.OTF'
        npc.write_bytes(b'npc')
        original_npc = self.npc.read_bytes()
        with patch.object(fonts, 'system_directories', return_value=[(self.auto, False)]):
            self.assertEqual(fonts.install(self.output, [self.manual]),
                             {self.face['path']: renamed.resolve(), self.dialog['path']: npc.resolve()})
        self.assertEqual((self.output / self.face['path']).read_bytes(), b'ui')
        self.assertEqual((self.output / self.dialog['path']).read_bytes(), b'npc')
        self.face['source_path'] = renamed.resolve().as_posix()
        self.assertEqual(self.profile.read_bytes(),
                         (json.dumps(self.ui, ensure_ascii=False, indent=2) + '\n').encode())
        self.assertEqual(self.npc.read_bytes(), original_npc)

    def test_partial(self):
        """关闭自动搜索时，即使下载目录存在所需界面字体也只安装指定目录的对话字体。"""
        (self.auto / 'SimSun.ttc').write_bytes(b'ui')
        npc = self.manual / 'other.otf'
        npc.write_bytes(b'npc')
        original = self.profile.read_bytes()
        with patch.object(fonts, 'system_directories') as system:
            result = fonts.install(self.output, [self.manual], auto=False)
            system.assert_not_called()
        self.assertEqual(result, {self.dialog['path']: npc.resolve()})
        self.assertFalse((self.output / self.face['path']).exists())
        self.assertEqual(self.profile.read_bytes(), original)

    def test_missing(self):
        """不递归扫描下载目录，不接受错误版本或从输出目录反向拾取字体。"""
        (self.auto / 'SimSun.ttc').write_bytes(b'wrong')
        (self.auto / 'nested').mkdir()
        (self.auto / 'nested/other.ttf').write_bytes(b'ui')
        (self.output / 'leftover.ttf').write_bytes(b'ui')
        original = self.profile.read_bytes()
        with patch.object(fonts, 'system_directories', return_value=[(self.auto, False)]):
            self.assertEqual(fonts.install(self.output, [self.output]), {})
        self.assertEqual(self.profile.read_bytes(), original)
        self.assertFalse((self.output / 'Fonts').exists())


if __name__ == '__main__':
    unittest.main()
