// Independent per-address architectural scoreboard, with directed and random stimuli.
// The same vectors execute on original RTL and the synthesized netlist.
import assert from 'node:assert/strict';
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const rtl=readFileSync(new URL('../rtl/atto_msi_two_address.sv',import.meta.url),'utf8');
function vectors(w){
 let seed=0x8f31e042,latest=[0,0],phase=0,prefer=0,owner=0,addr=0,write=0,held=0;
 let accepted=0,reads=0,writes=0,stalls=0,resets=0,replies=0;
 const rows=[],byAddr=[0,0],byCore=[0,0];
 const next=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed;};
 for(let i=0;i<4096;i++){
  const bits=next()>>>16;
  const rst=Number(i===0||(i>120&&bits%97===0));
  const v0=i<120?1:bits&1,v1=i<120?0:(bits>>>1)&1;
  const w0=i<120?Number(i%24<12):(bits>>>2)&1,w1=(bits>>>3)&1;
  const a0=i<120?Math.floor(i/12)%2:(bits>>>5)&1,a1=(bits>>>6)&1;
  const r=i<120?1:(bits>>>4)&1;
  const d0=next()%2**w,d1=next()%2**w;
  const e0=Number(!rst&&phase===0&&v0&&(!v1||!prefer));
  const e1=Number(!rst&&phase===0&&v1&&(!v0||prefer));
  const rv=Number(!rst&&phase===5);
  rows.push([rst,v0,v1,w0,w1,a0,a1,r,d0,d1,e0,e1,rv,rv?owner:0,rv?addr:0,rv?latest[addr]:0,...latest,addr,phase]);
  if(rst){latest=[0,0];phase=0;prefer=0;owner=0;addr=0;write=0;held=0;resets++;}
  else if(phase===0){if(e0||e1){accepted++;owner=e1;prefer=e0;addr=e1?a1:a0;write=e1?w1:w0;held=e1?d1:d0;byAddr[addr]++;byCore[owner]++;phase=1;}}
  else if(phase===5){if(r){phase=0;replies++;}else stalls++;}
  else {if(phase===4){if(write){latest[addr]=held;writes++;}else reads++;}phase++;}
 }
 for(const [k,v] of Object.entries({accepted,reads,writes,stalls,resets,replies}))assert.ok(v>0,k);
 assert.ok([...byAddr,...byCore].every(x=>x>0));
 return {rows,accepted,reads,writes,stalls,resets,replies,byAddr,byCore};
}
function bench(w,rows){
 const lines=rows.map((a,i)=>{
  const [rst,v0,v1,w0,w1,a0,a1,r,d0,d1,e0,e1,rv,rc,ra,out,last0,last1,addr,phase]=a;
  return `rst=${rst};v0=${v0};v1=${v1};w0=${w0};w1=${w1};a0=${a0};a1=${a1};rr=${r};d0=${w}'d${d0};d1=${w}'d${d1};#2;
 if ({r0,r1,rv,rc,ra,out} !== {1'b${e0},1'b${e1},1'b${rv},1'b${rc},1'b${ra},${w}'d${out}}) $fatal(1,"MSI_TWO_SCOREBOARD response cycle ${i}");
 if (!rst) begin
 if (((c0<=2 && c1<=2) && !(c0==2 && c1!=0 && t0==t1) && !(c1==2 && c0!=0 && t0==t1) &&
 (c0==0 || l0==(t0?${w}'d${last1}:${w}'d${last0})) && (c1==0 || l1==(t1?${w}'d${last1}:${w}'d${last0})) &&
 ((c0==2&&!t0)||(c1==2&&!t1)||(dirty&&!1'b${addr})||m0==${w}'d${last0}) &&
 ((c0==2&&t0)||(c1==2&&t1)||(dirty&&1'b${addr})||m1==${w}'d${last1}) &&
 (!dirty || (3'd${phase}==3 && saved==${w}'d${addr?last1:last0}))) !== 1'b1) $fatal(1,"MSI_TWO_SCOREBOARD coherence cycle ${i}");
 end
 #2;clk=1;#2;clk=0;`;
 }).join('\n');
 return `module tb;
 reg clk=0,rst=1,v0,v1,w0,w1,a0,a1,rr;
 reg [${w-1}:0] d0,d1;
 wire r0,r1,rv,rc,ra,t0,t1,dirty;wire [1:0] c0,c1;
 wire [${w-1}:0] out,l0,l1,m0,m1,saved;
 candidate dut(.clk(clk),.rst(rst),.valid0(v0),.valid1(v1),.write0(w0),.write1(w1),.addr0(a0),.addr1(a1),.data0(d0),.data1(d1),.ready0(r0),.ready1(r1),.rsp_valid(rv),.rsp_core(rc),.rsp_addr(ra),.rsp_data(out),.rsp_ready(rr),.state0(c0),.state1(c1),.tag0(t0),.tag1(t1),.line0(l0),.line1(l1),.backing0(m0),.backing1(m1),.dirty_pending(dirty),.dirty_value(saved));
 initial begin
 ${lines}
 $display("MSI_TWO_SIM_PASS");$finish;
 end endmodule`;
}
const dir=mkdtempSync(join(tmpdir(),'atto-msi-two-netlist-'));
function run(cmd,args,negative=false){
 const r=spawnSync(cmd,args,{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
 const log=(r.stdout??'')+(r.stderr??'');
 if(r.error||r.signal||(negative?(r.status===0||!log.includes('MSI_TWO_SCOREBOARD')):r.status!==0))throw Error(cmd+' '+log);
 return log;
}
try{
 for(const w of [1,8,32]){
  const {rows,...counts}=vectors(w);
  writeFileSync(join(dir,'tb.sv'),bench(w,rows));
  const source=rtl.replace('module atto_msi_two_address','module candidate').replace('parameter integer WIDTH=8','parameter integer WIDTH='+w);
  writeFileSync(join(dir,'rtl.sv'),source);
  run('yosys',['-Q','-T','-p','read_verilog -sv rtl.sv; synth -top candidate; check -assert; write_verilog -noattr net.v']);
  for(const file of ['rtl.sv','net.v']){
   run('iverilog',['-g2012','-s','tb','-o','sim',file,'tb.sv']);
   assert.ok(run('vvp',['sim']).includes('MSI_TWO_SIM_PASS'));
   console.log('MSI_TWO_SIMULATION_PASS '+JSON.stringify({width:w,representation:file,cycles:rows.length,...counts}));
  }
  if(w===8){
   for(const [name,from,to] of [
    ['drop-eviction','if(c0==M)begin if(t0)mem1<=cache0;else mem0<=cache0;end','if(c0==M)begin end'],
    ['wrong-address','if(dirty)begin if(addr)mem1<=saved;else mem0<=saved;end','if(dirty)begin if(addr)mem0<=saved;else mem1<=saved;end']
   ]){
    const mutant=source.replace(from,to);assert.notEqual(mutant,source);
    writeFileSync(join(dir,'mutant.sv'),mutant);
    run('iverilog',['-g2012','-s','tb','-o','sim','mutant.sv','tb.sv']);
    run('vvp',['sim'],true);console.log('MSI_TWO_SIM_MUTANT_DETECTED '+name);
   }
  }
 }
}finally{rmSync(dir,{recursive:true,force:true});}
