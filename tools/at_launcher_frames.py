"""核对 97 同步双视角回放，原图保持 Canvas 实际宽度。"""
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
import struct
import sys


def verify(root: Path):
    """比较阶段、朝向、相机、动画层和全帧差异，统计绘制耗时，不把共享机器耗时当作手机帧率。"""
    rows=[]
    images={}
    for width in (854,1067):
        for seat in (0,1):
            stem=f'97-{width}-{seat}'
            phases=json.loads((root/(stem+'.json')).read_text())
            assert [r['phase'] for r in phases]==[
                'pole','appear','sub','main','full','finish','vanish','clear']
            times=[r['t'] for r in phases]
            assert sorted(set(times))==times
            x=[r['camera'][0] for r in phases]
            direction=1 if seat==0 else -1
            assert direction*(x[2]-x[0])==200,(seat,x)
            assert direction*(x[4]-x[2])==150,(seat,x)
            assert phases[2]['layers']>phases[0]['layers']>0
            assert phases[4]['layers']>0 and phases[-1]['layers']==0
            for role,suffix,key in [('party','','render_us'),('caster','-caster','caster_us')]:
                for r in phases:
                    name=stem+'-'+r['phase']+suffix+'.png'
                    data=(root/name).read_bytes()
                    assert data[:8]==b'\x89PNG\r\n\x1a\n' and struct.unpack_from('>II',data,16)==(width,480),name
                    images[width,seat,role,r['phase']]=sha256(data).hexdigest()
                for phase in ('appear','sub','main','full','finish','vanish'):
                    assert images[width,seat,role,phase]!=images[width,seat,role,'clear'],(stem,role,phase)
                assert images[width,seat,role,'main']!=images[width,seat,role,'full']
                us=[r[key] for r in phases]
                rows.append(dict(width=width,seat=seat,role=role,
                                 median_us=median(us),peak_us=max(us),frames=len(us)))
    for width,seat,role,phase in images:
        if phase in ('sub','main','full'):
            assert images[width,seat,role,phase]!=images[width,1-seat,role,phase]
    return dict(frames=len(images),runs=rows)


if __name__=='__main__':
    print(json.dumps(verify(Path(sys.argv[1])),ensure_ascii=False,indent=2))
