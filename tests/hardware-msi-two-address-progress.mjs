// Conditional bounded progress on actual RTL: no reset after initialization,
// response consumer always ready, selected requester continuously valid.
// The other requester, addresses, op and data remain unconstrained.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const rtl=readFileSync(new URL('../rtl/atto_msi_two_address.sv',import.meta.url),'utf8');
function harness(w,who){return `module formal_top(input clk,rst,other,w0,w1,a0,a1,input [${w-1}:0] d0,d1,output ok);
 wire r0,r1,rv,rc,ra;
 wire [${w-1}:0] out;
 atto_msi_two_address #(.WIDTH(${w})) dut(.clk(clk),.rst(rst),.valid0(${who===0?"1'b1":"other"}),.valid1(${who===1?"1'b1":"other"}),.write0(w0),.write1(w1),.addr0(a0),.addr1(a1),.data0(d0),.data1(d1),.ready0(r0),.ready1(r1),.rsp_valid(rv),.rsp_core(rc),.rsp_addr(ra),.rsp_data(out),.rsp_ready(1'b1));
 wire grant=${who===0?'r0':'r1'};
 wire reply=rv&&(rc==1'b${who});
 reg [3:0] admission_age,reply_age;
 reg pending;
 // No requester can wait more than one competing transaction plus its own
 // admission cycle. A granted operation reaches its response in five edges.
 // Saturation ensures counter overflow cannot hide a violation.
 always @(posedge clk)begin
  if(rst)begin admission_age<=0;reply_age<=0;pending<=0;end
  else begin
   if(grant)admission_age<=0;
   else if(admission_age!=15)admission_age<=admission_age+1'b1;
   if(grant)begin pending<=1;reply_age<=0;end
   else if(reply)begin pending<=0;reply_age<=0;end
   else if(pending&&reply_age!=15)reply_age<=reply_age+1'b1;
  end
 end
 assign ok=rst||(admission_age<=11 && (!pending||reply_age<=4) && !(grant&&pending) && (!reply||pending));
 endmodule`;}
const dir=mkdtempSync(join(tmpdir(),'atto-msi-progress-'));
function prove(w,who,mutation=null){
 let source=rtl;
 if(mutation==='fixed-priority')source=source.replace('prefer1<=ready0;','prefer1<=0;');
 if(mutation==='stuck-snoop')source=source.replace('phase<=WRITEBACK;','phase<=SNOOP;');
 if(mutation&&source===rtl)throw Error('mutation missing');
 writeFileSync(join(dir,'dut.sv'),source);writeFileSync(join(dir,'formal.sv'),harness(w,who));
 const depth=28;
 const reset=Array.from({length:depth-1},(_,i)=>' -set-at '+(i+2)+' rst 0').join('');
 const cmd='read_verilog -sv dut.sv formal.sv; hierarchy -check -top formal_top; proc; flatten; opt; dffunmap; check -assert; sat -seq '+depth+' -set-at 1 rst 1'+reset+' -prove-skip 1 -prove ok 1 '+(mutation?'-falsify':'-verify');
 const r=spawnSync('yosys',['-Q','-T','-p',cmd],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:32*1024*1024});
 const log=(r.stdout??'')+(r.stderr??'');
 if(r.error||r.status!==0||!log.includes(mutation?'model found: FAIL':'no model found: SUCCESS'))throw Error('progress '+(r.error?.message??log));
 console.log('MSI_PROGRESS_'+(mutation?'COUNTEREXAMPLE':'PASS')+' '+JSON.stringify({w,who,depth,mutation}));
}
try{
 for(const w of [1,8,32])for(const who of [0,1])prove(w,who);
 prove(8,1,'fixed-priority');prove(8,0,'stuck-snoop');
}finally{rmSync(dir,{recursive:true,force:true});}
