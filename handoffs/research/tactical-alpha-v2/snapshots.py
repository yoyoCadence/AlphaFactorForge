import urllib.request, concurrent.futures, json, re, pathlib, time, datetime
ROOT=pathlib.Path(__file__).resolve().parent; (ROOT/'snap').mkdir(exist_ok=True)
DATES=['20171231','20181230','20191229','20201227','20220102','20230101','20231231','20241229']
def download(u,t=20):
 return urllib.request.urlopen(urllib.request.Request(u,headers={'User-Agent':'Mozilla/5.0'}),timeout=t).read()
def cmc(date):
 path=ROOT/'snap'/f'cmc_{date}.json'
 try:
  s=download(f'https://coinmarketcap.com/historical/{date}/').decode()
  initial=json.loads(re.search(r'<script id="__NEXT_DATA__"[^>]*>(.*?)</script>',s,re.S).group(1))['props']['initialState']; 
  try: state=json.loads(initial)
  except: state=json.loads(initial.replace('\\"','"'))
  rows=state['cryptocurrency']['listingHistorical']['data'];rows=sorted(rows,key=lambda r:r['cmcRank'])[:100]
  assert len(rows)==100 and rows[0]['cmcRank']==1 and rows[-1]['cmcRank']==100
  # compact row with IDs/name/tags, price from quote
  print(date,len(rows),[(r['cmcRank'],r['id'],r['symbol']) for r in rows[:5]],flush=True)
  path.write_text(json.dumps(rows,ensure_ascii=False))
 except Exception as e: print(date,repr(e),flush=True)
with concurrent.futures.ThreadPoolExecutor(max_workers=4) as e:list(e.map(cmc,DATES))
