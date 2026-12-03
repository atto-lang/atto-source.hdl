import test from 'node:test';
import assert from 'node:assert/strict';
import {stepFifo} from './fifo.mjs';

test('reachable ring states refine an independent abstract queue',()=>{
  let states=0,transitions=0,fullExchange=0,stalled=0;
  for(const capacity of [1,2,3,4]){
    const initial={capacity,head:0,count:0,memory:Array(capacity).fill(0)};
    const pending=[[initial,[]]],seen=new Set();
    for(let cursor=0;cursor<pending.length;cursor++){
      const [state,queue]=pending[cursor];
      const key=JSON.stringify(state);
      if(seen.has(key))continue;
      seen.add(key);states++;
      for(const valid of [false,true])for(const ready of [false,true])for(const input of [0,1]){
        const got=stepFifo(state,{valid,ready,input});
        const outValid=queue.length>0;
        const pop=outValid&&ready;
        const inReady=queue.length<capacity||pop;
        const put=valid&&inReady;
        const next=queue.slice();
        if(pop)next.shift();
        if(put)next.push(input);
        assert.deepEqual([got.outValid,got.out,got.inReady,got.pop,got.put],
          [outValid,outValid?queue[0]:null,inReady,pop,put]);
        assert.equal(got.state.count,next.length);
        assert.deepEqual(Array.from({length:got.state.count},(_,i)=>
          got.state.memory[(got.state.head+i)%capacity]),next);
        assert.ok(got.state.head>=0&&got.state.head<capacity);
        if(queue.length===capacity&&put&&pop)fullExchange++;
        if(outValid&&!ready){stalled++;assert.equal(got.state.memory[got.state.head],queue[0]);}
        transitions++;
        pending.push([got.state,next]);
      }
    }
  }
  console.log({states,transitions,fullExchange,stalled});
  assert.deepEqual([states,transitions,fullExchange,stalled],[444,3552,196,1384]);
});
