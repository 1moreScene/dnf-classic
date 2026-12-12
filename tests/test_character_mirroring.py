"""用真实入场、方向输入和原角色素材验证锚点镜像，不能只检查坐标或图层记录存在。"""
from __future__ import annotations
import unittest
import test_town as town_tests
from test_ui_runtime import png


def actor_pixels(path):
    """读取实际离屏输出；隐藏其它控件后只剩角色九层及统一画布背景。"""
    width,height,rows=png(path)
    return width,height,b''.join(rows)


def reflect_pixels(raw,width,height,anchor):
    """按像素中心绕世界锚点反射，独立于 Rust 的 IMG 画布、裁剪和缩放实现。"""
    background=raw[:3];result=bytearray(background*(width*height))
    for y in range(height):
        for x in range(width):
            target=2*anchor-1-x
            if 0<=target<width:
                source=(y*width+x)*3;at=(y*width+target)*3
                result[at:at+3]=raw[source:source+3]
    return bytes(result)


class CharacterMirroringTests(unittest.TestCase):
    """使用隔离 TCP/数据库，不操作用户窗口或连接正在运行的服务。"""
    setUp=town_tests.TownNetwork.setUp
    start=town_tests.TownNetwork.start
    stop=town_tests.TownNetwork.stop
    tearDown=town_tests.TownNetwork.tearDown
    peer=town_tests.TownNetwork.peer
    ui=town_tests.TownNetwork.ui

    def test_move_rest_and_repeated_turns_reflect_every_actor_pixel(self):
        """移动与静止分别验证左向逐像素镜像、返回右向以及再次转左，不以渲染对象存在代替可见。"""
        peer=self.peer();peer.roster();self.assertEqual(peer.create('镜像回归')[0],b'\1');peer.close()
        base=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server')]
        report,_=self.ui(base,'mirror-entry')
        hide=[dict(type='visible',control=name,value=False) for name in report['control_names'] if not name.startswith('appearance-')]
        anchor=report['town']['player']['axes'][0]['position']-report['town']['camera'][0]
        self.assertEqual(anchor,int(anchor));anchor=int(anchor)
        events=base.copy()
        for moving in (True,False):
            right=None
            for index,key in enumerate(('ArrowRight','ArrowLeft','ArrowRight','ArrowLeft')):
                events += [dict(type='key_state',key='ArrowRight',down=False),dict(type='key_state',key='ArrowLeft',down=False),
                           dict(type='key_state',key=key,down=True),dict(type='tick',milliseconds=0),dict(type='tick',milliseconds=0)]
                if not moving:
                    events += [dict(type='key_state',key=key,down=False),dict(type='tick',milliseconds=0),dict(type='tick',milliseconds=0)]
                state,path=self.ui(events+hide,f'mirror-{moving}-{index}')
                width,height,actual=actor_pixels(path)
                self.assertEqual(state['town']['motion'],dict(facing='Right' if key=='ArrowRight' else 'Left',moving=moving))
                self.assertEqual(state['town']['player']['axes'][0]['position']-state['town']['camera'][0],anchor)
                self.assertTrue(any(actual[at:at+3]!=actual[:3] for at in range(0,len(actual),3)),f'{key}: all actor pixels disappeared')
                if right is None:right=actual
                expected=right if key=='ArrowRight' else reflect_pixels(right,width,height,anchor)
                self.assertEqual(actual,expected,f'{key}, moving={moving}, turn={index}: actor must mirror around its world anchor')
