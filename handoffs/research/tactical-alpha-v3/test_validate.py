import unittest, numpy as np,pandas as pd
from validate import verify_panel,sim,metric
class ExecutionTests(unittest.TestCase):
 def test_no_signal_before_warmup_and_no_lookahead(self):
  dates=pd.date_range('2025-01-01',periods=220)
  x=np.linspace(10.,20.,220);v=np.ones(220)*1000000;v[199]=v[199]*2
  d=pd.DataFrame(dict(open=x,close=x,high=x*1.01,low=x*.99,volume=v,raw_dollarvol=v*x),index=dates)
  m=verify_panel({'a':d},dates,[(dates[150],['a'])],['a'],'US')
  self.assertFalse(m['sig'][:150].any())
  self.assertTrue(m['sig'][199,0])
  self.assertTrue(m['cond']['volume'][199,0])
  old=m['sig'][:200].copy()
  d.loc[dates[200]:,'close']*=100
  m2=verify_panel({'a':d},dates,[(dates[150],['a'])],['a'],'US')
  np.testing.assert_array_equal(old,m2['sig'][:200])
 def test_open_execution_no_future_day_close_required(self):
  dates=pd.date_range('2025-01-01',periods=4)
  arr=lambda x:np.array(x,dtype=float)[:,None]
  m=dict(kind='US',dates=dates,keys=['a'],M=dict(close=arr([10,10,np.nan,12]),open=arr([10,10,10,12]),mom20=arr([.1]*4),low10=arr([0]*4),ma100=arr([1]*4),liq=arr([1e7]*4),lo10=arr([1]*4)),sig=np.array([False,True,False,False])[:,None],mem=np.ones((4,1),bool),limit=1e6,cond={'weak':np.zeros((4,1),bool),'volume':np.ones((4,1),bool)})
  a,_,_,_=sim(m,'volume',dates[2],dates[3],mode='open')
  self.assertEqual(a['open_positions'],1)
  self.assertGreater(a['total'],0)
  b,_,_,_=sim(m,'volume',dates[2],dates[3],mode='close')
  self.assertEqual(b['open_positions'],0)
  self.assertEqual(b['skip_missing'],1)
 def test_capacity(self):
  dates=pd.date_range('2025-01-01',periods=3)
  a=lambda x:np.array(x,dtype=float)[:,None]
  m=dict(kind='US',dates=dates,keys=['a'],M=dict(close=a([10,10,10]),open=a([10,10,10]),mom20=a([.1]*3),lo10=a([1]*3),ma100=a([1]*3),liq=a([1e6]*3)),sig=np.array([True,False,False])[:,None],mem=np.ones((3,1),bool),limit=1e6,cond={'volume':np.ones((3,1),bool),'weak':np.zeros((3,1),bool)})
  r,_,_,_=sim(m,'volume',dates[1],dates[2],mode='open',cap=True)
  self.assertLess(r['exposure'],.101)
  self.assertEqual(r['capacity_limits'],1)
 def test_dca(self):
  t=pd.to_datetime(['2025-01-01','2025-02-01','2025-03-01'])
  x=metric([1,2,3],t);self.assertAlmostEqual(x['dca'],(3+1.5+1)/3-1)
if __name__=='__main__':unittest.main()
