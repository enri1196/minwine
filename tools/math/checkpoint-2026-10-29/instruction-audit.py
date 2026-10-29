from pathlib import Path
import subprocess,json,re
evidence=Path(__file__).resolve().parent
with (evidence/'extra-checks.jsonl').open('a') as records:
 for dll in ['ucrtbase','ntdll','msvcrt']:
  command=['timeout','120s','llvm-objdump','-d','--no-show-raw-insn',f'guest-dlls/target/x86_64-pc-windows-gnu/release/{dll}.dll']
  result=subprocess.run(command,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
  (evidence/(dll+'-release.asm')).write_text(result.stdout)
  assert result.returncode==0,result.stderr
  forbidden=[]
  for line in result.stdout.splitlines():
   match=re.match(r'\s*[0-9a-f]+:\s+([a-z][a-z0-9.]*)\b',line)
   if match:
    instruction=match[1]
    if instruction.startswith('v') or instruction in ['roundsd','roundss','roundpd','roundps','popcnt','lzcnt','tzcnt']:
     forbidden.append(line)
  row=dict(command=command,exit=result.returncode,forbidden_instructions=forbidden)
  records.write(json.dumps(row)+'\n');print(json.dumps(row),flush=True)
  assert not forbidden
