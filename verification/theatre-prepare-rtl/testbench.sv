module tb;
 reg [2:0] count, receipt_count;
 reg [255:0] plan;
 reg [2239:0] expected;
 reg [3519:0] receipts;
 reg [4:0] trusted;
 wire admitted;
 theatre_prepare_gate dut(.*);
 integer i,j,k,n,mask,perm,checked,selected;
 integer a[0:4];
 reg [447:0] saved;
 task check(input bit want);
   begin #1; if(admitted!==want) $fatal(1,"wrong gate result n=%0d check=%0d",count,checked); checked=checked+1; end
 endtask
 task setup(input integer size);
   begin
     count=size;receipt_count=size;plan=256'hfedcba9876543210;expected=0;receipts=0;trusted=31;
     for(integer q=0;q<size;q=q+1) begin
       expected[q*448 +:128]=q+1;
       expected[q*448+128 +:64]=(q==0?64'd1:q==1?64'h20000000000001:64'hffffffffffffffff);
       expected[q*448+192 +:256]=q+11;
       receipts[q*704 +:448]=expected[q*448 +:448];
       receipts[q*704+448 +:256]=plan;
     end
   end
 endtask
 initial begin
   checked=0;
   for(n=1;n<=5;n=n+1) begin
     setup(n);check(1);
     for(mask=0;mask<(1<<n);mask=mask+1) begin
       setup(n);selected=0;
       for(i=0;i<n;i=i+1) if(mask&(1<<i)) begin
         receipts[selected*704 +:448]=expected[i*448 +:448];
         receipts[selected*704+448 +:256]=plan;selected=selected+1;
       end
       receipt_count=selected;check(selected==n);
       setup(n);trusted=mask;check(mask==(1<<n)-1);
     end
     for(i=0;i<n;i=i+1) begin
       setup(n);receipts[i*704+448]=~receipts[i*704+448];check(0);
       setup(n);receipts[i*704+128]=~receipts[i*704+128];check(0);
       setup(n);receipts[i*704+192]=~receipts[i*704+192];check(0);
       setup(n);receipts[i*704]=~receipts[i*704];check(0);
       setup(n);expected[i*448 +:128]=0;receipts[i*704 +:128]=0;check(0);
       setup(n);expected[i*448+128 +:64]=0;receipts[i*704+128 +:64]=0;check(0);
     end
     for(i=0;i<n;i=i+1) for(j=0;j<n;j=j+1) if(i!=j) begin
       setup(n);receipts[j*704 +:448]=receipts[i*704 +:448];check(0);
       setup(n);expected[j*448 +:128]=expected[i*448 +:128];receipts[j*704 +:128]=expected[i*448 +:128];check(0);
     end
     setup(n);
     // Every permutation of 1..5, using mixed-radix enumeration.
     for(perm=0;perm<(n==5?120:n==4?24:n==3?6:n==2?2:1);perm=perm+1) begin
       k=perm;
       for(i=0;i<n;i=i+1) a[i]=i;
       for(i=n-1;i>0;i=i-1) begin
         j=k%(i+1);k=k/(i+1);selected=a[i];a[i]=a[j];a[j]=selected;
       end
       for(i=0;i<n;i=i+1) receipts[i*704 +:448]=expected[a[i]*448 +:448];
       check(1);
     end
   end
   setup(5);count=0;receipt_count=0;check(0);
   setup(5);count=6;receipt_count=6;check(0);
   setup(5);count=7;receipt_count=7;check(0);
   $display("HDL_TX_PREPARE_PASS checks=%0d guest_atto=0 host_auth=1 host_hash=1",checked);
   $finish;
 end
endmodule
