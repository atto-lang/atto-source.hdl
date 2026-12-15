// Five-participant bounded candidate. Auth/durable flags and plan hash must
// come from a trusted host. This gate is NOT a cryptographic verifier.
module theatre_prepare_gate(
 input wire [2:0] count, receipt_count,
 input wire [255:0] plan,
 input wire [5*448-1:0] expected,
 input wire [5*704-1:0] receipts,
 input wire [4:0] trusted,
 output reg admitted
);
 integer i,j;
 reg [4:0] seen;
 reg found;
 reg [447:0] part;
 always @* begin
   admitted=1'b0; seen=0; found=0; part=0;
   if (count>=1 && count<=5 && receipt_count==count) begin
     admitted=1'b1;
     for(i=0;i<5;i=i+1) begin
       if(i<count) begin
         if(expected[i*448 +:128]==0 || expected[i*448+128 +:64]==0) admitted=0;
         for(j=0;j<5;j=j+1)
           if(j<i && expected[i*448 +:128]==expected[j*448 +:128]) admitted=0;
         part=receipts[i*704 +:448];
         found=0;
         if(!trusted[i] || receipts[i*704+448 +:256]!=plan) admitted=0;
         for(j=0;j<5;j=j+1) begin
           if(j<count && part==expected[j*448 +:448] && !seen[j]) begin
             seen[j]=1; found=1;
           end
         end
         if(!found) admitted=0;
       end
     end
   end
 end
endmodule
