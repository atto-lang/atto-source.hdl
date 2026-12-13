// Independent FIFO/reference arbitration model and bounded RTL check.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
function step(s,x,mode){
 const c1=x.v1&&(!x.v0||s.p===1),c0=x.v0&&!c1;
 const ov=!x.rst&&s.q!==null, pop=ov&&x.ready, fr=!x.rst&&(s.q===null||pop);
 const a0=c0&&fr,a1=c1&&fr;
 const ready0=a0,ready1=mode==='double-grant'?x.v1&&fr:a1;
 let p=s.p,q=s.q;
 if(x.rst){p=0;q=null;}
 else {
   if(pop)q=null;
   if(a0||a1){q=[a1?1:0,a1?x.d1:x.d0];p=mode==='no-rotation'?s.p:(a1?0:1);}
   else if(mode==='rotate-on-stall'&&(c0||c1))p=1-s.p;
 }
 if(mode==='overwrite-stall'&&!x.rst&&ov&&!x.ready&&(c0||c1))q=[c1?1:0,c1?x.d1:x.d0];
 return {ready0,ready1,ov,out:ov?s.q:null,p,q};
}
function reference(s,x){
 const q=s.q===null?[]:[s.q],ov=!x.rst&&q.length===1;
 const out=ov?q[0]:null;
 if(x.rst)return {ready0:false,ready1:false,ov:false,out:null,p:0,q:null};
 if(ov&&x.ready)q.shift();
 const order=[s.p,1-s.p];
 const selected=q.length===0?order.find(i=>i===0?x.v0:x.v1):undefined;
 if(selected!==undefined)q.push([selected,selected===0?x.d0:x.d1]);
 return {ready0:selected===0,ready1:selected===1,ov,out,p:selected===undefined?s.p:1-selected,q:q[0]??null};
}
function suite(width,mode='correct'){
 const n=2**width;let cases=0;
 const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
 for(const p of [0,1])for(let tag=-1;tag<2*n;tag++){
  const s={p,q:tag===-1?null:[Math.floor(tag/n),tag%n]};
  for(const rst of [false,true])for(const v0 of [false,true])for(const v1 of [false,true])for(const ready of [false,true])
   for(let d0=0;d0<n;d0++)for(let d1=0;d1<n;d1++){
    const x={rst,v0,v1,ready,d0,d1};
    const a=step(s,x,mode),e=reference(s,x);
    if(!equal(a,e))throw Error('ARBITER_REFINEMENT_MISMATCH');
    if(!rst&&v0&&a.ready1){
      const next=step({p:a.p,q:a.q},{rst:false,v0:true,v1:true,ready:true,d0,d1},mode);
      if(!next.ready0)throw Error('ARBITER_REFINEMENT_MISMATCH');
    }
    if(!rst&&v1&&a.ready0){
      const next=step({p:a.p,q:a.q},{rst:false,v0:true,v1:true,ready:true,d0,d1},mode);
      if(!next.ready1)throw Error('ARBITER_REFINEMENT_MISMATCH');
    }
    cases++;
   }
 }
 return cases;
}
function model(){
 const byWidth=[1,2,3,4].map(w=>({width:w,cases:suite(w)}));
 let mutants=0;
 for(const m of ['double-grant','no-rotation','rotate-on-stall','overwrite-stall']){
  let killed=false;try{suite(2,m)}catch(e){if(e.message!=='ARBITER_REFINEMENT_MISMATCH')throw e;killed=true}
  if(!killed)throw Error('surviving mutant '+m);mutants++;
 }
 return {byWidth,mutants};
}
function harness(w){
 return `module formal_top(input clk,rst,valid0,valid1,out_ready,input [${w-1}:0] data0,data1,output ok);
 wire r0,r1,ov,os;
 wire [${w-1}:0] od;
 atto_actor_arbiter2 #(.WIDTH(${w})) dut(.clk(clk),.rst(rst),.valid0(valid0),.valid1(valid1),.data0(data0),.data1(data1),.ready0(r0),.ready1(r1),.out_valid(ov),.out_source(os),.out_data(od),.out_ready(out_ready));
 reg preferred,pending,tag;
 reg [${w-1}:0] payload;
 wire qv=!rst && pending;
 wire free_slot=!rst && (!pending || out_ready);
 wire take0=free_slot && valid0 && (!valid1 || !preferred);
 wire take1=free_slot && valid1 && (!valid0 || preferred);
 assign ok=(r0==take0 && r1==take1 && ov==qv && os==(qv?tag:1'b0) && od==(qv?payload:${w}'d0));
 always @(posedge clk) begin
  if(rst) begin preferred<=0;pending<=0;end
  else begin
   if(qv && out_ready)pending<=0;
   if(take0)begin preferred<=1;pending<=1;tag<=0;payload<=data0;end
   if(take1)begin preferred<=0;pending<=1;tag<=1;payload<=data1;end
  end
 end
 endmodule`;
}
console.log('ARBITER_MODEL_PASS '+JSON.stringify(model()));
if(process.argv.length>3||(process.argv[2]&&process.argv[2]!=='--model-only'))throw Error('usage: node tests/hardware-actor-arbiter-formal.mjs [--model-only]');
if(process.argv[2]!=='--model-only'){
 const dir=mkdtempSync(join(tmpdir(),'atto-arbiter-'));
 const read=p=>readFileSync(fileURLToPath(new URL(p,import.meta.url)),'utf8');
 const rtl=read('../rtl/atto_actor_arbiter2.sv');
 writeFileSync(join(dir,'fifo.sv'),read('../rtl/atto_fifo.sv'));
 function sat(w,mutant=false){
  const source=mutant?rtl.replace("else if (ready0) prefer1 <= 1'b1;","else if (ready0) prefer1 <= 1'b0;"):rtl;
  if(mutant&&source===rtl)throw Error('missing mutation target');
  writeFileSync(join(dir,'arbiter.sv'),source);
  writeFileSync(join(dir,'formal.sv'),harness(w));
  const command='read_verilog -sv fifo.sv arbiter.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; memory_map; opt; dffunmap; check -assert; sat -seq 10 -set-at 1 rst 1 -prove-skip 1 -prove ok 1 '+(mutant?'-falsify':'-verify');
  const run=spawnSync('yosys',['-Q','-T','-p',command],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:16*1024*1024});
  const log=(run.stdout??'')+(run.stderr??'');
  if(run.error||run.status!==0||!log.includes(mutant?'model found: FAIL':'no model found: SUCCESS'))throw Error('missing SAT evidence '+(run.error?.message??log));
  console.log('ARBITER_BOUNDED_SAT '+JSON.stringify({width:w,depth:10,result:mutant?'COUNTEREXAMPLE':'PASS'}));
 }
 try{for(const w of [1,8,32])sat(w);sat(8,true);}finally{rmSync(dir,{recursive:true,force:true});}
}
