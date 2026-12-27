"""公共悬停说明的父窗口层级、遮挡与生命周期，纯离屏验证。"""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from reference_characters import Reference
from test_ui_runtime import png
from viewport import check_frame

ROOT=Path(__file__).resolve().parents[1]


class HelpTests(unittest.TestCase):
    """使用真正 Scene 与独立原 IMG 合成，说明不能绕过其父窗口绘制层级。"""
    @classmethod
    def setUpClass(cls):
        """构建公共提示入口，不创建操作系统窗口。"""
        subprocess.run(['cargo','build','-q','-p','dnf-client','--example','help','--locked','--target-dir','target/game-ui'],cwd=ROOT,check=True)

    def render(self,root,name,cover,events,text=None):
        """明确传入命令，返回实际绘制像素与控件报告。"""
        source=root/f'{name}.json';output=root/f'{name}.png'
        source.write_text(json.dumps(dict(cover=cover,events=events,text=text)),encoding='utf-8')
        result=subprocess.run([str(ROOT/'target/game-ui/debug/examples/help.exe'),str(source),str(output)],cwd=ROOT,capture_output=True,text=True,encoding='utf-8',timeout=30)
        self.assertEqual(result.returncode,0,result.stderr)
        check_frame(output)
        return json.loads(result.stdout),b''.join(png(output)[2])

    def test_help_keeps_its_parent_layer(self):
        """后绘制的窗口覆盖早先窗口的说明，提示本身不越过父窗口或制造输入目标。"""
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);pointer=[dict(type='pointer',x=205,y=300)]
            alone,before=self.render(root,'alone',False,pointer)
            covered,after=self.render(root,'covered',True,pointer)
            reference=Reference();reference.canvas=bytearray(before)
            for y in range(190,290):
                for x in range(250,350,9):reference.sprite('interface/windowcommon.img',28,(x,y),clip=(250,190,350,290))
            self.assertEqual(bytes(reference.canvas),after)
            self.assertEqual(alone['help']['text'],covered['help']['text'])
            self.assertIsNone(covered['focus'])
            self.assertTrue(all(hit['action']['type'] in ['window_body','window_title'] for hit in covered['hits']))
            blocked,_=self.render(root,'blocked',True,[dict(type='pointer',x=270,y=270)])
            self.assertNotIn('help',blocked)

    def test_help_dies_with_owner_and_respects_focus(self):
        """隐藏、析构、离开与系统失焦不能留下旧说明，也不会改变控件焦点。"""
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for name,command in [('hidden',dict(type='visible',control=0,value=False)),('destroyed',dict(type='destroy',control=0)),
                ('left',dict(type='pointer_leave')),('unfocused',dict(type='window_focus',value=False))]:
                report,_=self.render(root,name,False,[dict(type='pointer',x=205,y=300),command])
                self.assertNotIn('help',report,name);self.assertIsNone(report['focus'])
            report,_=self.render(root,'empty',False,[dict(type='pointer',x=205,y=300)],'')
            self.assertNotIn('help',report)

    def test_help_width_executes_native_rounding_block(self):
        """十二像素整倍数保留原 x87 乘法精度，不能先存 f32 再向上取整。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EBX,UC_X86_REG_ESI,UC_X86_REG_ESP,UC_X86_REG_FPCW
        native=OriginalGameWindows()
        with tempfile.TemporaryDirectory() as folder:
            for count in [1,2,4,8,12,20]:
                report,_=self.render(Path(folder),f'width-{count}',False,[dict(type='pointer',x=205,y=300)],'A'*count)
                frame=native.stack;native.write(frame-0x10,report['help_text_width']);native.cpu.mem_write(frame-0x21,b'\xff')
                for register,value in [(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,frame-0x1000),(UC_X86_REG_EAX,11),(UC_X86_REG_ESI,1),(UC_X86_REG_EBX,1),(UC_X86_REG_FPCW,0x27f)]:native.cpu.reg_write(register,value)
                native.cpu.emu_start(0xa52593,0xa525c0,count=10000)
                columns=native.cpu.reg_read(UC_X86_REG_EAX)
                self.assertEqual(report['help']['rect'][2],columns*12+10)

    def test_number_format_rejects_unsupported_or_incomplete_arguments(self):
        """原说明已使用的数字格式得到确定结果，未知格式或错误参数必须失败。"""
        with tempfile.TemporaryDirectory() as folder:
            source=Path(folder)/'format.json';binary=ROOT/'target/game-ui/debug/examples/help.exe'
            source.write_text(json.dumps(dict(format='%+d %3.1f%%%%',arguments=[3,2.5])),encoding='utf-8')
            result=subprocess.run([str(binary),str(source)],cwd=ROOT,capture_output=True,text=True,encoding='utf-8',timeout=30)
            self.assertEqual(result.returncode,0,result.stderr);self.assertEqual(json.loads(result.stdout),'+3 2.5%%')
            for template,arguments in [('%s',[1]),('%d',[]),('%d',[1.5]),('x',[1]),('%03d',[1]),('%.d',[1])]:
                source.write_text(json.dumps(dict(format=template,arguments=arguments)),encoding='utf-8')
                result=subprocess.run([str(binary),str(source)],cwd=ROOT,capture_output=True,timeout=30)
                self.assertNotEqual(result.returncode,0,template)


if __name__=='__main__':unittest.main()
