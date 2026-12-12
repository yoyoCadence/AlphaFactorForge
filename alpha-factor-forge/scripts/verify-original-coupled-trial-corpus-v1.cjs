// Independent read-only Node built-ins oracle for the coupled corpus. Never import/execute product code.
// Run from any cwd. Recomputes every coupled row from pinned fixtures, then proves that
// coherent invalid artifacts are caught (exit 0 only when all controls are refused).
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const root=path.resolve(__dirname,'../..'),dir=path.resolve(__dirname,'../fixtures/research');
const read=n=>JSON.parse(fs.readFileSync(path.join(dir,n),'utf8').replace(/^﻿/,''));
const baseline='31b366ea52cb4194ce409c83fb760eaa35a6a70c';
const sha=s=>crypto.createHash('sha256').update(s).digest('hex');
const order=(a,b)=>Buffer.compare(Buffer.from(a),Buffer.from(b));
const sorted=x=>Array.isArray(x)?x.map(sorted):x&&typeof x==='object'?Object.fromEntries(Object.keys(x).sort(order).map(k=>[k,sorted(x[k])])):x;
const json=x=>JSON.stringify(sorted(x)),clone=structuredClone;
const keys=(value,expected)=>assert.deepEqual(Object.keys(value).sort(),[...expected].sort());
const named=(list,id)=>{const found=list.filter(x=>x.id===id);assert.equal(found.length,1,id);return found[0];};
const EX={workspaceId:'0123456789abcdef0123456789abcdef',localRegistryId:'example-local-registry-id',sourceRegistryId:'example-source-registry-id',runId:1};
const CHECKS=['global_validation_broken','conflict_recorded','admission_batch_missing','unsupported_target_origin','unsupported_target_kind','target_identity_mismatch','market_link_mismatch','extra_batch_event','missing_member','attempt_event_link_mismatch'];
const HASHES=['hypothesisHash','strategyHash','datasetHash','snapshotId','splitHash','seedsHash','engineFingerprintHash','benchmarkId','benchmarkParamsHash','reproductionOf'];
const SOURCES=['discovery_runner/mod.rs','discovery_runner/execution.rs','research/trial_ledger.rs','research/trial_ledger_workspace.rs','research/trial_ledger_transfer.rs','research/history.rs','research/campaign_admission.rs','db/discovery.rs','db/runtime_ledger.rs','research/confirmation_inputs/source_rows.rs','research/confirmation_inputs/source_rows/graph/rows.rs','research/trial_ledger_capture.rs'].map(p=>'alpha-factor-forge/src-tauri/src/'+p);
const PACKAGES=['original-trial-projections-v1.json','original-trial-registry-capture-v1.json','original-market-consumer-v2.json','original-warmup-consumer-v1.json','source-row-graph-v1.json','original-lineage-preparation-v1.json'];
const realBits=n=>{const b=Buffer.alloc(8);b.writeDoubleBE(n);return b.toString('hex');};

// Small exact integer arithmetic (counts here are at most 4); same rules as projections v1 §2.
const range=(from,count)=>({from,to:from+count-1,count});
function split(total,e){
 const usable=total-2*e;if(e<0||usable<5)return null;
 const w=[3,1,1],q=Math.floor(usable/5),r=usable%5,c=w.map(x=>x*q+Math.floor(x*r/5));
 const idx=[0,1,2].sort((a,b)=>(w[b]*r%5)-(w[a]*r%5)||a-b);for(let i=0;i<usable-c[0]-c[1]-c[2];i++)c[idx[i]]++;
 const v=range(c[0]+e,c[1]);
 return {totalBars:total,usableBars:usable,embargoBars:e,train:range(0,c[0]),trainValidationEmbargo:e?range(c[0],e):null,validation:v,validationTestEmbargo:e?range(v.to+1,e):null,test:range(v.to+e+1,c[2])};
}
function walk(total,e,d){
 const required=d.minimumTrainBars+d.foldCount*(e+d.foldValidationBars);
 const out={contractVersion:'research-walk-forward-v1',plan:{totalBars:total,embargoBars:e,...d},status:'NOT_ELIGIBLE',reasons:[],outerTrain:null,availableTrainBars:null,requiredTrainBars:required,folds:[]};
 const outer=split(total,e);if(!outer){out.reasons=['insufficient_outer_history'];return out;}
 out.outerTrain=outer.train;out.availableTrainBars=outer.train.count;
 assert(outer.train.count<required,'only refusing plans occur at these verified counts');out.reasons=['insufficient_train_history'];return out;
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
 keys(v,['version','baseline','scope','exampleInstantiation','sourcePins','sourceFixtures','campaignConfigFinding','linkCheckOrder','cases','coherentRefusals','notAuthored']);
 assert.equal(v.version,'original-coupled-trial-corpus-v1');assert.equal(v.baseline,baseline);assert.deepEqual(v.linkCheckOrder,CHECKS);
 for(const k of Object.keys(EX))assert.equal(v.exampleInstantiation[k],EX[k]);
 const projections=read('original-trial-projections-v1.json'),market=read('original-market-consumer-v2.json');
 function coupled(id,marketId,projectionId,request){
  const f=named(market.cases,marketId).family,campaign=JSON.parse(f.campaignDocumentJson),b=campaign.instruments[0],policy=b.samplePolicy;
  const config=JSON.parse(f.configJson);assert.notDeepEqual(config.walkForward,{minimumTrainBars:policy.minimumTrainBars,foldValidationBars:policy.foldValidationBars,foldCount:policy.foldCount});
  config.walkForward={foldCount:policy.foldCount,foldValidationBars:policy.foldValidationBars,minimumTrainBars:policy.minimumTrainBars};
  const ms={'1h':3600000,'1d':86400000}[b.interval],bars=(b.toMs-b.fromMs)/ms+1;assert(Number.isInteger(bars));assert.equal(bars,policy.minimumTotalBars);
  const p=named(projections.cases,projectionId),[familyKey,familyId]=familyOf(b.instrumentId);assert.equal(p.expectedBatch.familyId,familyId);
  assert.equal(b.datasetHash,config.dataset.contentHash);assert.equal(b.snapshotId,named(market.cases,marketId).expectedMarket.snapshotId);
  const candidates=[],events=[];
  p.candidates.forEach((d,i)=>{
   const e=p.batchInput.events[i];assert.equal(e.origin.candidateIndex,d.index);const emb=JSON.parse(d.identityJson).embargo;assert.deepEqual(emb,f.expectedWarmup[d.index]);
   const doc=identity(config,emb,bars),wrapped=json({version:'trial-split-v1',identity:doc}),h={};for(const k of HASHES)h[k]=e[k];h.splitHash='trial-split-v1:'+sha(wrapped);
   const report=emb===null?{status:'refused',phase:'embargo'}:config.walkForward.minimumTrainBars<emb.maxSignalLookbackBars?{status:'refused',phase:'candidate_lookback'}:null;
   assert(report,'every coupled candidate must take bind_campaign\'s error path');
   candidates.push({index:d.index,identityJson:json(doc),splitHash:h.splitHash,splitIsNull:doc.split===null,candidateWalkForwardReport:report,payloadHashesFromProjection:HASHES.filter(k=>k!=='splitHash')});
   events.push(payload(familyId,'variant',EX.workspaceId,request,d.index,h));
  });
  const registry=emptyRegistry(),[batch,ids]=register(registry,familyId,familyKey,events,EX.localRegistryId);
  return {id,expected:'linked',marketCase:marketId,projectionCase:projectionId,projectionCaseSha256:sha(json(p)),requestId:request,verifiedBarCount:bars,
   barCountSource:'campaign binding span fromMs..toMs at its interval; equals resolved.bar_count and the VerifiedDataset count bind_campaign requires',
   configJson:json(config),configHash:sha(json(config)),campaignId:f.campaignId,
   market:{instrumentId:b.instrumentId,familyId,familyKeyJson:familyKey,snapshotId:b.snapshotId,datasetHash:b.datasetHash},candidates,
   workspace:{workspaceId:EX.workspaceId,admission:{discovery_run_id:EX.runId,campaign_id:f.campaignId,instrument_id:b.instrumentId,batch_id:batch,fee_pct:{realBits:realBits(config.benchmarkCosts.feePct)},slip_pct:{realBits:realBits(config.benchmarkCosts.slipPct)}},
    attempts:Object.keys(ids).map(Number).sort((a,b)=>a-b).map(i=>({attempt_key:`run:${EX.runId}:candidate:${i}`,discovery_run_id:EX.runId,candidate_index:i,trial_event_id:ids[i]}))},registry};
 }
 const crypto_=coupled('crypto-v3-mixed','new-revision-mixed','v3-mixed-insufficient-outer','coupled-crypto-v3');
 const etf=coupled('etf-v3-declared','etf-declared-references','etf-declared-family','coupled-etf-v3');
 const unrelated=projections.batchControls.find(c=>c.id==='diagnostic-kind').batchInput;
 const history=clone(crypto_);history.id='crypto-v3-with-unrelated-history';
 register(history.registry,null,null,unrelated.events.map(e=>payload(null,e.kind,unrelated.workspaceId,e.origin.requestId,e.origin.candidateIndex,e)),EX.localRegistryId);
 history.unrelatedHistory='complete original twelve-event mixed variant/diagnostic batch from another workspace and request, registered after the target; retained, never filtered';
 const positives=[crypto_,etf,history];
 assert.equal(v.cases.length,3);
 positives.forEach((c,i)=>{assert.deepEqual(v.cases[i],c,c.id);assert.equal(check(v.cases[i]),'linked',c.id);});
 assert(crypto_.candidates.every(c=>c.splitIsNull)&&etf.candidates.every(c=>c.splitIsNull),'verified counts give null splits');
 assert.equal(history.registry.events.length,16);assert.equal(new Set(history.registry.events.map(e=>e.kind)).size,2);
 // Coherent refusals, re-authored from their recipes.
 const rebuild=(c,edit)=>{const old=c.registry.events.map(r=>JSON.parse(r.payload_json)),ed=edit(clone(old));c.registry=emptyRegistry();assert.equal(ed[0].familyId,c.market.familyId);
  const [b,ids]=register(c.registry,ed[0].familyId,c.market.familyKeyJson,ed,EX.localRegistryId);c.workspace.admission.batch_id=b;return ids;};
 const relink=(c,ids)=>c.workspace.attempts.forEach(a=>{if(a.candidate_index in ids)a.trial_event_id=ids[a.candidate_index];});
 const swapKey=(v,from,to)=>v.idempotencyKey.replace(from,to);
 const recipes=[
  ['missing-member',crypto_,c=>relink(c,rebuild(c,e=>e.filter(x=>x.candidateIndex!==3))),'missing_member'],
  ['extra-batch-event',crypto_,c=>relink(c,rebuild(c,e=>{const m=clone(e[0]);m.candidateIndex=4;m.idempotencyKey=m.idempotencyKey.replace(/:\d+$/,':4');return [...e,m];})),'extra_batch_event'],
  ['wrong-batch-id',crypto_,c=>{c.workspace.admission.batch_id=etf.workspace.admission.batch_id;},'admission_batch_missing'],
  ['unsupported-kind',crypto_,c=>relink(c,rebuild(c,e=>e.map(x=>({...x,kind:'diagnostic'})))),'unsupported_target_kind'],
  ['imported-origin',crypto_,c=>{for(const r of [...c.registry.events,...c.registry.batches])r.origin_registry_id=EX.sourceRegistryId;for(const r of c.registry.receipts)r.receipt_registry_id=EX.sourceRegistryId;},'unsupported_target_origin'],
  ['receipt-conflict',crypto_,c=>c.registry.familyConflicts.push({family_id:c.market.familyId,kind:'import_conflict',detail_json:'dynamic original detail'}),'conflict_recorded'],
  ['origin-divergence',crypto_,c=>c.registry.registryConflicts.push({origin_registry_id:EX.sourceRegistryId,detail_json:json({reason:'checkpoint_diverged_or_incomplete'})}),'conflict_recorded'],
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

const file=path.join(dir,'original-coupled-trial-corpus-v1.json'),raw=fs.readFileSync(file,'utf8');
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
];
for(const [name,mutate] of controls){const x=clone(v);mutate(x);assert.throws(()=>verify(x,{pins:false}),undefined,'control not caught: '+name);}
console.log(`PASS independent Node: ${v.cases.length} coupled positives, ${v.coherentRefusals.length} coherent refusals over ${CHECKS.length} link checks, ${v.sourcePins.length} source pins/${v.sourceFixtures.length} immutable packages; ${controls.length} invalid-artifact controls caught; ${Buffer.byteLength(raw)} LF bytes SHA256 ${sha(raw)}`);
