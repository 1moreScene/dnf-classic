"""以原 x86 指令验证删除确认词和请求门，避免只检查重写实现本身。"""
import unittest
from reference_character_delete_exe import OriginalCharacterDelete


class CharacterDeleteExeTests(unittest.TestCase):
    """固定版本输入消费者的可执行依据，网络和操作系统边界均在隔离内存中。"""

    def test_confirmation_word_gate(self):
        """空值、角色名、前后空格和不完整确认词均不得通过原提交门。"""
        for value in ['', '待删除角色', '立即删', '立即删除 ', ' 立即删除', '立即删除']:
            with self.subTest(value=value):
                state=OriginalCharacterDelete().update(value, submitted=True)
                valid=value=='立即删除'
                self.assertEqual(state['enabled'],valid)
                self.assertEqual(state['waiting'],valid)
                self.assertEqual(state['closed'],valid)
                self.assertEqual(state['commands'],[('command',6),('index','02'),('name','待删除角色'),('send',)] if valid else [])

    def test_native_click_and_stale_roster(self):
        """原按钮点击和提交均发送绑定姓名；名册姓名发生变化则只关闭而不发送。"""
        clicked=OriginalCharacterDelete().update('立即删除',clicked=True)
        self.assertEqual(clicked['commands'],[('command',6),('index','02'),('name','待删除角色'),('send',)])
        for submitted in [False,True]:
            with self.subTest(submitted=submitted):
                stale=OriginalCharacterDelete().update('立即删除',clicked=not submitted,submitted=submitted,current_name='另一个角色')
                self.assertFalse(stale['waiting'])
                self.assertTrue(stale['closed'])
                self.assertEqual(stale['commands'],[])

    def test_native_response_notices_and_logs(self):
        """成功及八种失败按原分派执行，数据库/不存在只日志，所有结果均释放等待。"""
        for code,word,popup in [(None,688,True),(2,689,False),(19,690,True),(21,691,False),
                (22,692,True),(40,693,True),(36,25005,True),(116,7550,True),(132,13010,True)]:
            with self.subTest(code=code):
                state=OriginalCharacterDelete().response(code)
                self.assertFalse(state['waiting'])
                self.assertEqual(state['strings'],[word])
                self.assertEqual(state['notices'],[word] if popup else [])


if __name__=='__main__':
    unittest.main()
