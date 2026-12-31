import subprocess,sys,os,time,re
S=os.path.dirname(os.path.abspath(__file__)); R=S+'/t34g'; os.makedirs(R,0o700,exist_ok=True); os.chdir('/home/user/minwine')
open(S+'/t34g.cfg','w').write('xwayland disable\noutput HEADLESS-1 mode 1920x1080@60Hz\nfor_window [app_id=".*"] floating enable\n')
e={**os.environ,'XDG_RUNTIME_DIR':R}
sw=subprocess.Popen(['sway','-c',S+'/t34g.cfg'],env={**e,'WLR_BACKENDS':'headless','WLR_RENDERER':'pixman','WLR_LIBINPUT_NO_DEVICES':'1'},stdout=open(S+'/t34g.log','w'),stderr=subprocess.STDOUT)
time.sleep(2); D=[n for n in os.listdir(R) if re.fullmatch(r'wayland-\d+',n)][0]
def run(m,*a):
    p=subprocess.run(['target/release/minwine','run','--prefix',S+'/t34g-prefix','--system32','target/guest/system32','target/guest-progs/'+a[0],*a[1:]],env={**e,'WAYLAND_DISPLAY':D,'MINWINE_WINDOWS':m},stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,timeout=100)
    return p
try:
    for r in range(3):
        for m in (('own','sdl') if r%2 else ('sdl','own')):
            p=run(m,'m10_gl_swap_interval.exe','set-lavapipe'); print('##',m,r,p.returncode); print(p.stdout.replace('\r',''),flush=True)
    for r in range(5):
        for m in (('own','sdl') if r%2 else ('sdl','own')):
            p=run(m,'bench_gl_draws.exe'); print(m,p.stdout.strip() or p.stderr[-300:],flush=True)
finally: sw.terminate()
