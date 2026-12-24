// Core-level testbench: fd 1 to +out=<file> (default stdout), fd 2 to stderr, fd 0 from +stdin=<file>.
// Writes "exit N" / "halt" / "fault F at B" / "timeout" to +status=<file>.
// The core itself preloads +prog=<dir> (mhex's hex files); trace.sv has +trace and +stats.
`timescale 1ns / 1ps
module tb_core;
    logic clk = 0, rst = 1;
    always #5 clk = ~clk;

    logic       out_valid, out_err, in_ready, done;
    logic [7:0] out_byte, code;
    logic [1:0] why;
    logic [15:0] stop_pc;
    int         c = -1;

    millet_core dut (
        .clk, .rst,
        .out_valid, .out_byte, .out_err, .out_ready(1'b1),
        .in_valid(c >= 0), .in_byte(c[7:0]), .in_eof(c < 0), .in_ready,
        .done, .why, .code, .stop_pc, .user()
    );

    trace tr (.clk);

    int     fin = 0, sf = 0, of = 32'h8000_0001;
    longint maxcyc = 2_000_000_000, n = 0;
    string  fn;
    initial begin
        if ($value$plusargs("stdin=%s", fn)) begin
            fin = $fopen(fn, "rb");
            c = $fgetc(fin);
        end
        if ($value$plusargs("status=%s", fn)) sf = $fopen(fn, "w");
        if ($value$plusargs("out=%s", fn)) of = $fopen(fn, "wb");
        void'($value$plusargs("maxcycles=%d", maxcyc));
        repeat (3) @(posedge clk);
        rst = 0;
    end

    always @(posedge clk) begin
        n++;
        if (in_ready && c >= 0) c <= $fgetc(fin);
        if (out_valid) begin
            if (out_err) $fwrite(32'h8000_0002, "%c", out_byte);
            else $fwrite(of, "%c", out_byte);
        end
        if (done) stop(why == 0 ? $sformatf("exit %0d", code) : why == 1 ? "halt"
                       : $sformatf("fault %0d at %0d", code, stop_pc));
        else if (n > maxcyc) stop("timeout");
    end

    task stop(string how);
        $fdisplay(sf, "%s", how);
        $fdisplay(32'h8000_0002, "rtl: %0d clocks", n);
        $fclose(of);
        $finish(0);
    endtask
endmodule
