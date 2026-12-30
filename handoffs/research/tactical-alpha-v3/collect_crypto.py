import concurrent.futures as cf,json,re,csv,datetime as dt,numpy as np,pandas as pd,pathlib
from common import R,raw,digest,epoch,stamp
P=R/'data'/'crypto'; V=R/'data'/'venue';P.mkdir(parents=True,exist_ok=True);V.mkdir(parents=True,exist_ok=True)
STABLE=set('USDT USDC BUSD TUSD DAI UST USTC USDP PAX GUSD USDD FRAX USDN USDE USDS USD1 FDUSD HUSD SUSD USDX EURS EURT XAUT PAXG WBTC WETH WBNB WSTETH STETH RETH CBETH WEETH WTRX WSOL RENBTC TBTC BTCB CBBTC USD0 USDD USDB USDY'.split())
def snapshot(date,activation):
 url=f'https://coinmarketcap.com/historical/{date}/';f=P/f'snapshot_{date}.json'
 if f.exists():b=f.read_bytes();rows=json.loads(b)['rows'];h=json.loads(b)['raw_sha256']
 else:
  b=raw(url);s=b.decode();j=json.loads(re.search(r'<script id="__NEXT_DATA__"[^>]*>(.*?)</script>',s,re.S).group(1))['props']['initialState']
  try:j=json.loads(j)
  except:j=json.loads(j.replace('\\\"','"'))
  rows=sorted(j['cryptocurrency']['listingHistorical']['data'],key=lambda x:x['cmcRank'])[:100]
  assert [x['cmcRank'] for x in rows]==list(range(1,101))
  h=digest(b);f.write_text(json.dumps({'rows':rows,'raw_sha256':h}))
 out=[]
 for x in rows:
  tags=set(x.get('tags') or []);sym=x['symbol'];eligible=not(sym.upper() in STABLE or tags&{'stablecoin','wrapped-tokens','liquid-staking-tokens'})
  out.append(dict(period=activation,id=str(x['id']),symbol=sym,rank=x['cmcRank'],eligible=eligible,snapshot_price=x['quote']['USD']['price'],snapshot_date=dt.datetime.strptime(date,'%Y%m%d').date().isoformat(),source_sha256=h))
 return out
# Primary fixed Dec 28; quarter sensitivity only. Historical v2 cohorts reused verbatim.
old=pd.read_csv(R/'v2'/'membership_CRYPTO.csv',dtype={'id':str})
old=old[old.period>='2022-01-01'].copy();old['snapshot_date']=(pd.to_datetime(old.period)-pd.Timedelta(days=1)).dt.strftime('%Y-%m-%d');old['source_sha256']='v2 membership'
rows=[]
for d,a in [('20251228','2026-01-01'),('20260329','2026-04-01'),('20260628','2026-07-01'),('20260927','2026-10-01')]:
 try:rows+=snapshot(d,a);print('snapshot',d,'OK',flush=True)
 except Exception as e:print('snapshot',d,'FAILED',repr(e),flush=True)
new=pd.DataFrame(rows);new.to_csv(R/'out'/'crypto_2026_membership.csv',index=False)
allm=pd.concat([old,new],ignore_index=True);allm=allm[allm.eligible].copy()
def cmc(k):
 fn=P/f'{k}.csv';meta=P/f'{k}.meta.json'
 if fn.exists() and meta.exists():return k,'cached'
 try:
  # 2025 warmup + 2026 holdout in <=600day chunks. CMC returns endpoints occasionally inclusive.
  s=epoch('2025-01-01');e=epoch('2026-12-01');data={};chunks=[]
  for a in range(s,e,600*86400):
   b=min(e,a+599*86400);url=f'https://api.coinmarketcap.com/data-api/v3/cryptocurrency/historical?id={k}&convertId=2781&timeStart={a}&timeEnd={b}&interval=daily';bb=raw(url);j=json.loads(bb)['data'];assert str(j['id'])==str(k);qs=j.get('quotes',[])
   for x in qs:
    q=x['quote'];data[x['timeOpen'][:10]]=[q.get(i) for i in ('open','high','low','close','volume','marketCap')]
   chunks.append(dict(start=a,end=b,rows=len(qs),sha256=digest(bb)))
  if not data:raise ValueError('no quotes')
  d=pd.DataFrame.from_dict(data,orient='index',columns=['open','high','low','close','volume','marketCap']).sort_index();d.index.name='date'
  if len(d)>1 and pd.Series(pd.to_datetime(d.index)).diff().dt.days.median()!=1:raise ValueError('non-daily data')
  d.to_csv(fn);meta.write_text(json.dumps(dict(id=k,status='ok',chunks=chunks,n=len(d),first=d.index[0],last=d.index[-1],normalized_sha256=digest(fn.read_bytes()))));return k,len(d)
 except Exception as ex:meta.write_text(json.dumps(dict(id=k,status='missing',reason=str(ex))));return k,'missing',str(ex)
# Binance: fetch all historical exact ticker pairs once, verify against each separate historical snapshot.
def archive(pair,months):
 import zipfile,io
 rows=[];meta=[]
 for m in months:
  u=f'https://data.binance.vision/data/spot/monthly/klines/{pair}/1d/{pair}-1d-{m}.zip'
  try:
   b=raw(u,timeout=12,attempts=1);z=zipfile.ZipFile(io.BytesIO(b));df=pd.read_csv(z.open(z.namelist()[0]),header=None)
   for row in df.values.tolist():
    try:float(row[0]);rows.append(row)
    except:continue
   meta.append({'month':m,'sha256':digest(b),'rows':len(df)})
  except Exception:continue
 return rows,meta
def venue(pair):
 fn=V/f'{pair}.csv';meta=V/f'{pair}.meta.json'
 if fn.exists() and meta.exists():return pair,'cached'
 try:
  data=[];chunks=[];s=epoch('2021-01-01')*1000;e=epoch('2026-12-01')*1000
  for a in range(s,e,999*86400*1000):
   b=min(e,a+999*86400*1000-1);url=f'https://data-api.binance.vision/api/v3/klines?symbol={pair}&interval=1d&startTime={a}&endTime={b}&limit=1000'
   try:
    bb=raw(url,timeout=20);q=json.loads(bb);assert isinstance(q,list)
    chunks.append(dict(start=a,end=b,sha256=digest(bb),rows=len(q)));data+=q
   except Exception as ex:
    chunks.append(dict(start=a,end=b,error=str(ex)))
    # Invalid-symbol APIs: targeted monthly archive fallback on cohort-relevant months only.
    break
  if not data:
   # first test one month close to any eligible snapshot, then retrieve relevant historical months
   periods=allm.loc[allm.symbol.str.upper()+'USDT'==pair,'snapshot_date'].tolist()
   probes=sorted(set(x[:7] for x in periods))
   test,ma=archive(pair,probes)
   if test:
    start=(pd.Timestamp(min(periods))-pd.Timedelta(days=260)).to_period('M')
    end=min(pd.Timestamp(max(periods))+pd.Timedelta(days=370),pd.Timestamp('2026-11-30')).to_period('M')
    months=[str(x) for x in pd.period_range(start,end,freq='M') if str(x) not in probes]
    rest,mb=archive(pair,months);data=test+rest;chunks+=ma+mb
  if not data:raise ValueError('no API or relevant archive quotes')
  out={}
  for x in data:
   t=float(x[0]);sec=t/(1e6 if t>=1e15 else 1e3);day=stamp(sec)
   if day<'2021-01-01' or day>'2026-11-30':continue
   out[day]=[float(x[i]) for i in [1,2,3,4,5,7,8]]
  if not out:raise ValueError('no in-range quotes')
  d=pd.DataFrame.from_dict(out,orient='index',columns=['open','high','low','close','volume','raw_dollarvol','trades']).sort_index();d.index.name='date';d.to_csv(fn)
  meta.write_text(json.dumps(dict(pair=pair,status='ok',n=len(d),first=d.index[0],last=d.index[-1],chunks=chunks,normalized_sha256=digest(fn.read_bytes()))));return pair,len(d)
 except Exception as ex:meta.write_text(json.dumps(dict(pair=pair,status='missing',reason=str(ex))));return pair,'missing',str(ex)
def run(fn,items,tag,workers):
 with cf.ThreadPoolExecutor(max_workers=workers) as ex:
  jobs={ex.submit(fn,k):k for k in items}
  for i,f in enumerate(cf.as_completed(jobs),1):
   print(tag,i,len(jobs),f.result(),flush=True)
if __name__=='__main__':
 ids=sorted(set(new.loc[new.eligible,'id']));pairs=sorted({s.upper()+'USDT' for s in allm.symbol if re.fullmatch('[A-Za-z0-9]{1,20}',s)})
 with cf.ThreadPoolExecutor(max_workers=2) as ex:
  f=ex.submit(run,cmc,ids,'CMC',10);g=ex.submit(run,venue,pairs,'VENUE',10);f.result();g.result()
