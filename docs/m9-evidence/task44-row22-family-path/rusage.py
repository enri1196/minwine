import resource, subprocess, sys, os
R='/home/enrico/Projects/minwine'
for exe in sys.argv[1:]:
    for i in range(3):
        b=resource.getrusage(resource.RUSAGE_CHILDREN)
        p=subprocess.run(['timeout','60',R+'/target/release/minwine','run','--prefix','/tmp/t44-probe/prefix','--system32',R+'/target/guest/system32','--work-dir','/tmp/t44-probe/work',exe],capture_output=True)
        a=resource.getrusage(resource.RUSAGE_CHILDREN)
        print(os.path.basename(exe), 'exit', p.returncode, 'vol', a.ru_nvcsw-b.ru_nvcsw, 'invol', a.ru_nivcsw-b.ru_nivcsw, 'user_s %.3f sys_s %.3f'%(a.ru_utime-b.ru_utime, a.ru_stime-b.ru_stime))
