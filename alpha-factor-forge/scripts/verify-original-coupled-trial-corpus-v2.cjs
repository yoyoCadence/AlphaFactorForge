// Independent read-only Node built-ins oracle for the coupled corpus v2. Never import/execute product code.
// Run from any cwd. Recomputes every coupled row from pinned fixtures, then proves that
// coherent invalid artifacts are caught (exit 0 only when all controls are refused).
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const root=path.resolve(__dirname,'../..'),dir=path.resolve(__dirname,'../fixtures/research');
const read=n=>JSON.parse(fs.readFileSync(path.join(dir,n),'utf8').replace(/^﻿/,''));
const baseline='f6ce91394598c3bd17a76910cc7c0c92ec6710b7';
const sha=s=>crypto.createHash('sha256').update(s).digest('hex');
const order=(a,b)=>Buffer.compare(Buffer.from(a),Buffer.from(b));
const sorted=x=>Array.isArray(x)?x.map(sorted):x&&typeof x==='object'?Object.fromEntries(Object.keys(x).sort(order).map(k=>[k,sorted(x[k])])):x;
const json=x=>JSON.stringify(sorted(x)),clone=structuredClone;
const keys=(value,expected)=>assert.deepEqual(Object.keys(value).sort(),[...expected].sort());
const named=(list,id)=>{const found=list.filter(x=>x.id===id);assert.equal(found.length,1,id);return found[0];};
const EX={workspaceId:'0123456789abcdef0123456789abcdef',localRegistryId:'example-local-registry-id',sourceRegistryId:'example-source-registry-id',otherRegistryId:'example-other-registry-id',runId:1};
const CHECKS=['global_validation_broken','conflict_recorded','admission_batch_missing','unsupported_target_origin','unsupported_target_kind','target_identity_mismatch','market_link_mismatch','extra_batch_event','missing_member','attempt_event_link_mismatch'];
const HASHES=['hypothesisHash','strategyHash','datasetHash','snapshotId','splitHash','seedsHash','engineFingerprintHash','benchmarkId','benchmarkParamsHash','reproductionOf'];
const SOURCES=['discovery_runner/mod.rs','discovery_runner/execution.rs','research/trial_ledger.rs','research/trial_ledger_workspace.rs','research/trial_ledger_transfer.rs','research/history.rs','research/campaign_admission.rs','db/discovery.rs','db/runtime_ledger.rs','research/confirmation_inputs/source_rows.rs','research/confirmation_inputs/source_rows/graph/rows.rs','research/trial_ledger_capture.rs','identity.rs','market/snapshot.rs','discovery_core/market_foundation.rs','discovery_core/walk_forward.rs','discovery_core/campaign.rs'].map(p=>'alpha-factor-forge/src-tauri/src/'+p);
const PACKAGES=['original-coupled-trial-corpus-v1.json','original-market-source-projections-v1.json','original-market-registry-projections-v1.json','original-trial-projections-v1.json','original-trial-registry-capture-v1.json','original-market-consumer-v2.json','original-warmup-consumer-v1.json','source-row-graph-v1.json','original-lineage-preparation-v1.json'];
const realBits=n=>{const b=Buffer.alloc(8);b.writeDoubleBE(n);return b.toString('hex');};
const POLICY={foldCount:2,foldValidationBars:4,minimumTrainBars:34},HOLDING=0,FROZEN_HOLDING=7,CRYPTO_BARS=300,CRYPTO_LISTED_FROM=1704067200000,ETF_AS_OF=1735689600000;
const RATIONALE='Synthetic coupled-corpus walk-forward consistency only; not numerical execution, sample sufficiency or source admission.';
const CANDLE={open:100,high:101,low:99,close:100.5,volume:10},MS={'1h':3600000,'1d':86400000};
const u32=n=>{const b=Buffer.alloc(4);b.writeUInt32BE(n);return b;},i64=n=>{const b=Buffer.alloc(8);b.writeBigInt64BE(BigInt(n));return b;};
const f64=n=>{const b=Buffer.alloc(8);b.writeDoubleBE(n===0?0:n);return b;},text=s=>{const e=Buffer.from(s,'utf8');return Buffer.concat([u32(e.length),e]);};
// Original canonical binary value framing (identity.rs write_canonical_value).
function bin(x){
 if(x===null)return Buffer.from([0]);if(x===false)return Buffer.from([1]);if(x===true)return Buffer.from([2]);
 if(typeof x==='number')return Buffer.concat([Buffer.from([3]),f64(x)]);if(typeof x==='string')return Buffer.concat([Buffer.from([4]),text(x)]);
 if(Array.isArray(x))return Buffer.concat([Buffer.from([5]),u32(x.length),...x.map(bin)]);
 const k=Object.keys(x).sort(order);return Buffer.concat([Buffer.from([6]),u32(k.length),...k.flatMap(n=>[text(n),bin(x[n])])]);
}
const campaignId=d=>sha(Buffer.concat([Buffer.from('research-campaign-declaration-v1\0'),bin(d)]));
function datasetHash(m,ts){
 const parts=[text('ohlcv(timestamp:i64-ms,open:f64,high:f64,low:f64,close:f64,volume:f64)-v1'),text(m.exchange),text(m.symbol),text(m.interval),i64(m.startTime),i64(m.endTime),u32(ts.length)];
 for(const t of ts)parts.push(i64(t),...['open','high','low','close','volume'].map(k=>f64(CANDLE[k])));
 return 'dataset-content-v2:'+sha(Buffer.concat([Buffer.from('dataset-content-v2\0'),...parts]));
}
function seedOf(root,dataset,strategy){const f=Buffer.concat([Buffer.from('seed-v1\0'),u32(root),text(dataset),text(strategy),text('random-entry')]);assert.equal(f.length,195);
 return {randomEntry:crypto.createHash('sha256').update(f).digest().readUInt32BE(0)};}
const day=s=>Date.parse(s+'T00:00:00Z');
function extension(src,reg){
 const ins=named(reg.instruments,'instrument-1'),input=JSON.parse(ins.inputJson);assert.equal(input.listedFrom,null);
 input.listedFrom=CRYPTO_LISTED_FROM;const content={...input,version:'market-instrument-v1'};assert.deepEqual({...JSON.parse(ins.expected.contentJson),listedFrom:CRYPTO_LISTED_FROM},content);
 const instrument={id:'crypto-listed',baseInstrument:'instrument-1',expectedRow:4,created:true,inputJson:json(input),contentJson:json(content),contentHash:sha(json(content))};
 const cal=JSON.parse(named(reg.calendars,'calendar-1').inputJson),spy=JSON.parse(named(reg.instruments,'instrument-2').inputJson);
 const cOld=named(src.datasets,'crypto').metadata,eOld=named(src.datasets,'etf').metadata;
 const cts=Array.from({length:CRYPTO_BARS},(_,i)=>cOld.endTime-(CRYPTO_BARS-1-i)*MS['1h']),ets=[];
 for(let t=day('2024-01-03');t<=day('2024-12-31');t+=MS['1d']){const d=new Date(t),wd=d.getUTCDay()||7;
  if(cal.tradingWeekdays.includes(wd)&&!cal.holidays.includes(d.toISOString().slice(0,10))&&!spy.suspensions.some(s=>s.fromMs<=t&&t<s.toMsExclusive)){assert(spy.listedFrom<=t&&t<spy.delistedAt);ets.push(t);}}
 const datasets=[],snapshots=[];
 for(const [id,row,old,ts,srow,base,asOf] of [['crypto-long',3,cOld,cts,8,'historical-new-instrument-revision',null],['etf-long',4,eOld,ets,9,'etf-versions-declared',ETF_AS_OF]]){
  const meta={exchange:old.exchange,symbol:old.symbol,interval:old.interval,source:old.source,startTime:ts[0],endTime:ts.at(-1),candleCount:ts.length};meta.datasetHash=datasetHash(meta,ts);
  datasets.push({id,rowId:row,metadata:meta,candleTemplate:CANDLE,timestamps:ts});
  const b=named(src.snapshots,base),req=JSON.parse(b.requestJson);req.datasetId=row;if(asOf!==null)req.asOfMs=asOf;assert(ts.at(-1)+MS[meta.interval]<=req.asOfMs);
  const c=JSON.parse(b.expected.contentJson);assert.equal(sha(json(c)),b.expected.snapshotId);c.datasetHash=meta.datasetHash;if(id==='crypto-long')c.instrumentContentHash=instrument.contentHash;
  snapshots.push({id,baseSnapshot:base,requestJson:json(req),expected:{rowId:srow,outcome:'created',contentJson:json(c),snapshotId:sha(json(c)),status:b.expected.scalars.status,
   coverage:{blocking:false,events:[],expectedCount:ts.length,issue:null,matchedCount:ts.length,notDueCount:0,observedCount:ts.length,version:'market-foundation-v1'}}});
 }
 assert.equal(ets.length,259);
 return {order:'after the complete frozen market-source setup (both datasets, all provenance, all eight snapshot calls): register the crypto-listed instrument revision (row 4, the latest BTCUSDT revision), import crypto-long then etf-long, then build their snapshots in order; the latest SPY row is 3',instrument,datasets,snapshots};
}

// Small exact integer arithmetic (counts here are at most 4); same rules as projections v1 §2.
const range=(from,count)=>({from,to:from+count-1,count});
function split(total,e){
 const usable=total-2*e;if(e<0||usable<5)return null;
 const w=[3,1,1],q=Math.floor(usable/5),r=usable%5,c=w.map(x=>x*q+Math.floor(x*r/5));
 const idx=[0,1,2].sort((a,b)=>(w[b]*r%5)-(w[a]*r%5)||a-b);const missing=usable-c[0]-c[1]-c[2];for(let i=0;i<missing;i++)c[idx[i]]++;
 const v=range(c[0]+e,c[1]);
 return {totalBars:total,usableBars:usable,embargoBars:e,train:range(0,c[0]),trainValidationEmbargo:e?range(c[0],e):null,validation:v,validationTestEmbargo:e?range(v.to+1,e):null,test:range(v.to+e+1,c[2])};
}
function walk(total,e,d){
 const required=d.minimumTrainBars+d.foldCount*(e+d.foldValidationBars);
 const out={contractVersion:'research-walk-forward-v1',plan:{totalBars:total,embargoBars:e,...d},status:'NOT_ELIGIBLE',reasons:[],outerTrain:null,availableTrainBars:null,requiredTrainBars:required,folds:[]};
 const outer=split(total,e);if(!outer){out.reasons=['insufficient_outer_history'];return out;}
 const available=outer.train.count;out.outerTrain=outer.train;out.availableTrainBars=available;
 if(available<required){out.reasons=['insufficient_train_history'];return out;}
 let cursor=available-d.foldCount*(e+d.foldValidationBars);
 for(let index=0;index<d.foldCount;index++){const train=range(0,cursor),gap=e?range(cursor,e):null;cursor+=e;const validation=range(cursor,d.foldValidationBars);cursor=validation.to+1;out.folds.push({index,train,embargo:gap,validation});}
 assert.equal(cursor,available);out.status='ELIGIBLE';return out;
}
const identity=(config,emb,total)=>({contracts:{split:config.contracts.split,embargo:config.contracts.embargo},totalBars:total,holdingAllowanceBars:config.embargo.holdingAllowanceBars,
 embargo:emb,split:emb===null?null:split(total,emb.embargoBars),walkForward:{declaration:config.walkForward,report:emb===null?null:walk(total,emb.embargoBars,config.walkForward)}});
const familyOf=i=>{const raw=json({version:'trial-family-v1',instrumentId:i});return [raw,'trial-family-v1:'+sha(raw)];};
function payload(familyId,kind,ws,request,index,h){
 const p={version:'trial-event-v1',familyId,kind,effective:true,idempotencyKey:`${ws}:request:${request}:candidate:${index}`,workspaceId:ws,requestId:request,candidateIndex:index,legacyAttemptKey:null};
 for(const k of HASHES)p[k]=h[k];assert.equal(Object.keys(p).length,19);return p;
}
const emptyRegistry=()=>({localRegistryId:EX.localRegistryId,families:[],batches:[],events:[],receipts:[],familyConflicts:[],registryConflicts:[]});
function register(reg,familyId,familyKey,events,origin){
 const rows=events.map(v=>{const raw=json(v);return {event_id:'trial-event-v1:'+sha(raw),family_id:familyId,idempotency_key:v.idempotencyKey,kind:v.kind,effective:1,payload_json:raw,origin_registry_id:origin};}).sort((a,b)=>order(a.idempotency_key,b.idempotency_key));
 const members=rows.map(r=>[r.idempotency_key,r.event_id]),batch='trial-batch-v1:'+sha(json({version:'trial-batch-v1',familyId,members}));
 for(const r of rows){const prev=reg.events.length?reg.events.at(-1).chain:sha('trial-ledger-v1:genesis:'+reg.localRegistryId);Object.assign(r,{seq:reg.events.length+1,batch_id:batch,chain:sha(prev+r.event_id)});reg.events.push(r);}
 reg.batches.push({batch_id:batch,family_id:familyId,members_json:json(members),origin_registry_id:origin});
 if(familyId!==null&&!reg.families.some(f=>f.family_id===familyId))reg.families.push({family_id:familyId,family_key:familyKey,protocol_json:json({correction:'holm',testsPerTrial:2})});
 reg.receipts.push({batch_id:batch,receipt_registry_id:origin});
 return [batch,Object.fromEntries(rows.map(r=>[JSON.parse(r.payload_json).candidateIndex,r.event_id]))];
}
// Independent reference oracle, written from trial_ledger.rs verify_chain and the scope obligations.
function check({registry:g,workspace:w,market:m}){
 let prev=sha('trial-ledger-v1:genesis:'+g.localRegistryId);const by=new Map();
 for(const [i,r] of g.events.entries()){
  const p=JSON.parse(r.payload_json);
  if(r.seq!==i+1||r.event_id!=='trial-event-v1:'+sha(r.payload_json)||p.familyId!==r.family_id||p.kind!==r.kind||p.effective!==(r.effective===1)||p.idempotencyKey!==r.idempotency_key||r.chain!==sha(prev+r.event_id))return 'global_validation_broken';
  prev=r.chain;if(!by.has(r.batch_id))by.set(r.batch_id,[]);by.get(r.batch_id).push([r.idempotency_key,r.event_id]);
 }
 for(const b of g.batches){
  const members=JSON.parse(b.members_json),stored=(by.get(b.batch_id)||[]).sort((x,y)=>order(x[0],y[0])||order(x[1],y[1]));by.delete(b.batch_id);
  if('trial-batch-v1:'+sha(json({version:'trial-batch-v1',familyId:b.family_id,members}))!==b.batch_id||JSON.stringify(stored)!==JSON.stringify(members))return 'global_validation_broken';
 }
 if(by.size)return 'global_validation_broken';
 if(g.familyConflicts.length||g.registryConflicts.length)return 'conflict_recorded';
 const t=g.batches.find(b=>b.batch_id===w.admission.batch_id);if(!t)return 'admission_batch_missing';
 const ev=g.events.filter(r=>r.batch_id===t.batch_id),vs=ev.map(r=>JSON.parse(r.payload_json));
 if(t.origin_registry_id!==g.localRegistryId||ev.some(r=>r.origin_registry_id!==g.localRegistryId))return 'unsupported_target_origin';
 if(vs.some(v=>v.kind!=='variant'||v.legacyAttemptKey!==null||v.requestId===null))return 'unsupported_target_kind';
 if(new Set(vs.map(v=>v.requestId)).size!==1||vs.some(v=>v.workspaceId!==w.workspaceId))return 'target_identity_mismatch';
 if(w.admission.instrument_id!==m.instrumentId||t.family_id!==m.familyId||vs.some(v=>v.familyId!==m.familyId||v.snapshotId!==m.snapshotId||v.datasetHash!==m.datasetHash))return 'market_link_mismatch';
 const idx=new Map(vs.map((v,i)=>[v.candidateIndex,ev[i].event_id])),att=new Map(w.attempts.map(a=>[a.candidate_index,a.trial_event_id]));
 if([...idx.keys()].some(i=>!att.has(i)))return 'extra_batch_event';
 if([...att.keys()].some(i=>!idx.has(i)))return 'missing_member';
 if([...att].some(([i,e])=>idx.get(i)!==e))return 'attempt_event_link_mismatch';
 return 'linked';
}

function verify(v,{pins=true}={}){
 keys(v,['version','baseline','supersedes','scope','exampleInstantiation','sourcePins','sourceFixtures','campaignConfigFinding','walkForwardPolicy','holdingAllowanceBars','marketExtension','linkCheckOrder','cases','coherentRefusals','startRefusals','notAuthored']);
 assert.equal(v.version,'original-coupled-trial-corpus-v2');assert.equal(v.baseline,baseline);assert.deepEqual(v.linkCheckOrder,CHECKS);
 assert.equal(v.supersedes.path,'original-coupled-trial-corpus-v1.json');
 assert.deepEqual(v.walkForwardPolicy,POLICY);assert.equal(v.holdingAllowanceBars,HOLDING);
 for(const k of Object.keys(EX))assert.equal(v.exampleInstantiation[k],EX[k]);
 const projections=read('original-trial-projections-v1.json'),market=read('original-market-consumer-v2.json');
 const ext=extension(read('original-market-source-projections-v1.json'),read('original-market-registry-projections-v1.json'));
 assert.deepEqual(v.marketExtension,ext,'market extension');
 function coupled(id,marketId,projectionId,request,extId,holding=HOLDING,refused=false){
  const f=named(market.cases,marketId).family,campaign=JSON.parse(f.campaignDocumentJson),b=campaign.instruments[0];
  assert.equal(campaignId(campaign),f.campaignId,'original campaign ID framing');assert.equal(campaign.instruments.length,1);
  const ds=named(ext.datasets,extId),snap=named(ext.snapshots,extId),meta=ds.metadata,bars=meta.candleCount;assert.equal(b.interval,meta.interval);
  if(b.instrumentId==='crypto:binance:BTCUSDT')b.listedAtMs=CRYPTO_LISTED_FROM;assert(b.listedAtMs<=meta.startTime);
  Object.assign(b,{datasetHash:meta.datasetHash,fromMs:meta.startTime,toMs:meta.endTime,snapshotId:snap.expected.snapshotId,samplePolicy:{...POLICY,minimumTotalBars:bars,rationale:RATIONALE}});
  assert((b.toMs-b.fromMs)/MS[b.interval]+1>=bars);
  const config=JSON.parse(f.configJson);config.dataset={contentHash:meta.datasetHash,id:ds.rowId};config.walkForward={...POLICY};assert.equal(config.embargo.holdingAllowanceBars,FROZEN_HOLDING);config.embargo.holdingAllowanceBars=holding;
  const p=named(projections.cases,projectionId),[familyKey,familyId]=familyOf(b.instrumentId);assert.equal(p.expectedBatch.familyId,familyId);
  const hyp=new Map();
  for(const h of f.hypotheses){const c=JSON.parse(h.contentJson);assert.equal(sha(h.contentJson),h.contentHash);Object.assign(c.applicability,{datasetHash:meta.datasetHash,datasetId:ds.rowId});hyp.set(h.baseId,{old:h.contentHash,contentJson:json(c),contentHash:sha(json(c))});}
  const candidates=[],events=[];
  p.candidates.forEach((d,i)=>{
   const e=p.batchInput.events[i],index=d.index;assert.equal(e.origin.candidateIndex,index);
   const lin=f.expectedLineage.candidates[index];assert.equal(lin.index,index);assert.equal(lin.strategyHash,e.strategyHash);
   const hy=hyp.get(lin.baseId);assert.equal(e.hypothesisHash,hy.old);
   const lookback=f.expectedWarmup[index].maxSignalLookbackBars;assert(POLICY.minimumTrainBars>=lookback,'candidate lookback');
   const derivation={maxSignalLookbackBars:lookback,holdingAllowanceBars:holding,embargoBars:lookback+holding};
   if(holding===FROZEN_HOLDING)assert.deepEqual(derivation,f.expectedWarmup[index]);
   const doc=identity(config,derivation,bars),report=walk(bars,derivation.embargoBars,POLICY);
   if(refused){candidates.push({index,derivation,candidateWalkForwardReport:{status:'ok',report}});return;}
   assert.equal(report.status,'ELIGIBLE',id+' '+index);
   const seed=seedOf(config.rootSeed,meta.datasetHash,e.strategyHash);
   const h={hypothesisHash:hy.contentHash,strategyHash:e.strategyHash,datasetHash:meta.datasetHash,snapshotId:b.snapshotId,splitHash:'trial-split-v1:'+sha(json({version:'trial-split-v1',identity:doc})),
    seedsHash:sha(json(seed)),engineFingerprintHash:e.engineFingerprintHash,benchmarkId:null,benchmarkParamsHash:null,reproductionOf:null};
   candidates.push({index,baseId:lin.baseId,derivation,identityJson:json(doc),splitHash:h.splitHash,seedsJson:json(seed),seedsHash:h.seedsHash,
    candidateWalkForwardReport:{status:'ok',report},payloadHashesFromProjection:['strategyHash','engineFingerprintHash']});
   events.push(payload(familyId,'variant',EX.workspaceId,request,index,h));
  });
  const changes=['dataset','walkForward',...(holding===FROZEN_HOLDING?[]:['embargo.holdingAllowanceBars'])];
  if(refused){const failing=candidates.filter(c=>c.candidateWalkForwardReport.report.status!=='ELIGIBLE').map(c=>c.index);assert(failing.length);
   return {id,expected:'start_refused',marketCase:marketId,marketExtension:extId,requestId:request,verifiedBarCount:bars,holdingAllowanceBars:holding,
    configJson:json(config),configHash:sha(json(config)),configChanges:changes,campaignDocumentJson:json(campaign),campaignId:campaignId(campaign),
    instrumentId:b.instrumentId,candidates,firstRefusedCandidate:failing[0],
    expectedError:`candidate ${failing[0]} walk-forward preflight: walk-forward plan is NOT_ELIGIBLE for this candidate`,
    writes:'none: no discovery run, admission, attempt, runtime or trial row; every workspace and registry row is unchanged'};}
  const registry=emptyRegistry(),[batch,ids]=register(registry,familyId,familyKey,events,EX.localRegistryId),cid=campaignId(campaign);
  return {id,expected:'linked',marketCase:marketId,projectionCase:projectionId,projectionCaseSha256:sha(json(p)),marketExtension:extId,requestId:request,verifiedBarCount:bars,
   barCountSource:'the market-extension dataset candleCount; equals resolved.bar_count, the VerifiedDataset count bind_campaign requires and samplePolicy.minimumTotalBars',
   configJson:json(config),configHash:sha(json(config)),configChanges:changes,campaignDocumentJson:json(campaign),campaignId:cid,
   hypotheses:[...hyp].map(([baseId,x])=>({baseId,contentJson:x.contentJson,contentHash:x.contentHash})),
   market:{instrumentId:b.instrumentId,familyId,familyKeyJson:familyKey,snapshotId:b.snapshotId,datasetHash:b.datasetHash},candidates,
   workspace:{workspaceId:EX.workspaceId,admission:{discovery_run_id:EX.runId,campaign_id:cid,instrument_id:b.instrumentId,batch_id:batch,fee_pct:{realBits:realBits(config.benchmarkCosts.feePct)},slip_pct:{realBits:realBits(config.benchmarkCosts.slipPct)}},
    attempts:Object.keys(ids).map(Number).sort((a,b)=>a-b).map(i=>({attempt_key:`run:${EX.runId}:candidate:${i}`,discovery_run_id:EX.runId,candidate_index:i,trial_event_id:ids[i]}))},registry};
 }
 const crypto_=coupled('crypto-v3-mixed','new-revision-mixed','v3-mixed-insufficient-outer','coupled-crypto-v3','crypto-long');
 const etf=coupled('etf-v3-declared','etf-declared-references','etf-declared-family','coupled-etf-v3','etf-long');
 const unrelated=projections.batchControls.find(c=>c.id==='diagnostic-kind').batchInput;
 const history=clone(crypto_);history.id='crypto-v3-with-unrelated-history';
 register(history.registry,null,null,unrelated.events.map(e=>payload(null,e.kind,unrelated.workspaceId,e.origin.requestId,e.origin.candidateIndex,e)),EX.localRegistryId);
 history.unrelatedHistory='complete original twelve-event mixed variant/diagnostic batch from another workspace and request, registered after the target; retained, never filtered';
 const holding7=coupled('crypto-v3-holding-7','new-revision-mixed','v3-mixed-insufficient-outer','coupled-crypto-v3-holding-7','crypto-long',FROZEN_HOLDING);
 const positives=[crypto_,etf,history,holding7];
 assert.equal(v.cases.length,4);
 // The holding allowance is exercised both ways: ELIGIBLE at 300 BTCUSDT bars, refused at 259 SPY sessions.
 const startRefusals=[coupled('etf-holding-7-not-eligible','etf-declared-references','etf-declared-family','coupled-etf-holding-7','etf-long',FROZEN_HOLDING,true)];
 assert.deepEqual(v.startRefusals,startRefusals,'start refusals');
 const r0=startRefusals[0];assert.equal(r0.firstRefusedCandidate,2);
 const c2=r0.candidates[2].candidateWalkForwardReport.report;assert.deepEqual([c2.availableTrainBars,c2.requiredTrainBars,c2.reasons],[106,124,['insufficient_train_history']]);
 const h2=holding7.candidates[2].candidateWalkForwardReport.report;assert.deepEqual([h2.availableTrainBars,h2.requiredTrainBars,h2.status],[131,124,'ELIGIBLE']);
 positives.forEach((c,i)=>{assert.deepEqual(v.cases[i],c,c.id);assert.equal(check(v.cases[i]),'linked',c.id);});
 assert.equal(history.registry.events.length,16);assert.equal(new Set(history.registry.events.map(e=>e.kind)).size,2);
 // Coherent refusals, re-authored from their recipes.
 const rebuild=(c,edit)=>{const old=c.registry.events.map(r=>JSON.parse(r.payload_json)),ed=edit(clone(old));c.registry=emptyRegistry();assert.equal(ed[0].familyId,c.market.familyId);
  const [b,ids]=register(c.registry,ed[0].familyId,c.market.familyKeyJson,ed,EX.localRegistryId);c.workspace.admission.batch_id=b;return ids;};
 const relink=(c,ids)=>c.workspace.attempts.forEach(a=>{if(a.candidate_index in ids)a.trial_event_id=ids[a.candidate_index];});
 const swapKey=(v,from,to)=>v.idempotencyKey.replace(from,to);
 const sourceReceipt=c=>c.registry.receipts.push({batch_id:c.workspace.admission.batch_id,receipt_registry_id:EX.sourceRegistryId});
 const recipes=[
  ['missing-member',crypto_,c=>relink(c,rebuild(c,e=>e.filter(x=>x.candidateIndex!==3))),'missing_member'],
  ['extra-batch-event',crypto_,c=>relink(c,rebuild(c,e=>{const m=clone(e[0]);m.candidateIndex=4;m.idempotencyKey=m.idempotencyKey.replace(/:\d+$/,':4');return [...e,m];})),'extra_batch_event'],
  ['wrong-batch-id',crypto_,c=>{c.workspace.admission.batch_id=etf.workspace.admission.batch_id;},'admission_batch_missing'],
  ['unsupported-kind',crypto_,c=>relink(c,rebuild(c,e=>e.map(x=>({...x,kind:'diagnostic'})))),'unsupported_target_kind'],
  ['imported-origin',crypto_,c=>{for(const r of [...c.registry.events,...c.registry.batches])r.origin_registry_id=EX.sourceRegistryId;for(const r of c.registry.receipts)r.receipt_registry_id=EX.sourceRegistryId;},'unsupported_target_origin'],
  ['receipt-conflict',crypto_,c=>{sourceReceipt(c);c.registry.familyConflicts.push({family_id:c.market.familyId,kind:'import_conflict',detail_json:'dynamic original detail'});},'conflict_recorded'],
  ['origin-divergence',crypto_,c=>{sourceReceipt(c);const t=c.workspace.admission.batch_id;
    const d=c.registry.events.filter(r=>r.batch_id===t).map(r=>JSON.parse(r.payload_json)).map(x=>({...x,requestId:x.requestId+'-divergent',idempotencyKey:swapKey(x,':request:'+x.requestId+':',':request:'+x.requestId+'-divergent:')}));
    register(c.registry,c.market.familyId,c.market.familyKeyJson,d,EX.otherRegistryId);
    c.registry.registryConflicts.push({origin_registry_id:EX.sourceRegistryId,detail_json:json({reason:'checkpoint_diverged_or_incomplete'})});},'conflict_recorded'],
  ['unrelated-history-hidden',history,c=>{const o=c.registry.batches.find(b=>b.batch_id!==c.workspace.admission.batch_id),m=JSON.parse(o.members_json);m[0][1]=m[1][1];
    const id='trial-batch-v1:'+sha(json({version:'trial-batch-v1',familyId:null,members:m}));for(const r of [...c.registry.events,...c.registry.receipts])if(r.batch_id===o.batch_id)r.batch_id=id;Object.assign(o,{batch_id:id,members_json:json(m)});},'global_validation_broken'],
  ['tampered-request-id',crypto_,c=>{rebuild(c,e=>e.map(x=>({...x,requestId:'coupled-crypto-v3-other',idempotencyKey:swapKey(x,':request:coupled-crypto-v3:',':request:coupled-crypto-v3-other:')})));},'attempt_event_link_mismatch'],
  ['swapped-attempt-links',crypto_,c=>{const a=c.workspace.attempts;[a[0].trial_event_id,a[1].trial_event_id]=[a[1].trial_event_id,a[0].trial_event_id];},'attempt_event_link_mismatch'],
  ['snapshot-divergence',crypto_,c=>relink(c,rebuild(c,e=>e.map(x=>({...x,snapshotId:etf.market.snapshotId})))),'market_link_mismatch'],
  ['foreign-workspace',crypto_,c=>relink(c,rebuild(c,e=>e.map(x=>({...x,workspaceId:'fedcba9876543210fedcba9876543210',idempotencyKey:swapKey(x,EX.workspaceId,'fedcba9876543210fedcba9876543210')})))),'target_identity_mismatch'],
 ];
 assert.equal(v.coherentRefusals.length,recipes.length);
 recipes.forEach(([id,base,mutate,code],i)=>{
  const r=v.coherentRefusals[i];keys(r,['id','baseCase','originalRecipe','meaning','expected','workspace','registry']);
  assert.equal(r.id,id);assert.equal(r.baseCase,base.id);assert.equal(r.expected,code);assert(Array.isArray(r.originalRecipe)&&r.originalRecipe.length&&r.meaning.length);
  const c=clone(base);mutate(c);assert.deepEqual(r.workspace,c.workspace,id);assert.deepEqual(r.registry,c.registry,id);
  assert.equal(check({registry:r.registry,workspace:r.workspace,market:base.market}),code,id);
 });
 assert.deepEqual([...new Set(v.coherentRefusals.map(r=>r.expected))].sort(),[...CHECKS].sort());
 if(pins){
  assert.deepEqual(v.sourcePins.map(p=>p.path),SOURCES);
  for(const p of v.sourcePins)assert.equal(p.lfSha256,sha(execFileSync('git',['show',baseline+':'+p.path],{cwd:root,encoding:'utf8'}).replace(/\r\n/g,'\n')),p.path);
  assert.deepEqual(v.sourceFixtures.map(p=>p.path),PACKAGES);
  for(const p of v.sourceFixtures)assert.equal(p.lfSha256,sha(fs.readFileSync(path.join(dir,p.path),'utf8').replace(/^﻿/,'').replace(/\r\n/g,'\n')),p.path);
 }
}

const file=path.join(dir,'original-coupled-trial-corpus-v2.json'),raw=fs.readFileSync(file,'utf8');
assert(!raw.startsWith('﻿')&&!raw.includes('\r'));
const v=JSON.parse(raw);verify(v);
const controls=[
 ['rehashed wrong split',x=>{x.cases[0].candidates[0].splitHash='trial-split-v1:'+'0'.repeat(64);}],
 ['attempt link moved to another batch event',x=>{x.cases[0].workspace.attempts[0].trial_event_id=x.cases[1].workspace.attempts[0].trial_event_id;}],
 ['positive filtered to target only',x=>{const c=x.cases[2];c.registry.events=c.registry.events.slice(0,4);c.registry.batches=c.registry.batches.slice(0,1);c.registry.receipts=c.registry.receipts.slice(0,1);}],
 ['members reordered',x=>{const b=x.cases[0].registry.batches[0],m=JSON.parse(b.members_json).sort((p,q)=>p[0].localeCompare(q[0],undefined,{numeric:true})).reverse();b.members_json=JSON.stringify(m);}],
 ['refusal code relabelled',x=>{x.coherentRefusals[0].expected='missing_member_or_subset';}],
 ['refusal dropped',x=>{x.coherentRefusals.pop();}],
 ['market walkForward kept unchanged',x=>{const c=JSON.parse(x.cases[0].configJson);c.walkForward={foldCount:3,foldValidationBars:8,minimumTrainBars:20};x.cases[0].configJson=JSON.stringify(sorted(c));}],
 ['counterfactual bar count',x=>{x.cases[1].verifiedBarCount=600;}],
 ['invented receipt count',x=>{x.cases[0].registry.receipts[0].family_effective_before=0;}],
 ['holding allowance restored',x=>{const c=JSON.parse(x.cases[1].configJson);c.embargo.holdingAllowanceBars=7;x.cases[1].configJson=JSON.stringify(sorted(c));}],
 ['extension candle dropped',x=>{const d=x.marketExtension.datasets[1];d.timestamps.pop();d.metadata.candleCount--;}],
 ['snapshot ID not rederived',x=>{x.marketExtension.snapshots[0].expected.snapshotId='0'.repeat(64);}],
 ['walk-forward folds dropped',x=>{x.cases[0].candidates[2].candidateWalkForwardReport.report.folds=[];}],
 ['campaign listing left null',x=>{const d=JSON.parse(x.cases[0].campaignDocumentJson);d.instruments[0].listedAtMs=null;x.cases[0].campaignDocumentJson=JSON.stringify(sorted(d));}],
 ['holding-7 positive relaxed to 0',x=>{const c=JSON.parse(x.cases[3].configJson);c.embargo.holdingAllowanceBars=0;x.cases[3].configJson=JSON.stringify(sorted(c));}],
 ['start refusal relabelled eligible',x=>{x.startRefusals[0].candidates[2].candidateWalkForwardReport.report.status='ELIGIBLE';}],
 ['start refusal dropped',x=>{x.startRefusals=[];}],
 ['divergent batch dropped',x=>{const r=x.coherentRefusals.find(y=>y.id==='origin-divergence').registry;r.batches.pop();r.receipts.pop();}],
];
for(const [name,mutate] of controls){const x=clone(v);mutate(x);assert.throws(()=>verify(x,{pins:false}),undefined,'control not caught: '+name);}
console.log(`PASS independent Node: ${v.cases.length} coupled positives (market extension ${v.marketExtension.datasets.map(d=>d.metadata.candleCount).join('/')} bars, every candidate walk-forward ELIGIBLE, one at holding allowance 7), ${v.startRefusals.length} start refusal (holding 7 at 259 bars), ${v.coherentRefusals.length} coherent refusals over ${CHECKS.length} link checks, ${v.sourcePins.length} source pins/${v.sourceFixtures.length} immutable packages; ${controls.length} invalid-artifact controls caught; ${Buffer.byteLength(raw)} LF bytes SHA256 ${sha(raw)}`);
