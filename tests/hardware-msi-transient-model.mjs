// Experimental two-core, one-address MSI coordinator reference model.
// A single global coherence transaction serializes all read/write commits;
// each core can hold one outstanding command. No independent cache-hit path,
// timing, loss/retransmission, memory ordering, or RTL refinement claim.
import assert from 'node:assert/strict';
const invalid=()=>['I',0];
const initial=()=>({mem:0,last:0,lines:[invalid(),invalid()],q:[null,null],t:null,next:0});
const clone=s=>JSON.parse(JSON.stringify(s));
const key=s=>JSON.stringify(s);
function violation(s){
  const live=s.lines.filter(l=>l[0]!=='I');
  const dirty=live.filter(l=>l[0]==='M');
  if(dirty.length>1||(dirty.length&&live.length!==1))return 'exclusive modified owner';
  if(live.some(l=>l[1]!==s.last))return 'stale live copy';
  const ack=s.t&&(s.t.phase==='ack'||s.t.phase==='commit')&&s.t.dirty;
  if(ack&&s.t.value!==s.last)return 'stale dirty acknowledgment';
  if(!dirty.length&&s.mem!==s.last&&!ack)return 'lost dirty ownership';
  if(s.t&&s.q[s.t.core]!==null)return 'duplicate outstanding command';
  return null;
}
function successors(s,mode){
  const out=[];
  const add=(label,fn)=>{const n=clone(s);const error=fn(n);out.push({label,n,error});};
  for(let c=0;c<2;c++)if(s.q[c]===null&&s.t?.core!==c){
    for(const op of ['R','W0','W1'])add(`issue ${c}:${op}`,n=>{n.q[c]=op;});
  }
  if(!s.t&&s.q.some(x=>x!==null))add('grant',n=>{
    const c=n.q[n.next]!==null?n.next:1-n.next;
    n.t={core:c,op:n.q[c],phase:'snoop',dirty:false,value:0};n.q[c]=null;n.next=1-c;
  });
  if(s.t?.phase==='snoop')add('peer snoop',n=>{
    const t=n.t,p=n.lines[1-t.core];
    t.dirty=p[0]==='M';t.value=t.dirty?p[1]:0;
    if(t.op==='R'){if(p[0]==='M'&&mode!=='omit-downgrade')p[0]='S';}
    else if(mode!=='omit-invalidation')n.lines[1-t.core]=invalid();
    t.phase='ack';
  });
  if(s.t?.phase==='ack')add('deliver acknowledgment',n=>{
    const t=n.t;
    if(t.dirty&&mode!=='drop-writeback')n.mem=t.value;
    t.dirty=false;t.value=0;t.phase='commit';
  });
  if(s.t?.phase==='commit'||(mode==='commit-before-ack'&&s.t?.phase==='snoop'))add('commit',n=>{
    const t=n.t,c=t.core;
    if(t.phase!=='commit')return 'commit without acknowledgment';
    if(t.op==='R'){
      const l=n.lines[c],value=l[0]==='I'?n.mem:l[1];
      if(value!==n.last)return 'read differs from last committed write';
      if(l[0]==='I')n.lines[c]=['S',value];
    }else{
      const value=Number(t.op[1]);n.lines[c]=['M',value];n.last=value;
    }
    n.t=null;
  });
  return out;
}
function explore(mode){
  const start=initial(),nodes=[{s:start,parent:-1,via:null}],seen=new Map([[key(start),0]]);
  let edges=0,maxDepth=0;
  const trace=(i,last)=>{const a=[last];while(i>=0&&nodes[i].parent!==-1){a.push(nodes[i].via);i=nodes[i].parent;}return a.reverse();};
  for(let i=0;i<nodes.length;i++){
    const {s}=nodes[i];
    for(const {label,n,error} of successors(s,mode)){
      edges++;
      const problem=error||violation(n);
      if(problem)return {mode,states:seen.size,edges,problem,witness:trace(i,label)};
      const k=key(n);if(!seen.has(k)){seen.set(k,nodes.length);nodes.push({s:n,parent:i,via:label});maxDepth=Math.max(maxDepth,trace(i,label).length);}
    }
  }
  // Under fairness of internal transitions, in-flight work has an available
  // internal action. This checks absence of an internal dead end, not liveness.
  let active=0;
  for(const {s} of nodes)if(s.t||s.q.some(x=>x!==null)){
    assert.ok(successors(s,mode).some(x=>!x.label.startsWith('issue ')));
    active++;
  }
  return {mode,states:seen.size,edges,active,maxDepth,witness:null};
}
const result=['correct','omit-downgrade','omit-invalidation','drop-writeback','commit-before-ack'].map(explore);
assert.equal(result[0].witness,null);
for(const r of result.slice(1))assert.ok(r.witness,`surviving mutant ${r.mode}`);
console.log('MSI_TRANSIENT_MODEL_PASS '+JSON.stringify(result));
