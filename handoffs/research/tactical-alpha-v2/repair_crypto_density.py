import pathlib,json,pandas as pd, urllib.request,urllib.parse,concurrent.futures,hashlib,csv,datetime as dt,time
R=pathlib.Path(__file__).resolve().parent;P=R/'crypto'
bad=[]
for f in P.glob('*.csv'):
 a=pd.read_csv(f,parse_dates=['date'])
 if a.date.diff().dt.days.median()==1 and len(a)/max(1,(a.date.max()-a.date.min()).days+1)<.95 and not json.load(open(f.with_suffix('.meta.json'))).get('repaired_daily'):
  bad.append(f.stem)
print('non-daily',len(bad),flush=True)
def one(k):
 meta=P/f'{k}.meta.json';f=P/f'{k}.csv';j=json.load(open(meta));u=urllib.parse.urlparse(j['url']);q=urllib.parse.parse_qs(u.query);start=int(q['timeStart'][0]);end=int(q['timeEnd'][0])
 rows={};chunks=[];step=600*86400
 for a in range(start,end+1,step):
  b=min(a+step-86400,end)
  url=f'https://api.coinmarketcap.com/data-api/v3/cryptocurrency/historical?id={k}&convertId=2781&timeStart={a}&timeEnd={b}&interval=daily'
  raw=None
  for attempt in range(3):
   try:
    raw=urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0'}),timeout=20).read()
    d=json.loads(raw)['data'];quotes=d.get('quotes',[]);assert int(d['id'])==int(k)
    if len(quotes)>1:
     ds=pd.to_datetime([x['timeOpen'] for x in quotes]); assert (ds[1:]-ds[:-1]).days.min()>=1
     assert pd.Series((ds[1:]-ds[:-1]).days).median()==1, 'not daily'
    for z in quotes:
     q=z['quote']; rows[z['timeOpen'][:10]]=[q.get(x) for x in ['open','high','low','close','volume','marketCap']]
    chunks.append({'url':url,'sha256':hashlib.sha256(raw).hexdigest(),'n':len(quotes)});break
   except Exception as e:err=str(e);time.sleep(.6)
  else:return k,'repair failed',err
 if not rows:return k,'no daily rows'
 tmp=f.with_suffix('.tmp')
 with open(tmp,'w') as out:
  w=csv.writer(out);w.writerow(['date','open','high','low','close','volume','marketCap'])
  for d,values in sorted(rows.items()):w.writerow([d,*values])
 tmp.replace(f);j['chunks']=chunks;j['n']=len(rows);j['first']=min(rows);j['last']=max(rows);j['repaired_daily']=True;meta.write_text(json.dumps(j))
 return k,len(rows)
with concurrent.futures.ThreadPoolExecutor(max_workers=6) as ex:
 for i,r in enumerate(ex.map(one,bad)):print(i+1,len(bad),r,flush=True)
