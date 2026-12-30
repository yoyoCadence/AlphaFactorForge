"""Research-only diagnostics, monthly block resampling and direct RSV9 event audit."""
import pathlib, numpy as np, pandas as pd, json
from backtest import make_market
R=pathlib.Path(__file__).resolve().parent
rng=np.random.default_rng(20261221)
def block_spread(m):
 d=pd.read_csv(R/f'events_{m}.csv'); d['excess']=d.r10-d.b10
 d=d.dropna(subset=['excess']);d['month']=d.date.str[:7]
 g=d.groupby(['month','volume']).excess.agg(['sum','count']).unstack(fill_value=0).reindex(columns=pd.MultiIndex.from_product([['sum','count'],[False,True]]),fill_value=0)
 a=g.to_numpy();bs=a[rng.integers(0,len(a),size=(5000,len(a)))].sum(axis=1)
 ok=(bs[:,2]>0)&(bs[:,3]>0);delta=bs[ok,1]/bs[ok,3]-bs[ok,0]/bs[ok,2]
 return {'months':len(a),'n_bootstrap':int(ok.sum()),'observed_spread':float(d[d.volume].excess.mean()-d[~d.volume].excess.mean()),'ci95_percentile':[float(x) for x in np.quantile(delta,[.025,.975])]}
def rsv_audit(kind):
 # Load full point-in-time panels, then recompute RSV against *intraday* 9-session highs/lows.
 from backtest import loadcsv,tw_csv
 m=make_market(kind); dates=m['dates']; p=m['M']['close']; l=dates.searchsorted(m['start']); h=len(dates)
 rows=[]
 for k,ident in enumerate(m['keys']):
  f=R/('crypto' if kind=='CRYPTO' else 'us' if kind=='US' else 'tw')/(ident+'.csv')
  if not f.exists() or not np.isfinite(p[:,k]).any():continue
  d=(tw_csv(f) if kind=='TW' else loadcsv(f)).reindex(dates)
  hi=d.high.where(np.isfinite(p[:,k])).rolling(9,min_periods=9).max(); lo=d.low.where(np.isfinite(p[:,k])).rolling(9,min_periods=9).min()
  rsv=((d.close-lo)/(hi-lo)*100).to_numpy()
  bench=m['main'].reindex(dates).to_numpy();fee=.00585 if kind=='TW' else .004 if kind=='CRYPTO' else .002
  # Separately de-cluster each profile to avoid selecting events in the other profile.
  for label,threshold in [('RSV9_zero',1e-8),('RSV9_le5',5.)]:
   last=-99
   for j in np.flatnonzero((rsv[:h-21]>=0)&(rsv[:h-21]<=threshold)&m['mem'][:h-21,k]&(m['M']['liq'][:h-21,k]==1)):
    i=j+1
    if i<l or i-last<20 or not np.isfinite(p[i,k]):continue
    last=i
    row={'profile':label,'date':str(dates[i].date()),'id':ident}
    for n in [10,20]:
     row[f'r{n}']=p[i+n,k]/p[i,k]*(1-fee)-1 if np.isfinite(p[i+n,k]) else np.nan
     row[f'b{n}']=bench[i+n]/bench[i]-1 if np.isfinite(bench[i+n]) and np.isfinite(bench[i]) else np.nan
    rows.append(row)
 d=pd.DataFrame(rows);out={}
 for label,a in d.groupby('profile'):
  out[label]={}
  for n in [10,20]:
   r=a[f'r{n}'];x=r-a[f'b{n}'];out[label][str(n)]={'n':int(r.notna().sum()),'missing':int(r.isna().sum()),'win':float((r.dropna()>0).mean()),'mean':float(r.mean()),'excess':float(x.mean()),'stress_mean':float(r.fillna(-1).mean())}
 return out
if __name__=='__main__':
 result={}
 for m in ['TW','US','CRYPTO']:
  result[m]={'volume_minus_no_volume_10d_excess_month_block':block_spread(m),'rsv_event':rsv_audit(m)}
  print(m,result[m],flush=True)
 (R/'diagnostics.json').write_text(json.dumps(result,indent=2,allow_nan=False))
