// Two cores, two addresses, binary payload, one cache line per core.
// Atomic stable-state MSI; transient messages and timing are excluded.
function explore(fault){
 const I=()=>['I',0,0], init=[[0,0],[0,0],I(),I()];
 const q=[init], keys=new Set([JSON.stringify(init)]);let edges=0;
 for(let i=0;i<q.length;i++)for(let c=0;c<2;c++)for(let op=0;op<7;op++){
  const s=JSON.parse(JSON.stringify(q[i])),[mem,latest]=s,L=s[2+c],P=s[3-c];
  const evict=(l)=>{if(l[0]==='M'&&fault!==1)mem[l[1]]=l[2];l.splice(0,3,...I());};
  const a=op<=2?op-1:Math.floor((op-3)/2),d=(op-3)%2;
  if(op===0)evict(L);
  else{
   if(L[0]!=='I'&&L[1]!==a)evict(L);
   if(op>=3){
    if(P[0]!=='I'&&P[1]===a&&fault!==2)evict(P);
    L.splice(0,3,'M',a,d);latest[a]=d;
   }else{
    if(L[0]==='I'){
     if(P[0]==='M'&&P[1]===a){if(fault!==3)mem[a]=P[2];if(fault!==4)P[0]='S';}
     L.splice(0,3,'S',a,mem[a]);
    }
    if(L[2]!==latest[a])return {fault,edges,violation:'read'};
   }
  }
  edges++;
  for(let k=0;k<2;k++){
   const owners=s.slice(2).filter(l=>l[0]!=='I'&&l[1]===k),dirty=owners.filter(l=>l[0]==='M');
   if((dirty.length&&owners.length!==1)||(!dirty.length&&mem[k]!==latest[k])||owners.some(l=>l[2]!==latest[k]))return {fault,edges,violation:'coherence'};
  }
  const key=JSON.stringify(s);if(!keys.has(key)){keys.add(key);q.push(s);}
 }
 return {fault,states:keys.size,edges};
}
const results=[0,1,2,3,4].map(explore);
if(results[0].violation||results.slice(1).some(r=>!r.violation))throw Error('MSI qualification failed');
console.log('MSI_ATOMIC_MODEL_PASS '+JSON.stringify(results));
