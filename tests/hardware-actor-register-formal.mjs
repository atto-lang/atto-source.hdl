// Abstract transactional state model and actual RTL bounded comparison.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
function stateProof(width,fault=null){
  const size=2**width;
  let cases=0;
  for(let value=0;value<size;value++)for(let pending=-1;pending<size;pending++)
    for(const rst of [false,true])for(const valid of [false,true])for(const write of [false,true])for(const ready of [false,true])
      for(let data=0;data<size;data++){
        const replyValid=!rst&&pending!==-1;
        const pop=replyValid&&ready;
        const requestReady=!rst&&(pending===-1||pop);
        const put=valid&&requestReady;
        const expectedValue=rst?0:put&&write?data:value;
        const queue=pending===-1?[]:[pending];
        if(rst)queue.length=0;
        else{if(pop)queue.shift();if(put)queue.push(value);}
        const actualValue=rst?(fault==='ignore-reset'?value:0):((fault==='write-when-blocked'?valid:put)&&write?data:value);
        let actualPending=pending;
        if(rst||pop||(fault==='clear-stall'&&replyValid&&!ready))actualPending=-1;
        if(put)actualPending=fault==='reply-new-value'&&write?data:value;
        if(actualValue!==expectedValue||actualPending!==(queue[0]??-1))throw Error('STATE_REFINEMENT_MISMATCH');
        cases++;
      }
  return cases;
}
function stateModelSuite(){
  const cases=[1,2,3,4].reduce((sum,w)=>sum+stateProof(w),0);
  let mutants=0;
  for(const fault of ['ignore-reset','write-when-blocked','clear-stall','reply-new-value']){
    let killed=false;
    try{stateProof(2,fault);}catch(e){if(e.message!=='STATE_REFINEMENT_MISMATCH')throw e;killed=true;}
    if(!killed)throw Error('surviving mutant '+fault);
    mutants++;
  }
  return {cases,mutants};
}
function reference(w){
  return `module formal_top(input clk,rst,request_valid,request_write,reply_ready,input [${w-1}:0] request_data,output ok);
    wire request_ready,reply_valid;
    wire [${w-1}:0] reply_data;
    atto_actor_register #(.WIDTH(${w})) dut(.clk(clk),.rst(rst),.request_valid(request_valid),.request_write(request_write),.request_data(request_data),.request_ready(request_ready),.reply_valid(reply_valid),.reply_data(reply_data),.reply_ready(reply_ready));
    reg [${w-1}:0] value, response;
    reg pending;
    wire rv=!rst && pending;
    wire rr=!rst && (!pending || reply_ready);
    wire [${w-1}:0] rd=rv?response:${w}'d0;
    assign ok=(request_ready==rr && reply_valid==rv && reply_data==rd);
    always @(posedge clk) begin
      if(rst) begin pending<=0; value<=0; end
      else begin
        if(rv && reply_ready) pending<=0;
        if(rr && request_valid) begin
          pending<=1;
          response<=value;
          if(request_write) value<=request_data;
        end
      end
    end
  endmodule
  `;
}
console.log('ACTOR_REGISTER_MODEL_PASS '+JSON.stringify(stateModelSuite()));
if(process.argv.length>3||(process.argv[2]&&process.argv[2]!=='--model-only'))throw Error('usage: node tests/hardware-actor-register-formal.mjs [--model-only]');
if(process.argv[2]!=='--model-only'){
  const dir=mkdtempSync(join(tmpdir(),'atto-actor-register-'));
  const read=p=>readFileSync(fileURLToPath(new URL(p,import.meta.url)),'utf8');
  const rtl=read('../rtl/atto_actor_register.sv');
  writeFileSync(join(dir,'fifo.sv'),read('../rtl/atto_fifo.sv'));
  function run(w,mutant=false){
    const source=mutant?rtl.replace('accepted && request_write','request_valid && request_write'):rtl;
    if(mutant&&source===rtl)throw Error('missing mutation target');
    writeFileSync(join(dir,'register.sv'),source);
    writeFileSync(join(dir,'formal.sv'),reference(w));
    const command='read_verilog -sv fifo.sv register.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; memory_map; opt; dffunmap; check -assert; sat -seq 10 -set-at 1 rst 1 -prove-skip 1 -prove ok 1 '+(mutant?'-falsify':'-verify');
    const r=spawnSync('yosys',['-Q','-T','-p',command],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:16*1024*1024});
    const log=(r.stdout??'')+(r.stderr??'');
    if(r.error||r.status!==0||!log.includes(mutant?'model found: FAIL':'no model found: SUCCESS'))throw Error('missing SAT evidence: '+(r.error?.message??log));
    console.log('ACTOR_REGISTER_BOUNDED_SAT '+JSON.stringify({width:w,depth:10,mutant,result:mutant?'COUNTEREXAMPLE':'PASS'}));
  }
  try{for(const w of [1,8,32])run(w);run(8,true);}
  finally{rmSync(dir,{recursive:true,force:true});}
}
