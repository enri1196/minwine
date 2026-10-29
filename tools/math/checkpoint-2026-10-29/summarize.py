import csv,json
from pathlib import Path
root=Path(__file__).resolve().parent
summary={}
for profile in ['debug','release']:
 output={}
 for family in ['exact','logarithms','extended','remquo']:
  p=root/f'{family}-{profile}.tsv'
  if not p.exists():continue
  text=p.read_text();offset=text.index('function\t')
  rows=list(csv.DictReader(text[offset:].splitlines(),delimiter='\t'))
  totals={k:sum(int(r[k]) for r in rows) for k in ['raw','stratified','boundary','valid_extra','bound_failures','special_failures','effect_failures']}
  totals['rows']=len(rows);totals['baseline']=len(rows);totals['tuples']=len(rows)+sum(totals[k] for k in ['raw','stratified','boundary','valid_extra']);totals['worst_ulp']=max(int(r['worst_ulp']) for r in rows)
  functions={}
  for row in rows:
   f=functions.setdefault(row['function'],dict(rows=0,tuples=0,worst_ulp=0,bound_failures=0,special_failures=0,effect_failures=0))
   f['rows']+=1;f['tuples']+=1+sum(int(row[k]) for k in ['raw','stratified','boundary','valid_extra']);f['worst_ulp']=max(f['worst_ulp'],int(row['worst_ulp']))
   for k in ['bound_failures','special_failures','effect_failures']:f[k]+=int(row[k])
  totals['functions']=functions;output[family]=totals
 for family in ['complex','integers']:
  p=root/f'{family}-{profile}.tsv'
  if not p.exists():continue
  rows=list(csv.DictReader(p.open(),delimiter='\t'))
  output[family]={'rows':len(rows),'tuples':sum(sum(int(r[k]) for k in ['raw','stratified','boundary']) for r in rows)}
  if family=='integers':output[family]['tuples']+=len(rows)
  if family=='complex':output[family].update(failures=sum(int(r['failures']) for r in rows),max_ulp=max(int(r['max_ulp']) for r in rows))
 summary[profile]=output
(root/'numeric-summary.json').write_text(json.dumps(summary,indent=2)+'\n')
for profile,fs in summary.items():
 for family,s in fs.items():print(profile,family,{k:v for k,v in s.items() if k!='functions'})
