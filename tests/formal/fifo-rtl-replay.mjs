import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {stepFifo} from './fifo.mjs';
import {requireYosysSatResult} from '../../src/formal-proof-result.mjs';

const caps=[1,2,3,4,8,16];
const widths=[8,32];
function vectors(capacity,width){
  const initial=()=>({capacity,head:0,count:0,memory:Array(capacity).fill(0)});
  let state=initial(),queue=[],rng=0x12345678;
  const rows=[];let exchange=0,stall=0,resetNonempty=0;
  const emit=(rst,valid,ready,input)=>{
    let expected;
    if(rst){if(queue.length)resetNonempty++;state=initial();queue=[];expected=[0,0,0];}
    else{
      const got=stepFifo(state,{valid,ready,input});
      const pop=queue.length>0&&ready,put=valid&&(queue.length<capacity||pop);
      expected=[Number(queue.length<capacity||pop),Number(queue.length>0),queue[0]??0];
      assert.deepEqual([Number(got.inReady),Number(got.outValid),got.out??0],expected);
      if(queue.length===capacity&&pop&&put)exchange++;
      if(queue.length>0&&!ready)stall++;
      if(pop)queue.shift();if(put)queue.push(input);
      state=got.state;
      assert.deepEqual(Array.from({length:state.count},(_,i)=>state.memory[(state.head+i)%capacity]),queue);
    }
    rows.push([Number(rst),Number(valid),Number(ready),input,...expected]);
  };
  const data=i=>width===8?i&255:i>>>0;
  emit(true,true,true,data(0));
  for(let i=0;i<capacity;i++)emit(false,true,false,data(i+1));
  emit(false,true,false,data(99));
  for(let i=0;i<3*capacity;i++)emit(false,true,true,data(100+i));
  emit(true,true,true,data(7));
  emit(false,false,true,0);
  for(let i=0;i<capacity;i++)emit(false,true,false,data(i+11));
  for(let i=0;i<capacity+1;i++)emit(false,false,true,0);
  for(let i=0;i<1024;i++){
    rng=(Math.imul(rng,1664525)+1013904223)>>>0;
    emit(i%127===126,Boolean(rng&0x10000),Boolean(rng&0x20000),data(rng));
  }
  assert.ok(exchange>=3*capacity&&stall>0&&resetNonempty>0);
  return {rows,exchange,stall,resetNonempty};
}
function bench(c,w,rows){
  const drives=rows.map(([rst,v,r,d,ir,ov,od],i)=>
    `rst=${rst}; in_valid=${v}; out_ready=${r}; in_data=${w}'d${d}; #1; `+
    `if (in_ready !== 1'b${ir} || out_valid !== 1'b${ov} || out_data !== ${w}'d${od}) $fatal(1,"cycle ${i}"); `+
    `clk=1; #1; clk=0; #1;`).join('\n');
  return `module tb; reg clk=0,rst,in_valid,out_ready; reg [${w-1}:0] in_data; wire in_ready,out_valid; wire [${w-1}:0] out_data;\n`+
    `atto_fifo #(.CAPACITY(${c}),.DATA_WIDTH(${w})) dut(clk,rst,in_valid,in_data,in_ready,out_valid,out_data,out_ready);\n`+
    `initial begin\n${drives}\n$display("FIFO_SIM_PASS cycles=${rows.length}"); $finish; end endmodule\n`;
}
const profiles=caps.flatMap(c=>widths.map(w=>({c,w,...vectors(c,w)})));
const cycles=profiles.reduce((n,p)=>n+p.rows.length,0);
assert.equal(profiles.length,12);
assert.equal(cycles,12756);
assert.equal(profiles.reduce((n,p)=>n+p.exchange,0),1066);
assert.equal(profiles.reduce((n,p)=>n+p.stall,0),5258);
console.log('FIFO_VECTOR_INVENTORY',JSON.stringify({profiles:profiles.length,cycles,exchanges:profiles.reduce((n,p)=>n+p.exchange,0),stalls:profiles.reduce((n,p)=>n+p.stall,0)}));
if(process.argv.includes('--vectors-only')) process.exit(0);
const dir=mkdtempSync(join(tmpdir(),'atto-fifo-rtl-'));
const rtl=readFileSync(new URL('../../rtl/atto_fifo.sv',import.meta.url),'utf8');
const miter=readFileSync(new URL('./fifo-miter.sv',import.meta.url),'utf8');
const run=(tool,args,timeout=120000)=>spawnSync(tool,args,{cwd:dir,encoding:'utf8',timeout,maxBuffer:32*1024*1024,env:{...process.env,LC_ALL:'C'}});
const clean=(r,label)=>{if(r.status!==0||r.signal||r.error)throw Error(label+': '+String(r.error??r.stderr??r.status));};
try{
  writeFileSync(join(dir,'fifo.sv'),rtl);writeFileSync(join(dir,'miter.sv'),miter);
  for(const {c,w,rows} of profiles){
    writeFileSync(join(dir,'tb.sv'),bench(c,w,rows));
    clean(run('iverilog',['-g2012','-s','tb','-o','sim','fifo.sv','tb.sv']),`compile c${c} w${w}`);
    const r=run('vvp',['sim']);clean(r,`simulate c${c} w${w}`);
    assert.equal(r.stdout.split(/\r?\n/).filter(l=>l===`FIFO_SIM_PASS cycles=${rows.length}`).length,1);
    console.log(`FIFO_RTL_SIM_PASS capacity=${c} width=${w} cycles=${rows.length}`);
    const synth=`read_verilog -sv fifo.sv; chparam -set CAPACITY ${c} -set DATA_WIDTH ${w} atto_fifo; synth -top atto_fifo; check -assert; write_verilog -noattr netlist.sv`;
    clean(run('yosys',['-Q','-T','-p',synth]),`synthesize c${c} w${w}`);
    console.log(`FIFO_SYNTH_PASS capacity=${c} width=${w}`);
    // Parameter specialization is already fixed in the synthesized netlist.
    writeFileSync(join(dir,'tb.sv'),bench(c,w,rows).replace(` #(.CAPACITY(${c}),.DATA_WIDTH(${w}))`,''));
    clean(run('iverilog',['-g2012','-s','tb','-o','sim','netlist.sv','tb.sv']),`netlist compile c${c} w${w}`);
    const nr=run('vvp',['sim']);clean(nr,`netlist simulate c${c} w${w}`);
    assert.equal(nr.stdout.split(/\r?\n/).filter(l=>l===`FIFO_SIM_PASS cycles=${rows.length}`).length,1);
    console.log(`FIFO_NETLIST_SIM_PASS capacity=${c} width=${w} cycles=${rows.length}`);
  }
  const prove=(c,seq,equivalent)=>{
    const seconds=c===8?570:100;
    console.log(`FIFO_SAT_START capacity=${c} depth=${seq} equivalent=${equivalent} budget_seconds=${seconds}`);
    const script=`read_verilog -sv fifo.sv miter.sv; chparam -set CAPACITY ${c} -set DATA_WIDTH 2 fifo_miter; prep -top fifo_miter -flatten; memory_map; opt; sat ${equivalent?'-verify':'-falsify'} -timeout ${seconds} -seq ${seq} -set-at 1 rst 1 -set-init-zero -set-def-inputs -prove ok 1`;
    requireYosysSatResult(run('yosys',['-Q','-T','-p',script],(seconds+30)*1000),equivalent,`FIFO c${c} seq${seq}`);
    console.log(`FIFO_SAT_PASS capacity=${c} depth=${seq} equivalent=${equivalent}`);
  };
  for(const c of [1,2,3,4])prove(c,2*c+4,true);
  const mutant=rtl.replace('(count != LIMIT || pop)','(count != LIMIT)');
  assert.notEqual(mutant,rtl);writeFileSync(join(dir,'fifo.sv'),mutant);prove(2,8,false);
  const mutant2=rtl.replace('storage[tail] <= in_data;','storage[head] <= in_data;');
  assert.notEqual(mutant2,rtl);writeFileSync(join(dir,'fifo.sv'),mutant2);prove(3,10,false);
  writeFileSync(join(dir,'fifo.sv'),rtl);prove(8,20,true);
  console.log('FIFO_RTL_PASS rtl_profiles=12 netlist_profiles=12 bounded_proofs=5 mutants=2');
}finally{rmSync(dir,{recursive:true,force:true});}
