// Simulate an actor that answers each pair of numbers with their checked product,
// quotient or remainder.
// Usage: node tests/multiply-actor-rtl.mjs GENERATED.sv TYPE [CYCLES [OPERATION]] (needs iverilog)
// TYPE is an Atto type such as i16. The actor must be `Scaler`, with message
// fields `a` and `b`, and turns of CYCLES cycles (1 if absent).
// OPERATION is `*` (if absent), `div_trunc` or `rem`.
import {mkdtempSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';

assert(process.argv[2],'generated RTL path required');
const design=resolve(process.argv[2]),type=process.argv[3],cycles=Number(process.argv[4]??1);
assert.match(type,/^[iu](8|16|32|64)$/);
assert(Number.isInteger(cycles)&&cycles>=1&&cycles<=1024,'1 to 1024 cycles');
const operation=process.argv[5]??'*';
// The exact result, or null for a zero divisor. BigInt division rounds toward zero.
const exact={'*':(a,b)=>a*b,div_trunc:(a,b)=>b===0n?null:a/b,rem:(a,b)=>b===0n?null:a%b}[operation];
assert(exact,'unknown operation');
const bits=Number(type.slice(1)),signed=type[0]==='i';
const MIN=signed?-(1n<<BigInt(bits-1)):0n,MAX=(1n<<BigInt(bits-signed))-1n;
const fits=v=>v>=MIN&&v<=MAX;
const hex=v=>`${bits}'h${BigInt.asUintN(bits,v).toString(16)}`;

let seed=1;
const random=()=>{seed=(Math.imul(seed,1103515245)+12345)>>>0;return seed>>>8;};
const value=()=>{
  const raw=BigInt(random())<<48n^BigInt(random())<<24n^BigInt(random());
  const v=signed?BigInt.asIntN(bits,raw):BigInt.asUintN(bits,raw);
  return v>>BigInt(random()%bits);
};
const edges=[MIN,MIN+1n,-2n,-1n,0n,1n,2n,MAX-1n,MAX].filter(fits);
const pairs=edges.flatMap(a=>edges.map(b=>[a,b]));
// A 64-bit division has the most gates and the longest turns to simulate.
const samples=bits<=16?2000:operation!=='*'&&bits===64?60:500;
for(let k=0;k<samples;k++){
  const a=value();
  pairs.push([a,value()]);
  // The largest factor that fits, and its neighbours.
  if(operation!=='*')pairs.push([a,a],[a,a-1n],[a,a+1n],[a,0n]);
  else if(a!==0n)for(const d of [-1n,0n,1n])pairs.push([a,(random()%2?MAX:MIN)/a+d]);
}
let faults=0;
const lines=pairs.filter(([,b])=>fits(b)).map(([a,b])=>{
  const result=exact(a,b),error=result===null||!fits(result);faults+=error;
  return `send(${hex(a)},${hex(b)},1'b${+error},${hex(error?0n:result)});`;
});
assert(faults>lines.length/10&&faults<lines.length*9/10,'both outcomes must be common');
const dir=mkdtempSync(join(tmpdir(),'atto-multiply-actor-'));
try{
  writeFileSync(join(dir,'tb.sv'),`module tb;
reg clk=0,rst=1,in_valid=0,out_ready=0,restart=0; reg [${bits-1}:0] in_a=0,in_b=0;
wire in_ready,out_valid,out_error,fault; wire [${bits-1}:0] out_reply;
ores_Scaler d(.clk(clk),.rst(rst),.in_valid(in_valid),.in_a(in_a),.in_b(in_b),.in_ready(in_ready),
 .out_valid(out_valid),.out_error(out_error),.out_reply(out_reply),.out_ready(out_ready),.fault(fault),.restart(restart));
integer n=0;
task tick; begin #1 clk=1; #1 clk=0; #1; end endtask
// Accept a message, take its turn, then take the reply and restart.
task send(input [${bits-1}:0] a,input [${bits-1}:0] b,input e,input [${bits-1}:0] x); begin
 if({in_ready,out_valid,fault}!==3'b100)$fatal(1,"message %0d: not idle",n);
 in_a=a; in_b=b; in_valid=1; tick; in_valid=0;
 repeat(${cycles-1})begin tick; if({out_valid,fault}!==2'b00)$fatal(1,"message %0d: too early",n); end
 tick;
 if({out_valid,out_error,out_reply,fault}!=={1'b1,e,x,e})
  $fatal(1,"message %0d: %h and %h gave %h, error %b",n,a,b,out_reply,out_error);
 out_ready=1; restart=1; tick; out_ready=0; restart=0; n=n+1; end endtask
initial begin
tick; rst=0; #1;
${lines.join('\n')}
$display("SIM_DONE"); $finish; end endmodule
`);
  execFileSync('iverilog',['-g2012','-s','tb','-o',join(dir,'sim'),design,join(dir,'tb.sv')],{stdio:'inherit'});
  assert.match(execFileSync('vvp',[join(dir,'sim')],{encoding:'utf8',timeout:600000}),/^SIM_DONE$/m);
  console.log(`MULTIPLY_ACTOR_SIM_PASS: ${type} ${operation}, ${cycles} cycle(s); ${lines.length} results, ${faults} of them faults`);
}finally{rmSync(dir,{recursive:true,force:true});}
