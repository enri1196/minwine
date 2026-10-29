import json
from pathlib import Path
import subprocess
import time
import hashlib

root=Path('/home/enrico/Projects/minwine')
evidence=root/'target/m8b/task11/expansion/final'
commands=[
 (120,['python3','tools/math/generate.py','--check']),
 (120,['python3','tools/math/logarithms.py','--check']),
 (120,['python3','tools/math/elementary.py','--check']),
 (120,['python3','tools/math/circular.py','--check']),
 (120,['python3','tools/math/abi_headers.py','--check']),
 (120,['python3','tools/math/inventory.py']),
 (120,['cargo','fmt','--all','--','--check']),
 (120,['cargo','xtask','api-status','--write']),
 # Full contract, exactly in order; preserve failures and continue recording.
 (600,['cargo','xtask','guest-dlls']),
 (120,['cargo','xtask','check-guest-binaries']),
 (600,['cargo','xtask','guest-progs']),
 (1800,['cargo','xtask','conformance']),
 (300,['cargo','xtask','conformance','crt_hello','crt_selfcheck','crt_strings']),
 (1800,['cargo','xtask','ci']),
 # Explicitly run BOTH whole profiles and retain all numeric failures.
 (1800,['cargo','test','-p','crt','--features','math-reference','--test','math_reference','--','--test-threads=1']),
 (1800,['cargo','test','-p','crt','--release','--features','math-reference','--test','math_reference','--','--test-threads=1']),
 (1800,['cargo','xtask','conformance','math_exact','math_smoke','math_aux','math_log','math_more','math_more_aux','math_complex']),
 (600,['cargo','xtask','guest-dlls','--release']),
 (120,['cargo','xtask','check-guest-binaries']),
 (1800,['cargo','xtask','conformance','math_exact','math_smoke','math_aux','math_log','math_more','math_more_aux','math_complex']),
 (600,['cargo','clippy','--manifest-path','guest-dlls/Cargo.toml','--workspace','--target','x86_64-pc-windows-gnu','--','-D','warnings']),
 (1800,['cargo','test','--workspace']),
 (120,['cargo','xtask','check-lints']),
 (120,['cargo','xtask','check-guest-unsafe']),
 (600,['cargo','xtask','guest-dlls']),
 (120,['cargo','xtask','check-guest-binaries']),
 (120,['git','diff','--check']),
]
tracked=subprocess.check_output(['git','ls-files','tests/conformance'],cwd=root,text=True).splitlines()
goldens={p:hashlib.sha256((root/p).read_bytes()).hexdigest() for p in tracked if '/expected/' in p or p.endswith('/expected')}
(evidence/'goldens-before.json').write_text(json.dumps(goldens,indent=2)+'\n')
rows=[]
with (evidence/'validation.jsonl').open('w') as records:
 for index,(seconds,args) in enumerate(commands):
  command=['timeout',str(seconds)+'s']+args
  name=f'{index:02}-'+ '-'.join(args[:4]).replace('/','_')+'.log'
  started=time.time()
  with (evidence/name).open('wb') as output:
   result=subprocess.run(command,cwd=root,stdout=output,stderr=subprocess.STDOUT)
  row=dict(command=command,exit=result.returncode,elapsed_seconds=round(time.time()-started,3),log=name)
  records.write(json.dumps(row)+'\n');records.flush();rows.append(row)
  print(json.dumps(row),flush=True)
  if args[:4]==['cargo','test','-p','crt']:
   profile='release' if '--release' in args else 'debug'
   for family in ['exact','logarithms','extended','integers','complex','remquo']:
    source=root/f'target/m8b/math/{family}-{profile}.tsv'
    if source.exists():(evidence/source.name).write_bytes(source.read_bytes())
  if args==['python3','tools/math/inventory.py']:(evidence/'matrix.tsv').write_bytes((evidence/name).read_bytes())
(evidence/'summary.json').write_text(json.dumps(dict(commands=rows,failures=[r for r in rows if r['exit']]),indent=2)+'\n')
assert all(hashlib.sha256((root/p).read_bytes()).hexdigest()==digest for p,digest in goldens.items()),'existing golden changed'
print('existing oracle golden bytes unchanged',flush=True)
