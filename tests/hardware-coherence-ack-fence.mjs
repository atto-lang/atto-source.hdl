// Abstract coherence acknowledgment gate. Two epochs, two monotonically allocated
// sequence numbers per epoch, two peers. Old emitted messages remain deliverable.
// Wrong-peer routing is a negative control; this is not a network authentication proof.
// Restart explicitly aborts the active control transaction, not dirty-data recovery.
function qualify(mode='correct'){
 const key=s=>JSON.stringify(s), id=(e,n,p)=>e*4+n*2+p, decode=i=>({e:i>>2,n:(i>>1)&1,p:i&1});
 const start={e:0,next:0,a:null,history:0,committed:0,aborted:0};
 const q=[{s:start,parent:-1,op:''}],seen=new Map([[key(start),0]]);
 let edges=0,rejected=0,accepted=0,replayed=0,exhausted=0;
 const trace=(i,op)=>{const out=[op];while(q[i].parent>=0){out.push(q[i].op);i=q[i].parent;}return out.reverse();};
 for(let i=0;i<q.length;i++){
  const s=q[i].s;const todo=[];
  const add=(op,fn)=>{const n=JSON.parse(key(s));const problem=fn(n);todo.push({op,n,problem});};
  if(!s.a&&s.next<2)for(let p=0;p<2;p++)add('start '+p,n=>{n.a={e:n.e,n:n.next++,p,ready:false};});
  if(!s.a&&s.next===2){exhausted++;add('exhausted admission',()=>{});}
  if(s.a&&!s.a.ready)add('emit ack',n=>{const a=n.a;n.history|=1<<id(a.e,a.n,a.p);});
  for(let k=0;k<8;k++)if(s.history&(1<<k))for(const wrongPeer of [false,true]){
   const msg=decode(k);if(wrongPeer)msg.p^=1;
   add('deliver '+JSON.stringify(msg),n=>{
    const a=n.a;
    const expected=!!a&&!a.ready&&a.e===msg.e&&a.n===msg.n&&a.p===msg.p;
    const got=!!a&&(mode==='accept-duplicate'||!a.ready)&&(mode==='ignore-epoch'||a.e===msg.e)&&(mode==='ignore-sequence'||a.n===msg.n)&&(mode==='ignore-peer'||a.p===msg.p);
    if(got!==expected)return 'ack acceptance mismatch';
    if(got){a.ready=true;accepted++;}
    else{rejected++;if(a&&(a.ready||a.e!==msg.e||a.n!==msg.n))replayed++;}
    if(!got&&key(n)!==key(s))return 'rejected ack mutated transaction';
   });
  }
  if(s.a&&(s.a.ready||mode==='early-commit'))add('commit',n=>{
   const a=n.a;if(!a.ready)return 'commit before matching ack';
   const bit=1<<id(a.e,a.n,a.p);
   if((n.committed|n.aborted)&bit)return 'double or aborted commit';
   n.committed|=bit;n.a=null;
  });
  if(s.e===0)add('restart/fence',n=>{
   if(n.a)n.aborted|=1<<id(n.a.e,n.a.n,n.a.p);
   n.a=null;n.e=1;n.next=0;
  });
  for(const {op,n,problem} of todo){
   edges++;let error=problem;
   if(n.committed&n.aborted)error='overlapping commit/abort';
   if(n.a){const a=n.a,bit=1<<id(a.e,a.n,a.p);if(a.e!==n.e||a.n>=n.next||(n.committed|n.aborted)&bit)error='invalid active identity';if(a.ready&&!(n.history&bit))error='ready without matching emission';}
   if(error)return {mode,states:seen.size,edges,error,witness:trace(i,op)};
   const k=key(n);if(!seen.has(k)){seen.set(k,q.length);q.push({s:n,parent:i,op});}
  }
 }
 return {mode,states:seen.size,edges,accepted,rejected,replayed,exhausted,witness:null};
}
const results=["correct","ignore-epoch","ignore-sequence","ignore-peer","accept-duplicate","early-commit"].map(qualify);
if(results[0].witness||results.slice(1).some(x=>!x.witness))throw Error('model qualification failed');
console.log('COHERENCE_ACK_FENCE_PASS '+JSON.stringify(results));
