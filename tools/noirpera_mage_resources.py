"""CNMage 原入口隐式装载的诺伊佩拉 APC 资源，逐项保留来源地址与 CHR 槽位。"""
import re

from pvf_paths import relative
from noirpera_enhanced_resources import declarations as enhanced_declarations


def declarations(pvf):
    """仅登记已经找到原运行时赋值的动作、粒子、对象及声音，不按 IMG 文件名补图。"""
    resources=[]
    base='character/mage/effect/animation/'
    for group in (0,3):
        for phase in ('magiconcharge','magicfullcharge'):
            for layer in (1,2):resources.append(dict(entry='4DFB40',file=f'{base}{phase}{group}{layer}.ani'))
    for skill,folder in ((89,'chillingpowder'),(90,'deathpowder')):
        for action,count in (('attack',3),('jumpattack',2),('dashattack',1),('upperswing',1),('thrust',1)):
            for index in range(1,count+1):
                for layer in range(1,4):
                    name=f'{action}{index}-{layer}' if count>1 else f'{action}{layer}'
                    resources.append(dict(entry='72E130',skill=skill,file=f'{base}{folder}/{name}.ani'))
    for entry,path in [('73AAE0','chillingpowder/cast'),('73AAE0','deathpowder/cast1'),('73AAE0','deathpowder/cast2'),
        ('744D29','thrustunder'),('744D77','thrustover'),('743170','randompiercestrike/swing'),
        ('73AAE0','randompiercestrike/hit'),('73AAE0','randompiercestrike/dust'),
        ('743170','broomspin/ready'),('743170','broomspin/attack'),('743170','broomspin/delay'),
        ('743170','launchfluorescentshoot'),('743170','warpcloud')]:
        resources.append(dict(entry=entry,file=base+path+'.ani'))
    chr_path='character/mage/mage.chr'
    text=pvf.read(chr_path).decode('cp949')
    for tag,indices,entry in [('etc motion',(1,12,13,14,22,23,24,26,27,28,29,34,35,36,37),'743170'),
        ('etc attack info',(0,12,13,23,26),'743170')]:
        block=re.search(r'\['+tag+r'\](.*?)\[/'+tag+r'\]',text,re.S)
        paths=re.findall(r'`([^`]*)`',block[1])
        for index in indices:
            if paths[index]:resources.append(dict(entry=entry,file=relative(chr_path,paths[index]),declaration=chr_path,tag=f'[{tag}]',index=index))
    for group in range(1,5):
        for phase in (1,2):
            tag=f'throw motion {group}-{phase}'
            value=re.search(r'\['+tag+r'\]\s*`([^`]+)`',text,re.S)[1]
            resources.append(dict(entry='4E8AED',file=relative(chr_path,value),declaration=chr_path,tag=f'[{tag}]'))
    for name in ('launchjol','launchfluorescent','halloweenbuster','provocationdoll'):
        resources.append(dict(entry='743170',file=f'character/mage/particle/{name}.ptl'))
    for name in ('dust-normal','dust-dodge','gbla-normal','gbla-dodge'):
        resources.append(dict(entry='68F1C0',file=f'passiveobject/character/mage/animation/flamestrike/{name}.ani'))
    for name in ('flamestrikeparticle-1','flamestrikeparticle-2'):
        resources.append(dict(entry='68F1C0',file=f'passiveobject/character/mage/particle/{name}.ptl'))
    for name in ('crash','dust','over','under'):
        resources.append(dict(entry='5FEB60',file=f'passiveobject/character/mage/animation/broomspincrash/{name}.ani'))
    for name in ('shootingstarfire','shootingstarexpsmoke','shootingstarexp','shootingstarexpetc'):
        resources.append(dict(entry='695550' if name!='shootingstarfire' else '695460',file=f'passiveobject/common/particle/{name}.ptl'))
    resources.append(dict(entry='7B3CB0',file='monster/mage/provocationdoll.mob',index=60010))
    for name in ('provocationdollsymbol1','provocationdollsymbol2','provocationdollareastart','provocationdollarealoop',
                 'provocationdollsymbol1loop','provocationdollsymbol2loop'):
        resources.append(dict(entry='5D83D0',file=base+name+'.ani'))
    resources.append(dict(entry='5CD2E0',file='character/fighter/effect/animation/provocationed.ani'))
    objects=pvf.read('passiveobject/passiveobject.lst').decode('cp949')
    for index in (23001,23008,23010,23013,23014,23017,23023,23040,23043):
        name=re.search(rf'(?m)^{index}\s+`([^`]+)`',objects)[1]
        resources.append(dict(entry='743170',file=relative('passiveobject/passiveobject.lst',name),index=index))
    sounds=[dict(entry=entry,tag=tag) for entry,tag in [
        ('743170','WZ_CHILLING_POWDER'),('743170','WZ_DEATH_POWDER'),('744F00','R_WZ_PRICK'),('73AAE0','PRICK'),
        ('4DFD50','ENERGY_CHARGE'),('4DFD50','ENERGY_CHARGE_END'),('743170','WZ_BROOM_SPIN'),('743170','WZ_BROOM_SPIN_LANDING'),
        ('72BF40','R_WZ_LANTERN_FIRE_READY'),('733460','R_WZ_LANTERN_FIRE'),('72BF40','R_WZ_FLUORE_READY'),('733460','R_WZ_FLUORE'),
        ('72BF40','R_WZ_SHOOTING_STAR_READY'),('733460','R_WZ_SHOOTING_STAR'),('743170','WZ_ENHANCED_MISSILE'),
        ('743170','WZ_FLAMES'),('68F1C0','FLAMES_FIRECIRCLE'),('68F1C0','FLAMES_EXPLOSION'),('68F1C0','FLAMES_HIT'),
        ('743170','WZ_THUNDER_01'),('743170','WZ_THUNDER_02'),('73AAE0','R_THUNDERC_ATK'),('73AAE0','CHASERP_SWING'),
        ('743170','PHASE_SHIFT'),('743170','WZ_PHASE_SHIFT'),('743170','WZ_SHURR'),
        ('7D5170','SHU_APPEAR'),('7D46E0','SHU_DIE'),('7D49A0','FROZEN'),('7D49A0','SHU_DMG')]]
    enhanced_resources,enhanced_sounds=enhanced_declarations(pvf)
    resources.extend(enhanced_resources);sounds.extend(enhanced_sounds)
    for row in resources:
        if row['file'] not in pvf.by_path:raise ValueError(f"原法师资源缺失: {row}")
    return resources,sounds
