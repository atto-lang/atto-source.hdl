// Independent architectural scoreboard + observable MSI invariants.
// All input bits are symbolic after first reset. Negative controls must fail.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const rtl=readFileSync(fileURLToPath(new URL('../rtl/atto_msi_pair.sv',import.meta.url)),'utf8');
function harness(w){return `module formal_top(input clk,rst,valid0,valid1,write0,write1,rsp_ready,input [${w-1}:0] data0,data1,output ok);
 wire r0,r1,rv,rc,dirty;
 wire [1:0] c0,c1;
 wire [${w-1}:0] out,cache0,cache1,mem,saved;
 atto_msi_pair #(.WIDTH(${w})) dut(.clk(clk),.rst(rst),.valid0(valid0),.valid1(valid1),.write0(write0),.write1(write1),.data0(data0),.data1(data1),.ready0(r0),.ready1(r1),.rsp_valid(rv),.rsp_core(rc),.rsp_data(out),.rsp_ready(rsp_ready),.state0(c0),.state1(c1),.line0(cache0),.line1(cache1),.backing(mem),.dirty_pending(dirty),.dirty_value(saved));
 reg [2:0] wait_count;
 reg preference,owner,is_write;
 reg [${w-1}:0] captured,latest;
 wire idle=wait_count==0;
 wire expected0=!rst&&idle&&valid0&&(!valid1||!preference);
 wire expected1=!rst&&idle&&valid1&&(!valid0||preference);
 wire response=!rst&&wait_count==4;
 wire coherence=(c0<=2 && c1<=2) &&
    (c0!=2 || c1==0) && (c1!=2 || c0==0) &&
    (c0==0 || cache0==latest) && (c1==0 || cache1==latest) &&
    (c0==2 || c1==2 || dirty || mem==latest) &&
    (!dirty || (wait_count==2 && saved==latest));
 assign ok=(r0==expected0 && r1==expected1 && rv==response &&
    rc==(response?owner:1'b0) && out==(response?latest:${w}'d0) &&
    (rst||coherence));
 always @(posedge clk) begin
  if(rst)begin wait_count<=0;preference<=0;owner<=0;is_write<=0;captured<=0;latest<=0;end
  else if(idle)begin
    if(expected0||expected1)begin
      wait_count<=1;preference<=expected0;owner<=expected1;
      is_write<=expected1?write1:write0;captured<=expected1?data1:data0;
    end
  end else if(wait_count==4)begin
    if(rsp_ready)wait_count<=0;
  end else begin
    if(wait_count==3&&is_write)latest<=captured;
    wait_count<=wait_count+1'b1;
  end
 end
 endmodule`;}
const mutations={
 'drop-writeback':['if(dirty)mem<=saved;','if(dirty)mem<=0;'],
 'omit-invalidation':['if(wr)c0<=I;','if(wr)c0<=c0;'],
 'omit-downgrade':['else if(c0==M)c0<=S;','else if(c0==M)c0<=M;'],
 'wrong-priority':['prefer1<=ready0;','prefer1<=0;'],
 'drop-stalled-response':['RESPONSE: if(rsp_ready)phase<=IDLE;','RESPONSE: phase<=IDLE;']
};
const dir=mkdtempSync(join(tmpdir(),'atto-msi-rtl-'));
try{
 function prove(w,mutant=null){
  const source=mutant?rtl.replace(...mutations[mutant]):rtl;
  if(mutant&&source===rtl)throw Error('missing mutation target '+mutant);
  writeFileSync(join(dir,'dut.sv'),source);writeFileSync(join(dir,'formal.sv'),harness(w));
  const depth=18;
  const cmd='read_verilog -sv dut.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; opt; dffunmap; check -assert; sat -seq '+depth+' -set-at 1 rst 1 -prove-skip 1 -prove ok 1 '+(mutant?'-falsify':'-verify');
  const res=spawnSync('yosys',['-Q','-T','-p',cmd],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
  const log=(res.stdout??'')+(res.stderr??'');
  if(res.error||res.status!==0||!log.includes(mutant?'model found: FAIL':'no model found: SUCCESS'))throw Error('missing SAT evidence '+(res.error?.message??log));
  console.log('MSI_RTL_BOUNDED_SAT '+JSON.stringify({width:w,depth,mutant,result:mutant?'COUNTEREXAMPLE':'PASS'}));
 }
 for(const w of [1,8,32])prove(w);
 for(const m of Object.keys(mutations))prove(8,m);
}finally{rmSync(dir,{recursive:true,force:true});}
