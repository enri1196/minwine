# first.py N: ms from the launch to the first commit with a buffer, and to its frame, taking turns
import subprocess,sys,os,time,re,statistics as st
S=os.path.dirname(os.path.abspath(__file__)); N=int(sys.argv[1]); R=S+'/t34f'; os.makedirs(R,0o700,exist_ok=True)
open(S+'/t34f.cfg','w').write('xwayland disable\noutput HEADLESS-1 mode 1920x1080@60Hz\nfor_window [app_id=".*"] floating enable\n')
e={**os.environ,'XDG_RUNTIME_DIR':R}
sw=subprocess.Popen(['sway','-c',S+'/t34f.cfg'],env={**e,'WLR_BACKENDS':'headless','WLR_RENDERER':'pixman','WLR_LIBINPUT_NO_DEVICES':'1'},stdout=open(S+'/t34f.log','w'),stderr=subprocess.STDOUT)
time.sleep(2); D=[n for n in os.listdir(R) if re.fullmatch(r'wayland-\d+',n)][0]
res={'own':[],'sdl':[]}
def ts(l):
    m=re.match(r'\[ *(\d+)[.,](\d+)\]',l); return int(m[1])*1000+int(m[2]) if m else None
for i in range(N+2):
    for m in (('own','sdl') if i%2 else ('sdl','own')):
        t0=int(time.time()*1e6)&0xffffffff
        p=subprocess.run(['/home/user/minwine/target/release/minwine','run','--prefix',S+'/t34f-prefix','--system32','/home/user/minwine/target/guest/system32',S+'/first.exe'],env={**e,'WAYLAND_DISPLAY':D,'WAYLAND_DEBUG':'1','MINWINE_WINDOWS':m},stderr=subprocess.PIPE,text=True,errors='replace',timeout=60)
        surf=None; first=None; shown=None; conn=None; cb=[]
        for l in p.stderr.splitlines():
            t=ts(l)
            if t is None: continue
            conn=conn or t
            a=re.search(r'(wl_surface[@#]\d+)\.attach\(wl_buffer',l)
            if a and not first: surf=a[1]
            if surf and not first and surf+'.commit' in l: first=t
        if i>=2: res[m].append(((conn-t0)/1000,(first-t0)/1000) if first else print(m,'no frame',p.returncode))
        open(S+'/first-'+m+'.err','w').write(p.stderr)
sw.terminate()
for m in res:
    v=[x for x in res[m] if x]
    print(m,len(v),'connects %.1f'%st.median(a for a,_ in v),'first picture median %.1f q1 %.1f q3 %.1f'%(st.median(b for _,b in v),*[st.quantiles([b for _,b in v],n=4)[k] for k in(0,2)]))
