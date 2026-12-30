import urllib.request, concurrent.futures, json, pathlib, xml.etree.ElementTree as E, hashlib, datetime as dt, csv, re, difflib, time
R=pathlib.Path(__file__).resolve().parent;P=R/'us';P.mkdir(exist_ok=True)
ACC={2019:'000175272420038661',2020:'000175272421040718',2021:'000175272422046410',2022:'000175272423039260',2023:'000175272424043096',2024:'000175272425043851'}
def get(url,t=25):
 return urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0 (historical market research)'}),timeout=t).read()
def clean(n):
 return re.sub(r'\b(incorporated|corporation|corp|inc|company|co|limited|ltd|plc|holdings|holding|the|class|common|a|b)\b','',re.sub(r'[^a-z0-9 ]',' ',n.lower())).replace(' ','')
members={}
for y,acc in ACC.items():
 f=R/f'probe_sec{str(y)[2:]}'
 if not f.exists():f.write_bytes(get(f'https://www.sec.gov/Archives/edgar/data/1100663/{acc}/primary_doc.xml'))
 rt=E.parse(f).getroot()
 for a in rt.iter():a.tag=a.tag.split('}')[-1]
 assert rt.findtext('.//seriesName')=='iShares Russell 2000 ETF'
 # EC domestic equities USD long, valid identifiers
 rows={}
 for x in rt.findall('.//invstOrSec'):
  k=x.findtext('cusip');n=x.findtext('name')
  if x.findtext('assetCat')!='EC' or x.findtext('invCountry')!='US' or x.findtext('curCd')!='USD' or not k or len(k)!=9 or not n:continue
  if float(x.findtext('balance') or 0)<=0: continue
  rows[k]={'cusip':k,'name':n,'reported_close':float(x.findtext('valUSD'))/float(x.findtext('balance'))}
 sample=sorted(rows.values(),key=lambda r:hashlib.sha256(('IWM-PIT-v2:'+r['cusip']).encode()).hexdigest())[:100]
 print('cohort',y,len(rows),len(sample),flush=True)
 members[y]={'source':f'https://www.sec.gov/Archives/edgar/data/1100663/{acc}/primary_doc.xml','raw_sha256':hashlib.sha256(f.read_bytes()).hexdigest(),'eligible_count':len(rows),'sample':sample,'effective':f'{y+1}-03-01'}
(R/'snap'/'us_cohorts.json').write_text(json.dumps(members))
ranges={}
for y,c in members.items():
 for x in c['sample']:
  k=x['cusip']
  if k not in ranges:ranges[k]=x.copy()
def one(x):
 k,r=x;meta=P/f'{k}.meta.json';fn=P/f'{k}.csv'
 if meta.exists():return (k,'cached')
 try:
  search='https://query1.finance.yahoo.com/v1/finance/search?q='+k+'&quotesCount=5&newsCount=0'
  q=json.loads(get(search))['quotes'];qs=[a for a in q if a.get('quoteType')=='EQUITY' and a.get('exchange') in ['NYQ','NMS','NGM','NCM','ASE','PCX','BTS','PNK','OQX','OQB']]
  if not qs:raise ValueError('no US equity for CUSIP')
  def sim(a):return max(difflib.SequenceMatcher(None,clean(r['name']),clean(a.get(i,''))).ratio() for i in ['longname','shortname'])
  qs.sort(key=sim,reverse=True);a=qs[0];score=sim(a)
  if score<.6:raise ValueError(f'identity mismatch {r["name"]} vs {a.get("longname")} {score:.2f}')
  symbol=a['symbol'];url=f'https://query2.finance.yahoo.com/v8/finance/chart/{symbol}?period1=1546300800&period2=1767225600&interval=1d&events=history'
  raw=get(url);data=json.loads(raw)['chart']['result'][0]
  if data['meta']['currency']!='USD':raise ValueError('currency mismatch')
  ts=data['timestamp'];quote=data['indicators']['quote'][0];adj=data['indicators']['adjclose'][0]['adjclose']
  with open(fn,'w') as f:
   w=csv.writer(f);w.writerow(['date','open','high','low','close','volume','raw_close','raw_dollarvol'])
   for i,t in enumerate(ts):
    if not adj[i] or not quote['close'][i] or not quote['volume'][i]: continue
    factor=adj[i]/quote['close'][i];row=[quote[j][i] for j in ['open','high','low']]
    if any(v is None for v in row):continue
    w.writerow([dt.datetime.fromtimestamp(t,dt.timezone.utc).date(),*[v*factor for v in row],adj[i],quote['volume'][i],quote['close'][i],quote['close'][i]*quote['volume'][i]])
  meta.write_text(json.dumps({'cusip':k,'reported_name':r['name'],'ticker':symbol,'name':a.get('longname',a.get('shortname')),'similarity':score,'search_url':search,'price_url':url,'raw_sha256':hashlib.sha256(raw).hexdigest(),'sector':a.get('sector'),'status':'ok','n':len(ts)}))
  return k,symbol,len(ts)
 except Exception as e:
  meta.write_text(json.dumps({'cusip':k,'reported_name':r['name'],'status':'missing','reason':str(e)}));return(k,'missing',str(e))
print('unique selected',len(ranges),flush=True)
with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
 for i,x in enumerate(ex.map(one,sorted(ranges.items()))): print(i+1,len(ranges),x,flush=True)
