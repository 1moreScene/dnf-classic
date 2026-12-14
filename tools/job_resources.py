"""读取六职业的默认装备分组与实际动作引用，仅打包新增 IMG。"""
import posixpath
import re
import sys
from pathlib import Path
from ui_resources import ROOT, sha
sys.path.insert(0,str(ROOT/'tests'))
from reference_pvf import Archive
from reference_ani import parse


def dependencies(pvf, *, throws=False):
    """按职业号选择匹配的 animation job，主体与所有装备层走相同的动作目录。"""
    archive=Archive(pvf.read_bytes())
    scripts={}
    images=set()

    def read(path):
        """记录引用的脚本与原始正文摘要。"""
        path=path.replace('\\','/').lower()
        body=archive.read(path)
        scripts[path]=dict(path=path,sha256=sha(body),bytes=len(body))
        return body

    def paths(path):
        """读取 PVF 中按编号登记的原路径。"""
        return {int(n):p.lower() for n,p in re.findall(r'(\d+)\s+`([^`]+)`',read(path).decode('utf-8-sig'))}

    def animation(path,variation=(0,0)):
        """与客户端分别核对图片模板的资源编号和调色板编号。"""
        for image in parse(read(path))['image_paths']:
            name=image['text'].replace('\\','/').lower()
            name=name%variation[:name.count('%')]
            images.add(name if name.startswith('sprite/') else 'sprite/'+name)

    def motions(path,base,folder,variation,extras):
        """沿 CHR 或 LAY 获取普通动作列表以及本次接入的 etc 索引。"""
        text=read(path).decode('cp949','replace')
        for tag,values in re.findall(r'\[([^\]]+ motion(?: [12](?:-[12])?)?)\]([^\[]*)',text):
            if throws:
                if tag in ('throw motion 1-1','throw motion 1-2') and job==3:
                    for value in re.findall(r'\x60([^\x60]+)\x60',values):
                        animation(base+'/'+value.replace('%s',folder),variation)
                if tag!='etc motion' or job!=4:
                    continue
                extras=(7,8,9)
            if tag.split()[0] not in 'waiting move sit jump jumpattack dash dashattack rest damage down overturn attack etc'.split():
                continue
            for i,value in enumerate(re.findall(r'`([^`]*)`',values)):
                if value and (tag!='etc motion' or i in extras):
                    animation(base+'/'+value.replace('%s',folder),variation)

    equipment=paths('equipment/equipment.lst')
    jobs=paths('character/character.lst')
    rows=[[b+k for k in (400,1600,2000,2800,3200)]+[w] for b,w in
          [(43000,29000),(47000,31000),(51000,33000),(55000,35000)]]
    rows.append([1610000,1640000,1650000,1670000,1680000,31000])
    for job,(name,row,extras) in enumerate(zip(['fighter','gunner','mage','priest','at gunner'],rows,
            [[2],[0,1,2,3,4,5,6,7,8,11],[0,2],[1],[0,1,2,3,4,5,6,7,8,11]]),1):
        if throws and job not in (3,4):
            continue
        chr_path='character/'+jobs[job]
        for item in row:
            path='equipment/'+equipment[item]
            text=read(path).decode('cp949','replace')
            parts=re.split(r'\[animation job\]\s+`\[([^\]]+)\]`',text)
            if len(parts)>1:
                text=dict(zip(parts[1::2],parts[2::2]))[name]
            variation=tuple(map(int,re.search(r'\[variation\]\s+(\d+)\s+(\d+)',text).groups()))
            if item==row[4]:
                motions(chr_path,chr_path.rsplit('/',1)[0],'',variation,extras)
            else:
                for folder,include in re.findall(r'\[layer variation\]\s+-?\d+\s+`([^`]+)`\s+<include>\s+`([^`]+)`',text):
                    motions(include,path.rsplit('/',1)[0],folder,variation,extras)
    if throws:
        # 4C2910 的进度条与完成动画共用 CastingGage.img，按 ANI 引用只打包一次。
        animation('common/etc/animation/endofcasting.ani')
        for i in (1,2):
            animation(f'character/mage/effect/animation/onehandthrow{i}.ani')
        for i in (1,2,3,4,5,'loop'):
            animation(f'character/priest/effect/animation/smasher/smasher{i}.ani')
        animation('passiveobject/character/mage/animation/magicmissile.ani')
        for i in range(7):
            animation(f'passiveobject/character/mage/animation/magicmissiletail{i}.ani')
        animation('passiveobject/common/animation/bodyhit.ani')
        return images,list(scripts.values())
    for effect in ['fighter/effect/animation/upper','gunner/effect/animation/aerialkneekick',
                   'gunner/effect/animation/ataerialkneekick','mage/effect/animation/upperswing',
                   'priest/effect/animation/antiairupper/front','priest/effect/animation/antiairupper/back']:
        animation('character/'+effect+'.ani')
    animation('passiveobject/character/gunner/animation/bulletpistol.ani')
    # 4C23DC、4C243D 指定的霸体受击主体与粒子，继续按 PTL 自身目录解析。
    animation('common/commoneffect/animation/superarmordamage.ani')
    particle='common/commoneffect/particle/superarmor_damage_particle.ptl'
    for path in re.findall(rb'`([^`]+\.ani)`\s+-1',read(particle),re.I):
        animation(posixpath.normpath(posixpath.join(posixpath.dirname(particle),path.decode('ascii'))))
    for size in ('small','large'):
        animation(f'common/hiteffect/animation/knock{size}.ani')
        read(f'common/commoneffect/particle/dustdown{size}.ptl')
        for i in range(1,4):
            animation(f'common/hiteffect/animation/slash{size}{i}.ani')
    for i in range(1,4):
        animation(f'common/commoneffect/animation/dust{i}.ani')
        animation(f'common/hiteffect/animation/splashbloodsmall{i}.ani')
    animation('common/hiteffect/animation/splashbloodlarge.ani')
    for direction in ('up','down','jump'):
        animation(f'character/gunner/effect/animation/shooteffect/{direction}pistol.ani',(0,4))
    for index in (1,2):
        animation(f'character/gunner/effect/animation/dashattackdust{index}.ani')
    for name in ('updefault','downdefault','collisionfloor','collisionwall'):
        animation(f'character/gunner/effect/animation/hiteffect/{name}.ani')
    return images,list(scripts.values())


def skill_resources(client, output, *, refresh_manifest=False):
    """按角色和普通弹实际挂接的 ANI 选择新增 IMG，单独封包以便已有资源直接升级。"""
    from character_resources import build
    added, sources = dependencies(output/'Script.pvf', throws=True)
    previous, _ = dependencies(output/'Script.pvf')
    build(client, output, added-previous, 'throw-resources.json', sources, prefix='throw',
          refresh_manifest=refresh_manifest)
    archive = Archive((output/'Script.pvf').read_bytes())
    scripts, images = [], set()
    for name in ('swordman/effect/animation/hardattack1', 'swordman/effect/animation/hardattack2',
                 'fighter/effect/animation/singlekick', 'gunner/effect/animation/liftshotup',
                 'gunner/effect/animation/liftshotdown', 'gunner/effect/animation/bullet/liftshot'):
        path = 'character/'+name+'.ani'
        body = archive.read(path)
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
        for image in parse(body)['image_paths']:
            images.add('sprite/'+image['text'].lower().replace(chr(92), '/'))
    return build(client, output, images, 'initial-skill-resources.json', scripts, prefix='initial_skill',
                 refresh_manifest=refresh_manifest)


if __name__=='__main__':
    from character_resources import build, load_sources
    output=ROOT/'dnf-client'
    images,scripts=dependencies(output/'Script.pvf')
    report=build(load_sources()['client'],output,images,'job-resources.json',scripts,prefix='jobs',refresh_manifest=True)
    skill_resources(load_sources()['client'],output,refresh_manifest=True)
    print(len(images),len(scripts),len(report['packages']))
