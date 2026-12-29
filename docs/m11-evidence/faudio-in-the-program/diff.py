import array,math,os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
def r(n):
    a=array.array('f'); a.frombytes(open(n,'rb').read()); return a
for g in ('g0','g1','g2','g3','x3d'):
    h=r(f'host-{g}.f32')
    for t in ('x86_64','i686'):
        w=r(f'{t}-{g}.f32'); assert len(w)==len(h)
        e=max(abs(a-b) for a,b in zip(h,w)); n=sum(a!=b for a,b in zip(h,w))
        bad=sum(math.isnan(a)!=math.isnan(b) for a,b in zip(h,w))
        print(f'{g} {t}: {len(h)} values, peak {max(map(abs,h)):.4f}, {n} differ, largest difference {e:.3g} ({20*math.log10(e) if e else -999:.0f} dB), nan {bad}')
