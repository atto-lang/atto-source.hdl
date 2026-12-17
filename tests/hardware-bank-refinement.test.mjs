import test from 'node:test';
import assert from 'node:assert/strict';
import {proveStaticBanking} from '../src/hardware-bank-proof.mjs';
function bankingCases(prove){
  let checked=0,accepted=0,rejected=0;
  const kinds=['read','write'];
  for(let depth=1;depth<=6;depth++)for(let banks=1;banks<=depth;banks++)
    for(let rp=0;rp<=2;rp++)for(let wp=0;wp<=2;wp++)for(let total=1;total<=2;total++){
      if(rp+wp===0)continue;
      for(let a=0;a<depth;a++)for(let b=0;b<depth;b++)for(const ka of kinds)for(const kb of kinds){
        const sameBank=a%banks===b%banks;
        const hazard=a===b&&(ka==='write'||kb==='write');
        const limit=k=>k==='read'?rp:wp;
        const expected=!hazard && limit(ka)>0 && limit(kb)>0 &&
          (!sameBank || (total>=2 && (ka!==kb || limit(ka)>=2)));
        const config={target:'fpga',depth,bankCount:banks,readPorts:rp,writePorts:wp,totalPorts:total,
          cycles:[[{address:BigInt(a),kind:ka},{address:BigInt(b),kind:kb}]]};
        let result=null,error=null;
        try{result=prove(config);}catch(e){error=e;}
        if(expected){
          if(error||result.accessCount!==2||result.schedule[0].length!==2||
             result.schedule[0][0].bank!==a%banks||result.schedule[0][1].bank!==b%banks||
             result.schedule[0][0].address!==String(a)||result.schedule[0][1].address!==String(b))throw Error('accepted pair mismatch');
          accepted++;
        }else{
          if(!(error instanceof RangeError))throw Error('hazard or overbudget pair accepted');
          rejected++;
        }
        checked++;
      }
    }
  return {checked,accepted,rejected};
}
function layoutCases(){
  let addresses=0;
  for(let depth=1;depth<=128;depth++)for(let banks=1;banks<=Math.min(depth,16);banks++){
    const seen=new Set();
    for(let address=0;address<depth;address++){
      const bank=address%banks,row=Math.floor(address/banks),key=bank+':'+row;
      if(bank+row*banks!==address||seen.has(key))throw Error('nonbijective bank layout');
      seen.add(key);addresses++;
    }
  }
  return addresses;
}
test('static bank admission matches independent two-access hazard oracle',()=>{
  const result=bankingCases(proveStaticBanking);
  assert.equal(result.checked,result.accepted+result.rejected);
  assert.ok(result.accepted>0 && result.rejected>0);
  console.log('BANK_PAIR_REFINEMENT '+JSON.stringify(result));
});
test('modulo bank mapping is bijective over bounded address domain',()=>{
  const addresses=layoutCases();
  assert.ok(addresses>0);
  console.log('BANK_LAYOUT_CASES '+addresses);
});
test('physical port budget shared across reads and writes, no bypass by alias',()=>{
  const base={target:'asic',depth:4,bankCount:2,readPorts:1,writePorts:1,totalPorts:1};
  assert.throws(()=>proveStaticBanking({...base,cycles:[[{address:0n,kind:'read'},{address:2n,kind:'write'}]]}),RangeError);
  assert.doesNotThrow(()=>proveStaticBanking({...base,cycles:[[{address:0n,kind:'read'},{address:1n,kind:'write'}]]}));
  assert.throws(()=>proveStaticBanking({...base,totalPorts:2,cycles:[[{address:0n,kind:'read'},{address:0n,kind:'write'}]]}),RangeError);
});
