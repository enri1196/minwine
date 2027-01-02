# bw.py rounds: the window workloads of tests/bench under both backends, taking turns by launch, on two processors
import subprocess,sys,os,time,re,statistics as st
S=os.path.dirname(os.path.abspath(__file__)); N=int(sys.argv[1]); R=S+'/t34b'; os.makedirs(R,0o700,exist_ok=True)
os.chdir('/home/user/minwine')
exes={l.split()[0]:l.split()[3] for l in open('tests/bench/manifest.txt') if len(l.split())==5 and l[0]!='#'}
open(S+'/t34b.cfg','w').write('xwayland disable\noutput HEADLESS-1 mode 1920x1080@60Hz\nfor_window [app_id=".*"] floating enable\n')
e={**os.environ,'XDG_RUNTIME_DIR':R}
sw=subprocess.Popen(['sway','-c',S+'/t34b.cfg'],env={**e,'WLR_BACKENDS':'headless','WLR_RENDERER':'pixman','WLR_LIBINPUT_NO_DEVICES':'1'},stdout=open(S+'/t34b.log','w'),stderr=subprocess.STDOUT)
time.sleep(2); D=[n for n in os.listdir(R) if re.fullmatch(r'wayland-\d+',n)][0]
v={}
out=open(S+'/t34-samples.tsv','w'); out.write('round\twindows\tworkload\tvalue\n')
try:
  for i in range(-3,N):
    for w in ('startup-entry','gdi-window-present','peek-message-empty'):
      for m in (('own','sdl') if i%2 else ('sdl','own')):
        t=time.monotonic()
        p=subprocess.Popen(['taskset','-c','2,3','target/release/minwine','run','--prefix',S+'/t34b-prefix','--system32','target/guest/system32','target/guest-progs/'+exes[w]],env={**e,'WAYLAND_DISPLAY':D,'MINWINE_WINDOWS':m},stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True)
        l=p.stdout.readline(); dt=time.monotonic()-t; p.wait()
        if w=='startup-entry': x=dt*1e3
        else:
            f=dict(a.split('=') for a in l.split()[3:]); x=int(f['ticks'])/int(f['frequency'])*1e9/int(f['operations'])
        if i>=0: v.setdefault((w,m),[]).append(x); out.write(f'{i}\t{m}\t{w}\t{x:.3f}\n')
finally: sw.terminate()
for k,x in v.items():
    q=st.quantiles(x,n=4); print(*k,len(x),'median %.2f q1 %.2f q3 %.2f'%(st.median(x),q[0],q[2]))
