import gdb
gdb.execute("set pagination off"); gdb.execute("set detach-on-fork on"); gdb.execute("set follow-fork-mode child")
gdb.execute("handle SIGSEGV stop nopass")
gdb.execute("handle SIGSYS stop nopass")
gdb.execute("handle SIGUSR1 SIGUSR2 SIGPIPE SIGCHLD SIG34 SIG35 SIG36 SIG37 SIG38 SIG39 SIG40 SIG41 SIG42 SIG43 SIG44 SIGALRM SIGPROF SIGWINCH nostop noprint pass")
inf=lambda: gdb.selected_inferior()
def q(a): return int.from_bytes(bytes(inf().read_memory(a,8)),"little")
def w(a): return int.from_bytes(bytes(inf().read_memory(a,2)),"little")
def ustr(a):
    try:
        n=w(a); buf=q(a+8)
        return bytes(inf().read_memory(buf,n)).decode("utf-16-le","replace")
    except Exception as e: return "?%s"%e
pending=[]
gdb.execute("run")
for i in range(100000):
    try: pc=int(gdb.parse_and_eval("$pc"))
    except gdb.error as e: print("END",e); break
    sig=None
    try: sig=str(gdb.parse_and_eval("$_siginfo.si_signo"))
    except Exception: pass
    if pc==0x200000000: print("ABORT"); break
    if sig=="31":
        r={x:int(gdb.parse_and_eval("$"+x))&0xffffffffffffffff for x in ("rax","r10","rdx","r8","r9","rsp")}
        stk=[q(r["rsp"]+0x28+8*k) for k in range(8)]
        extra=""
        for cand in (r["r8"],r["rdx"]):
            try:
                if 0x10000<cand<0x400000000000 and int.from_bytes(bytes(inf().read_memory(cand,4)),"little")==0x30:
                    extra=" OA.name=%r root=%#x"%(ustr(q(cand+16)), q(cand+8))
            except Exception: pass
        if r["rax"]&0xffffffff in ():
            pass
        print("SYSCALL pc=%#x nr=%#x a1=%#x a2=%#x a3=%#x a4=%#x stk=%s%s"%(pc,r["rax"]&0xffffffff,r["r10"],r["rdx"],r["r8"],r["r9"],[hex(x) for x in stk],extra), flush=True)
        # step to the return: finish out of the dispatcher frame: break at the resume address
        gdb.execute("tbreak *%#x"%pc)
        gdb.execute("signal SIGSYS", to_string=True)
        try: print("   -> rax=%#x"%(int(gdb.parse_and_eval("$rax"))&0xffffffff), flush=True)
        except gdb.error as e: print("   ->", e)
        continue
    gdb.execute("continue", to_string=True)
gdb.execute("kill")
