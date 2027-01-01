// Simulate the level-alarm pipeline compiled from Atto under random input,
// stalls, failures, restarts and resets. The model handles one message at a
// time and knows nothing about cycles: only the order of messages matters.
// Usage: node tests/actor-pipeline-rtl.mjs GENERATED.sv (needs iverilog)
import {mkdtempSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';

assert(process.argv[2],'generated RTL path required');
const design=resolve(process.argv[2]);
const CYCLES=20000,DRAIN=40;
let seed=7;
const random=n=>{seed=(Math.imul(seed,1103515245)+12345)>>>0;return (seed>>>8)%n;};

// Busy and quiet phases, so that mailboxes both fill up and run dry.
const inputs=[];
for(let k=0;k<CYCLES;k++){
  const phase=Math.floor(k/100)%4,draining=k>=CYCLES-DRAIN;
  inputs.push({
    rst:k===0||!draining&&random(1500)===0,
    valid:!draining&&random(4)<[4,3,1,3][phase],
    // Mostly normal levels; some underflow in Calibrate or overflow in Smooth.
    level:[random(3),random(131),random(131),random(131),random(256)][random(5)],
    take:draining||random(4)<[3,1,4,2][phase],
    restart:[0,1,2].map(()=>draining||random(5)===0),
  });
}
const lines=inputs.map(({rst,valid,level,take,restart})=>
  `rst=${+rst}; in_valid=${+valid}; in_level=${level}; out_ready=${+take}; restart=3'b${[...restart].reverse().map(Number).join('')}; #1;`+
  ` $display("%b %b %0d %0d %b",in_ready,out_valid,out_level,out_number,fault); clk=1; #1; clk=0; #1;`);
const dir=mkdtempSync(join(tmpdir(),'atto-actor-pipeline-'));
let rows;
try{
  const bench=join(dir,'bench.sv'),binary=join(dir,'bench');
  writeFileSync(bench,`module bench;
  reg clk=0,rst=1,in_valid=0,out_ready=0;
  reg [7:0] in_level=0; reg [2:0] restart=0;
  wire in_ready,out_valid; wire [7:0] out_level; wire [15:0] out_number; wire [2:0] fault;
  ores_level_alarm dut(.clk(clk),.rst(rst),.in_valid(in_valid),.in_level(in_level),.in_ready(in_ready),
    .out_valid(out_valid),.out_level(out_level),.out_number(out_number),.out_ready(out_ready),
    .fault_0(fault[0]),.restart_0(restart[0]),.fault_1(fault[1]),.restart_1(restart[1]),
    .fault_2(fault[2]),.restart_2(restart[2]));
  initial begin
${lines.join('\n')}
    $finish;
  end
endmodule
`);
  execFileSync('iverilog',['-g2012','-o',binary,bench,design],{stdio:'inherit'});
  rows=execFileSync('vvp',['-n',binary],{encoding:'utf8',maxBuffer:1<<26}).split('\n').filter(l=>/^[01] /.test(l));
}finally{rmSync(dir,{recursive:true,force:true});}
assert.equal(rows.length,CYCLES);

let previous,alarms,expected,held,was;
const reset=()=>{previous=0;alarms=0;expected=[];held=null;was=[0,0,0];};
reset();
const failures=[0,0,0],seen=[0,0,0];
let sent=0,received=0,stalls=0,full=0;
// One message through all three stages.
function accept(reading){
  if(reading<3){failures[0]++;return;}
  const level=reading-3,sum=previous+level;
  if(sum>255){failures[1]++;return;}
  previous=level;
  if(sum>100)expected.push(`${sum} ${++alarms}`);
}
rows.forEach((row,k)=>{
  const [ready,valid,level,number,faults]=row.split(' '),{rst,valid:offered,level:reading,take}=inputs[k];
  const at=`cycle ${k}: ${row}`;
  if(rst){
    assert.equal(`${ready}${valid}${faults}`,'00000',at);
    // A failure or message still inside the pipeline ends with the reset.
    for(const s of [0,1,2])failures[s]=seen[s];
    reset();
    return;
  }
  [...faults].reverse().forEach((f,s)=>{if(+f&&!was[s])seen[s]++;was[s]=+f;});
  const output=valid==='1'?`${level} ${number}`:null;
  if(held!==null)assert.equal(output,held,`a waiting message changed, ${at}`);
  held=output!==null&&!take?output:null;
  if(held!==null)stalls++;
  if(output!==null&&take){
    assert.equal(output,expected.shift(),`lost, repeated or reordered, ${at}`);
    received++;
  }
  if(ready==='0')full++;
  if(ready==='1'&&offered){accept(reading);sent++;}
});
assert.deepEqual(expected,[],'messages left after draining');
assert.deepEqual(seen,failures,'every failure raises fault once');
assert(sent>3000&&received>500&&stalls>500&&full>500&&seen[0]>100&&seen[1]>20,
  `traffic must reach every condition: ${JSON.stringify({sent,received,stalls,full,seen})}`);
console.log(`ACTOR_PIPELINE_SIM_PASS: ${CYCLES} cycles; ${sent} sent, ${received} received, ${stalls} stalled, ${seen[0]+seen[1]} failures`);
