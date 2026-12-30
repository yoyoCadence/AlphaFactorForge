import pathlib,urllib.request,re,html,concurrent.futures,json,datetime as dt
R=pathlib.Path(__file__).resolve().parent;ids=[31,45,56,68,72,77,91,96,101,110,120,126,132,141,149,169,171]
def get(i):
 url=f'https://taiwanindex.com.tw/news/{i}'
 try:
  s=urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0'}),timeout=15).read().decode()
  text0=html.unescape(re.sub(r'<[^>]+>',' ',s))
  m=re.search(r'二、\s*臺灣中型\s*100\s*指數\s*(.*?)三、\s*臺灣',text0,re.S)
  if not m: raise ValueError('no section')
  text=m.group(1)
  codes=list(dict.fromkeys(re.findall(r'\(\s*(\d{4})\s*\)',text.replace('（','(').replace('）',')'))))
  print(i,codes,text[:260],flush=True);return i,codes
 except Exception as e: print(i,e,flush=True);return i,[]
with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:result=dict(ex.map(get,ids))
(R/'snap'/'tw_official.json').write_text(json.dumps(result))
