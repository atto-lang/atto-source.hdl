module scalar_wire_v1_tb;
 reg [63:0] bits, want, fractions [0:6];
 reg [7:0] boolean_byte;
 wire [63:0] normalized, wire_bytes;
 wire admitted, bool_admitted, bool_value;
 scalar_wire_v1 dut(.*);
 integer s,e,f,i,j,records,outcomes,count,rejected;
 string record_path,outcome_path;
 initial begin
   if (!$value$plusargs("records=%s",record_path) || !$value$plusargs("outcomes=%s",outcome_path)) $fatal(1,"missing paths");
   records=$fopen(record_path,"wb");outcomes=$fopen(outcome_path,"wb");
   if (!records || !outcomes) $fatal(1,"open");
   bits=0;boolean_byte=0;
   for(i=0;i<256;i=i+1) begin
     boolean_byte=i[7:0];#1;
     if(bool_admitted !== (i<2) || bool_value !== (i==1)) $fatal(1,"bool mismatch");
   end
   fractions[0]=0;fractions[1]=1;fractions[2]=2;
   fractions[3]=64'h0007ffffffffffff;fractions[4]=64'h0008000000000000;
   fractions[5]=64'h0008000000000001;fractions[6]=64'h000fffffffffffff;
   count=0;rejected=0;
   for(s=0;s<2;s=s+1) for(e=0;e<2048;e=e+1) for(f=0;f<7;f=f+1) begin
     bits={s[0],e[10:0],fractions[f][51:0]};
     want=(e==2047 && fractions[f]!=0)?64'h7ff8000000000000:bits;#1;
     if(normalized !== want || admitted !== (bits==want)) $fatal(1,"normalize mismatch");
     for(j=0;j<8;j=j+1) begin
       if(wire_bytes[63-j*8-:8] !== want[j*8+:8]) $fatal(1,"byte mismatch");
       $fwrite(records,"%c",wire_bytes[63-j*8-:8]);
     end
     $fwrite(outcomes,"%c",{7'b0,admitted});
     if(!admitted) rejected=rejected+1;
     count=count+1;
   end
   $fclose(records);$fclose(outcomes);
   if(count!=28672 || rejected!=11) $fatal(1,"census mismatch");
   $display("HDL_SCALAR_WIRE_REFERENCE_PASS bool=256 f64=28672 noncanonical=11");
   $finish;
 end
endmodule
