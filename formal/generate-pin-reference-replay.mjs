// Generate exhaustive edge replay from a set-based, independent finite model.
import {writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
const init={phase:0,g:0,issued:0,live:[],closed:0};
const acts=[0,1,2,4,5].map(op=>[op,0,0]);
for(let g=0;g<4;g++)for(let id=0;id<3;id++)acts.push([3,g,id]);
const key=s=>JSON.stringify(s);
function step(s,[op,g,id]){
 const t={...s,live:[...s.live]};
 if(op===0&&s.phase===0&&!s.closed&&s.g<3)Object.assign(t,{phase:1,g:s.g+1,issued:0,live:[]});
 if(op===1&&s.phase===1&&!s.closed&&s.issued<2){t.live.push(s.issued);t.issued++;}
 if(op===2&&s.phase===1)t.phase=2;
 if(op===3&&[1,2].includes(s.phase)&&g===s.g&&s.live.includes(id))t.live=t.live.filter(x=>x!==id);
 if(op===4&&s.phase===2&&s.live.length===0)t.phase=s.g===3?3:0;
 if(op===5)t.closed=1;
 return t;
}
const q=[{s:init,trace:[]}],seen=new Set([key(init)]);
let edges=0,denials=0,depth=0;
const lines=['module tb; reg clk=0, reset=0; reg [2:0] op=0; reg [1:0] tg=0,tid=0; wire [1:0] phase,generation,issued,active; wire closed;',
 '`ifdef MUTANT', 'continuation_pin_reference #(.MUTANT(`MUTANT)) dut(clk,reset,op,tg,tid,phase,generation,issued,active,closed);',
 '`else','continuation_pin_reference dut(clk,reset,op,tg,tid,phase,generation,issued,active,closed);','`endif',
 'task tick; begin #1; clk=1; #1; clk=0; #1; end endtask',
 'task observe(input [1:0] p,g,n,a,input c); begin if ({phase,generation,issued,active,closed} !== {p,g,n,a,c}) $fatal(1,"MODEL_MISMATCH"); end endtask',
 'initial begin'];
const check=s=>`observe(2'd${s.phase},2'd${s.g},2'd${s.issued},2'd${s.live.reduce((m,id)=>m|(1<<id),0)},1'd${s.closed});`;
const drive=([op,g,id])=>`op=3'd${op}; tg=2'd${g}; tid=2'd${id}; tick;`;
for(let i=0;i<q.length;i++){
 const {s,trace}=q[i];depth=Math.max(depth,trace.length);
 for(const a of acts){
  const t=step(s,a);edges++;if(key(s)===key(t))denials++;
  lines.push('reset=1; tick; reset=0;',check(init));
  let state=init;
  for(const prev of trace){state=step(state,prev);lines.push(drive(prev),check(state));}
  lines.push(drive(a),check(t));
  if(!seen.has(key(t))){seen.add(key(t));q.push({s:t,trace:[...trace,a]});}
 }
}
assert.equal(q.length,104);assert.equal(edges,1768);
lines.push(`$display("RTL_PIN_PASS states=${q.length} edges=${edges} stutters=${denials} max_depth=${depth}"); $finish; end endmodule`);
writeFileSync(process.argv[2],lines.join('\n')+'\n');
console.log(`RTL_CORPUS states=${q.length} edges=${edges} stutters=${denials} max_depth=${depth}`);
