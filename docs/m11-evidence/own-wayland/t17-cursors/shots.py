# shots.py out.png own|sdl scale [ENV=V...]: a strip of cursors.exe's cursors
import os,sys,socket,struct,subprocess,time,tempfile,shutil
S=os.path.dirname(os.path.abspath(__file__)); out,which,scale=sys.argv[1:4]
rt=tempfile.mkdtemp(prefix='/tmp/mwr-'); os.chmod(rt,0o700)
env={k:v for k,v in os.environ.items() if k not in('WAYLAND_DISPLAY','DISPLAY')}
env.update(XDG_RUNTIME_DIR=rt)
cfg=rt+'/cfg'; open(cfg,'w').write(f'''xwayland disable
default_border none
default_floating_border none
floating_minimum_size 1 x 1
for_window [app_id=".*"] floating enable, move position 0 0
output HEADLESS-1 mode 1920x1080@60Hz position 0 0 scale {scale}
output HEADLESS-1 bg #808080 solid_color
''')
sway=subprocess.Popen(['sway','-c',cfg],env={**env,'WLR_BACKENDS':'headless','WLR_RENDERER':'pixman','WLR_LIBINPUT_NO_DEVICES':'1'},stdout=open(os.devnull,'w'),stderr=subprocess.STDOUT)
p=None
try:
    for _ in range(50):
        if os.path.exists(rt+'/wayland-1'): break
        time.sleep(.1)
    env['WAYLAND_DISPLAY']='wayland-1'
    s=socket.socket(socket.AF_UNIX); s.connect(rt+'/wayland-1')
    def send(o,op,b=b''): s.sendall(struct.pack('<II',o,(8+len(b))<<16|op)+b)
    send(1,1,struct.pack('<I',2)); send(1,0,struct.pack('<I',3))
    buf=b''; g={}
    done=False
    while not done:
        buf+=s.recv(65536)
        while len(buf)>=8:
            o,w=struct.unpack('<II',buf[:8]); n=w>>16
            if len(buf)<n: break
            b=buf[8:n]; buf=buf[n:]
            if o==2:
                name,l=struct.unpack('<II',b[:8]); g[b[8:8+l-1].decode()]=(name,struct.unpack('<I',b[-4:])[0])
            if o==3: done=True
    i=b'zwlr_virtual_pointer_manager_v1\0'; name=g[i[:-1].decode()][0]
    send(2,0,struct.pack('<II',name,len(i))+i+b'\0'*(-len(i)%4)+struct.pack('<II',1,4))
    send(4,0,struct.pack('<II',0,5))
    def to(x,y):
        W,H=1920/float(scale),1080/float(scale)
        send(5,1,struct.pack('<IIIII',0,int(x*10),int(y*10),int(W*10),int(H*10))); send(5,4)
    e={**env,'MINWINE_WINDOWS':which,'MINWINE_PREFIX':rt+'/p',**dict(a.split('=',1) for a in sys.argv[4:])}
    p=subprocess.Popen([os.environ['MINWINE'],'run',S+'/cursors.exe'],env=e,stdout=subprocess.PIPE,stderr=open(out+'.log','w'))
    p.stdout.readline(); time.sleep(1.5)
    f=float(scale); rows=[]
    from PIL import Image
    strip=Image.new('RGB',(11*int(60),70))
    for k in range(11):
        # logical = pixels/scale as the program is DPI aware
        to((k*60+30)/f,50/f); time.sleep(.5)
        subprocess.run(['grim','-c',rt+'/x.png'],env=env,check=True)
        im=Image.open(rt+'/x.png').convert('RGB'); strip.paste(im.crop((k*60,15,k*60+60,85)),(k*60,0))
    strip.save(out)
finally:
    if p: p.kill()
    sway.kill(); time.sleep(.3); shutil.rmtree(rt,ignore_errors=True)
