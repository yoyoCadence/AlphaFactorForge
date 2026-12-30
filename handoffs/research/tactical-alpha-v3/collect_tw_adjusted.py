"""Use historic official turnover ranks for membership. Yahoo adjusted quotes only after identity anchors."""
from common import R,raw,epoch,stamp,digest
import pandas as pd, numpy as np,json,urllib.parse,concurrent.futures as cf
P=R/'data'/'tw';Y=R/'data'/'twadj';Y.mkdir(exist_ok=True)
def candidates():
 fs=sorted(P.glob('[0-9]*.csv'));dates=pd.DatetimeIndex(pd.to_datetime([f.stem for f in fs],format='%Y%m%d'))
 members=[]
 for t in pd.date_range('2026-01-01','2026-10-01',freq='QS'):
  hist=[f for f,d in zip(fs,dates) if d<t][-60:]
  if len(hist)<60 or (t-pd.Timestamp(hist[-1].stem)).days>8:continue
  ds=[]
  for f in hist:
   d=pd.read_csv(f,dtype={'id':str});d['date']=pd.to_datetime(f.stem,format='%Y%m%d');ds.append(d)
  d=pd.concat(ds);last=d.date.max();g=d.groupby('id').raw_dollarvol.agg(['median','count']);g=g[(g['count']>=50)&(g['median']>=1e7)&(g.index!='0050')&g.index.isin(d.loc[(d.date==last)&(d.close>0),'id'])].sort_values('median',ascending=False)
  for i,(k,q) in enumerate(g.iloc[50:250].iterrows(),51):members.append(dict(period=str(t.date()),id=k,turnover_rank=i,median_60d_turnover=q['median'],anchor_date=str(last.date()),official_close=float(d[(d.id==k)&(d.date==last)].close.iloc[0])))
 return pd.DataFrame(members)
def one(k):
 fn=Y/f'{k}.csv';meta=Y/f'{k}.meta.json'
 if fn.exists() and meta.exists():return k,'cached'
 try:
  url=f'https://query2.finance.yahoo.com/v8/finance/chart/{k}.TW?period1={epoch("2025-01-01")}&period2={epoch("2026-12-01")}&interval=1d&events=history'
  b=raw(url,timeout=18);j=json.loads(b)['chart']['result'][0];assert j['meta']['currency']=='TWD';q=j['indicators']['quote'][0];adj=j['indicators']['adjclose'][0]['adjclose'];d=pd.DataFrame(q,index=[stamp(t) for t in j['timestamp']]);d.index.name='date';d['adjclose']=adj;d.to_csv(fn)
  meta.write_text(json.dumps(dict(id=k,status='ok',source_url=url,raw_sha256=digest(b),normalized_sha256=digest(fn.read_bytes()),rows=len(d))));return k,len(d)
 except Exception as ex:meta.write_text(json.dumps(dict(id=k,status='missing',reason=str(ex))));return k,'missing',str(ex)
if __name__=='__main__':
 m=candidates();m.to_csv(R/'out'/'tw_2026_raw_candidates.csv',index=False);keys=sorted(set(m.id)|{'0050'})
 print('cohorts',m.groupby('period').id.count().to_dict(),'unique',len(keys),flush=True)
 with cf.ThreadPoolExecutor(max_workers=10) as ex:
  jobs={ex.submit(one,k):k for k in keys}
  for i,f in enumerate(cf.as_completed(jobs),1):print(i,len(jobs),f.result(),flush=True)
