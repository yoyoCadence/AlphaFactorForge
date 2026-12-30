import pathlib,json,urllib.request,datetime as dt, concurrent.futures, time, csv, hashlib
R=pathlib.Path(__file__).resolve().parent; P=R/'crypto';P.mkdir(exist_ok=True)
def date(s): return dt.datetime.strptime(s,'%Y%m%d').replace(tzinfo=dt.timezone.utc)
files=sorted((R/'snap').glob('cmc_*.json')); cohorts=[]
for i,p in enumerate(files):
 d=date(p.stem[4:]);end=(date(files[i+1].stem[4:]) if i<len(files)-1 else date('20260101'))
 rows=json.load(open(p));cohorts.append((d,end,rows))
ranges={}
for d,end,rows in cohorts:
 for r in rows:
  k=r['id']
  if k not in ranges:ranges[k]=[d-dt.timedelta(days=260),end,r['symbol']]
  else:ranges[k][1]=end
def get(item):
 k,(d,e,sym)=item;fn=P/f'{k}.csv'; jf=P/f'{k}.meta.json'
 if fn.exists():return (k,'cached')
 url=f'https://api.coinmarketcap.com/data-api/v3/cryptocurrency/historical?id={k}&convertId=2781&timeStart={int(d.timestamp())}&timeEnd={int(e.timestamp())}'
 for trial in range(2):
  try:
   with urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0'}),timeout=25) as r: raw=r.read()
   data=json.loads(raw)['data'];q=data['quotes']; 
   if not q:raise ValueError('empty quotes')
   with open(fn,'w') as f:
    w=csv.writer(f);w.writerow(['date','open','high','low','close','volume','marketCap'])
    for row in q:
     a=row['quote']; w.writerow([row['timeOpen'][:10],*[a.get(x) for x in ['open','high','low','close','volume','marketCap']]])
   jf.write_text(json.dumps({'url':url,'raw_sha256':hashlib.sha256(raw).hexdigest(),'response_id':data['id'],'symbol':data.get('symbol'),'n':len(q),'first':q[0]['timeOpen'],'last':q[-1]['timeOpen']}))
   assert int(data['id'])==k
   return (k,sym,len(q))
  except Exception as ex: err=str(ex);time.sleep(.7)
 return (k,sym,'missing',err)
# prioritize known failure assets / older cohorts, then remaining; avoid parallel retry storms
priority=[1,1027,4172,4195,1635,7129]
items=sorted(ranges.items(),key=lambda x:(x[0] not in priority, x[1][0],x[0]))
with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
 for i,res in enumerate(ex.map(get,items)):
  print(i+1,len(items),res,flush=True)
