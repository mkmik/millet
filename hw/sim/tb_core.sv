// Core-level testbench: fd 1 to +out=<file> (default stdout), fd 2 to stderr, fd 0 from +stdin=<file>.
// Writes "exit N" / "halt" / "fault F at B" / "timeout" to +status=<file>.
// The core itself preloads +prog=<dir> (mhex's hex files); trace.sv has +trace and +stats.
`timescale 1ns / 1ps
//
// LOW=1 puts the DRAM where the block RAM is, behind a cache of two lines:
// the same programs then test the DRAM path instead.
module tb_core #(parameter LOW = 0);
    logic fclk = 0, dclk = 0, rst = 1;
    always #5 fclk = ~fclk;
    always #3 dclk = ~dclk;                      // about 78 to the core's 50 MHz

    // the core's clock, stopped while it waits for the DRAM
    wire  clk, go;
    clkgate gate (.clk(fclk), .go, .gclk(clk));

    logic       out_valid, out_err, in_ready, done;
    logic [7:0] out_byte, code;
    logic [1:0] why;
    logic [15:0] stop_pc;
    int         c = -1;

    wire         dr_req, dr_st, dr_ask, dr_cross, dr_bak, dr_slow, dr_free;
    wire [27:0]  dr_ea;
    wire [63:0]  dr_sd, dr_q;
    wire [7:0]   dr_swe;
    wire [24:0]  dr_w1;
    wire [11:0]  dr_xw0, dr_xw1;
    wire [2:0]   dr_xo;
    wire         wb_stb, wb_we, wb_stall, wb_ack, dready;
    wire [23:0]  wb_addr;
    wire [127:0] wb_wdata, wb_rdata;
    localparam LW = LOW ? 1 : 8;
    dcache #(.LW(LW), .LOW(LOW)) cache (
        .clk(fclk), .go, .rst, .req(dr_req), .st(dr_st), .ask(dr_ask), .ea(dr_ea), .span(dr_cross), .sd(dr_sd), .swe(dr_swe),
        .w1(dr_w1), .xw0(dr_xw0[LW+2:0]), .xw1(dr_xw1[LW+2:0]), .xo(dr_xo), .q(dr_q), .bak(dr_bak), .slow(dr_slow), .free(dr_free),
        .dclk, .dready, .wb_stb, .wb_we, .wb_addr, .wb_wdata, .wb_stall, .wb_ack, .wb_rdata
    );
    dram_model #(.LOW(LOW)) dram (
        .clk(dclk), .ready(dready), .stb(wb_stb), .we(wb_we), .addr(wb_addr), .wdata(wb_wdata),
        .stall(wb_stall), .ack(wb_ack), .rdata(wb_rdata)
    );

    millet_core #(.DRAM(LOW ? 36'd0 : 36'd1)) dut (
        .clk, .rst,
        .out_valid, .out_byte, .out_err, .out_ready(1'b1),
        .in_valid(c >= 0), .in_byte(c[7:0]), .in_eof(c < 0), .in_ready,
        .done, .why, .code, .stop_pc, .user(),
        .dr_req, .dr_st, .dr_ask, .dr_ea, .dr_cross, .dr_sd, .dr_swe, .dr_w1, .dr_xw0, .dr_xw1, .dr_xo,
        .dr_q, .dr_bak, .dr_slow, .dr_free
    );

    trace tr (.clk, .fclk, .go);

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
        repeat (3) @(negedge clk);
        rst = 0;
    end

    always @(posedge fclk) begin
        n++;
        if (n > maxcyc) stop("timeout");
    end
    always @(posedge clk) begin
        if (in_ready && c >= 0) c <= $fgetc(fin);
        if (out_valid) begin
            if (out_err) $fwrite(32'h8000_0002, "%c", out_byte);
            else $fwrite(of, "%c", out_byte);
        end
        if (done) stop(why == 0 ? $sformatf("exit %0d", code) : why == 1 ? "halt"
                       : $sformatf("fault %0d at %0d", code, stop_pc));
    end

    task stop(string how);
        $fdisplay(sf, "%s", how);
        $fdisplay(32'h8000_0002, "rtl: %0d clocks", n);
        $fclose(of);
        $finish(0);
    endtask
endmodule
