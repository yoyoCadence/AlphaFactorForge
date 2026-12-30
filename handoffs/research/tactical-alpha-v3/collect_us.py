import pandas as pd, json, hashlib, xml.etree.ElementTree as ET, re, difflib, datetime as dt, concurrent.futures as cf, urllib.parse
from common import R,raw,digest,epoch,stamp
P=R/'data'/'us';P.mkdir(parents=True,exist_ok=True)
url='https://www.sec.gov/Archives/edgar/data/1100663/000207169126004226/primary_doc.xml'
src=P/'nport_20251231.xml'
if not src.exists():src.write_bytes(raw(url))
b=src.read_bytes();rt=ET.fromstring(b)
for x in rt.iter():x.tag=x.tag.split('}')[-1]
assert rt.findtext('.//seriesName')=='iShares Russell 2000 ETF' and rt.findtext('.//repPdDate')=='2025-12-31'
rows={}
for x in rt.findall('.//invstOrSec'):
 k=x.findtext('cusip');n=x.findtext('name')
 if x.findtext('assetCat')!='EC' or x.findtext('invCountry')!='US' or x.findtext('curCd')!='USD' or not k or len(k)!=9 or not n:continue
 if float(x.findtext('balance') or 0)<=0:continue
 rows[k]=dict(period='2026-03-01',id=k,name=n,reported_close=float(x.findtext('valUSD'))/float(x.findtext('balance')),eligible=True)
sample=sorted(rows.values(),key=lambda a:hashlib.sha256(('IWM-PIT-v2:'+a['id']).encode()).hexdigest())[:100]
assert len(sample)==100
new=pd.DataFrame(sample);new['snapshot_date']='2025-12-31';new['source_sha256']=digest(b);new.to_csv(R/'out'/'us_2026_membership.csv',index=False)
old=pd.read_csv(R/'v2'/'membership_US.csv',dtype={'id':str});old['snapshot_date']=old.period.str[:4].astype(int).sub(1).astype(str)+'-12-31'
# Try all 2026 cohort plus all unresolved old IDs (some overlap).
target=set(new.id)|set(old.loc[old.mapping_status!='ok','id'])
allm=pd.concat([old,new],ignore_index=True)
EX={'NYQ','NMS','NGM','NCM','ASE','PCX','BTS','PNK','OQX','OQB'}
def clean(n):
 return re.sub(r'\b(incorporated|corporation|corp|inc|company|co|limited|ltd|plc|holdings|holding|the|class|common|a|b)\b','',re.sub(r'[^a-z0-9 ]',' ',str(n).lower())).replace(' ','')
def chart(sym,start='2019-01-01',end='2026-12-01'):
 u='https://query2.finance.yahoo.com/v8/finance/chart/'+urllib.parse.quote(sym,safe='')+f'?period1={epoch(start)}&period2={epoch(end)}&interval=1d&events=history'
 p=raw(u,timeout=20);d=json.loads(p)['chart']['result'][0]
 assert d['meta']['currency']=='USD'
 q=d['indicators']['quote'][0];adj=d['indicators']['adjclose'][0]['adjclose']
 a=pd.DataFrame(q,index=[stamp(t) for t in d['timestamp']]);a.index.name='date';a['adjusted']=adj
 a=a.dropna(subset=['open','high','low','close','volume','adjusted']);a=a[(a.close>0)&(a.adjusted>0)&(a.volume>0)]
 a['raw_close']=a.close;a['raw_dollarvol']=a.close*a.volume
 for c in ['open','high','low','close']:a[c]=a[c]*(a.adjusted/a.raw_close)
 return a[['open','high','low','close','volume','raw_close','raw_dollarvol']],digest(p),u
def anchor(a,obs):
 res=[]
 for _,q in obs.iterrows():
  t=q.snapshot_date;z=a.loc[:t]
  if len(z) and (pd.Timestamp(t)-pd.Timestamp(z.index[-1])).days<=5 and q.reported_close>0:
   ratio=float(z.raw_close.iloc[-1]/q.reported_close)
   res.append(dict(date=t,reported=q.reported_close,yahoo=float(z.raw_close.iloc[-1]),ratio=ratio))
 return res
def one(k):
 meta=P/f'{k}.meta.json';fn=P/f'{k}.csv'
 if meta.exists():return k,'cached'
 obs=allm[allm.id==k].drop_duplicates('snapshot_date').sort_values('snapshot_date');name=obs.name.iloc[-1]
 errors=[];best=None
 for route,query,threshold in [('cusip',k,.6),('name',name,.80)]:
  try:
   u='https://query1.finance.yahoo.com/v1/finance/search?'+urllib.parse.urlencode({'q':query,'quotesCount':7,'newsCount':0})
   qs=json.loads(raw(u,timeout=15))['quotes'];qs=[a for a in qs if a.get('quoteType')=='EQUITY' and a.get('exchange') in EX]
   def sim(a):return max(difflib.SequenceMatcher(None,clean(n),clean(a.get(i,''))).ratio() for n in obs.name for i in ['longname','shortname'])
   for a in sorted(qs,key=sim,reverse=True)[:3]:
    sym=a['symbol'];s=sim(a)
    if s<threshold:continue
    try:
     d,h,pu=chart(sym)
     checks=anchor(d,obs)
     # No unverified split conversion; require contemporary 2025 anchor for new cohort; old anchor for old recovery.
     tol=.10 if route=='cusip' else .05
     valid=[c for c in checks if abs(c['ratio']-1)<=tol]
     if not valid or (k in set(new.id) and not any(c['date']=='2025-12-31' for c in valid)):raise ValueError('no matching required price anchor')
     historical_ok=any(c['date']!='2025-12-31' for c in valid)
     d.to_csv(fn);meta.write_text(json.dumps(dict(id=k,status='ok',route=route,ticker=sym,reported_name=name,resolved_name=a.get('longname',a.get('shortname')),similarity=s,anchors=checks,verified_dates=[c['date'] for c in valid],historical_anchor_ok=historical_ok,sector=a.get('sector'),source_url=pu,raw_sha256=h,normalized_sha256=digest(fn.read_bytes()),n=len(d),first=d.index[0],last=d.index[-1])))
     return k,'ok',route,sym,len(d)
    except Exception as ex:errors.append(sym+': '+str(ex))
  except Exception as ex:errors.append(route+': '+str(ex))
 meta.write_text(json.dumps(dict(id=k,status='missing',reported_name=name,reason='; '.join(errors[-6:]) or 'no name/price verified match')))
 return k,'missing'
if __name__=='__main__':
 print('2025-12-31 eligible full',len(rows),'sample',len(new),'target',len(target),flush=True)
 for k in ['IWM','QQQ','SPY']:
  try:
   d,h,u=chart(k,'2021-01-01');d.to_csv(P/f'bench_{k}.csv');print('benchmark',k,len(d),h,flush=True)
  except Exception as e:print(k,e,flush=True)
 with cf.ThreadPoolExecutor(max_workers=10) as ex:
  fs={ex.submit(one,k):k for k in sorted(target)}
  for i,f in enumerate(cf.as_completed(fs),1):print(i,len(fs),f.result(),flush=True)
