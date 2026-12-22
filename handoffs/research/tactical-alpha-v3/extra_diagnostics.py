"""Post-holdout diagnostics (not model selection); objective swing study TRAIN ONLY."""
from validate import *
def packmetrics(r):return {k:(float(v) if isinstance(v,np.floating) else v) for k,v in r.items()}
def stress_one(m,bench,start,end,pro):
 r,n,e,t=sim(m,pro,start,end,mode='open',cap=True)
 t=pd.DataFrame(t)
 out={'primary_open_capacity':packmetrics(r)}
 if len(t):
  ids=t.groupby('id').r.sum().sort_values(ascending=False).index.tolist()
  for n in [1,3,5]:
   z,_,_,_=sim(m,pro,start,end,mode='open',cap=True,exclude=ids[:n])
   out[f'omit_top_{n}']={'ids':ids[:n],'metrics':packmetrics(z)}
 # volume family diagnostic post-holdout only. Not promoted to frozen primary.
 for pro2 in ['base','volume','weak_volume']:
  for k,kwargs in [('open_capacity',dict(mode='open',cap=True)),('high_cost_capacity',dict(mode='open',cap=True,stress=True))]:
   z,_,_,_=sim(m,pro2,start,end,**kwargs);out[f'{pro2}_{k}']=packmetrics(z)
 # Monthly return breakdown from actual NAV, start 1; full only, no tuning.
 r,nav,_,_=sim(m,pro,start,end,mode='open',cap=True)
 x=nav.groupby(nav.index.to_period('M')).last();xprev=x.shift(1).fillna(1);out['monthly_nav_returns']={str(k):float(v) for k,v in (x/xprev-1).items()}
 return out
def event(m,start,end,benchmark):
 dates=m['dates'];M=m['M'];p=M['close'];o=M['open'];l=dates.searchsorted(start);h=dates.searchsorted(end,side='right');b=benchmark.reindex(dates).ffill().to_numpy()
 rows=[]
 for k in range(len(m['keys'])):
  last=-999
  for j in np.flatnonzero(m['sig'][:,k]):
   i=j+1
   if i<l or i+10>=h or i-last<20 or not np.isfinite(o[i,k]):continue
   last=i;fee=.006 if m['kind']=='CRYPTO' else .004;r=p[i+10,k]/o[i,k]*(1-fee)-1 if np.isfinite(p[i+10,k]) else np.nan
   br=b[i+10]/b[i]-1 if np.isfinite(b[i]) and np.isfinite(b[i+10]) else np.nan
   rows.append(dict(date=str(dates[i].date()),id=m['keys'][k],r=r,excess=r-br,weak=bool(m['cond']['weak'][j,k]),volume=bool(m['cond']['volume'][j,k])))
 d=pd.DataFrame(rows);out={}
 for label,mask in [('base',np.ones(len(d),bool)),('volume',d.volume),('no_volume',~d.volume),('weak',d.weak),('nonweak',~d.weak),('weak_volume',d.weak&d.volume)]:
  a=d[mask];complete=a.r.dropna();out[label]=dict(events=int(len(a)),complete=int(len(complete)),mean=float(complete.mean()) if len(complete) else None,excess=float(a.excess.mean()) if a.excess.notna().any() else None,win=float((complete>0).mean()) if len(complete) else None)
 return out
def swings(m,start,end):
 # TREND-PULLBACK control vs confirmed fib retrace, no use of 2026 in this study.
 # Confirm extrema at +5 days using centered 11-day extrema; only act after confirmation.
 d=m['dates'];M=m['M'];N,K=M['close'].shape
 rows=[];l=d.searchsorted(start);h=d.searchsorted(end,side='right')
 for k in range(K):
  p=M['close'][:,k];o=M['open'][:,k];hi=M['high'][:,k];lo=M['low'][:,k]
  prior_low=None;swing=None;last=-999
  for i in range(10,h-11):
   j=i-5
   a=hi[i-10:i+1];b=lo[i-10:i+1]
   # Require 11 complete bars; no using future relative to current day.
   if np.isfinite(b).all() and lo[j]==np.min(b):
    prior_low=(j,lo[j])
    if swing is not None and j>swing[0]:swing=None
   if np.isfinite(a).all() and hi[j]==np.max(a) and prior_low is not None and prior_low[0]<j and hi[j]>prior_low[1]:
    swing=(j,hi[j],prior_low[1])
   if i<l or i-last<20 or not (m['mem'][i,k] and M['liq'][i,k]>=m['limit'] and p[i]>M['ma100'][i,k] and p[i]>p[i-1] and M['vratio'][i,k]>=1.5):continue
   if swing is None or not np.isfinite(o[i+1]) or not np.isfinite(p[i+11]):continue
   _,top,bottom=swing
   if not bottom<p[i-1]<top or not bottom<p[i]<top:continue
   retr=(top-p[i-1])/(top-bottom)
   r=p[i+11]/o[i+1]*.994-1
   rows.append(dict(i=i,asset=m['keys'][k],fib=.382<=retr<=.618,r=r))
   last=i
 a=pd.DataFrame(rows);res={}
 for label,mask in [('all_confirmed_pullbacks',np.ones(len(a),bool)),('fib_382_618',a.fib),('other_pullback',~a.fib)]:
  x=a[mask];res[label]={'n':len(x),'mean10':float(x.r.mean()),'win':float((x.r>0).mean())}
 return res
if __name__=='__main__':
 us,b,g=us_panel();venue,vb,vg=crypto_panel(venue=True,historical=True)
 cmc,cb,cg=crypto_panel()
 vp=crypto_panel(venue=True,historical=True,quarter=True)
 result={'US_2026':stress_one(us,b,USSTART,END,'volume'),'VENUE_2026_annual':stress_one(venue,vb,START,END,'weak_volume'),'VENUE_2026_quarter':stress_one(vp[0],vp[1],START,END,'weak_volume'),'VENUE_2022_25':stress_one(venue,vb,'2022-01-03','2025-12-31','weak_volume')}
 # Same PIT IDs isolate coverage effect; data aggregation, volume and fill still differ.
 verified={z['id'] for z in vg if z['period']=='2026-01-01' and z['verified']}
 restricted=set(cmc['keys'])-verified
 z,_,_,_=sim(cmc,'weak_volume',START,END,mode='open',cap=True,exclude=restricted)
 result['CMC_2026_same_venue_ids']={'n':len(verified),'metrics':packmetrics(z)}
 result['event_10d']={'US_2026':event(us,USSTART,END,b['IWM']),'VENUE_2022_25':event(venue,'2022-01-03','2025-12-31',vb['BTC']),'VENUE_2026':event(venue,START,END,vb['BTC'])}
 result['training_only_fib_confirmed_pivots']=swings(venue,'2022-01-03','2025-12-31')
 (O/'extra_diagnostics.json').write_text(json.dumps(result,indent=2,allow_nan=False))
 print('done',flush=True)
