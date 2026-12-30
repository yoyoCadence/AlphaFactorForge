"""Research-only daily point-in-time prototype. Python 3 + pandas/numpy.
Run after data collectors have produced folders under ROOT. No order API."""
import pathlib, json, re, hashlib, math, argparse, warnings
import numpy as np,pandas as pd
warnings.filterwarnings('ignore',category=RuntimeWarning)
R=pathlib.Path(__file__).resolve().parent
STABLE=set('USDT USDC BUSD TUSD DAI UST USTC USDP PAX GUSD USDD FRAX USDN USDE USDS USD1 FDUSD HUSD SUSD USDX EURS EURT XAUT PAXG WBTC WETH WBNB WSTETH STETH RETH CBETH WEETH WTRX WSOL RENBTC TBTC BTCB CBBTC USD0 USDD USDB USDY'.split())
PROFILES={'base':(), 'weak':('weak',),'volume':('volume',),'highvol':('highvol',),'bull':('bull',),'weak_volume':('weak','volume'),'volume_bull':('volume','bull'),'highvol_volume':('highvol','volume')}
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def loadcsv(p):
 d=pd.read_csv(p);d['date']=pd.to_datetime(d.date);d=d.drop_duplicates('date',keep='last').sort_values('date').set_index('date')
 for c in ['close','high','low','open','volume']:d[c]=pd.to_numeric(d[c],errors='coerce')
 if 'raw_dollarvol' not in d:d['raw_dollarvol']=d['volume'] if 'marketCap' in d else d.close*d.volume
 return d
def tw_csv(p):
 x=pd.read_csv(p,skiprows=2,header=None,names=['date','volume','open','high','low','close','change','trades','raw_dollarvol'],dtype={'date':str},on_bad_lines='skip')
 d=x.date.str.extract(r'^(\d+)/(\d+)/(\d+)$');x['date']=pd.to_datetime(dict(year=pd.to_numeric(d[0],errors='coerce')+1911,month=pd.to_numeric(d[1],errors='coerce'),day=pd.to_numeric(d[2],errors='coerce')),errors='coerce')
 for c in ['close','high','low','open','volume','raw_dollarvol']:x[c]=pd.to_numeric(x[c],errors='coerce')
 return x.dropna(subset=['date']).drop_duplicates('date',keep='last').sort_values('date').set_index('date')
def prepare(d,dates,kind):
 d=d.reindex(dates)
 for c in ['open','high','low','close','volume','raw_dollarvol']:d.loc[d[c]<=0,c]=np.nan
 # valid bar demands consistent OHLC, positive real volume; exclude malformed rows
 valid=d[['open','high','low','close','volume']].notna().all(axis=1)&(d.high>=d[['open','close','low']].max(axis=1)*.999999)&(d.low<=d[['open','close','high']].min(axis=1)*1.000001)
 p=d.close.where(valid);dv=d.raw_dollarvol.where(valid);v=d.volume.where(valid)
 ret=p.pct_change(fill_method=None)
 # no future fill; rolling windows require sufficient prior observations
 vol=ret.rolling(20,min_periods=18).std()
 ma=p.rolling(100,min_periods=90).mean()
 mom20=p/p.shift(20)-1;mom180=p/p.shift(180)-1
 hi20=p.shift(1).rolling(20,min_periods=19).max();lo10=p.shift(1).rolling(10,min_periods=9).min()
 vratio=v/v.shift(1).rolling(20,min_periods=18).mean()
 liquid=dv.shift(1).rolling(20,min_periods=18).median()>=(1e7 if kind=='TW' else 1e6)
 highvol=vol>vol.shift(1).rolling(120,min_periods=100).median()
 return {'close':p.to_numpy(),'volume':v.to_numpy(),'dollar':dv.to_numpy(),'liq':liquid.to_numpy(),'mom20':mom20.to_numpy(),'mom180':mom180.to_numpy(),'high20':hi20.to_numpy(),'low10':lo10.to_numpy(),'ma100':ma.to_numpy(),'vratio':vratio.to_numpy(),'highvol':highvol.to_numpy(),'vol20':vol.to_numpy()}
def make_market(kind):
 bench=pd.read_csv(R/'bench.csv',index_col=0,parse_dates=True)
 if kind=='CRYPTO':
  dates=pd.date_range('2017-01-01','2025-12-31');paths=sorted((R/'snap').glob('cmc_*.json'))
  panel_members=[];names={};rawmembers=[]
  for p in paths:
   dt=pd.to_datetime(p.stem[4:],format='%Y%m%d')+pd.Timedelta(days=1);rows=json.load(open(p));xs=[]
   for r in rows:
    k=str(r['id']);names[k]=r['symbol'];tags=set(r.get('tags') or [])
    exclude=r['symbol'].upper() in STABLE or bool(tags&{'stablecoin','wrapped-tokens','liquid-staking-tokens'})
    rawmembers.append({'period':str(dt.date()),'id':k,'symbol':r['symbol'],'rank':r['cmcRank'],'eligible':not exclude,'snapshot_price':r.get('quote',{}).get('USD',{}).get('price')})
    if not exclude:xs.append(k)
   panel_members.append((dt,xs))
  keys=sorted(set(k for d,ks in panel_members for k in ks))
  data={k:loadcsv(R/'crypto'/f'{k}.csv') for k in keys if (R/'crypto'/f'{k}.csv').exists()}
  base=loadcsv(R/'crypto'/'1.csv').close.reindex(dates); benchmark=bench[['QQQ','SPY']];main=base;start='2018-01-01'
 elif kind=='US':
  dates=bench.loc['2019-01-01':'2025-12-31'].index; rawmembers=[];names={};panel_members=[]
  j=json.load(open(R/'snap'/'us_cohorts.json'))
  for y,c in sorted(j.items()):
   d=pd.Timestamp(c['effective']);keys=[]
   for q in c['sample']:
    k=q['cusip'];keys.append(k)
    meta=json.load(open(R/'us'/f'{k}.meta.json')) if (R/'us'/f'{k}.meta.json').exists() else {'status':'pending'}
    names[k]=meta.get('ticker',q['name']);rawmembers.append({'period':str(d.date()),'id':k,'symbol':names[k],'name':q['name'],'eligible':True,'reported_close':q['reported_close'],'mapping_status':meta['status'],'mapping_reason':meta.get('reason')})
   panel_members.append((d,keys))
  keys=sorted(set(k for d,ks in panel_members for k in ks));data={k:loadcsv(R/'us'/f'{k}.csv') for k in keys if (R/'us'/f'{k}.csv').exists() and json.load(open(R/'us'/f'{k}.meta.json'))['status']=='ok'}
  base=bench.IWM.reindex(dates);main=base;benchmark=bench[['QQQ','SPY','IWM']];start='2020-03-02'
 else:
  base=tw_csv(R/'tw'/'0050.csv').close;dates=base.loc['2015-01-01':'2020-12-31'].index;start='2017-01-01';main=base.reindex(dates);benchmark=base.to_frame('0050');names={};data={}
  for p in sorted((R/'tw').glob('*.csv')):
   k=p.stem
   if not re.fullmatch(r'\d{4}',k) or not (1101<=int(k)<=8999 or 9901<=int(k)<=9999):continue
   try:d=tw_csv(p)
   except Exception:continue
   if len(d)>0:
    names[k]=k;data[k]=d
  keys=sorted(data);rawmembers=[];panel_members=[]
 # feature matrices for all historical eligible/requested assets, retaining unavailable IDs
 ix={k:i for i,k in enumerate(keys)};fns=['close','volume','dollar','liq','mom20','mom180','high20','low10','ma100','vratio','highvol','vol20']
 N=len(dates);K=len(keys);M={v:np.full((N,K),np.nan) for v in fns}
 for k,d in data.items():
  f=prepare(d,dates,kind)
  for v in fns:M[v][:,ix[k]]=f[v]
 if kind=='TW':
  # Every quarter choose rank 51–250 on past 60 trading-day median TWD turnover;
  # no market cap data. Complement with official mid-cap additions/removals/reserves
  # from the latest previously public index review, no membership by later winners.
  reviews=json.load(open(R/'snap'/'tw_official.json'))
  # date at release or later (quarter starts after the review). If missing, no addition.
  rr={'2017-01-01':31,'2017-04-01':45,'2017-07-01':56,'2017-10-01':68,'2018-01-01':72,'2018-04-01':77,'2018-07-01':91,'2018-10-01':96,'2019-01-01':101,'2019-04-01':110,'2019-07-01':120,'2019-10-01':126,'2020-01-01':132,'2020-04-01':141,'2020-07-01':149,'2020-10-01':169}
  for t in pd.date_range('2017-01-01','2020-10-01',freq='QS'):
   i=dates.searchsorted(t);v=np.nanmedian(M['dollar'][max(0,i-60):i],axis=0);n=np.sum(np.isfinite(M['dollar'][max(0,i-60):i]),axis=0)
   rank=[int(z) for z in np.argsort(-np.nan_to_num(v,nan=-1)) if n[z]>=50 and v[z]>=1e7 and np.isfinite(M['close'][i-1,z])]
   use=rank[50:250];official=set(reviews.get(str(rr[str(t.date())]),[]))
   xs=set(keys[z] for z in use)|official
   xs=sorted(k for k in xs if k in ix)
   panel_members.append((t,xs))
   rawmembers += [{'period':str(t.date()),'id':k,'symbol':k,'eligible':True,'official_review':k in official,'turnover_rank':rank.index(ix[k])+1 if ix[k] in rank else None} for k in xs]
 mem=np.zeros((N,K),bool)
 for i,(t,ks) in enumerate(panel_members):
  l=dates.searchsorted(t);h=dates.searchsorted(panel_members[i+1][0]) if i+1<len(panel_members) else N
  mem[l:h,[ix[k] for k in ks if k in ix]]=True
 # coverage at activation: has price within preceding seven dates, plus one-year history not mandatory
 cover=[]
 for i,(t,ks) in enumerate(panel_members):
  l=dates.searchsorted(t);h=dates.searchsorted(panel_members[i+1][0]) if i+1<len(panel_members) else N
  avail=sum(k in data for k in ks);known=sum(np.isfinite(M['close'][max(0,l-7):l,ix[k]]).any() for k in ks if k in ix)
  cover.append({'date':str(t.date()),'eligible':len(ks),'file_available':avail,'quote_before_activation':int(known),'active_assets_with_quote':int(np.sum(np.any(np.isfinite(M['close'][l:h]) & mem[l:h],axis=0)))})
 bull=(main>main.rolling(200,min_periods=180).mean()).reindex(dates).fillna(False).to_numpy()
 sig=(M['close']>M['high20'])&(M['close']>M['ma100'])&(M['mom20']>0)&(M['liq']==1)&mem
 cond={'weak':M['mom180']<0,'highvol':M['highvol']==1,'volume':M['vratio']>=1.5,'bull':bull[:,None]}
 # Additional volatility + cycle metadata, not entry conditions.
 cyc=np.array([kind=='TW' and k[:2] in {'11','12','13','14','15','16','17','19','20','21','22','25','26'} for k in keys])
 print(kind,len(keys),len(data),len(dates),'signals',sig.sum(),flush=True)
 return dict(kind=kind,dates=dates,keys=keys,names=names,M=M,mem=mem,sig=sig,cond=cond,cycle=cyc,bench=benchmark,main=main,start=pd.Timestamp(start),coverage=cover,membership=rawmembers)
def metrics(v,dates):
 x=np.array(v);arr=np.r_[1.,x];dd=(arr/np.maximum.accumulate(arr)-1).min();yrs=(dates[-1]-dates[0]).days/365.25
 g=pd.Series(x,index=dates);first=g.groupby(g.index.to_period('M')).first();dca=first.rdiv(1).sum()*x[-1]/len(first)-1
 return {'return':float(x[-1]-1),'cagr':float(x[-1]**(1/yrs)-1) if yrs>0 and x[-1]>0 else None,'mdd':float(dd),'dca':float(dca),'months':len(first)}
def benchmark(m,start,end):
 ret={}
 for k in m['bench'].columns:
  p=m['bench'][k].loc[start:end].dropna();ret[k]=metrics((p/p.iloc[0]).values,p.index)
 if m['kind']=='CRYPTO':
  p=m['main'].loc[start:end].dropna();ret['BTC']=metrics((p/p.iloc[0]).values,p.index)
 return ret
def profile_signal(m,profile):
 s=m['sig'].copy()
 for filt in PROFILES[profile]:s=s&m['cond'][filt]
 return s
def simulate(m,profile,start,end,fee=None,K=5,missing_zero=True,exclude=()):
 dates=m['dates'];M=m['M'];s=profile_signal(m,profile);p=M['close'];l=max(1,dates.searchsorted(start));h=dates.searchsorted(end,side='right');cash=1.;hold={};nav=[];expos=[];trades=[];zeroed=0;skipped=0
 if fee is None:buy,sell=(.001425,.004425) if m['kind']=='TW' else ((.002,.002) if m['kind']=='CRYPTO' else (.001,.001))
 else:buy,sell=fee,fee
 ex={m['keys'].index(x) for x in exclude if x in m['keys']}
 for i in range(l,h):
  prev=i-1
  for k,q in list(hold.items()):
   if np.isfinite(p[i,k]):
    q['last']=p[i,k];q['miss']=0
   else:q['miss']+=1
   exit_signal=(np.isfinite(p[prev,k]) and (p[prev,k]<M['low10'][prev,k] or p[prev,k]<M['ma100'][prev,k])) or not m['mem'][prev,k] or (M['liq'][prev,k]!=1) or i-q['entry']>=20
   if q['miss']>=5 and missing_zero:
    ret=-1.;cash+=0;zeroed+=1
   elif q['miss']==0 and exit_signal:
    proceeds=q['units']*p[i,k]*(1-sell);cash+=proceeds;ret=proceeds/q['cost']-1
   else:continue
   trades.append({'id':m['keys'][k],'name':m['names'][m['keys'][k]],'entry':str(dates[q['entry']].date()),'exit':str(dates[i].date()),'r':float(ret),'days':i-q['entry'],'missing_zero':q['miss']>=5});del hold[k]
  value=cash+sum(q['units']*q['last'] for q in hold.values())
  # signal and eligible set at prior close, actual execution requires a valid next close
  candidates=np.where(s[prev])[0];candidates=sorted((k for k in candidates if k not in hold and k not in ex),key=lambda k:(-M['mom20'][prev,k],m['keys'][k]))
  for k in candidates:
   if len(hold)>=K:break
   if not np.isfinite(p[i,k]):skipped+=1;continue
   cost=min(cash,value/K)
   if cost<1e-12:break
   cash-=cost;hold[k]={'cost':cost,'units':cost*(1-buy)/p[i,k],'entry':i,'last':p[i,k],'miss':0}
  v=cash+sum(q['units']*q['last'] for q in hold.values())
  nav.append(v);expos.append(1-cash/v if v>0 else 0)
 r=metrics(nav,dates[l:h]);r.update({'exposure':float(np.mean(expos)),'trades':len(trades),'win':float(np.mean([q['r']>0 for q in trades])) if trades else None,'mean_trade':float(np.mean([q['r'] for q in trades])) if trades else None,'avg_days':float(np.mean([q['days'] for q in trades])) if trades else None,'missing_zero':zeroed,'skipped_entry_missing':skipped,'open_positions':len(hold)})
 return r,trades,nav,dates[l:h]
def event(m,start,end):
 # base breakout events de-clustered per asset (no new event within 20 trading days).
 # Fixed 10/20-day returns from next close; missing horizon retained with count and -100% stress.
 dates=m['dates'];p=m['M']['close'];l=max(1,dates.searchsorted(start));h=dates.searchsorted(end,side='right');fee=.00585 if m['kind']=='TW' else .004 if m['kind']=='CRYPTO' else .002
 rows=[];bench=m['main'].reindex(dates).to_numpy()
 for k in range(len(m['keys'])):
  eligible=np.flatnonzero(m['sig'][l-1:h-21,k])+l-1;last=-9999
  for j in eligible:
   i=j+1
   if i-last<20 or not np.isfinite(p[i,k]):continue
   last=i;a={'year':str(dates[i].year),'id':m['keys'][k],'name':m['names'][m['keys'][k]],'date':str(dates[i].date()),'weak':bool(m['cond']['weak'][j,k]),'volume':bool(m['cond']['volume'][j,k]),'highvol':bool(m['cond']['highvol'][j,k]),'bull':bool(m['cond']['bull'][j,0]),'cycle':bool(m['cycle'][k])}
   for n in [10,20]:
    a[f'r{n}']=p[i+n,k]/p[i,k]*(1-fee)-1 if np.isfinite(p[i+n,k]) else np.nan
    a[f'b{n}']=bench[i+n]/bench[i]-1 if np.isfinite(bench[i+n]) and np.isfinite(bench[i]) else np.nan
   rows.append(a)
 d=pd.DataFrame(rows)
 groups={'all':np.ones(len(d),bool),'weak':d.weak,'not_weak':~d.weak,'volume':d.volume,'no_volume':~d.volume,'highvol':d.highvol,'lowvol':~d.highvol,'bull':d.bull,'bear':~d.bull,'weak_volume':d.weak&d.volume,'volume_bull':d.volume&d.bull,'highvol_volume':d.highvol&d.volume}
 if m['kind']=='TW':groups.update({'cycle_proxy':d.cycle,'other':~d.cycle})
 out={}
 for k,mask in groups.items():
  a=d[mask];z={}
  for n in [10,20]:
   r=a[f'r{n}'];b=a[f'b{n}'];x=r-b
   z[f'n{n}']=int(r.notna().sum());z[f'miss{n}']=int(r.isna().sum())
   z[f'mean{n}']=None if not r.notna().sum() else float(r.mean());z[f'median{n}']=None if not r.notna().sum() else float(r.median());z[f'win{n}']=None if not r.notna().sum() else float((r.dropna()>0).mean());z[f'excess{n}']=None if not x.notna().sum() else float(x.mean());z[f'stress{n}']=None if len(r)==0 else float(r.fillna(-1).mean())
  out[k]=z
 return out,d
def serial(obj):
 return obj.item() if hasattr(obj,'item') else str(obj)
def run(kind):
 m=make_market(kind);start=m['start'];end=m['dates'][-1];cuts={'CRYPTO':'2024-01-01','US':'2024-03-01','TW':'2019-01-01'};cut=pd.Timestamp(cuts[kind]);split=[('full',start,end),('early',start,cut-pd.Timedelta(days=1)),('later',cut,end)]
 out={'kind':kind,'coverage':m['coverage'],'unique_eligible':len(set(x['id'] for x in m['membership'] if x['eligible'])),'unique_with_data':sum(np.any(np.isfinite(m['M']['close']),axis=0)),'periods':{},'profiles':list(PROFILES)}
 pd.DataFrame(m['membership']).to_csv(R/f'membership_{kind}.csv',index=False)
 for label,a,b in split:
  row={'benchmarks':benchmark(m,a,b),'strategies':{}}
  for pro in PROFILES:
   z,t,nav,dates=simulate(m,pro,a,b);row['strategies'][pro]=z
   if label=='full':
    pd.DataFrame(t).to_csv(R/f'trades_{kind}_{pro}.csv',index=False)
    if pro in ['base','weak','volume','volume_bull']:
     pd.DataFrame({'date':dates,'nav':nav}).to_csv(R/f'nav_{kind}_{pro}.csv',index=False)
  ev,df=event(m,a,b);row['events']=ev
  if label=='full':df.to_csv(R/f'events_{kind}.csv',index=False)
  out['periods'][label]=row
 # sensitivity: expensive fills; drop highest aggregate positive-return asset using ex-post trade diagnostic.
 for pro in ['base','weak','volume','volume_bull','weak_volume']:
  z,t,_,_=simulate(m,pro,start,end,fee=.005 if kind!='TW' else .006)
  out.setdefault('stress',{})[pro]={'high_cost':z}
  z,t,_,_=simulate(m,pro,start,end)
  if t:
   sums=pd.DataFrame(t).groupby('id').r.sum();best=sums.idxmax();z2,_,_,_=simulate(m,pro,start,end,exclude=[best])
   out['stress'][pro]['omit_top_asset']={'id':best,'name':m['names'][best],'metrics':z2}
  z,_,_,_=simulate(m,pro,start,end,missing_zero=False);out['stress'][pro]['stale_mark']=z
 (R/f'result_{kind}.json').write_text(json.dumps(out,default=serial,indent=2,allow_nan=False))
 print('DONE',kind,flush=True)
if __name__=='__main__':
 ap=argparse.ArgumentParser();ap.add_argument('markets',nargs='*',default=['CRYPTO','US','TW']);a=ap.parse_args()
 for k in a.markets:run(k)
