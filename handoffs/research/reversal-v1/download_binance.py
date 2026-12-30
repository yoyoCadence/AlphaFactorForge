"""Every USDT spot pair that Binance ever archived, delisted ones included: monthly 1d klines into one parquet, with the
SHA-256 of each downloaded file next to it.   python3 -I download_binance.py OUT_DIR/binance_1d.parquet"""
import sys,re,json,io,os,zipfile,hashlib,urllib.request,urllib.parse,concurrent.futures as cf
import urllib3,certifi,pandas as pd
B="https://s3-ap-northeast-1.amazonaws.com/data.binance.vision?"
def get(p):
    for k in range(5):
        try: return urllib.request.urlopen(B+urllib.parse.urlencode(p),timeout=30).read().decode()
        except Exception as e:
            if k==4: raise
def prefixes(p):
    out=[];m=""
    while 1:
        x=get({"delimiter":"/","prefix":p,"marker":m}); out+=re.findall(r"<CommonPrefixes><Prefix>([^<]+)</Prefix>",x)
        if "<IsTruncated>true" not in x: return out
        m=re.search(r"<NextMarker>([^<]+)",x).group(1)
def keys(p):
    out=[];m=""
    while 1:
        x=get({"prefix":p,"marker":m}); k=re.findall(r"<Key>([^<]+)</Key>",x); out+=k
        if "<IsTruncated>true" not in x: return out
        m=k[-1]
s=[x.split("/")[-2] for x in prefixes("data/spot/monthly/klines/")]
s=[x for x in s if x.endswith("USDT")]
def f(y): return y,[k for k in keys(f"data/spot/monthly/klines/{y}/1d/") if k.endswith(".zip")]
with cf.ThreadPoolExecutor(24) as e: r=dict(e.map(f,s))
print(len(s),sum(map(len,r.values())))
out=sys.argv[1]
ca=os.environ.get("SSL_CERT_FILE") or os.environ.get("REQUESTS_CA_BUNDLE") or certifi.where()
px=os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
P=urllib3.ProxyManager(px,maxsize=40,ca_certs=ca,retries=urllib3.Retry(5,backoff_factor=.5,status_forcelist=[500,502,503,429])) if px else urllib3.PoolManager(maxsize=40,ca_certs=ca)
C=["t","open","high","low","close","volume","ct","quote","trades","tb","tq","x"]
def fetch(k):
    d=P.request("GET","https://data.binance.vision/"+k,timeout=40); assert d.status==200,(k,d.status)
    z=zipfile.ZipFile(io.BytesIO(d.data)); raw=z.read(z.namelist()[0])
    a=pd.read_csv(io.BytesIO(raw),header=None,names=C,dtype=str); a=a[a.t.str.isdigit()].astype(float)
    a["symbol"]=k.split("/")[4]; return k,hashlib.sha256(d.data).hexdigest(),a[["symbol","t","open","high","low","close","volume","quote","trades"]]
K=[k for v in r.values() for k in v]; fr=[];h={}
with cf.ThreadPoolExecutor(36) as e:
    for i,(k,s,a) in enumerate(e.map(fetch,K)):
        fr.append(a);h[k]=s
        if i%3000==0: print(i,flush=True)
d=pd.concat(fr,ignore_index=True)
d["t"]=d.t.where(d.t<1e14,d.t/1000); d["date"]=pd.to_datetime(d.t,unit="ms"); d=d.drop(columns="t").sort_values(["symbol","date"])
d.to_parquet(out,index=False); json.dump(h,open(out+".sha.json","w")); print(len(d),d.symbol.nunique(),d.date.min(),d.date.max())
