"""Download external inputs; vendor files stay local. Python 3.11+."""
import pathlib, urllib.request, zipfile, hashlib
R=pathlib.Path(__file__).resolve().parent
(R/'snap').mkdir(exist_ok=True);(R/'tw').mkdir(exist_ok=True)
def get(url,out):
 if not out.exists():
  with urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0'}),timeout=180) as response: out.write_bytes(response.read())
 print(out.name,hashlib.sha256(out.read_bytes()).hexdigest())
get('https://codeload.github.com/taiwanan/TW_Stock_Exchange_Crawler/zip/e1ba4ef5068c54b43f432be01ea449308a21d68e',R/'tw.zip')
with zipfile.ZipFile(R/'tw.zip') as z:
 for n in z.namelist():
  if '/tse_trading_raw_data/' in n and n.endswith('.csv'):
   (R/'tw'/pathlib.Path(n).name).write_bytes(z.read(n))
get('https://raw.githubusercontent.com/manisahni/marketdata/main/daily_adjclose.csv',R/'bench.csv')
