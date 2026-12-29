"""以独立 PVF/IMG/ANI 读取器验证房间整帧、时间轴和真实 TCP 入场。"""
from __future__ import annotations
import hashlib
import math
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import mysql_database
import tempfile
import unittest
from contextlib import closing
from test_characters import ROOT, CLIENT
import test_characters as characters
from reference_characters import Reference
from reference_npk import filename_key, read_index, parse_img, resolve, decode_pixels
from reference_font import BitmapFont, outline_cache
from reference_ani import parse
from reference_pvf import Archive, fixture
from test_ui_runtime import png
from viewport import HEIGHT, INSET, SIZE, WIDTH, camera_x


# Gate.map 横向四块地砖，首次跟随得到 104。所有场景层使用同一宽屏相机。
ROOM_CAMERA_X = camera_x(104, 4 * 224) + INSET
ENTRY_X = 474 - ROOM_CAMERA_X


class TownReference(Reference):
    """完全从来源声明和像素独立组合，包含原版重复动画记录。"""
    def __init__(self):
        """读取按需房间 NPK，不使用 Rust 的加载、时间轴或渲染代码。"""
        super().__init__()
        key=filename_key(ROOT/'raw-exe/DNF.exe')
        for name in ['town-resources.json','town-area-resources.json','town-object-resources.json','town-player-resources.json','game-ui-resources.json',
                     'game-ui-profile-resources.json','skill-quickslot-resources.json']:
            manifest=json.loads((ROOT/'dnf-client'/name).read_text(encoding='utf-8'))
            for package in manifest['packages']:
                path=ROOT/'dnf-client'/package['output']
                with path.open('rb') as stream:
                    for entry in read_index(stream,path.stat().st_size,key):
                        stream.seek(entry['offset']);raw=stream.read(entry['bytes'])
                        self.images[entry['path'].lower()]=(raw,parse_img(raw))
        text=self.pvf.read('map/elvengard/gate.map').decode('cp949')
        self.placements = re.findall(r'(\d+)\s+`\[(left|right)\]`\s+(\d+)\s+(\d+)\s+0',
                                     text.split('[NPC]')[1].split('[/NPC]')[0])
        block=re.search(r'\[animation\](.*?)\[/animation\]',text,re.S)[1]
        self.rows=re.findall(r'`([^`]+)`\s+`(\[[^`]+\])`\s+(-?\d+)\s+(-?\d+)\s+(-?\d+)',block)
        listing=self.pvf.read('passiveobject/passiveobject.lst').decode('utf-8-sig')
        paths={int(n):p.lower() for n,p in re.findall(r'(\d+)\s+`([^`]+)`',listing)}
        objects=re.search(r'\[passive object\](.*?)\[/passive object\]',text,re.S)[1]
        for number,x,y,z in re.findall(r'(\d+)\s+(-?\d+)\s+(-?\d+)\s+(-?\d+)',objects):
            self.assert_object_type(int(number))
            path='passiveobject/'+paths[int(number)];obj=self.pvf.read(path).decode('cp949')
            layer=re.search(r'\[layer\]\s+`([^`]+)`',obj)[1]
            strings=re.findall(r'`([^`]+)`',re.search(r'\[string data\](.*?)\[/string data\]',obj,re.S)[1])
            integers=list(map(int,re.findall(r'-?\d+',re.search(r'\[int data\](.*?)\[/int data\]',obj,re.S)[1])))
            for i,relative in enumerate(strings):
                if integers[i*2] in [0,1]:self.rows.append((path.rsplit('/',1)[0]+'/'+relative,layer,x,y,z))
        profile=json.loads((ROOT/'dnf-client/ui-font.json').read_text(encoding='utf-8'))
        self.fonts=[BitmapFont(ROOT/'dnf-client'/f['path'],f['face_index'],f['pixel_size']) for f in profile['faces']]

    def text_width(self,value):
        """按来源中英文字体的实际墨迹边界独立计算字距。"""
        result=0
        for char in value:
            glyph=self.fonts[1 if char.isascii() else 0].glyph(char)
            result+=glyph['ink_width']+1+(2 if char=='1' else 0) if glyph['ink_width'] else glyph['advance']
        return result

    def text(self,value,position,color,outline=False):
        """独立绘制来源点阵字形，使用已有中文字体的公共基线。"""
        pen=position[0]+INSET
        for char in value:
            glyph=self.fonts[1 if char.isascii() else 0].glyph(char)
            width=glyph['ink_width']
            cache=outline_cache(glyph) if outline else [[0xFFFF if v else 0 for v in row[glyph['ink_left']:glyph['ink_left']+width]] for row in glyph['mask']]
            for y,row in enumerate(cache):
                for x,word in enumerate(row):
                    xx,yy=pen+x-int(outline),position[1]+self.fonts[0].baseline-glyph['top']+y-int(outline)
                    if word and 0<=xx<WIDTH and 0<=yy<HEIGHT:
                        at=(yy*WIDTH+xx)*3;alpha=(word>>12)*17;rgb=color if word==0xFFFF else (0,0,0)
                        self.canvas[at:at+3]=bytes((s*alpha+d*(255-alpha)+127)//255 for s,d in zip(rgb,self.canvas[at:at+3]))
            pen+=width+1+(2 if char=='1' else 0) if width else glyph['advance']

    def outlined_text(self,value,position):
        """普通城镇使用原版覆盖生成的八邻域字形缓存，不套用游戏模式 7 的分支。"""
        self.text(value,position,(255,255,255),outline=True)

    def welcome_lines(self):
        """按当前入场公告及 BA7770 的 290 像素宽度独立分行，保留数字中的断行。"""
        rows = ['']
        width = 0
        for char in characters.WELCOME:
            advance = self.text_width(char)
            if width + advance > 290:
                rows.append('')
                width = 0
            rows[-1] += char
            width += advance
        return rows

    def hud(self,level,sp):
        """独立组合 MainHUD、原 SP 数字、六个扩展槽、鬼剑士初始技能与原键帽。"""
        # 城镇 HUD 还包含 A6B82A、A6B8BB 的频道标题，临时频道默认连接洛兰。
        self.sprite('interface/community.img',206,(456+INSET,0))
        self.sprite('interface/mainhud.img',77,(600+INSET,0))
        title='ch01.洛兰'
        self.text(title,(599+INSET-self.text_width(title),6),(230,200,155))
        self.sprite('interface/mainhud.img',0,(0,392))
        self.sprite('interface/mainhud.img',3,(280,441))
        # A4C16B、A5420B 和 BB69F0：普通数字为 Base 26..35，按原画布宽度在 (603,467) 居中。
        frames=[26+int(digit) for digit in str(sp)]
        image=self.images['sprite/interface/base.img'][1]
        widths=[resolve(image,index)[1]['canvas_width'] for index in frames]
        pen=603-sum(widths)//2
        for index,width in zip(frames,widths):
            self.sprite('interface/base.img',index,(pen,467))
            pen+=width
        self.sprite('interface/mainhud.img',1,(12,407))
        self.sprite('interface/mainhud.img',2,(572,407))
        for i in range(6):
            self.sprite('interface/option/shortcut.img',46+i,(84+i*30,441))
        for i, key in enumerate([55,73,58,60,61,62]):
            x=378+i*30
            self.sprite('interface/exskillquickslot.img',0,(x,405))
            self.sprite('interface/option/shortcut.img',[71,77,59,72,74,79][i],(x,405))
            if i < 3:
                path='common' if i==2 else 'swordman/effect'
                self.sprite(f'character/{path}/skillicon.img',[10,94,0][i],(x,441))
                self.sprite('interface/skillbuywindow.img',60,(x+9,441))
                self.sprite('interface/skillbuywindow.img',62,(x+24,441))
            self.sprite('interface/option/shortcut.img',key,(x,441))
        for index in range(5):self.sprite('interface/mainhud.img',5+index*3,(280+index*17,449))
        self.sprite('interface/mainhud.img',30,(60,468))
        label=f'Lv.{level}'
        self.outlined_text(label,(20+(37-self.text_width(label))//2,467))
        # BC2247..BC2317 对整行绘制黑色八邻域，然后绘制通知正文。
        for index, line in enumerate(self.welcome_lines()):
            y = 53 + 8 + index * 16
            for dx in (-1, 0, 1):
                for dy in (-1, 0, 1):
                    if dx or dy:
                        self.text(line, (21 - INSET + dx, y + dy), (0, 0, 0))
            self.text(line, (21 - INSET, y), (230, 200, 155))

    def floor(self, elapsed):
        """4B2880 先叠加本人光圈，AD5F97 再按当前 Rest 主体遮罩独立反算投影采样点。"""
        phase = min(elapsed % 800, 800 - elapsed % 800)
        self.sprite('interface/base.img', 101, (ENTRY_X-63, 354-21), 2, 150+105*phase//400)
        clip = parse(self.pvf.read('character/swordman/animation/rest.ani'))
        times = self.rest_times()
        index = next(i for i, end in enumerate(times[1:]) if elapsed % times[-1] < end)
        frame = clip['frames'][index]
        path = clip['image_paths'][frame['image_path_index']]['text'] % 0
        raw, image = self.images['sprite/' + path.lower()]
        _, img = resolve(image, frame['image_frame'])
        _, pixels = decode_pixels(raw, image, frame['image_frame'])
        assert img['color'] == 14
        x0 = img['trim_x'] + frame['image_position'][0]
        y0 = img['trim_y'] + frame['image_position'][1]
        angle, scale = struct.unpack('<ff', bytes.fromhex('cdcccc3e9a99993e'))
        c, s = math.cos(angle), math.sin(angle)
        radius = math.ceil(max(math.hypot(x, y*scale)
                               for x in (x0, x0+img['width']) for y in (y0, y0+img['height'])))
        for y in range(-radius, radius):
            for x in range(-radius, radius):
                u = math.floor((x+0.5)*c - (y+0.5)*s) - x0
                v = math.floor(((x+0.5)*s + (y+0.5)*c)/scale) - y0
                if 0 <= u < img['width'] and 0 <= v < img['height'] and pixels[2*(v*img['width']+u)+1] & 128:
                    at = ((354+y)*WIDTH+INSET+ENTRY_X+x)*3
                    self.canvas[at:at+3] = bytes((v*155+127)//255 for v in self.canvas[at:at+3])

    def player(self,elapsed,actor):
        """按主体深度绘制九层角色和带真实等级姓名的头顶文字。"""
        self.swordman(elapsed,(ENTRY_X,354))
        clip=parse(self.pvf.read('character/swordman/animation/rest.ani'));frame=clip['frames'][0]
        path=clip['image_paths'][frame['image_path_index']]['text'];count=path.count('%');path=path%tuple([0]*count) if count else path
        _,body=resolve(self.images['sprite/'+path.lower()][1],frame['image_frame'])
        height=-frame['image_position'][1]-body['trim_y']
        name,level=actor;level=f'Lv.{level}';width=self.text_width(level)
        start=(ENTRY_X-(width+3+self.text_width(name))//2,354-height-24)
        self.outlined_text(level,start);self.outlined_text(name,(start[0]+width+3,start[1]))

    def rest_times(self):
        """从当前可编辑 PVF 读取每帧起点和完整循环时长，禁止假定四帧等时长。"""
        clip=parse(self.pvf.read('character/swordman/animation/rest.ani'));times=[0]
        for frame in clip['frames']:
            times.append(times[-1]+next(p['value']['value'] for p in frame['parameters'] if p['code']==12))
        return times

    def assert_object_type(self,number):
        """固定 EXE 的 610710 case 0x2B2 对应 CNGuildAgitEntrance，其他对象不套用该数据语义。"""
        if number!=690:raise ValueError('uninvestigated object type')

    def residents(self, elapsed, front):
        """从入场 MAP 的 NPC 放置表补齐全屏参照，金库停在初始容量帧。"""
        if 'sprite/map/gatestorage.img' not in self.images:
            key = filename_key(ROOT/'raw-exe/DNF.exe')
            for name in ('npc', 'npc-overhead', 'storage'):
                for package in json.loads((ROOT/'dnf-client'/f'{name}-resources.json').read_bytes())['packages']:
                    path = ROOT/'dnf-client'/package['output']
                    with path.open('rb') as stream:
                        for e in read_index(stream, path.stat().st_size, key):
                            stream.seek(e['offset'])
                            raw = stream.read(e['bytes'])
                            self.images[e['path'].lower()] = raw, parse_img(raw)
        labels = {2: ('npc_se','赛丽亚 '), 32: ('postbox','邮件箱'), 22: ('storage','破烂的铁质金库'),
                  1005: ('lunar_2018_ophelia','代币商店 NPC')}
        for number, direction, wx, wy in sorted(self.placements, key=lambda row:int(row[3])):
            if (int(wy)>234) != front:
                continue
            x, y = int(wx)-ROOM_CAMERA_X, int(wy)+120
            path, text = labels[int(number)]
            ani = parse(self.pvf.read(f'npc/animation/{path}.ani'))
            frames = ani['frames']
            times = [next(p['value']['value'] for p in f['parameters'] if p['code']==12) for f in frames]
            time = elapsed % sum(times) if int(number)!=22 and len(frames)>1 else 0
            index = 0
            while time >= times[index] and index+1<len(frames):
                time -= times[index]
                index += 1
            f = frames[index]
            image = ani['image_paths'][f['image_path_index']]['text'].lower()
            data = self.images['sprite/'+image][1]
            _, first = resolve(data, frames[0]['image_frame'])
            head = y + frames[0]['image_position'][1] + first['trim_y']
            dx, dy = f['image_position']
            negative = any(p['code']==7 and p['value']['value'][0]>>31 for p in f['parameters'])
            self.sprite(image, f['image_frame'], (x+dx,y+dy), mirror=(direction=='left') != negative, anchor=x)
            self.text(text, (x-self.text_width(text)//2,head-(15 if int(number)==22 else 16)), (230,200,155), True)
            if int(number)==2:
                self.quest_point = (x-30,head-70)

    def town_controls(self, elapsed):
        """入场页的领取按钮及赛丽亚任务标志，沿用各自的常态帧和亮度周期。"""
        self.sprite('interface/windowcommon.img',12,(574+INSET,77))
        label = '物品领取'
        x = 575+INSET+(56-self.text_width(label))//2
        y = 77+(23-max(f.height for f in self.fonts))//2
        self.text(label,(x,y+1),(0,0,0))
        self.text(label,(x,y),(221,197,141))
        phase = min(elapsed%800,800-elapsed%800)
        # 55731A 史诗任务入口前景和光晕共用同一明暗周期。
        alpha = 255*(400-phase)//400
        self.sprite('common/etc/npcquest.img',0,self.quest_point,2,alpha)
        self.sprite('common/etc/npcquest.img',1,self.quest_point,0,alpha)

    def room(self,elapsed,actor=False,hud=False,sp=0):
        """核对 54ECF0 层次、48F8D0 首次跟随和 51BE50 的纵坐标偏移。"""
        self.canvas=bytearray(bytes.fromhex('27232b')*(WIDTH*HEIGHT))
        hud_level=actor[1] if actor else None
        layers=['[distantback]','[middleback]','[closeback]','[bottom]','[normal]','[close]','[cover]']
        rows=sorted(enumerate(self.rows),key=lambda item:(layers.index(item[1][1]),int(item[1][3]) if item[1][1]=='[normal]' else 0,item[0]))
        floor_pending = bool(actor)
        for _,(path,layer,x,y,z) in rows:
            if floor_pending and layers.index(layer)>=layers.index('[normal]'):
                self.floor(elapsed)
                floor_pending=False
            if actor and (layers.index(layer)>layers.index('[normal]') or layer=='[normal]' and int(y)>234):
                self.residents(elapsed,False)
                self.player(elapsed,actor)
                self.residents(elapsed,True)
                actor=False
            script_path=path.lower() if path.lower().startswith('passiveobject/') else 'map/elvengard/'+path.lower()
            clip=parse(self.pvf.read(script_path))
            frames=clip['frames']
            delays=[next((p['value']['value'] for p in f['parameters'] if p['code']==12),0) for f in frames]
            looping=any(p['code']==0 and p['value']['value'] for p in clip['global_parameters'])
            remaining=elapsed%sum(delays) if looping else min(elapsed,sum(delays)-1)
            index=0
            while index<len(frames)-1 and remaining>=delays[index]:
                remaining-=delays[index];index+=1
            frame=frames[index]
            params={p['code']:p['value']['value'] for p in frame['parameters']}
            alpha=params.get(9,[255]*4)[3]
            if params.get(10,0) and delays[index]:
                following=frames[(index+1)%len(frames)]
                next_alpha=next((p['value']['value'][3] for p in following['parameters'] if p['code']==9),255)
                alpha=int(alpha+(next_alpha-alpha)*remaining/delays[index])
            effect=params.get(11,{'mode':0})['mode']
            image=clip['image_paths'][frame['image_path_index']]['text']
            offset=frame['image_position']
            self.sprite(image,frame['image_frame'],(int(x)-ROOM_CAMERA_X+offset[0],int(y)-int(z)+120+offset[1]),effect,alpha)
        if actor:self.player(elapsed,actor)
        if hud:
            self.town_controls(elapsed)
            self.hud(hud_level,sp)
        return bytes(self.canvas)


class TownPixels(unittest.TestCase):
    """全屏像素、光效时刻、版本与解析失败边界。"""
    def test_complete_room_and_interpolated_lights(self):
        """逐像素核对静态房间与循环前后的六个时刻，不能用单帧通过代替时间轴。"""
        reference=TownReference()
        hashes=set()
        with tempfile.TemporaryDirectory() as folder:
            for elapsed in [0,500,1000,1500,2000,2500]:
                output=Path(folder)/f'room-{elapsed}.png'
                result=subprocess.run([str(CLIENT),'--town','--elapsed',str(elapsed),'--screenshot',str(output)],cwd=ROOT,capture_output=True,timeout=30)
                self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
                report=json.loads(result.stdout)
                self.assertEqual(report['town']['map_path'],'map/elvengard/gate.map')
                self.assertEqual(report['town']['entry']['position'],[474,234])
                self.assertEqual(report['town']['camera'],[104,0])
                self.assertEqual(report['ui']['controls'],9)
                self.assertEqual(report['ui']['pending'],[])
                w, h, rows = png(output)
                self.assertEqual((w, h), SIZE)
                actual=b''.join(rows);expected=reference.room(elapsed)
                self.assertEqual(actual,expected,f'room frame {elapsed}')
                hashes.add(hashlib.sha256(actual).hexdigest())
        self.assertEqual(len(hashes),3)

    def test_twn_and_til_complete_declarations(self):
        """遍历全部 TWN/TIL；原始截断条目继续明确失败，禁止用兼容填充消除诊断。"""
        tool=CLIENT.parent/('pvf-tool.exe' if os.name=='nt' else 'pvf-tool')
        # 单次进程汇总全部声明，避免逐文件启动数千进程。
        result=subprocess.run([str(tool),'town-verify',str(ROOT/'dnf-client/Script.pvf')],cwd=ROOT,capture_output=True,timeout=60)
        self.assertEqual(result.returncode,1)
        report=json.loads(result.stdout)
        self.assertEqual(report['towns'],10);self.assertEqual(report['tiles'],1777)
        baseline=json.loads((ROOT/'docs/pvf-script/evidence/town-script-diagnostics.json').read_text(encoding='utf-8'))
        pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
        expected=[]
        for diagnostic in baseline['diagnostics']:
            self.assertEqual(hashlib.sha256(pvf.read(diagnostic['path'])).hexdigest(),diagnostic['sha256'])
            expected.append({key:diagnostic[key] for key in ['path','error']})
        self.assertEqual(report['diagnostics'],expected)

    def test_malformed_records_fail_without_partial_scene(self):
        """不完整记录及未知标签不得变成静默缺层。"""
        tool=CLIENT.parent/('pvf-tool.exe' if os.name=='nt' else 'pvf-tool')
        with tempfile.TemporaryDirectory() as folder:
            for kind,text in [('til','[IMAGE]\n``\n0\n[pass type]\n0'),('twn','[area]\n1\n`Gate.map`\n`[gate]`\n474\n234'),('map','[tile]\n`a.til`\n[/tile]\n[animation]\n`a.ani`\n`[close]`\n0\n0\n[/animation]'),('map','[unknown]\n1')]:
                path=Path(folder)/'bad.pvf';path.write_bytes(fixture([('test.'+kind,text.encode())]))
                result=subprocess.run([str(tool),kind,str(path),'test.'+kind],cwd=ROOT,capture_output=True,timeout=10)
                self.assertNotEqual(result.returncode,0)


class TownNetwork(unittest.TestCase):
    """只复用隔离服务端进程夹具，协议仍由独立 Python 生成。"""
    setUp=characters.CharacterTests.setUp
    start=characters.CharacterTests.start
    stop=characters.CharacterTests.stop
    tearDown=characters.CharacterTests.tearDown
    peer=characters.CharacterTests.peer
    ui=characters.CharacterTests.ui

    def assert_room_pixels(self,actual,expected):
        """像素失败只报告首个坐标及颜色，保留完整独立比较而不输出整张字节数组。"""
        if actual==expected:
            return
        self.assertEqual(len(actual),len(expected))
        at=next(i for i,(a,b) in enumerate(zip(actual,expected)) if a!=b)//3*3
        self.fail(f'pixel ({at//3%WIDTH},{at//3//WIDTH}): {tuple(actual[at:at+3])} != {tuple(expected[at:at+3])}')

    def test_actual_held_input_moves_and_focus_loss_stops(self):
        """真实业务控制器连接城镇积分、Move 装备层、相机与松键/失焦清理，无桌面自动操作。"""
        peer=self.peer();peer.roster();peer.create('移动输入');peer.close()
        events=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),
                dict(type='checkpoint',name='entry'),dict(type='physical_key_state',key='Numpad2',down=True),
                dict(type='tick',milliseconds=100),dict(type='checkpoint',name='numpad'),
                dict(type='physical_key_state',key='Numpad2',down=False),dict(type='physical_key_state',key='ArrowRight',down=True),
                dict(type='tick',milliseconds=100),dict(type='checkpoint',name='right'),
                dict(type='tick',milliseconds=100),dict(type='checkpoint',name='held'),
                dict(type='window_focus',value=False),dict(type='tick',milliseconds=100),
                dict(type='checkpoint',name='unfocused'),dict(type='window_focus',value=True),
                dict(type='tick',milliseconds=100),dict(type='checkpoint',name='stopped'),
                dict(type='key_state',key='ArrowLeft',down=True),dict(type='tick',milliseconds=100),
                dict(type='key_state',key='ArrowLeft',down=False),dict(type='tick',milliseconds=100),
                dict(type='checkpoint',name='released')]
        report,_=self.ui(events,'town-held-movement')
        states=report['checkpoints']
        self.assertEqual(states['entry']['town']['player']['axes'][0]['position'],474)
        self.assertEqual(states['numpad']['town']['player']['axes'],states['entry']['town']['player']['axes'])
        self.assertAlmostEqual(states['right']['town']['player']['axes'][0]['position'],496.3,places=3)
        self.assertAlmostEqual(states['held']['town']['player']['axes'][0]['position'],518.6,places=3)
        self.assertEqual(states['unfocused']['town']['player']['axes'],states['stopped']['town']['player']['axes'])
        self.assertEqual(states['released']['town']['player']['axes'][0]['velocity'],0)
        self.assertLess(states['released']['town']['player']['axes'][0]['position'],states['stopped']['town']['player']['axes'][0]['position'])
        parameters=states['right']['ui']['parameters']
        layers=[p for name,p in zip(states['right']['control_names'],parameters) if name.startswith('appearance-')]
        self.assertEqual(len(layers),9)
        self.assertTrue(all('/move.ani/' in p['parameters']['path'] for p in layers))
        self.assertTrue(states['right']['town']['motion']['moving'])

    def test_select_enter_return_and_reenter(self):
        """真实页面创建后进入房间，返回角色列表再进入，验证租约和动画生命周期。"""
        peer=self.peer();peer.roster();self.assertEqual(peer.create('列表首位')[0],b'\1');self.assertEqual(peer.create('房间测试')[0],b'\1');peer.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:db.execute('UPDATE characters SET level=5 WHERE name=?',('房间测试',))
        reference=TownReference();times=reference.rest_times()
        events=[dict(type='wait_server'),dict(type='key',key='ArrowRight'),dict(type='tick',milliseconds=times[1]),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='checkpoint',name='entered'),dict(type='tick',milliseconds=times[2]),dict(type='key',key='Escape'), dict(type='click', control='system:character'),dict(type='wait_server'),dict(type='checkpoint',name='returned'),dict(type='key',key='Enter'),dict(type='wait_server')]
        # 明确最终指针位置，避免上一次点击系统菜单的坐标影响全屏像素对照。
        events.append(dict(type='pointer', x=320, y=300))
        report,output=self.ui(events,'town-entry')
        self.assertEqual(report['checkpoints']['entered']['flow']['page'],'town')
        self.assertEqual(report['checkpoints']['returned']['flow']['page'],'select')
        self.assertIsNone(report['checkpoints']['returned']['town'])
        self.assertEqual(report['flow']['page'],'town')
        self.assertIsNone(report['flow']['modal'])
        self.assertEqual(report['ui']['path'],'map/elvengard/gate.map')
        actors=[(name,state) for name,state in zip(report['control_names'],report['ui']['states']) if name.startswith('appearance-')]
        self.assertEqual(len(actors),9)
        self.assertTrue(all(name.startswith('appearance-1-房间测试-') for name,_ in actors))
        self.assertTrue(all(state['position']==[ENTRY_X,354] and state['visible'] for _,state in actors))
        welcome = reference.welcome_lines()
        channel_controls={'channel-panel','channel-orb','current-channel'}
        self.assertTrue(channel_controls.issubset(report['control_names']))
        progress_controls={'hud:experience','hud:sp','hud:fatigue','hud:level-toggle'}
        self.assertTrue(progress_controls.issubset(report['control_names']))
        item_keys={f'hud:item-key:{i}' for i in range(6)}
        self.assertTrue(item_keys.issubset(report['control_names']))
        town_controls = {f'town:npc:{i}{suffix}' for i in range(3) for suffix in ('',':name')}
        npc_index=report['control_names'].index('town:npc:1')
        town_controls.update(['town:storage:0','town:storage-name','claim:open',
                              f'npc-mark:2:{npc_index}:light:0',f'npc-mark:2:{npc_index}:face:1'])
        self.assertTrue(town_controls.issubset(report['control_names']))
        self.assertEqual(report['ui']['controls'], 42 + len(town_controls) + len(channel_controls) + len(welcome) + len(progress_controls) + len(item_keys))
        states=dict(zip(report['control_names'],report['ui']['states']))
        self.assertEqual([states[f'chat:line:{i}']['text'] for i in range(len(welcome))], welcome)
        self.assertEqual(states['town-player-name']['text'],'房间测试')
        self.assertEqual(states['town-player-level']['text'],'Lv.5')
        styles=dict(zip(report['control_names'],report['ui']['parameters']))
        self.assertTrue(styles['town-player-name']['parameters']['outline'])
        self.assertTrue(styles['town-player-level']['parameters']['outline'])
        self.assertEqual(states['town-player-circle']['position'],[ENTRY_X-63,333])
        actual=b''.join(png(output)[2]);reference=TownReference()
        reference.room(0,actor=('房间测试',5),hud=True,sp=report['game_ui']['data']['skill_info']['sp'])
        reference.sprite('interface/base.img',62,(320,300))
        self.assert_room_pixels(actual,bytes(reference.canvas))
        self.assertNotEqual(actual,reference.room(0))

    def test_selected_actor_rest_frames_and_depth(self):
        """实际入城角色九层 Rest 四帧循环完整可见，前景仍在角色之后绘制。"""
        peer=self.peer();peer.roster();self.assertEqual(peer.create('入场角色')[0],b'\1');peer.close()
        reference=TownReference();hashes=set()
        capture=os.environ.get('DNF_TEST_TOWN_CAPTURE_DIR')
        times=reference.rest_times()
        for index,elapsed in enumerate(times):
            events=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='tick',milliseconds=elapsed)]
            report,output=self.ui(events,f'actor-{elapsed}')
            actual=b''.join(png(output)[2]);self.assert_room_pixels(actual,reference.room(elapsed,actor=('入场角色',1),hud=True,
                sp=report['game_ui']['data']['skill_info']['sp']))
            names=report['control_names'];indices=[i for i,name in enumerate(names) if name.startswith('appearance-')]
            self.assertEqual(len(indices),9)
            self.assertEqual([report['ui']['states'][i]['animation']['frame'] for i in indices],[index%(len(times)-1)]*9)
            self.assertTrue(all(report['ui']['states'][i]['position']==[ENTRY_X,354] for i in indices))
            front=[i for i,p in enumerate(report['ui']['parameters']) if names[i].startswith('map-') and p.get('parameters',{}).get('path','').lower().endswith('gatepillar.ani')]
            self.assertTrue(front)
            self.assertGreater(min(front),max(indices))
            hashes.add(hashlib.sha256(actual).hexdigest())
            if capture:
                destination=Path(capture)/f'player-{elapsed}.png';destination.write_bytes(output.read_bytes())
                destination.with_suffix('.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
        self.assertGreater(len(hashes),1)

    def test_native_position_and_private_area_notifications(self):
        """成功通知保留原生包体格式；参考入口允许客户端坐标，不强制等于 TWN 出生点。"""
        peer=self.peer();peer.roster();peer.create('入场协议')
        peer.send(4,b'\0');selection=peer.receive()[2];sync=peer.read_player_sync()
        actor=struct.unpack_from('<H',selection,9)[0]
        self.assertEqual([struct.unpack_from('<H',body,3)[0] for opcode,body in sync if opcode==2],[actor,actor])
        self.assertEqual(selection[83:87],bytes([1,0,1,30]))
        peer.send(37,struct.pack('<HHBH',474,234,5,0))
        self.assertEqual(peer.receive(),(0,3,struct.pack('<BHB',1,actor,0)))
        body=struct.pack('<HBBHHBB',actor,1,1,474,234,5,3)
        self.assertEqual(peer.receive(), characters.WELCOME_FRAME)
        self.assertEqual(peer.receive(),(0,23,body))
        self.assertEqual(peer.receive(),(0,24,bytes([1,1,1,0])+body[:2]+body[4:]))
        peer.send(7);self.assertEqual(peer.receive(),(1,7,b'\1\0'))
        peer.send(37,struct.pack('<HHBH',474,234,5,0))
        with self.assertRaises((EOFError,ConnectionError)):peer.receive()
        bad=self.peer();bad.roster();bad.send(4,b'\0');selection=bad.receive()[2];self.assertEqual(selection[0],1);bad.read_player_sync()
        bad.send(37,struct.pack('<HHBH',475,234,5,0))
        next_actor=struct.unpack_from('<H',selection,9)[0]
        self.assertNotEqual(actor,next_actor)
        actor=next_actor
        self.assertEqual(bad.receive(),(0,3,struct.pack('<BHB',1,actor,0)))
        body=struct.pack('<HBBHHBB',actor,1,1,475,234,5,3)
        self.assertEqual(bad.receive(), characters.WELCOME_FRAME)
        self.assertEqual(bad.receive(),(0,23,body))
        self.assertEqual(bad.receive(),(0,24,bytes([1,1,1,0])+body[:2]+body[4:]))

    def test_movement_persists_without_reentry_or_other_private_room_broadcast(self):
        """真实 TCP 连续移动与返回形成处理屏障，并独立核对 MySQL 及私人房间隔离。"""
        import socket
        import mysql_database
        first=self.peer();first.roster();first.create('移动甲');first.create('移动乙')
        second=self.peer();second.roster()
        ids=[]
        for peer,index in [(first,0),(second,1)]:
            peer.send(4,bytes([index]));selection=peer.receive()[2];peer.read_player_sync()
            character_id=struct.unpack_from('<I',selection,1)[0]
            actor=struct.unpack_from('<H',selection,9)[0];ids.append((character_id,actor))
            peer.send(37,struct.pack('<HHBH',474,234,5,0))
            self.assertEqual(peer.receive(),(0,3,struct.pack('<BHB',1,actor,0)))
            self.assertEqual(peer.receive(), characters.WELCOME_FRAME)
            self.assertEqual(peer.receive()[1],23)
            self.assertEqual(peer.receive()[1],24)
        self.assertNotEqual(ids[0][1],ids[1][1])
        for x,direction,speed in [(475,6,100),(476,255,32768),(477,0,65535),(478,5,0)]:
            first.send(37,struct.pack('<HHBH',x,250,direction,speed))
        first.send(7)
        self.assertEqual(first.receive(),(1,7,b'\1\0'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT town,area,x,y,direction FROM character_area WHERE character_id=?', (ids[0][0],)).fetchone(),(1,1,478,250,5))
        second.sock.settimeout(0.2)
        with self.assertRaises(socket.timeout):second.receive()
        second.sock.settimeout(5)
        second.send(7);self.assertEqual(second.receive(),(1,7,b'\1\0'))


if __name__=='__main__':
    unittest.main()
