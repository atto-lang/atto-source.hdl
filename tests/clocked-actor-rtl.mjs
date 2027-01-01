// Simulate an accumulator actor compiled from Atto: the proposal's worked
// trace, then random traffic against a sequential model.
// Usage: node tests/clocked-actor-rtl.mjs GENERATED.sv CAPACITY (needs iverilog)
import {mkdtempSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';

assert(process.argv[2],'generated RTL path required');
const design=resolve(process.argv[2]),capacity=Number(process.argv[3]);
assert(capacity>=1);
const MAX=(1n<<63n)-1n,MIN=-(1n<<63n);
const hex=v=>"64'h"+BigInt.asUintN(64,v).toString(16);

let s;
const reset=()=>{s={mail:[],total:0n,reply:null,stopped:false};};
const lines=[];
// One cycle: drive inputs, check outputs just before the edge, then step.
function cycle({rst=false,amount=null,take=true,restart=false}){
  const ready=!rst&&s.mail.length<capacity;
  lines.push(`rst=${+rst}; in_valid=${+(amount!==null)}; in_amount=${hex(amount??0n)}; out_ready=${+take}; restart=${+restart}; #1;`,
    `check(1'b${+ready},1'b${+(!rst&&s.reply!==null)},1'b${+(s.reply?.error??false)},${hex(s.reply?.value??0n)},1'b${+(!rst&&s.stopped)});`,
    'clk=1; #1; clk=0; #1;');
  const seen={ready,queued:s.mail.length,total:s.total,reply:s.reply,stopped:s.stopped};
  if(rst){reset();return seen;}
  const stopped=s.stopped;
  if(take)s.reply=null;
  if(stopped&&restart)s.stopped=false;
  if(s.mail.length&&!stopped&&s.reply===null){
    const sum=s.total+s.mail.shift(),error=sum>MAX||sum<MIN;
    if(error)s.stopped=true;else s.total=sum;
    s.reply={error,value:error?0n:sum};
  }
  if(ready&&amount!==null)s.mail.push(amount);
  return seen;
}
reset();
lines.push('rst=1; #1; clk=1; #1; clk=0; #1;');
if(capacity===2){
  // The trace in atto-spec proposals/clocked-hardware-actors-v1.md, section 5,
  // with amounts that overflow int instead of u8.
  const big=MAX-55n;
  const trace=[[big],[100n],[5n],[],[null,true],[],[]].map(([amount=null,restart=false])=>cycle({amount,restart}));
  assert.deepEqual(trace.map(t=>[t.queued,t.total,t.reply&&(t.reply.error?'error':t.reply.value),t.stopped]),[
    [0,0n,null,false],[1,0n,null,false],[1,big,big,false],[1,big,'error',true],
    [1,big,null,true],[1,big,null,false],[0,big+5n,big+5n,false]]);
}
let seed=1;
const random=n=>{seed=(Math.imul(seed,1103515245)+12345)>>>0;return (seed>>>8)%n;};
let failures=0,replies=0,full=0;
for(let k=0;k<4000;k++){
  const amounts=[1n,-1n,MAX,MIN,MAX/2n,MIN/2n,BigInt(random(1000))];
  const t=cycle({rst:random(200)===0,amount:random(3)?amounts[random(amounts.length)]:null,
    take:random(3)!==0,restart:random(4)===0});
  failures+=t.stopped;replies+=t.reply!==null;full+=t.queued===capacity;
}
assert(failures>50&&replies>50&&full>50,'random traffic must reach every condition');
const dir=mkdtempSync(join(tmpdir(),'atto-clocked-actor-'));
try{
  writeFileSync(join(dir,'tb.sv'),`module tb;
reg clk=0,rst=1,in_valid=0,out_ready=0,restart=0; reg [63:0] in_amount=0;
wire in_ready,out_valid,out_error,fault; wire [63:0] out_reply;
ores_Accumulator d(.clk(clk),.rst(rst),.in_valid(in_valid),.in_amount(in_amount),.in_ready(in_ready),
 .out_valid(out_valid),.out_error(out_error),.out_reply(out_reply),.out_ready(out_ready),.fault(fault),.restart(restart));
integer n=0;
task check(input r,input v,input e,input [63:0] x,input f); begin
 if({in_ready,out_valid,out_error,out_reply,fault}!=={r,v,e,x,f})$fatal(1,"cycle %0d",n);
 n=n+1; end endtask
initial begin
${lines.join('\n')}
$display("SIM_DONE"); $finish; end endmodule
`);
  execFileSync('iverilog',['-g2012','-s','tb','-o',join(dir,'sim'),design,join(dir,'tb.sv')],{stdio:'inherit'});
  assert.match(execFileSync('vvp',[join(dir,'sim')],{encoding:'utf8',timeout:60000}),/^SIM_DONE$/m);
  console.log(`CLOCKED_ACTOR_SIM_PASS: capacity ${capacity}; ${capacity===2?'worked trace and ':''}4000 random cycles`);
}finally{rmSync(dir,{recursive:true,force:true});}
