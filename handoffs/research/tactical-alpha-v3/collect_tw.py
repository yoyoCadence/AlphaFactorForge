import concurrent.futures as cf,pandas as pd,json,re,datetime as dt,urllib.parse, pathlib
from common import R,raw,digest
P=R/'data'/'tw';P.mkdir(parents=True,exist_ok=True)
def num(x):
 try:return float(str(x).replace(',','').strip())
 except:return float('nan')
def one(day):
 t=day.strftime('%Y%m%d');f=P/f'{t}.csv';meta=P/f'{t}.meta.json'
 if f.exists() and meta.exists():return t,'cached'
 url=f'https://www.twse.com.tw/exchangeReport/MI_INDEX?response=json&date={t}&type=ALLBUT0999'
 try:
  b=raw(url,timeout=12,attempts=1);j=json.loads(b)
  if 'tables' not in j:
   return t,'no table',j.get('stat')
  assert str(j.get('date'))==t, 'response date mismatch'
  tab=next(a for a in j['tables'] if 'fields' in a and a['fields'][:2]==['證券代號','證券名稱'])
  out=[]
  for a in tab['data']:
   k=str(a[0]).strip()
   if k!='0050' and (not re.fullmatch(r'\d{4}',k) or not(1101<=int(k)<=8999 or 9901<=int(k)<=9999)):continue
   sign=re.sub('<[^>]+>','',a[9]).strip()
   out.append([k,a[1],num(a[5]),num(a[6]),num(a[7]),num(a[8]),num(a[2]),num(a[4]),sign,num(a[10])])
  if len(out)<500:raise ValueError('unexpected row count')
  d=pd.DataFrame(out,columns=['id','name','open','high','low','close','volume','raw_dollarvol','sign','change'])
  d.to_csv(f,index=False);meta.write_text(json.dumps(dict(date=t,url=url,sha256=digest(b),rows=len(d),normalized_sha256=digest(f.read_bytes()))));return t,len(d)
 except Exception as e:return t,'error',str(e)
if __name__=='__main__':
 days=pd.bdate_range('2025-01-01','2026-11-30')
 with cf.ThreadPoolExecutor(max_workers=7) as ex:
  fs={ex.submit(one,t):t for t in days}
  for i,f in enumerate(cf.as_completed(fs),1):print(i,len(fs),f.result(),flush=True)
