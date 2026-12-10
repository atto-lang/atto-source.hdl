// Independent architectural scoreboard applied to RTL and synthesized netlist.
// Deterministic directed and seeded-random requests, reset and backpressure.
import assert from 'node:assert/strict';
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
const rtl=readFileSync(fileURLToPath(new URL('../rtl/atto_msi_pair.sv',import.meta.url)),'utf8');
function vectors(w){
 let seed=0x12345678,latest=0,phase=0,prefer=0,owner=0,write=0,held=0;
 let accepted=0,reads=0,writes=0,stalls=0,resets=0,replies=0;
 const rows=[],mask=2**w-1;
 const next=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed;};
 for(let i=0;i<4096;i++){
  const bits=next()>>>16;
  const rst=Number(i===0||(i>80&&bits%97===0));
  const v0=i<80?1:bits&1,v1=i<80?1:(bits>>>1)&1;
  const w0=i<80?Number(i<16||i>=48):(bits>>>2)&1;
  const w1=i<80?Number(i>=32&&i<48):(bits>>>3)&1;
  const r=i<80?Number(i%9!==0):(bits>>>4)&1;
  const d0=next()%(mask+1),d1=next()%(mask+1);
  const a0=Number(!rst&&phase===0&&v0&&(!v1||!prefer));
  const a1=Number(!rst&&phase===0&&v1&&(!v0||prefer));
  const rv=Number(!rst&&phase===4);
  rows.push([rst,v0,v1,w0,w1,r,d0,d1,a0,a1,rv,rv?owner:0,rv?latest:0,latest]);
  if(rst){latest=0;phase=0;prefer=0;owner=0;write=0;held=0;resets++;}
  else if(phase===0){if(a0||a1){accepted++;owner=a1;prefer=a0;write=a1?w1:w0;held=a1?d1:d0;phase=1;}}
  else if(phase===4){if(r){phase=0;replies++;}else stalls++;}
  else {if(phase===3){if(write){latest=held;writes++;}else reads++;}phase++;}
 }
 for(const [k,v] of Object.entries({accepted,reads,writes,stalls,resets,replies}))assert.ok(v>0,k);
 return {rows,accepted,reads,writes,stalls,resets,replies};
}
function bench(w,rows){
 const lines=rows.map((a,i)=>{
  const [rst,v0,v1,w0,w1,r,d0,d1,a0,a1,rv,rc,out,last]=a;
  return `rst=${rst};v0=${v0};v1=${v1};w0=${w0};w1=${w1};rr=${r};d0=${w}'d${d0};d1=${w}'d${d1};#2;
 if ({r0,r1,rv,rc,out} !== {1'b${a0},1'b${a1},1'b${rv},1'b${rc},${w}'d${out}}) $fatal(1,"MSI_SCOREBOARD cycle ${i}");
 if (!rst && ((c0>2 || c1>2) || (c0==2 && c1!=0) || (c1==2 && c0!=0) || (c0!=0 && l0!==${w}'d${last}) || (c1!=0 && l1!==${w}'d${last}) || (c0!=2 && c1!=2 && !dirty && mem!==${w}'d${last}) || (dirty && saved!==${w}'d${last}))) $fatal(1,"MSI_SCOREBOARD coherence cycle ${i}");
 #2;clk=1;#2;clk=0;`;
 }).join('\n');
 return `module tb;
 reg clk=0,rst=1,v0,v1,w0,w1,rr;
 reg [${w-1}:0] d0,d1;
 wire r0,r1,rv,rc,dirty;wire [1:0] c0,c1;
 wire [${w-1}:0] out,l0,l1,mem,saved;
 candidate dut(.clk(clk),.rst(rst),.valid0(v0),.valid1(v1),.write0(w0),.write1(w1),.data0(d0),.data1(d1),.ready0(r0),.ready1(r1),.rsp_valid(rv),.rsp_core(rc),.rsp_data(out),.rsp_ready(rr),.state0(c0),.state1(c1),.line0(l0),.line1(l1),.backing(mem),.dirty_pending(dirty),.dirty_value(saved));
 initial begin
 ${lines}
 $display("MSI_SIM_PASS");$finish;
 end endmodule`;
}
const dir=mkdtempSync(join(tmpdir(),'atto-msi-netlist-'));
function run(cmd,args,negative=false){
 const r=spawnSync(cmd,args,{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
 const log=(r.stdout??'')+(r.stderr??'');
 if(r.error||r.signal|| (negative?(r.status===0||!log.includes('MSI_SCOREBOARD')):r.status!==0))throw Error(cmd+' '+log);
 return log;
}
try{
 for(const w of [1,8,32]){
  const {rows,...counts}=vectors(w);
  writeFileSync(join(dir,'tb.sv'),bench(w,rows));
  const source=rtl.replace('module atto_msi_pair','module candidate').replace('parameter integer WIDTH=8','parameter integer WIDTH='+w);
  writeFileSync(join(dir,'rtl.sv'),source);
  run('yosys',['-Q','-T','-p','read_verilog -sv rtl.sv; synth -top candidate; check -assert; write_verilog -noattr net.v']);
  for(const file of ['rtl.sv','net.v']){
   run('iverilog',['-g2012','-s','tb','-o','sim',file,'tb.sv']);
   assert.ok(run('vvp',['sim']).includes('MSI_SIM_PASS'));
   console.log('MSI_SIMULATION_PASS '+JSON.stringify({width:w,representation:file,cycles:rows.length,...counts}));
  }
  if(w===8){
   const mutant=source.replace('if(dirty)mem<=saved;','if(dirty)mem<=0;');
   assert.notEqual(mutant,source);writeFileSync(join(dir,'mutant.sv'),mutant);
   run('iverilog',['-g2012','-s','tb','-o','sim','mutant.sv','tb.sv']);
   run('vvp',['sim'],true);console.log('MSI_SIM_MUTANT_DETECTED drop-writeback');
  }
 }
}finally{rmSync(dir,{recursive:true,force:true});}
