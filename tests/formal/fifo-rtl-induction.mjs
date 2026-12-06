// Actual RTL induction harness. Instrumentation exposes state only; no DUT transition changes.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const original=readFileSync(new URL('../../rtl/atto_fifo.sv',import.meta.url),'utf8');
const anchor='    input wire out_ready\n);';
assert.equal(original.split(anchor).length,2);
assert.equal(original.split('endmodule').length,2);
const instrument=original.replace(anchor,`    input wire out_ready,
    output wire [31:0] obs_head, obs_tail, obs_count,
    output wire [CAPACITY*DATA_WIDTH-1:0] obs_storage
);`).replace('endmodule',`
    assign obs_head = head;
    assign obs_tail = tail;
    assign obs_count = count;
    genvar obs_i;
    generate for(obs_i=0;obs_i<CAPACITY;obs_i=obs_i+1) begin: expose
        assign obs_storage[obs_i*DATA_WIDTH+:DATA_WIDTH] = storage[obs_i];
    end endgenerate
endmodule`);
function harness(cap,w){
 return `module induct(input clk,rst,in_valid,out_ready,input [${w-1}:0] in_data,output ok);
 localparam integer C=${cap}, W=${w};
 wire ir,ov;
 wire [W-1:0] od;
 wire [31:0] h,t,n;
 wire [C*W-1:0] storage;
 atto_fifo #(.CAPACITY(C),.DATA_WIDTH(W)) dut(clk,rst,in_valid,in_data,ir,ov,od,out_ready,h,t,n,storage);
 reg [31:0] count=0;
 reg [W-1:0] q[0:C-1];
 wire valid=!rst && count!=0;
 wire pop=valid && out_ready;
 wire ready=!rst && (count<C || pop);
 wire put=ready && in_valid;
 wire [C-1:0] relation;
 genvar k;
 generate for(k=0;k<C;k=k+1) begin: rel
   wire [31:0] idx=(h+k)%C;
   assign relation[k]=(k>=count) || storage[idx*W+:W]==q[k];
 end endgenerate
 assign ok=h<C && t<C && count<=C && n==count && t==(h+count)%C &&
   (&relation) && ir==ready && ov==valid && od==(valid?q[0]:{W{1'b0}});
 integer i;
 always @(posedge clk) begin
   if(rst) count<=0;
   else begin
     if(pop) for(i=0;i<C-1;i=i+1) q[i]<=q[i+1];
     if(put) q[pop?count-1:count]<=in_data;
     case({put,pop})
       2'b10:count<=count+1;
       2'b01:count<=count-1;
       default:count<=count;
     endcase
   end
 end
 endmodule`;
}
const dir=mkdtempSync(join(tmpdir(),'fifo-induction-'));
try {
 for(const cap of [1,2,3,4]){
   writeFileSync(join(dir,'dut.sv'),instrument);
   writeFileSync(join(dir,'induct.sv'),harness(cap,2));
   const cmd='read_verilog -sv dut.sv induct.sv; prep -top induct -flatten; memory_map; opt; sat -verify -tempinduct -seq 1 -maxsteps 4 -timeout 90 -set-init-zero -set-def-inputs -prove ok 1';
   const r=spawnSync('yosys',['-Q','-T','-p',cmd],{cwd:dir,encoding:'utf8',timeout:120000,maxBuffer:16*1024*1024});
   if(r.error||r.signal||r.status!==0||!r.stdout?.includes('Induction step proven: SUCCESS!')){
     console.error(r.stdout,r.stderr);throw Error('induction not established for capacity '+cap);
   }
   console.log('FIFO_RTL_INDUCTION_PASS capacity='+cap+' width=2');
 }
}finally{rmSync(dir,{recursive:true,force:true});}
