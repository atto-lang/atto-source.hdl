import test from 'node:test';
import assert from 'node:assert/strict';
import {proveStaticBanking} from '../src/hardware-bank-proof.mjs';

test('exhaustive ordered two-access schedules match independent pairwise oracle',()=>{
 let checked=0,accepted=0,rejected=0;
 for(let depth=1;depth<=8;depth++)for(let bankCount=1;bankCount<=depth;bankCount++)
 for(let a=0;a<depth;a++)for(let b=0;b<depth;b++)
 for(const k of ['read','write'])for(const l of ['read','write'])
 for(let rd=0;rd<=2;rd++)for(let wr=0;wr<=2;wr++)for(let total=1;total<=2;total++){
  if(!rd&&!wr)continue;
  // Address differences determine same-bank access, independently of the
  // implementation's usage maps. Separate banks consume separate budgets.
  const sameBank=(a-b)%bankCount===0, sameAddr=a===b;
  const valid=!(sameAddr&&(k==='write'||l==='write'))&&
    (sameBank?(Number(k==='read')+Number(l==='read')<=rd&&
      Number(k==='write')+Number(l==='write')<=wr&&total>=2):
      ((k==='read'||l==='read'?rd>=1:true)&&(k==='write'||l==='write'?wr>=1:true)));
  const cfg={target:'fpga',depth,bankCount,readPorts:rd,writePorts:wr,totalPorts:total,
    cycles:[[{address:BigInt(a),kind:k},{address:BigInt(b),kind:l}]]};
  checked++;
  if(!valid){assert.throws(()=>proveStaticBanking(cfg),RangeError);rejected++;continue;}
  const p=proveStaticBanking(cfg);
  assert.equal(p.accessCount,2);
  assert.deepEqual(p.schedule[0],[{bank:a%bankCount,address:String(a),kind:k},
    {bank:b%bankCount,address:String(b),kind:l}]);
  accepted++;
 }
 assert.equal(checked,82944);
 assert.equal(accepted,36180);
 assert.equal(rejected,46764);
});
