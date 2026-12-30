"""Post-hoc diagnostic: current vendor classification, not PIT sector factor."""
import json,pandas as pd
from validate import us_panel,sim,USSTART,END,R,O,P
m,b,g=us_panel()
ids=[k for k in m['keys'] if json.load(open(P/'us'/f'{k}.meta.json')).get('sector')=='Healthcare']
r,_,_,_=sim(m,'volume',USSTART,END,mode='open',cap=True,exclude=ids)
d=pd.read_csv(O/'trades_US_2026.csv',dtype={'id':str});d['sector']=[json.load(open(P/'us'/f'{k}.meta.json')).get('sector') for k in d.id]
out=dict(sector_labels='current Yahoo resolution metadata, not point-in-time classification; post-hoc sensitivity',healthcare_roster_count=len(ids),exclude_healthcare=r,sector_closed_trade_return_sums=d.groupby('sector',dropna=False).r.agg(['count','sum','mean']).reset_index().to_dict('records'))
(O/'us_sector_diagnostic.json').write_text(json.dumps(out,indent=2,default=float,allow_nan=False))
