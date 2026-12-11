// Explicit experimental closed actor-register profile. Not the ordinary HDL
// parser or an implementation of hosted actors. No arbitrary source text is
// interpolated into Verilog; exact lexical shape establishes the fixed ABI.
const MAX=4096;
export function compileActorRegister(source){
 if(typeof source!=='string'||Buffer.byteLength(source,'utf8')>MAX||/[^\x09\x0a\x0d\x20-\x7e]/.test(source))
  throw Error('HDL_ACTOR_REGISTER_SOURCE: expected bounded ASCII source');
 // No comments, strings, effects, nested callbacks, or unknown tokens.
 const tokens=source.match(/critical-read|critical-write|[A-Za-z_][A-Za-z0-9_]*|->|[0-9]+|[^\s]/g)||[];
 let i=0;
 const fail=()=>{throw Error('HDL_ACTOR_REGISTER_PROFILE: unsupported shape at token '+i);};
 function take(s){if(tokens[i++]!==s)fail();}
 function id(){const t=tokens[i++];if(!/^[A-Za-z_][A-Za-z0-9_]*$/.test(t||'')||['declare','pub','actor','define','state','on','as','let','int','mtd','self','return','void','get','set','handle_state','critical','read','write','await','susp','unsafe','if','end'].includes(t))fail();return t;}
 const seq=(...xs)=>xs.forEach(take);
 seq('declare','actor');const actor=id();seq(';','define','state','on','actor',actor,'as','{','let','int');const field=id();seq(':','0',';','}');
 seq('pub','mtd','(',actor,'self',')','get','(',')',':','int','{','return','self','.','handle_state','(','critical-read','|');const read=id();seq('|','->',read,'.',field,')',';','}');
 seq('pub','mtd','(',actor,'self',')','set','(','int');const arg=id();seq(')',':','void','{','self','.','handle_state','(','critical-write','|');const write=id();if(write===arg)fail();seq('|','->','{',write,'.',field,'=',arg,';','}',')',';','return',';','}');
 if(i!==tokens.length)fail();
 const systemVerilog=`// Generated fixed signed-i64 sealed register actor; void writes return zero on hardware ABI.
module atto_actor_register_guest(
 input wire clk,rst,request_valid,request_write,
 input wire [63:0] request_data,
 output wire request_ready,reply_valid,
 output wire [63:0] reply_data,
 input wire reply_ready
);
 wire [63:0] prior;
 reg reply_write;
 wire accept=request_valid&&request_ready;
 atto_actor_register #(.WIDTH(64)) state_register(
  .clk(clk),.rst(rst),.request_valid(request_valid),.request_write(request_write),
  .request_data(request_data),.request_ready(request_ready),.reply_valid(reply_valid),
  .reply_data(prior),.reply_ready(reply_ready));
 always @(posedge clk)begin
  if(rst)reply_write<=0;
  else if(accept)reply_write<=request_write;
 end
 assign reply_data=reply_valid&&!reply_write?prior:64'd0;
endmodule
`;
 return Object.freeze({systemVerilog,profile:'sealed-i64-register-v1'});
}
