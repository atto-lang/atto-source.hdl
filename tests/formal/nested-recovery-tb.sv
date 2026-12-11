module nested_recovery_tb;
    reg signed [63:0] a,b,c,d,prior,expected;
    wire signed [63:0] result;
    wire [1:0] status;
    integer want_status, fd, n, count;
    reg [4095:0] vector_path;
    atto_nested_recovery_ref dut(a,b,c,d,prior,result,status);
    initial begin
        if (!$value$plusargs("vectors=%s",vector_path)) $fatal(1,"missing vectors");
        fd = $fopen(vector_path,"r");
        if (!fd) $fatal(1,"cannot open vectors");
        count = 0;
        while (!$feof(fd)) begin
            n = $fscanf(fd,"%h %h %h %h %h %h %d\n",a,b,c,d,prior,expected,want_status);
            if (n != 7) $fatal(1,"malformed vector %0d",count);
            #1;
            if (result !== expected || status !== want_status[1:0])
                $fatal(1,"mismatch at vector %0d",count);
            count = count+1;
        end
        $fclose(fd);
        if (count != 85683) $fatal(1,"incomplete vector count %0d",count);
        $display("HDL_NESTED_RECOVERY_RTL_PASS cases=%0d",count);
        $finish;
    end
endmodule
