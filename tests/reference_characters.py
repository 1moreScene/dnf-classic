"""独立读取原始 IMG、PVF、ANI 并组合页面像素，不调用 Rust 渲染器。"""
from __future__ import annotations
import json
import re
from pathlib import Path
from reference_npk import ROOT, filename_key, read_index, parse_img, resolve, decode_pixels
from reference_pvf import Archive
from reference_ani import parse
from viewport import HEIGHT, INSET, WIDTH


class Reference:
    """按固定 EXE 的位置和层顺序组合所验证区域，文字另由字体测试覆盖。"""
    alpha_ref = 0

    def __init__(self):
        """读取实际按需素材包，保存原始像素记录与完整 PVF。"""
        self.images={}
        key=filename_key(ROOT/'raw-exe/DNF.exe')
        for name in ['ui-resources.json','character-resources.json','appearance-resources.json','default-weapon-resources.json','character-dialog-resources.json','character-effects-resources.json']:
            manifest=json.loads((ROOT/'dnf-client'/name).read_text(encoding='utf-8'))
            for package in manifest['packages']:
                path=ROOT/'dnf-client'/package['output']
                with path.open('rb') as stream:
                    for entry in read_index(stream,path.stat().st_size,key):
                        stream.seek(entry['offset'])
                        raw=stream.read(entry['bytes'])
                        self.images[entry['path'].lower()]=(raw,parse_img(raw))
        self.pvf=Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        self.canvas=bytearray(WIDTH*HEIGHT*3)

    def sprite(self,path,index,position=(0,0),effect=0,alpha=255,clip=None,*,mirror=False,anchor=0,mono=None):
        """独立解释三种来源像素格式，以整数 Alpha 或加法组合裁剪帧。"""
        path=path.lower()
        raw,image=self.images[path if path.startswith('sprite/') else 'sprite/'+path]
        _,frame=resolve(image,index)
        _,pixels=decode_pixels(raw,image,index)
        if pixels is None:
            return
        width,height=frame['width'],frame['height']
        left,top=position[0]+frame['trim_x'],position[1]+frame['trim_y']
        for y in range(height):
            yy=top+y
            if not 0<=yy<HEIGHT:
                continue
            for x in range(width):
                xx=2*anchor-left-x-1 if mirror else left+x
                if not 0<=xx+INSET<WIDTH or (clip and not(clip[0]<=xx<clip[2] and clip[1]<=yy<clip[3])):
                    continue
                at=(y*width+x)*(4 if frame['color']==16 else 2)
                if frame['color']==16:
                    b,g,r,a=pixels[at:at+4]
                else:
                    value=int.from_bytes(pixels[at:at+2],'little')
                    if frame['color']==15:
                        r,g,b,a=((value>>8)&15)*17,((value>>4)&15)*17,(value&15)*17,(value>>12)*17
                    else:
                        r,g,b=[(v<<3)|(v>>2) for v in [(value>>10)&31,(value>>5)&31,value&31]]
                        a=255 if value&32768 else 0
                if mono is not None:
                    r,g,b=mono
                a=(a*alpha+127)//255
                if a <= self.alpha_ref:
                    continue
                target=(yy*WIDTH+INSET+xx)*3
                old=self.canvas[target:target+3]
                self.canvas[target:target+3]=bytes(min(255,d+(s*a+127)//255) if effect==2 else (s*a+d*(255-a)+127)//255 for s,d in zip([r,g,b],old))

    def panel(self,rect):
        """以原始 11 像素角和 12×13 像素平铺部件组合公共面板。"""
        x,y,w,h=rect
        for row,(yy,height) in enumerate([(y,11),(y+11,h-22),(y+h-11,11)]):
            for column,(xx,width) in enumerate([(x,11),(x+11,w-22),(x+w-11,11)]):
                image=self.images['sprite/interface/windowcommon.img'][1]
                _,frame=resolve(image,row*3+column)
                for ty in range(yy,yy+height,frame['canvas_height']):
                    for tx in range(xx,xx+width,frame['canvas_width']):
                        self.sprite('interface/windowcommon.img',row*3+column,(tx,ty),clip=(xx,yy,xx+width,yy+height))

    def animation(self,path,position,elapsed=0,variation=(0,0)):
        """直接解释来源 ANI 的帧序、延迟、位置、RGBA 与公共效果。"""
        clip=parse(self.pvf.read(path))
        delays=[next(p['value']['value'] for p in f['parameters'] if p['code']==12) for f in clip['frames']]
        time=elapsed%sum(delays)
        index=0
        while time>=delays[index]:
            time-=delays[index]
            index+=1
        frame=clip['frames'][index]
        image=clip['image_paths'][frame['image_path_index']]['text']
        count=image.count('%')
        image=image%variation[:count] if count else image
        alpha=255
        effect=0
        for previous in clip['frames'][:index+1]:
            for parameter in previous['parameters']:
                if parameter['code']==9:
                    assert parameter['value']['value'][:3]==[255]*3
                    alpha=parameter['value']['value'][3]
                elif parameter['code']==11:
                    effect=parameter['value']['value']['mode']
        offset=frame['image_position']
        self.sprite(image,frame['image_frame'],(position[0]+offset[0],position[1]+offset[1]),effect,alpha)

    def page_background(self, path):
        """只在原底图的左右边界外镜像续画，前景仍按居中坐标绘制。"""
        self.canvas = bytearray(WIDTH * HEIGHT * 3)
        self.sprite(path, 0)
        _, frame = resolve(self.images['sprite/' + path][1], 0)
        left = frame['trim_x']
        for anchor in (left, left + frame['width']):
            self.sprite(path, 0, mirror=True, anchor=anchor)

    def selection(self,elapsed=0,actor=False,*,equipment=None):
        """组合选择页背景、光束、公共动画、面板和光圈；可添加完整鬼剑士。"""
        path='interface/newselectcharacter.img'
        self.page_background(path)
        phase=elapsed%6000
        phase=min(phase,6000-phase)
        self.sprite('interface/selectcharactereffect.img',0,((270*3000+13*phase)//3000,0),2,128+54*phase//3000)
        self.sprite('interface/selectcharactereffect.img',0,((290*3000-13*phase)//3000,0),2,182+73*phase//3000)
        self.animation('common/etc/animation/selectcharactereffect.ani',(255,0),elapsed)
        self.panel((45,42,550,386))
        self.sprite(path,1)
        self.sprite(path,2,effect=2)
        for index in range(8):
            self.sprite(path,11 if actor and index==0 else 12,(59+129*(index%4),162+184*(index//4)),2)
        if actor:
            self.sprite(path,3,(56,53),2)
            self.swordman(elapsed,equipment=equipment)
        return self.canvas

    def swordman(self,elapsed,position=(118,185),*,equipment=None):
        """从完整装备清单和 LAY 独立发现默认装备动作，按有符号优先级排列。"""
        listing=self.pvf.read('equipment/equipment.lst').decode('utf-8-sig')
        paths={int(n):p.lower() for n,p in re.findall(r'(\d+)\s+`([^`]+)`',listing)}
        layers=[(0,'character/swordman/animation/rest.ani',(0,0))]
        for number in ([39400,40600,41000,41800,27900] if equipment is None else equipment):
            path='equipment/'+paths[number]
            text=self.pvf.read(path).decode('cp949')
            variation=tuple(map(int,re.search(r'\[variation\]\s+(\d+)\s+(\d+)',text).groups()))
            for priority,folder,include in re.findall(r'\[layer variation\]\s+(-?\d+)\s+`([^`]+)`\s+<include>\s+`([^`]+)`',text):
                declaration=self.pvf.read(include).decode('cp949')
                resting=re.search(r'\[rest motion\]\s+`([^`]+)`',declaration)[1]
                layers.append((int(priority),str(Path(path).parent).replace('\\','/')+'/'+resting.replace('%s',folder).lower(),variation))
        assert len(layers)==9
        for _,path,variation in sorted(layers,key=lambda layer:layer[0]):
            self.animation(path,position,elapsed,variation)

    def creation(self):
        """组合原始立绘、徽标、六张职业头像，保留来源像素。"""
        path='interface/newcreatecharacter.img'
        self.page_background(path)
        self.sprite(path,1)
        self.sprite(path,7,effect=2)
        for column,frame in enumerate([13,17,21,33,25,29]):
            self.sprite(path,frame,(33+96*column,390))
        return self.canvas


def region(canvas,rect):
    """将逻辑矩形移至宽屏 RGB 画布，按完整行宽取样。"""
    assert len(canvas) == WIDTH * HEIGHT * 3
    x, y, w, h = rect
    x += INSET
    assert 0 <= x <= x + w <= WIDTH and 0 <= y <= y + h <= HEIGHT, rect
    return b''.join(canvas[(yy*WIDTH+x)*3:(yy*WIDTH+x+w)*3] for yy in range(y,y+h))
