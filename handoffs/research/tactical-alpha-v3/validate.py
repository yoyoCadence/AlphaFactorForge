"""v3 frozen-profile point-in-time, date-based execution engine; independent research only."""
from common import R
import pandas as pd,numpy as np,json,math,pathlib
P=R/'data';O=R/'out'
START='2026-01-01';END='2026-11-30';USSTART='2026-03-02'
PROFILES={'base':(), 'weak':('weak',),'volume':('volume',),'weak_volume':('weak','volume')}
def load(p):
 d=pd.read_csv(p,index_col='date',parse_dates=True);return d.sort_index().loc[lambda d:~d.index.duplicated(keep='last')]
def metric(values,dates):
 x=np.array(values,dtype=float);arr=np.r_[1.,x]
 dd=float(np.min(arr/np.maximum.accumulate(arr)-1))
 a=pd.Series(x,index=dates);first=a.groupby(a.index.to_period('M')).first()
 return dict(total=float(x[-1]-1),dca=float((1/first).sum()*x[-1]/len(first)-1),mdd=dd,months=len(first))
def verify_panel(data, dates, members, keys, kind, vfield='volume'):
 # membership dates and historical quote anchors are determined before signals
 kx={k:i for i,k in enumerate(keys)};N=len(dates);K=len(keys)
 names=['open','close','high','low','vol','dollar','liq','mom20','mom180','ma100','hi20','lo10','vratio']
 M={a:np.full((N,K),np.nan) for a in names};mem=np.zeros((N,K),bool)
 for k,df in data.items():
  if k not in kx:continue
  d=df.reindex(dates);valid=(d[['open','high','low','close','volume']]>0).all(axis=1)&(d.high>=d[['open','close','low']].max(axis=1)*.999999)&(d.low<=d[['open','close','high']].min(axis=1)*1.000001)
  p=d.close.where(valid);v=d[vfield].where(valid);dv=(d.raw_dollarvol if 'raw_dollarvol' in d else d.volume).where(valid)
  # Opening price known at execution, do not check future daily close or volume for open fills.
  a={'open':d.open.where(d.open>0),'close':p,'high':d.high.where(valid),'low':d.low.where(valid),'vol':v,'dollar':dv,
  'liq':dv.shift(1).rolling(20,min_periods=18).median(),
  'mom20':p/p.shift(20)-1,'mom180':p/p.shift(180)-1,'ma100':p.rolling(100,min_periods=90).mean(),
  'hi20':p.shift(1).rolling(20,min_periods=19).max(),'lo10':p.shift(1).rolling(10,min_periods=9).min(),
  'vratio':v/v.shift(1).rolling(20,min_periods=18).mean()}
  for n,x in a.items():M[n][:,kx[k]]=x.to_numpy()
 for i,(t,ks) in enumerate(members):
  l=dates.searchsorted(t);h=dates.searchsorted(members[i+1][0]) if i+1<len(members) else N
  mem[l:h,[kx[x] for x in ks if x in kx]]=True
 limit=1e7 if kind=='TW' else 1e6
 sig=(M['close']>M['hi20'])&(M['close']>M['ma100'])&(M['mom20']>0)&(M['liq']>=limit)&mem
 return dict(kind=kind,M=M,dates=dates,keys=keys,mem=mem,sig=sig,cond={'weak':M['mom180']<0,'volume':M['vratio']>=1.5},limit=limit)
def us_panel():
 d=pd.read_csv(O/'us_2026_membership.csv',dtype={'id':str});B={k:load(P/'us'/f'bench_{k}.csv').close for k in ['QQQ','IWM','SPY']};dates=B['QQQ'].index
 data={};audit=[]
 for _,q in d.iterrows():
  k=q.id;f=P/'us'/f'{k}.meta.json';m=json.load(open(f)) if f.exists() else {'status':'pending'}
  ok=m['status']=='ok' and '2025-12-31' in m.get('verified_dates',[])
  if ok:data[k]=load(P/'us'/f'{k}.csv')
  audit.append(dict(id=k,symbol=m.get('ticker'),name=q['name'],period=q.period,status=m['status'],eligible=True,verified=ok,route=m.get('route'),reason=m.get('reason')))
 pd.DataFrame(audit).to_csv(O/'us_holdout_coverage.csv',index=False)
 m=verify_panel(data,dates,[(pd.Timestamp(q.period),list(data))],sorted(data),'US')
 return m,B,audit
def cmc_members():
 d=pd.read_csv(O/'crypto_2026_membership.csv',dtype={'id':str});d=d[d.eligible].copy()
 return d
def crypto_panel(venue=False,quarter=False,historical=False,vfield=None):
 new=cmc_members();old=pd.read_csv(R/'v2'/'membership_CRYPTO.csv',dtype={'id':str});old=old[(old.period>='2022-01-01')&old.eligible].copy();old['snapshot_date']=(pd.to_datetime(old.period)-pd.Timedelta(days=1)).dt.strftime('%Y-%m-%d')
 cohort=(pd.concat([old,new if quarter else new[new.period=='2026-01-01']],ignore_index=True) if historical else (new if quarter else new[new.period=='2026-01-01']))
 dates=pd.date_range('2021-01-01' if historical else '2025-01-01',END);data={};audit=[];members=[]
 for t,g in cohort.groupby('period',sort=True):
  selected=[]
  for _,q in g.iterrows():
   k=q.id;symbol=q.symbol.upper();key=f'{k}:{symbol}' if venue else k
   path=P/('venue' if venue else 'crypto')/((symbol+'USDT' if venue else k)+'.csv')
   verified=False;ratio=None;status='missing'
   if path.exists():
    df=load(path)
    # Legacy LUNAUSDT and LUNCUSDT are different pair streams. Prevent Terra 2.0
    # symbol reuse causing a fictitious million-fold gain. No automatic migration credit.
    if venue and k=='4172' and symbol=='LUNA':df=df.loc[:'2022-05-12']
    if venue and k!='4172' and symbol=='LUNA':df=df.loc['2022-05-31':]
    anchor=pd.Timestamp(q.snapshot_date);z=df.loc[:anchor]
    if len(z) and (anchor-z.index[-1]).days<=1 and q.snapshot_price>0:
     ratio=float(z.close.iloc[-1]/q.snapshot_price)
     verified=abs(ratio-1)<=.15
    status='ok' if verified else 'no dated price match'
    if verified:data[key]=df;selected.append(key)
   audit.append(dict(period=t,id=k,symbol=symbol,snapshot_date=q.snapshot_date,verified=verified,status=status,ratio=ratio,source='Binance USDT' if venue else 'CMC',key=key,eligible=True))
  members.append((pd.Timestamp(t),selected))
 if venue:
  B={'BTC':load(P/'venue'/'BTCUSDT.csv').close}
 else:B={'BTC':load(P/'crypto'/'1.csv').close}
 for k in ['QQQ','SPY']:
  f=P/'us'/f'bench_{k}.csv'
  if f.exists():B[k]=load(f).close
 if not venue:
  # CMC daily turnover column is USD; use it as reported volume per v2
  vf='volume'
 else:vf=vfield or 'raw_dollarvol'
 m=verify_panel(data,dates,members,sorted(data),'CRYPTO',vf)
 return m,B,audit
def tw_panel():
 # Full TWSE daily official snapshots, historic turnover ranking. TPEX absent.
 from collect_tw_adjusted import candidates
 paths=sorted((P/'tw').glob('[0-9]*.csv'))
 ds=[]
 for f in paths:
  d=pd.read_csv(f,dtype={'id':str});d['date']=pd.to_datetime(f.stem,format='%Y%m%d');ds.append(d)
 full=pd.concat(ds,ignore_index=True);dates=pd.DatetimeIndex(sorted(full.date.unique()))
 bench_raw=load(P/'twadj'/'0050.csv');bench={'0050_adj':bench_raw.adjclose.where(bench_raw.volume>0).reindex(dates).dropna()}
 # 0050 has several days of corporate-action suspension, so official calendar may contain more days;
 # every observed 0050 Yahoo session must be covered except a small explicitly logged tolerance.
 expected=bench_raw.index[bench_raw.close.notna() & (bench_raw.volume>0)];missing=expected.difference(dates)
 (O/'tw_calendar_audit.json').write_text(json.dumps(dict(official_sessions=len(dates),benchmark_sessions=len(expected),missing_benchmark_sessions=[str(x.date()) for x in missing],start=str(dates.min().date()),end=str(dates.max().date())),indent=2))
 if len(missing)>max(3,len(expected)*.01) or dates.max()<pd.Timestamp(END):raise ValueError(f'TW incomplete calendar {len(missing)} missing benchmark sessions, last {dates.max()}')
 roster=candidates();roster.to_csv(O/'tw_2026_raw_candidates.csv',index=False)
 # Identity: official prior quarter close must match Yahoo raw close on exact historic date
 # within 2%. Split-adjusted Yahoo history can differ, so reject rather than guess.
 audit=[];data={};members=[]
 for t,g in roster.groupby('period'):
  ks=[]
  for _,q in g.iterrows():
   k=q.id;f=P/'twadj'/f'{k}.csv';verified=False;ratio=None
   if f.exists():
    y=load(f);day=pd.Timestamp(q.anchor_date)
    if day in y.index and q.official_close>0:
     ratio=float(y.loc[day,'close']/q.official_close)
     verified=np.isfinite(ratio) and abs(ratio-1)<=.02
    if verified:
     if k not in data:
      d=full[full.id==k].set_index('date').sort_index()
      # Official unadjusted OHLC, adjusted close multiplier from Yahoo; use actual official
      # turnover/share volume. Missing Yahoo adjustment remains unavailable rather than filled.
      scale=y.adjclose.reindex(d.index)/d.close
      d['raw_close']=d.close
      for c in ['open','high','low','close']:d[c]=d[c]*scale
      data[k]=d
     ks.append(k)
   audit.append(dict(period=t,id=k,eligible=True,verified=verified,anchor_date=q.anchor_date,ratio=ratio,turnover_rank=int(q.turnover_rank),status='ok' if verified else 'missing/mismatch'))
  members.append((pd.Timestamp(t),ks))
 m=verify_panel(data,dates,members,sorted(data),'TW')
 return m,bench,audit
def sim(m,profile,start,end,mode='close',stress=False,cap=False,zero=True,exclude=()):
 M=m['M'];dates=m['dates'];keys=m['keys'];s=m['sig'].copy()
 for x in PROFILES[profile]:s&=m['cond'][x]
 for k in exclude:
  if k in m['keys']:s[:,m['keys'].index(k)]=False
 l=max(1,dates.searchsorted(start));h=dates.searchsorted(end,side='right');p=M['close'];o=M['open'];nav=[];exposure=[];cash=100000.;hold={};trades=[];fees=0.;volume=0.;missing=0;skips=0;capdays=0
 if m['kind']=='TW':buy,sell=(.001425,.004425)
 elif m['kind']=='US':buy=sell=.001
 else:buy=sell=.002
 if mode=='open':buy+=.001;sell+=.001
 if stress:buy=sell=.006 if m['kind']=='TW' else .005
 for i in range(l,h):
  j=i-1;px=p[i] if mode=='close' else o[i]
  # Prev close and observed current open (for open model), no intraday future data used for sizing.
  used={}
  def capacity(k):
   if not cap:return float('inf')
   # M.liq[j] itself is trailing volume through j-1; conservative one extra session lag.
   q=M['liq'][j,k];return max(0.,.01*q-used.get(k,0.)) if np.isfinite(q) else 0.
  for k,q in list(hold.items()):
   if np.isfinite(px[k]): q['last']=px[k];q['miss']=0
   else:q['miss']+=1
   exit_signal=((np.isfinite(p[j,k]) and (p[j,k]<M['lo10'][j,k] or p[j,k]<M['ma100'][j,k])) or not m['mem'][j,k] or not(M['liq'][j,k]>=m['limit']) or i-q['entry']>=20)
   if cap:q['pending']=q.get('pending',False) or exit_signal;exit_signal=q['pending']
   if zero and q['miss']>=5:
    q['realized']+=0;missing+=1;ret=q['realized']/q['cost']-1
    trades.append(dict(id=keys[k],entry=str(dates[q['entry']].date()),exit=str(dates[i].date()),r=ret,missing=True));del hold[k];continue
   if q['miss'] or not exit_signal:continue
   val=q['units']*px[k];gross=min(val,capacity(k))
   if gross<val-.001:capdays+=1
   if gross<=0:continue
   q['units']-=gross/px[k];q['realized']+=gross*(1-sell);cash+=gross*(1-sell);fees+=gross*sell;volume+=gross;used[k]=used.get(k,0)+gross
   if q['units']<=1e-10:
    trades.append(dict(id=keys[k],entry=str(dates[q['entry']].date()),exit=str(dates[i].date()),r=q['realized']/q['cost']-1,missing=False));del hold[k]
  value=cash+sum(q['units']*q['last'] for q in hold.values())
  candidates=sorted([k for k in np.where(s[j])[0] if k not in hold],key=lambda k:(-M['mom20'][j,k],keys[k]))
  for k in candidates:
   if len(hold)>=5:break
   if not np.isfinite(px[k]):skips+=1;continue
   # For close simulation use next close, as v2; next-open only requires open availability.
   size=min(cash,value/5,capacity(k))
   if size<=.01:continue
   if cap and size<min(cash,value/5)-.01:capdays+=1
   cash-=size;fees+=size*buy;volume+=size;used[k]=used.get(k,0)+size
   hold[k]=dict(units=size*(1-buy)/px[k],cost=size,realized=0.,entry=i,last=px[k],miss=0,pending=False)
  for k,q in hold.items():
   if np.isfinite(p[i,k]):q['last']=p[i,k]
  v=cash+sum(q['units']*q['last'] for q in hold.values());nav.append(v/100000);exposure.append(1-cash/v if v>0 else 0.)
 dates=dates[l:h];met=metric(nav,dates);met.update(exposure=float(np.mean(exposure)),closed=len(trades),win=float(np.mean([x['r']>0 for x in trades])) if trades else None,mean_trade=float(np.mean([x['r'] for x in trades])) if trades else None,missing_writeoffs=missing,skip_missing=skips,capacity_limits=capdays,fees_initial_nav=fees/100000,turnover_initial_nav=volume/100000,open_positions=len(hold))
 return met,pd.Series(nav,index=dates),pd.Series(exposure,index=dates),trades
def bench_metrics(bench,start,end):
 out={}
 for name,x in bench.items():
  y=x.loc[start:end].dropna()
  if len(y)>20:out[name]=metric(y/y.iloc[0],y.index)
 return out
def match_benchmark(x,ex):
 # Lagged actual exposure applied to same-market close-to-close return; synthetic cash at zero.
 b=x.reindex(ex.index).ffill();r=b.pct_change(fill_method=None).fillna(0);nav=(1+r*ex.shift(1).fillna(0)).cumprod()
 return metric(nav,ex.index)
def evaluate(label,m,bench,audit,start,end,primary):
 result={'label':label,'start':start,'end':end,'primary':primary,'coverage':{},'benchmarks':bench_metrics(bench,start,end),'profiles':{}}
 df=pd.DataFrame(audit)
 for t,g in df.groupby('period'):
  result['coverage'][str(t)]={'eligible':len(g),'verified':int(g.verified.sum()),'fraction':float(g.verified.mean())}
 rows=[]
 for profile in PROFILES:
  r,nav,ex,ts=sim(m,profile,start,end);result['profiles'][profile]={'v2_close':r}
  if profile==primary:
   for n,kw in [('open_slip',dict(mode='open')),('open_capacity',dict(mode='open',cap=True)),('high_cost_capacity',dict(mode='open',cap=True,stress=True)),('stale_mark',dict(mode='open',cap=True,zero=False))]:
    z,v,e,t=sim(m,profile,start,end,**kw);result['profiles'][profile][n]=z
    if n=='open_capacity':
     result['exposure_matched_benchmark']=match_benchmark(bench['IWM'] if m['kind']=='US' else bench['BTC'] if m['kind']=='CRYPTO' else bench['0050_adj'],e)
     r1=pd.DataFrame(t)
     if len(r1):
      r1.to_csv(O/f'trades_{label}.csv',index=False)
      result['largest_closed_trades']=r1.nlargest(min(5,len(r1)),'r').to_dict('records')
      result['worst_closed_trades']=r1.nsmallest(min(5,len(r1)),'r').to_dict('records')
     pd.DataFrame({'nav':v,'exposure':e}).to_csv(O/f'nav_{label}.csv')
  print(label,profile,r,flush=True)
 df.to_csv(O/f'coverage_{label}.csv',index=False)
 return result
def main():
 import argparse
 p=argparse.ArgumentParser();p.add_argument('markets',nargs='*',default=['US','CMC','VENUE','TW']);a=p.parse_args()
 for k in a.markets:
  try:
   if k=='US':
    m,b,g=us_panel();r=evaluate('US_2026',m,b,g,USSTART,END,'volume');res=[r]
   elif k=='CMC':
    res=[]
    for q in [False,True]:
     m,b,g=crypto_panel(quarter=q);res.append(evaluate('CMC_2026_'+('quarter' if q else 'annual'),m,b,g,START,END,'weak_volume'))
   elif k=='VENUE':
    res=[]
    for q in [False,True]:
     m,b,g=crypto_panel(venue=True,quarter=q,historical=True)
     if not q:res.append(evaluate('VENUE_2022_25',m,b,g,'2022-01-03','2025-12-31','weak_volume'))
     res.append(evaluate('VENUE_2026_'+('quarter' if q else 'annual'),m,b,g,START,END,'weak_volume'))
    m,b,g=crypto_panel(venue=True,quarter=False,historical=True,vfield='volume')
    res.append(evaluate('VENUE_2026_base_volume',m,b,g,START,END,'weak_volume'))
   elif k=='TW':
    m,b,g=tw_panel();res=[evaluate('TW_2026',m,b,g,START,END,'volume')]
   (O/f'result_{k}.json').write_text(json.dumps(res,indent=2,allow_nan=False,default=str))
  except Exception as e:
   import traceback;traceback.print_exc();(O/f'error_{k}.txt').write_text(str(e))
if __name__=='__main__':main()
