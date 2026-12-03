// Executable reference for a synchronous ready/valid FIFO, not production RTL.
// No empty fallthrough; a full FIFO may accept only when it also dequeues.
export function stepFifo(state, {valid, ready, input}) {
  const {capacity, head, count, memory}=state;
  const outValid=count>0;
  const out=outValid?memory[head]:null;
  const pop=outValid&&ready;
  const inReady=count<capacity||pop;
  const put=valid&&inReady;
  const nextMemory=memory.slice();
  if(put)nextMemory[(head+count)%capacity]=input;
  return {outValid,out,inReady,pop,put,state:{capacity,
    head:pop?(head+1)%capacity:head,count:count+Number(put)-Number(pop),memory:nextMemory}};
}
