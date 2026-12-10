// Two addresses, two participants, one direct-mapped line each, one serialized transaction.
// Distinct local eviction, peer snoop, writeback and commit phases. No distributed
// messages, reset recovery, independent hits, or RTL refinement claim.
function explore(mode){
 const inv=()=>[0,0,0], start={mem:[0,0],last:[0,0],lines:[inv(),inv()],t:null};
 const key=s=>JSON.stringify(s),q=[{s:start,p:-1,op:''}],seen=new Map([[key(start),0]]);
 let edges=0,evictions=0;
 function check(s){
  for(let a=0;a<2;a++){
   const l=s.lines.filter(x=>x[0]!==0&&x[1]===a),m=l.filter(x=>x[0]===2);
   if(m.length&&l.length!==1)return 'exclusive modified owner';
   if(l.some(x=>x[2]!==s.last[a]))return 'stale cache';
   const held=s.t?.phase==='ack'&&s.t.dirty&&s.t.addr===a;
   if(held&&s.t.saved!==s.last[a])return 'bad writeback payload';
   if(!m.length&&!held&&s.mem[a]!==s.last[a])return 'lost dirty data';
  }
 }
 for(let i=0;i<q.length;i++){
  const s=q[i].s,choices=[];
  const add=(op,fn)=>{const n=JSON.parse(key(s));const error=fn(n);choices.push({op,n,error});};
  if(!s.t)for(let c=0;c<2;c++)for(let a=0;a<2;a++)for(const op of ['R','W0','W1'])add(`issue ${c}:${a}:${op}`,n=>{n.t={c,addr:a,op,phase:'evict',dirty:false,saved:0};});
  else {
   const {c,addr:a,phase,op}=s.t;
   if(phase==='evict')add('evict local conflict',n=>{
    const l=n.lines[c];if(l[0]&&l[1]!==a){evictions++;if(l[0]===2&&mode!=='drop-evict')n.mem[l[1]]=l[2];n.lines[c]=inv();}
    n.t.phase='snoop';
   });
   if(phase==='snoop')add('peer snoop',n=>{
    const t=n.t,p=n.lines[1-c];if(p[0]&&(p[1]===a||mode==='ignore-address')){
     t.dirty=p[0]===2;t.saved=t.dirty?p[2]:0;
     if(op!=='R')n.lines[1-c]=inv();else if(p[0]===2)p[0]=1;
    }t.phase='ack';
   });
   if(phase==='ack')add('writeback',n=>{
    if(n.t.dirty)n.mem[mode==='wrong-address'?1-a:a]=n.t.saved;
    n.t.dirty=false;n.t.saved=0;n.t.phase='commit';
   });
   if(phase==='commit')add('commit',n=>{
    const l=n.lines[c];if(op==='R'){
     const v=l[0]&&l[1]===a?l[2]:n.mem[a];
     if(v!==n.last[a])return 'read mismatch';
     if(!l[0])n.lines[c]=[1,a,v];
    }else{
     const v=Number(op[1]);n.lines[c]=[2,a,v];n.last[a]=v;
    }n.t=null;
   });
  }
  for(const {op,n,error} of choices){
   edges++;const problem=error||check(n);
   if(problem){const witness=[op];let j=i;while(q[j].p!==-1){witness.push(q[j].op);j=q[j].p;}return {mode,states:seen.size,edges,problem,witness:witness.reverse()};}
   const k=key(n);if(!seen.has(k)){seen.set(k,q.length);q.push({s:n,p:i,op});}
  }
 }
 return {mode,states:seen.size,edges,evictions,witness:null};
}
const result=["correct","drop-evict","ignore-address","wrong-address"].map(explore);
if(result[0].witness||result.slice(1).some(x=>!x.witness))throw Error('multi-address coherence model failed');
console.log('MSI_MULTI_ADDRESS_MODEL_PASS '+JSON.stringify(result));
