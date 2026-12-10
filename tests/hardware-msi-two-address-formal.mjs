// Independent per-address architectural scoreboard; symbolic requests after reset.
// Check each live tag, dirty transit, admission and response under arbitrary stalls.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const rtl=readFileSync(fileURLToPath(new URL('../rtl/atto_msi_two_address.sv',import.meta.url)),'utf8');
function harness(w){return `module formal_top(input clk,rst,v0,v1,w0,w1,a0,a1,rr,input [${w-1}:0] d0,d1,output ok);
 wire r0,r1,rv,rc,ra,t0,t1,dirty;
 wire [1:0] c0,c1;
 wire [${w-1}:0] out,l0,l1,m0,m1,saved;
 atto_msi_two_address #(.WIDTH(${w})) dut(.clk(clk),.rst(rst),.valid0(v0),.valid1(v1),.write0(w0),.write1(w1),.addr0(a0),.addr1(a1),.data0(d0),.data1(d1),.ready0(r0),.ready1(r1),.rsp_valid(rv),.rsp_core(rc),.rsp_addr(ra),.rsp_data(out),.rsp_ready(rr),.state0(c0),.state1(c1),.tag0(t0),.tag1(t1),.line0(l0),.line1(l1),.backing0(m0),.backing1(m1),.dirty_pending(dirty),.dirty_value(saved));
 reg [2:0] count;
 reg pref,owner,addr,wr;
 reg [${w-1}:0] captured,last0,last1;
 wire e0=!rst&&count==0&&v0&&(!v1||!pref);
 wire e1=!rst&&count==0&&v1&&(!v0||pref);
 wire resp=!rst&&count==5;
 wire [${w-1}:0] selected=addr?last1:last0;
 wire live0a=c0!=0&&!t0,live1a=c1!=0&&!t1;
 wire live0b=c0!=0&&t0,live1b=c1!=0&&t1;
 wire mod_a=(c0==2&&!t0)||(c1==2&&!t1);
 wire mod_b=(c0==2&&t0)||(c1==2&&t1);
 wire coherence=(c0<=2&&c1<=2)&&
   (!(c0==2&&c1!=0&&t0==t1))&&(!(c1==2&&c0!=0&&t0==t1))&&
   (!live0a||l0==last0)&&(!live1a||l1==last0)&&
   (!live0b||l0==last1)&&(!live1b||l1==last1)&&
   (mod_a||(dirty&&!addr)||m0==last0)&&
   (mod_b||(dirty&&addr)||m1==last1)&&
   (!dirty||(count==3&&saved==selected));
 assign ok=(r0==e0&&r1==e1&&rv==resp&&rc==(resp?owner:1'b0)&&
    ra==(resp?addr:1'b0)&&out==(resp?selected:${w}'d0)&&(rst||coherence));
 always @(posedge clk)begin
  if(rst)begin count<=0;pref<=0;owner<=0;addr<=0;wr<=0;captured<=0;last0<=0;last1<=0;end
  else if(count==0)begin
   if(e0||e1)begin count<=1;pref<=e0;owner<=e1;addr<=e1?a1:a0;wr<=e1?w1:w0;captured<=e1?d1:d0;end
  end else if(count==5)begin if(rr)count<=0;end
  else begin
   if(count==4&&wr)begin if(addr)last1<=captured;else last0<=captured;end
   count<=count+1'b1;
  end
 end
 endmodule`;}
const mutations={
 'drop-eviction':['if(c0==M)begin if(t0)mem1<=cache0;else mem0<=cache0;end','if(c0==M)begin end'],
 'ignore-tag':['if(core && c0!=I && t0==addr)begin','if(core && c0!=I)begin'],
 'wrong-writeback-address':['if(dirty)begin if(addr)mem1<=saved;else mem0<=saved;end','if(dirty)begin if(addr)mem0<=saved;else mem1<=saved;end'],
 'drop-stall':['RESPONSE:if(rsp_ready)phase<=IDLE;','RESPONSE:phase<=IDLE;']
};
const dir=mkdtempSync(join(tmpdir(),'atto-msi-two-address-'));
try{
 function prove(w,mutant=null){
  const source=mutant?rtl.replace(...mutations[mutant]):rtl;
  if(mutant&&source===rtl)throw Error('missing mutation '+mutant);
  writeFileSync(join(dir,'dut.sv'),source);writeFileSync(join(dir,'formal.sv'),harness(w));
  const depth=22;
  const cmd='read_verilog -sv dut.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; opt; dffunmap; check -assert; sat -seq '+depth+' -set-at 1 rst 1 -prove-skip 1 -prove ok 1 '+(mutant?'-falsify':'-verify');
  const res=spawnSync('yosys',['-Q','-T','-p',cmd],{cwd:dir,encoding:'utf8',timeout:180000,maxBuffer:32*1024*1024});
  const log=(res.stdout??'')+(res.stderr??'');
  if(res.error||res.status!==0||!log.includes(mutant?'model found: FAIL':'no model found: SUCCESS'))throw Error('missing SAT evidence '+(res.error?.message??log));
  console.log('MSI_TWO_ADDRESS_RTL_SAT '+JSON.stringify({width:w,depth,mutant,result:mutant?'COUNTEREXAMPLE':'PASS'}));
 }
 for(const w of [1,8,32])prove(w);
 for(const m of Object.keys(mutations))prove(8,m);
}finally{rmSync(dir,{recursive:true,force:true});}
