import sys, numpy as np
d = np.fromfile(sys.argv[1], dtype='<f4', offset=44 if len(sys.argv)<3 else int(sys.argv[2])).reshape(-1,2)
R=48000
L=d[:,0]
nz = np.nonzero(np.abs(d).max(axis=1)>0)[0]
first, last = nz[0], nz[-1]
print("sound from %.3f s to %.3f s"%(first/R,last/R))
seg = d[first:last]
silent = (np.abs(seg).max(axis=1)==0).astype(np.int8)
# runs of exact zero
edges = np.diff(np.concatenate(([0],silent,[0])))
starts = np.nonzero(edges==1)[0]; ends=np.nonzero(edges==-1)[0]
lens = ends-starts
print("zero runs >=8 frames:", (lens>=8).sum(), " >=48 (1ms):", (lens>=48).sum(), ">=480:", (lens>=480).sum())
hist={}
for s,l in zip(starts,lens):
    if l>=8:
        hist.setdefault(l,0); hist[l]+=1
print("zero-run lengths (frames:count) top:", sorted(hist.items(), key=lambda x:-x[1])[:15])
big=[(int(s+first),int(l)) for s,l in zip(starts,lens) if l>=8]
print("first 30 runs (t s, frames):", [("%.4f"%(s/R),l) for s,l in big[:30]])
# discontinuity: second difference outliers relative to local rms
x=seg[:,0].astype(np.float64)
d2=np.abs(x[2:]-2*x[1:-1]+x[:-2])
loc=np.convolve(np.abs(np.diff(x)),np.ones(480)/480,mode='same')[1:]
ratio=d2/(loc+1e-4)
idx=np.nonzero((ratio>40)&(d2>0.02))[0]
print("click candidates:",len(idx))
# per-second count
if len(idx):
    secs=((idx+first)//R)
    u,c=np.unique(secs,return_counts=True)
    print("clicks per second:", list(zip(u.tolist(),c.tolist()))[:60])
# spacing between zero runs
if len(big)>2:
    sp=np.diff([b[0] for b in big])
    print("zero-run spacing median frames:", np.median(sp), "min", sp.min())
