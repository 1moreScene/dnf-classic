"""以真实 Rust TCP 会话、MySQL 及公共 CharacterFlow 验证城镇 HUD 和 I/M 窗口。"""
from viewport import INSET, WIDTH
from contextlib import closing,contextmanager
import json
from pathlib import Path
import select
import socket
import mysql_database
import struct
import threading
import unittest
import test_characters as characters
from reference_attributes_exe import OriginalAttributes


@contextmanager
def without_character_details(address):
    """透明转发真实 Rust 会话，只删除 USERINFO1，以稳定复现旧服务端缺通知的路径。"""
    stopped=threading.Event();connections=[];errors=[];dropped=[]
    with closing(socket.socket()) as listener:
        listener.bind(('127.0.0.1',0));listener.listen();listener.settimeout(5)

        def relay():
            """命令原样转发，服务端按完整七字节头分帧，不能破坏其它通知或区域回应。"""
            try:
                client,server=characters.tls_proxy(listener,address);connections.extend([client,server])
                pending=bytearray()
                while not stopped.is_set():
                    ready,_,_=select.select([client,server],[],[],0.1)
                    for connection in ready:
                        data=connection.recv(65536)
                        if not data:return
                        if connection is client:
                            server.sendall(data)
                            continue
                        pending.extend(data)
                        while len(pending)>=7:
                            kind,opcode,size=struct.unpack_from('<BHI',pending)
                            assert 7<=size<=4*1024*1024
                            if len(pending)<size:break
                            frame=bytes(pending[:size]);del pending[:size]
                            subtype=(((frame[7]<<6)|(frame[7]>>2))&255)^0xb5 if size>7 else None
                            if (kind,opcode,subtype)==(0,2,1):dropped.append(frame)
                            else:client.sendall(frame)
            except Exception as error:
                if not stopped.is_set():errors.append(error)

        worker=threading.Thread(target=relay,daemon=True);worker.start()
        try:
            yield listener.getsockname(),dropped
        finally:
            stopped.set()
            for connection in connections:connection.close()
            worker.join(timeout=10)
            assert not worker.is_alive(),'notification relay did not stop'
            assert not errors,errors


class GameUiSession(unittest.TestCase):
    """隔离数据库与端口，使用真实服务器通知，不能用离屏假数据绕过主流程。"""
    setUp=characters.CharacterTests.setUp
    start=characters.CharacterTests.start
    stop=characters.CharacterTests.stop
    tearDown=characters.CharacterTests.tearDown
    peer=characters.CharacterTests.peer
    ui=characters.CharacterTests.ui

    def prepare(self):
        """创建两个真实角色，仅向测试所有的数据库写入明确库存与进度夹具。"""
        peer=self.peer();peer.roster();peer.create("窗口甲");peer.create("窗口乙");peer.close()
        with closing(mysql_database.Session(self.root/"characters.json")) as database:
            with database:
                ids=[row[0] for row in database.execute("SELECT character_id FROM characters ORDER BY slot_index")]
                database.execute("INSERT INTO account_currency(account_id,cera) SELECT account_id,987654 FROM characters WHERE character_id=?",(ids[0],))
                for identity,gold,experience in [(ids[0],1234567,500),(ids[1],654,750)]:
                    database.execute("UPDATE character_progress SET gold=?,revival_coins=4,win_points=17,experience=?,skill_points=9,cargo_capacity=16 WHERE character_id=?",(gold,experience,identity))
                database.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(?,0,9,27000,123)",(ids[0],))
                database.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(?,3,9,27000,123)",(ids[0],))
        return ids

    def visible(self, report):
        """只计算实际活动所有者，不把池中已关闭对象当作窗口。"""
        return [window for window in report["game_ui"]["manager"]["instances"] if window["visible"]]

    def test_entry_data_native_attributes_and_windows(self):
        """真实会话建立后操作窗口，并将网络安装后的属性与原机器码逐项比对。"""
        self.prepare()
        events=[dict(type="wait_server"),dict(type="key",key="Enter"),dict(type="wait_server"),dict(type="checkpoint",name="entry"),
            dict(type="key",key="I"),dict(type="checkpoint",name="inventory"),dict(type="key",key="M"),dict(type="checkpoint",name="both",screenshot=str(self.root/"both.png")),
            dict(type="pointer",x=440,y=30),dict(type="mouse",down=True),dict(type="pointer",x=240,y=100),dict(type="tick",milliseconds=100),dict(type="mouse",down=False),dict(type="checkpoint",name="dragged"),
            dict(type="key",key="Escape"),dict(type="checkpoint",name="closed"),dict(type="key",key="I"),dict(type="click",control="game-window:inventory:close")]
        hidden=[dict(type='visible',control=f'personal:appearance:0-{index}',value=False) for index in range(9)]
        shown=[dict(type='visible',control=f'personal:appearance:0-{index}',value=True) for index in range(9)]
        events[8:8]=hidden+[dict(type='checkpoint',name='without-preview',screenshot=str(self.root/'without-preview.png'))]+shown
        report,output=self.ui(events,"session-windows")
        points=report["checkpoints"];entry=points["entry"];data=entry["game_ui"]["data"]
        self.assertEqual(entry["flow"]["page"],"town")
        self.assertEqual(data["inventory"]["spaces"]["0"]["0"]["additional"],1234567)
        self.assertEqual(data["inventory"]["spaces"]["0"]["9"]["id"],27000)
        self.assertEqual(data["inventory"]["cargo_capacity"],16)
        self.assertEqual(data["progress"]["experience"],500)
        self.assertEqual(data["cera"],987654)
        native=OriginalAttributes().initial({},raw=bytes(data["details"][0]["stats"]["raw"])+bytes(4))
        actual=entry["game_ui"]["status"]["attributes"]["values"]
        self.assertEqual({tag:value["base"] for tag,value in actual.items()},native)
        self.assertEqual(entry["game_ui"]["status"]["hp"]["value"],native["[hp max]"])
        self.assertEqual(entry["game_ui"]["status"]["mp"]["value"],native["[mp max]"])
        self.assertIn("hud:hp",entry["control_names"]);self.assertIn("hud:mp",entry["control_names"])
        self.assertEqual([window["kind"] for window in self.visible(points["inventory"])],[dict(Resident=0)])
        self.assertEqual(len(self.visible(points["both"])),2)
        both=points["both"];states=dict(zip(both["control_names"],both["ui"]["states"]))
        self.assertEqual(states["personal:attribute-value:0"]["text"],f'{native["[hp max]"]}/{native["[hp max]"]}')
        self.assertIn("inventory:item:9",states);self.assertIn("inventory:equipment:0",states)
        self.assertTrue(states['inventory:kind:0']['tab_selected'])
        self.assertTrue(states['inventory:page:0']['tab_selected'])
        self.assertTrue(states['personal:page:0']['tab_selected'])
        self.assertEqual(states['personal:job']['text'],'[鬼剑士]')
        styles=dict(zip(both['control_names'],both['ui']['parameters']))
        self.assertEqual(states['hud:level']['position'],[20,467])
        self.assertEqual((styles['hud:level']['parameters']['width'],styles['hud:level']['parameters']['alignment'],styles['hud:level']['parameters']['outline']),(37,1,True))
        layers=[(name,state) for name,state in states.items() if name.startswith('personal:appearance:')]
        self.assertEqual(len(layers),9)
        self.assertTrue(all(state['position']==[169,261] for _,state in layers))
        self.assertTrue(all('/stay.ani/' in styles[name]['parameters']['path'] for name,_ in layers))
        before=b''.join(characters.png(self.root/'both.png')[2]);after=b''.join(characters.png(self.root/'without-preview.png')[2])
        changed=[index//3 for index in range(0,len(before),3) if before[index:index+3]!=after[index:index+3]]
        self.assertGreater(len(changed),100)
        self.assertTrue(all(129<=pixel%WIDTH-INSET<229 and 129<=pixel//WIDTH<210 for pixel in changed),'preview escaped its native rectangle')
        self.assertEqual(states["inventory:currency:0"]["text"],"1,234,567 金币")
        self.assertEqual(states["inventory:currency:1"]["text"],"4 个")
        self.assertEqual(states["inventory:currency:2"]["text"],"17 点")
        self.assertEqual(states["inventory:currency:cera"]["text"],"987654 点券")
        self.assertEqual(next(window for window in self.visible(points["dragged"]) if window["kind"]==dict(Resident=0))["position"],[134,110])
        self.assertEqual(points["closed"]["flow"]["page"],"town");self.assertEqual(self.visible(points["closed"]),[])
        self.assertIn("hud:background",points["closed"]["control_names"])
        self.assertEqual(self.visible(report),[])
        capture=characters.os.environ.get("DNF_TEST_GAME_UI_CAPTURE_DIR")
        if capture:
            destination=Path(capture);destination.mkdir(parents=True,exist_ok=True)
            (destination/"session-windows.png").write_bytes(output.read_bytes())
            (destination/"session-both.png").write_bytes((self.root/"both.png").read_bytes())
            (destination/"session-windows.json").write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding="utf-8")

    def test_return_switch_character_and_new_session_lifecycle(self):
        """返回和换角色清空旧窗口、所有者及库存，再由新 ActorId 安装真实数据。"""
        self.prepare()
        events=[dict(type="wait_server"),dict(type="key",key="Enter"),dict(type="wait_server"),dict(type="key",key="I"),dict(type="key",key="M"),dict(type="key",key="Escape"),
            dict(type="key",key="Escape"), dict(type='click', control='system:character'),dict(type="wait_server"),dict(type="checkpoint",name="roster"),dict(type="key",key="ArrowRight"),dict(type="key",key="Enter"),dict(type="wait_server"),dict(type="checkpoint",name="second"),dict(type="key",key="I")]
        report,_=self.ui(events,"session-switch")
        roster=report["checkpoints"]["roster"]
        self.assertEqual(roster["flow"]["page"],"select");self.assertIsNone(roster["game_ui"]["status"])
        self.assertEqual(self.visible(roster),[])
        second=report["checkpoints"]["second"];data=second["game_ui"]["data"]
        self.assertEqual(second["flow"]["characters"][second["flow"]["selected"]]["name"],"窗口乙")
        self.assertEqual(data["inventory"]["spaces"]["0"]["0"]["additional"],654)
        self.assertNotIn("9",data["inventory"]["spaces"]["0"])
        self.assertEqual(data["progress"]["experience"],750)
        self.assertEqual(self.visible(second),[]);self.assertEqual(len(self.visible(report)),1)

    def test_portrait_stays_on_frame_zero_while_town_advances(self):
        """画像经时间推进和关闭重开仍固定首帧，城镇人物继续播放；裁剪内像素逐项相等。"""
        self.prepare()
        entry=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server')]
        initial,_=self.ui(entry,'portrait-map-controls')
        # 隐藏实际地图控件以隔离其动态背景，不能把背景动画造成的像素变化误判成画像变化。
        hidden=[dict(type='visible',control=name,value=False) for name in initial['control_names'] if name.startswith('map-')]
        self.assertTrue(hidden)
        events=entry+[dict(type='key',key='M')]+hidden+[dict(type='checkpoint',name='start',screenshot=str(self.root/'portrait-start.png'))]
        for index,elapsed in enumerate([800,300,600]):
            events+=[dict(type='tick',milliseconds=elapsed)]+hidden+[dict(type='checkpoint',name=f'time-{index}',screenshot=str(self.root/f'portrait-time-{index}.png'))]
        events+=[dict(type='key',key='M'),dict(type='tick',milliseconds=350),dict(type='key',key='M')]+hidden+[dict(type='checkpoint',name='reopened',screenshot=str(self.root/'portrait-reopened.png'))]
        report,_=self.ui(events,'portrait-static')
        samples=[];town_frames=[]
        for name in ['start','time-0','time-1','time-2','reopened']:
            point=report['checkpoints'][name];states=dict(zip(point['control_names'],point['ui']['states']))
            portrait=[state['animation'] for control,state in states.items() if control.startswith('personal:appearance:')]
            self.assertEqual(len(portrait),9)
            self.assertTrue(all(animation['frame']==0 and not animation['playing'] for animation in portrait),name)
            town_frames.append(tuple(state['animation']['frame'] for control,state in states.items() if control.startswith('appearance-')))
            filename='portrait-'+name+'.png'
            pixels=characters.png(self.root/filename)[2]
            samples.append(b''.join(row[(INSET+129)*3:(INSET+229)*3] for row in pixels[129:210]))
        self.assertTrue(all(pixels==samples[0] for pixels in samples[1:]))
        self.assertGreater(len(set(town_frames)),1,'town character was incorrectly frozen with its portrait')

    def test_cursor_physical_input_idle_focus_and_scene_lifecycle(self):
        """真实会话中空白处按下仍换帧，窗口重建不丢按键，失焦与离开归还系统指针。"""
        self.prepare()
        point=lambda name:dict(type='checkpoint',name=name)
        events=[dict(type='wait_server'),dict(type='pointer',x=10,y=10),dict(type='key',key='Enter'),dict(type='wait_server'),point('entry'),
            # 右侧 (620,160) 已能点到邮箱，这里只测空白地图的基础指针。
            dict(type='pointer',x=10,y=160),point('normal'),dict(type='mouse',down=True),point('world-down'),
            dict(type='key',key='I'),dict(type='key',key='M'),point('rebuilt-down'),dict(type='tick',milliseconds=2100),point('resident'),
            dict(type='key',key='I'),dict(type='mouse',down=False),dict(type='tick',milliseconds=1999),point('before-idle'),
            dict(type='tick',milliseconds=1),point('idle'),dict(type='right_mouse',down=True),point('right-wake'),
            dict(type='tick',milliseconds=2100),point('right-held'),dict(type='right_mouse',down=False),
            dict(type='tick',milliseconds=2000),point('idle-again'),dict(type='pointer',x=11,y=160),point('moved'),dict(type='mouse',down=True),
            dict(type='tick',milliseconds=2100),point('left-held'),
            dict(type='window_focus',value=False),point('lost'),dict(type='window_focus',value=True),point('gained'),dict(type='pointer_leave'),point('outside'),
            dict(type='pointer',x=11,y=160),point('returned'),dict(type='key',key='Escape'),dict(type='key',key='Escape'), dict(type='click', control='system:character'),dict(type='wait_server'),dict(type='pointer',x=11,y=160),point('roster'),
            dict(type='key',key='Enter'),dict(type='wait_server'),point('reentered')]
        report,_=self.ui(events,'cursor-lifecycle');points=report['checkpoints']
        cursor=lambda name:points[name]['ui']['cursor']
        self.assertEqual(cursor('entry')['position'],[10,10])
        for name in ['normal','right-wake','right-held','moved','gained','returned','reentered']:
            self.assertEqual((cursor(name)['frame'],cursor(name)['visible'],cursor(name)['owns_pointer']),(62,True,True),name)
        for name in ['world-down','rebuilt-down','resident','left-held']:
            self.assertEqual((cursor(name)['frame'],cursor(name)['visible']),(63,True),name)
        self.assertTrue(cursor('before-idle')['visible'])
        for name in ['idle','idle-again']:
            self.assertFalse(cursor(name)['visible'],name)
            self.assertTrue(cursor(name)['owns_pointer'],'idle hiding must not reveal the OS arrow')
        for name in ['lost','outside']:
            self.assertFalse(cursor(name)['visible']);self.assertFalse(cursor(name)['owns_pointer'])
        self.assertEqual(cursor('lost')['frame'],62)
        self.assertEqual(cursor('reentered')['position'],[11,160])
        self.assertEqual((cursor('roster')['frame'],cursor('roster')['visible']), (62, True))
        self.assertEqual(len(self.visible(points['before-idle'])),1)
        self.assertEqual(self.visible(points['before-idle'])[0]['kind'],dict(Popup=27))

    def test_cursor_source_pixels_above_windows_without_input_target(self):
        """以独立原 IMG 解码器在实际面板整帧上合成普通及按下指针，逐像素核对热点和层级。"""
        self.prepare()
        checkpoint=lambda name:dict(type='checkpoint',name=name,screenshot=str(self.root/f'cursor-{name}.png'))
        events=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='key',key='I'),dict(type='key',key='M'),
            checkpoint('base'),dict(type='pointer',x=200,y=390),checkpoint('normal'),dict(type='mouse',down=True),checkpoint('down')]
        report,_=self.ui(events,'cursor-pixels')
        from test_town import TownReference
        reference=TownReference()
        baseline=b''.join(characters.png(self.root/'cursor-base.png')[2])
        for name,frame in [('normal',62),('down',63)]:
            reference.canvas=bytearray(baseline)
            reference.sprite('sprite/interface/base.img',frame,(200,390))
            actual=b''.join(characters.png(self.root/f'cursor-{name}.png')[2])
            self.assertEqual(bytes(reference.canvas),actual,name)
            self.assertNotEqual(actual,baseline)
            self.assertEqual(report['checkpoints'][name]['ui']['controls'],report['checkpoints']['base']['ui']['controls'])
            self.assertEqual(report['checkpoints'][name]['ui']['hits'],report['checkpoints']['base']['ui']['hits'])
        capture=characters.os.environ.get('DNF_TEST_GAME_UI_CAPTURE_DIR')
        if capture:
            destination=Path(capture);destination.mkdir(parents=True,exist_ok=True)
            (destination/'cursor-pixels.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
            for name in ['base','normal','down']:
                (destination/f'cursor-{name}.png').write_bytes((self.root/f'cursor-{name}.png').read_bytes())

    def test_personal_all_attributes_scroll_arrows_drag_and_help(self):
        """实际会话验证三十项均有数值、滚轮/箭头/滑块同源，说明随滚动行及窗口移动而变化。"""
        self.prepare()
        point=lambda name:dict(type='checkpoint',name=name,screenshot=str(self.root/f'personal-attributes-{name}.png'))
        events=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='key',key='M'),
            dict(type='pointer',x=65,y=223),point('top'),dict(type='wheel',lines=-1),point('one'),
            dict(type='wheel',lines=-100),point('bottom'),dict(type='wheel',lines=100),
            dict(type='pointer',x=300,y=355),dict(type='mouse',down=True),dict(type='mouse',down=False),point('arrow'),
            dict(type='pointer',x=300,y=250),dict(type='mouse',down=True),dict(type='pointer',x=300,y=341),dict(type='mouse',down=False),point('drag'),
            dict(type='pointer',x=65,y=223),dict(type='wheel',lines=100),point('reset'),
            dict(type='pointer',x=160,y=78),dict(type='mouse',down=True),dict(type='pointer',x=220,y=110),dict(type='mouse',down=False),
            dict(type='pointer',x=125,y=255),point('moved'),dict(type='window_focus',value=False),point('lost'),
            dict(type='window_focus',value=True),dict(type='pointer_leave'),point('outside'),dict(type='key',key='M'),point('closed')]
        report,output=self.ui(events,'personal-attributes-scroll');points=report['checkpoints']
        states=lambda point:dict(zip(point['control_names'],point['ui']['states']))
        observed=set()
        for name,offset in [('top',0),('one',1),('bottom',7),('arrow',1),('drag',7),('reset',0)]:
            point=points[name];values=states(point)
            self.assertEqual(point['game_ui']['personal']['attribute_scroll'],offset,name)
            self.assertEqual(values['personal:attribute-scroll']['value'],offset)
            indices={int(key.split(':')[-1]) for key in values if key.startswith('personal:attribute-value:')}
            self.assertEqual(indices,set(range(offset*2,offset*2+16)),name);observed|=indices
            for index in indices:self.assertTrue(values[f'personal:attribute-value:{index}']['text'])
        self.assertEqual(observed,set(range(30)))
        top=states(points['top']);self.assertEqual(top['personal:attribute-scroll']['position'],[296,217]);self.assertEqual(top['personal:attribute-scroll']['size'],[9,144])
        self.assertIn('角色的生命值',points['top']['ui']['help']['text'])
        self.assertIn('物理攻击力',points['one']['ui']['help']['text'])
        self.assertIn('移动速度',points['bottom']['ui']['help']['text'])
        self.assertIn('850',points['bottom']['ui']['help']['text'])
        self.assertEqual(states(points['bottom'])['personal:attribute-value:19']['text'],'30')
        self.assertEqual(states(points['bottom'])['personal:attribute-value:27']['text'],'-20')
        before=points['top']['ui']['help'];after=points['moved']['ui']['help']
        self.assertEqual(before['text'],after['text'])
        self.assertEqual(after['rect'][:2],[before['rect'][0]+60,before['rect'][1]+32])
        for name in ['lost','outside','closed']:self.assertNotIn('help',points[name]['ui'])
        self.assertEqual(self.visible(points['closed']),[])
        capture=characters.os.environ.get('DNF_TEST_GAME_UI_CAPTURE_DIR')
        if capture:
            destination=Path(capture);destination.mkdir(parents=True,exist_ok=True)
            (destination/'personal-attributes-scroll.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
            (destination/'personal-attributes-scroll.png').write_bytes(output.read_bytes())
            for name in ['top','bottom']:
                (destination/f'personal-attributes-{name}.png').write_bytes((self.root/f'personal-attributes-{name}.png').read_bytes())

    def test_personal_help_hides_with_idle_cursor_and_does_not_take_focus(self):
        """原 A52420 共用指针可见门；说明不抢焦点或产生额外窗口，移开即消失。"""
        self.prepare()
        point=lambda name:dict(type='checkpoint',name=name,screenshot=str(self.root/f'help-{name}.png'))
        events=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='key',key='M'),
            point('base'),dict(type='pointer',x=65,y=223),point('shown'),dict(type='tick',milliseconds=1999),point('before-idle'),
            dict(type='tick',milliseconds=1),point('idle'),dict(type='right_mouse',down=True),point('wake'),dict(type='right_mouse',down=False),
            dict(type='pointer',x=160,y=238),point('gap'),dict(type='key',key='M'),point('closed')]
        report,_=self.ui(events,'personal-help');points=report['checkpoints']
        for name in ['shown','before-idle','wake']:
            self.assertIn('help',points[name]['ui'])
            self.assertEqual(points[name]['game_ui']['manager']['focus'],points['base']['game_ui']['manager']['focus'])
            self.assertEqual(points[name]['ui']['hits'],points['base']['ui']['hits'])
            self.assertEqual(len(self.visible(points[name])),1)
        for name in ['idle','gap','closed']:self.assertNotIn('help',points[name]['ui'])
        capture=characters.os.environ.get('DNF_TEST_GAME_UI_CAPTURE_DIR')
        if capture:
            destination=Path(capture);destination.mkdir(parents=True,exist_ok=True)
            for name in ['base','shown']:(destination/f'personal-help-{name}.png').write_bytes((self.root/f'help-{name}.png').read_bytes())

    def test_native_notification_order_and_persistence(self):
        """用独立 Python 协议检查初始同步帧及重启后库存，不依赖 Rust 协议解析器。"""
        identities=self.prepare();peer=self.peer();peer.roster();peer.send(4,b"\0")
        response=peer.receive();self.assertEqual(response[:2],(1,4))
        self.assertEqual(struct.unpack_from("<I",response[2],5)[0],987654)
        packets=peer.read_player_sync();self.assertEqual([opcode for opcode,_ in packets],[13,13,13,13,2,37,2,19])
        inventory=packets[0][1];self.assertEqual(struct.unpack_from("<H",inventory,1)[0],4)
        self.assertEqual(struct.unpack_from("<HIIBHBIBH",inventory,3)[0:3],(0,0,1234567))
        progress=struct.unpack("<BIIIHII",packets[5][1]);self.assertEqual(progress,(1,500,0,0,9,17,0))
        peer.send(7);self.assertEqual(peer.receive(),(1,7,b"\1\0"));peer.close();self.stop();self.start()
        restored=self.peer();restored.roster();restored.send(4,b"\0");self.assertEqual(restored.receive()[2][0],1)
        reloaded=restored.read_player_sync()
        for (opcode,before),(_,after) in zip(packets,reloaded):
            if opcode==2:
                self.assertEqual(before[:3]+before[5:],after[:3]+after[5:])
            else:
                self.assertEqual(before,after)
        with closing(mysql_database.Session(self.root/"characters.json")) as database:
            self.assertEqual(database.execute("SELECT gold FROM character_progress WHERE character_id=?",(identities[0],)).fetchone(),(1234567,))

    def test_missing_details_disconnects_without_exiting_client(self):
        """区域确认齐全但本机详情缺失时显示既有连接消息，进程继续存活且角色租约释放。"""
        self.prepare();original_address=self.address
        with without_character_details(original_address) as (proxy,dropped):
            self.address=proxy
            try:
                report,_=self.ui([dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server')],'missing-details')
            finally:self.address=original_address
        self.assertEqual(len(dropped),1)
        self.assertEqual(report['flow']['page'],'login')
        self.assertEqual(report['flow']['characters'], [])
        self.assertIsNone(report['flow']['selected'])
        self.assertIn('login', report['control_names'])
        self.assertFalse(report['flow']['connected'])
        self.assertIsNotNone(report['flow']['modal'])
        self.assertIsNone(report['flow']['character_session'])
        self.assertIsNone(report['game_ui']['status'])
        peer=self.peer();peer.roster();peer.send(4,b'\0')
        self.assertEqual(peer.receive()[2][0],1);peer.read_player_sync()


if __name__=="__main__":
    unittest.main()
