import urllib.request, urllib.parse, hashlib, pathlib, json, time, datetime as dt
R=pathlib.Path(__file__).resolve().parent
UA={'User-Agent':'Mozilla/5.0 (historical market research)'}
def raw(url,timeout=22,attempts=2):
 for i in range(attempts):
  try:
   with urllib.request.urlopen(urllib.request.Request(url,headers=UA),timeout=timeout) as f:return f.read()
  except Exception as e:
   if i==attempts-1:raise
   time.sleep(.4)
def digest(x):return hashlib.sha256(x).hexdigest()
def epoch(x):return int(dt.datetime.fromisoformat(x).replace(tzinfo=dt.timezone.utc).timestamp())
def stamp(x):return dt.datetime.fromtimestamp(x,dt.timezone.utc).date().isoformat()
