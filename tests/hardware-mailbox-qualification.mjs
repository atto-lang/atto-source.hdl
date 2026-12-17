// Bounded mailbox qualification: host model, RTL and synthesized netlist are separate evidence.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
function qualifyModel(cap) {
  const initial={head:0,tail:0,count:0,storage:Array(cap).fill(null),queue:[]};
  const pending=[initial],seen=new Set([JSON.stringify(initial)]);
  let transitions=0;
  for(let at=0;at<pending.length;at++){
    const s=pending[at];
    for(const rst of [false,true])for(const valid of [false,true])for(const ready of [false,true])for(const data of [0,1]){
      const ov=!rst&&s.count!==0, pop=ov&&ready;
      const ir=!rst&&(s.count!==cap||pop), put=ir&&valid;
      const qv=!rst&&s.queue.length>0, qp=qv&&ready;
      const qr=!rst&&(s.queue.length<cap||qp);
      if(ov!==qv||ir!==qr||(ov&&s.storage[s.head]!==s.queue[0]))throw Error("interface mismatch");
      const n={head:s.head,tail:s.tail,count:s.count,storage:s.storage.slice(),queue:s.queue.slice()};
      if(rst){Object.assign(n,{head:0,tail:0,count:0,storage:Array(cap).fill(null),queue:[]});}
      else{
        if(pop){n.storage[n.head]=null;n.head=(n.head+1)%cap;n.count--;}
        if(put){n.storage[n.tail]=data;n.tail=(n.tail+1)%cap;n.count++;}
        if(qp)n.queue.shift();
        if(qr&&valid)n.queue.push(data);
      }
      if(n.count!==n.queue.length||n.count<0||n.count>cap||n.tail!==(n.head+n.count)%cap)throw Error("conservation");
      for(let i=0;i<n.count;i++)if(n.storage[(n.head+i)%cap]!==n.queue[i])throw Error("order");
      transitions++;
      const key=JSON.stringify(n);
      if(!seen.has(key)){seen.add(key);pending.push(n);}
    }
  }
  return {capacity:cap,states:seen.size,transitions};
}
function vectors(cap,width) {
  const q=[], rows=[];
  const mask=(1n<<BigInt(width))-1n;
  function step(rst,valid,ready,data){
    data=BigInt(data)&mask;
    const ov=!rst&&q.length>0,pop=ov&&ready,ir=!rst&&(q.length<cap||pop);
    rows.push({rst,valid,ready,data,ov,ir,out:ov?q[0]:0n});
    if(rst)q.length=0;
    else {if(pop)q.shift();if(valid&&ir)q.push(data);}
  }
  step(true,false,false,0);
  for(let round=0;round<4;round++){
    for(let i=0;i<cap;i++)step(false,true,false,i+1+round);
    for(let i=0;i<4;i++)step(false,true,false,99);
    for(let i=0;i<cap*3;i++)step(false,true,true,0x80+i+round);
    if(round%2===0){step(true,true,true,255);step(false,false,true,0);}
    else for(let i=0;i<cap+2;i++)step(false,false,true,0);
  }
  let seed=0x12345678^cap^width;
  function random(){seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed;}
  for(let i=0;i<512;i++){const a=random()>>>16;step((a&63)===0,(a&64)!==0,(a&128)!==0,random());}
  for(let i=0;i<cap+2;i++)step(false,false,true,0);
  return rows;
}
const capacities=[1,2,3,4,5,8];
const models=capacities.map(qualifyModel);
console.log('MAILBOX_MODEL_PASS '+JSON.stringify(models));
if(process.argv.length>3 || (process.argv[2] && process.argv[2]!=='--model-only'))throw Error('usage: node tests/hardware-mailbox-qualification.mjs [--model-only]');
if(process.argv[2]!=='--model-only'){
  const dir=mkdtempSync(join(tmpdir(),'atto-mailbox-'));
  const rtl=readFileSync(fileURLToPath(new URL('../rtl/atto_fifo.sv',import.meta.url)),'utf8');
  function run(cmd,args,expectMismatch=false){
    const r=spawnSync(cmd,args,{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:8*1024*1024});
    const log=(r.stdout??'')+(r.stderr??'');
    if(expectMismatch){
      if(r.error||r.signal||r.status!==1||!log.includes('MAILBOX_TRACE_MISMATCH'))throw Error('mutation did not fail for the expected reason: '+log);
    }else if(r.error||r.status!==0)throw Error(cmd+' failed: '+(r.error?.message??log));
    return log;
  }
  let designs=0,cycles=0;
  try{
    for(const capacity of capacities)for(const width of [1,8,32]){
      const rows=vectors(capacity,width);
      const ports='input wire clk,rst,in_valid,out_ready, input wire ['+(width-1)+':0] in_data, output wire in_ready,out_valid, output wire ['+(width-1)+':0] out_data';
      const wrap='module mailbox_dut('+ports+'); atto_fifo #(.CAPACITY('+capacity+'),.DATA_WIDTH('+width+')) dut(.clk(clk),.rst(rst),.in_valid(in_valid),.in_data(in_data),.in_ready(in_ready),.out_valid(out_valid),.out_data(out_data),.out_ready(out_ready)); endmodule\n';
      const bit=v=>v?'1':'0';
      const hex=v=>width+"'h"+v.toString(16);
      const commands=rows.map((r,i)=>'rst='+bit(r.rst)+'; in_valid='+bit(r.valid)+'; out_ready='+bit(r.ready)+'; in_data='+hex(r.data)+'; #2; if(in_ready !== 1\'b'+bit(r.ir)+' || out_valid !== 1\'b'+bit(r.ov)+' || out_data !== '+hex(r.out)+') $fatal(1,"MAILBOX_TRACE_MISMATCH cycle '+i+'"); #2; clk=1; #2; clk=0; #2;');
      const tb='module tb; reg clk=0,rst=0,in_valid=0,out_ready=0; reg ['+(width-1)+':0] in_data=0; wire in_ready,out_valid; wire ['+(width-1)+':0] out_data; mailbox_dut dut(.clk(clk),.rst(rst),.in_valid(in_valid),.in_data(in_data),.in_ready(in_ready),.out_valid(out_valid),.out_data(out_data),.out_ready(out_ready)); initial begin\n'+commands.join('\n')+'\n$display("MAILBOX_TRACE_PASS"); $finish; end endmodule\n';
      writeFileSync(join(dir,'fifo.sv'),rtl);writeFileSync(join(dir,'wrap.sv'),wrap);writeFileSync(join(dir,'tb.sv'),tb);
      function simulate(files,mutation=false){
        run('iverilog',['-g2012','-s','tb','-o','sim.vvp',...files,'tb.sv']);
        const log=run('vvp',['sim.vvp'],mutation);
        if(!mutation&&!log.includes('MAILBOX_TRACE_PASS'))throw Error('missing simulation sentinel');
      }
      simulate(['fifo.sv','wrap.sv']);
      run('yosys',['-Q','-T','-p','read_verilog -sv fifo.sv wrap.sv; hierarchy -check -top mailbox_dut; synth -flatten -top mailbox_dut; check -assert; write_verilog -noattr netlist.v']);
      simulate(['netlist.v']);
      if(capacity===3&&width===8){
        const mutated=rtl.replace('storage[head] :','storage[tail] :');
        if(mutated===rtl)throw Error('mutation target missing');
        writeFileSync(join(dir,'mutant.sv'),mutated);
        simulate(['mutant.sv','wrap.sv'],true);
        console.log('MAILBOX_MUTATION_DETECTED');
      }
      designs++;cycles+=rows.length;
    }
    console.log('MAILBOX_RTL_AND_NETLIST_PASS designs='+designs+' cycles_per_representation='+cycles);
  }finally{rmSync(dir,{recursive:true,force:true});}
}
