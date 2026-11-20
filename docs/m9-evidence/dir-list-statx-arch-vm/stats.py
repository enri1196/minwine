import sys, statistics as st, collections
d=collections.defaultdict(list)
for l in open(sys.argv[1]):
    p=l.split()
    if len(p)==3 and p[2] not in ('', 'nan'): d[(p[1],p[0])].append(float(p[2]))
exes=sorted({k[0] for k in d}); 
for e in exes:
    base=None
    for (ee,v),xs in sorted(d.items()):
        if ee!=e: continue
        xs.sort(); q=st.quantiles(xs,n=4) if len(xs)>1 else [xs[0]]*3
        med=st.median(xs)
        if base is None: base=med
        p10=xs[max(0,len(xs)//10)]
        print(f"{e:28s} {v:16s} n={len(xs):3d} median={med:12.2f} IQR={q[2]-q[0]:10.2f} min={xs[0]:10.2f} p10={p10:10.2f} vs-first={med/base:6.3f}")
