"""Research-only signal scan. No brokerage API, orders, API keys or capital."""
import argparse,json
from validate import us_panel,crypto_panel,PROFILES,R
import numpy as np,pandas as pd
def scan(m,asof,profile):
 dates=m['dates'];t=pd.Timestamp(asof)
 if t not in dates:raise ValueError('as-of must be an observed session')
 i=dates.get_loc(t);s=m['sig'][i].copy()
 for c in PROFILES[profile]:s &= m['cond'][c][i]
 M=m['M'];ix=sorted(np.flatnonzero(s),key=lambda k:(-M['mom20'][i,k],m['keys'][k]))
 return [dict(rank=j+1,id=m['keys'][k],mom20=float(M['mom20'][i,k]),mom180=float(M['mom180'][i,k]),relative_volume=float(M['vratio'][i,k]),lagged_median_value=float(M['liq'][i,k])) for j,k in enumerate(ix)]
if __name__=='__main__':
 ap=argparse.ArgumentParser();ap.add_argument('--market',choices=['US','VENUE'],required=True);ap.add_argument('--asof',required=True);a=ap.parse_args()
 m,b,g=us_panel() if a.market=='US' else crypto_panel(venue=True,quarter=False,historical=True)
 profile='volume' if a.market=='US' else 'weak_volume'
 print(json.dumps(dict(status='RESEARCH_SIGNAL_ONLY',market=a.market,asof=a.asof,profile=profile,candidates=scan(m,a.asof,profile)),indent=2))
