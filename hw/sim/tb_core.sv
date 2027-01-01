// Core-level testbench: fd 1 to +out=<file> (default stdout), fd 2 to stderr, fd 0 from +stdin=<file>.
// Writes "exit N" / "halt" / "fault F at B" / "timeout" to +status=<file>.
// The core itself preloads +prog=<dir> (mhex's hex files); trace.sv has +trace and +stats.
// With +marks, clocks count from a '<' that the program writes to fd 2 up to a '>' (bench/ does that).
`timescale 1ns / 1ps
//
// LOW=1 puts the DRAM where the block RAM is, and makes room for 2048 bundles.
// The cache has eight lines then: the same programs test the DRAM path instead.
// With LW=7 it is the board's cache, and with DRAM_CTRL defined the DRAM is as
// slow as the board's (dram_ctrl.sv). bench/ measures that one.
// +bht starts the branch predictor with random counters, for guesses that programs seldom get.
// +mhz=60 gives the core another clock than 50 MHz; the DRAM's stays what it is.
module tb_core #(parameter LOW = 0, LW = LOW ? 1 : 7);
    logic fclk = 0, dclk = 0, rst = 1;
    real  mhz = 50;
    initial void'($value$plusargs("mhz=%f", mhz));
    always #(500 / mhz) fclk = ~fclk;
    always #6.4 dclk = ~dclk;

    // the core's clock, stopped while a load that cannot be put off waits for the DRAM
    wire  clk, go, held;
    clkgate gate (.clk(fclk), .go, .gclk(clk));

    logic       out_valid, out_err, in_ready, done;
    logic [7:0] out_byte, code;
    logic [1:0] why;
    logic [15:0] stop_pc;
    int         c = -1;

    wire         dr_req, dr_st, dr_ask, dr_bg, dr_cross, dr_bak, dr_slow, dr_put, dr_free;
    wire         dr_rv, dr_rnar, dr_rack, dr_busy;
    wire [5:0]   dr_rt;
    wire [8:0]   dr_dst;
    wire [27:0]  dr_ea;
    wire [63:0]  dr_sd, dr_q, dr_rq;
    wire [7:0]   dr_swe;
    wire [24:0]  dr_w1;
    wire [11:0]  dr_xw0, dr_xw1;
    wire [2:0]   dr_xo;
    wire         wb_stb, wb_we, wb_stall, wb_ack, dready;
    wire [23:0]  wb_addr;
    wire [127:0] wb_wdata, wb_rdata;
    dcache #(.LW(LW)) cache (
        .clk(fclk), .go, .held, .rst, .req(dr_req), .st(dr_st), .ask(dr_ask), .bg(dr_bg), .ea(dr_ea), .span(dr_cross),
        .sd(dr_sd), .swe(dr_swe), .w1(dr_w1), .dst(dr_dst), .xw0(dr_xw0[LW+2:0]), .xw1(dr_xw1[LW+2:0]), .xo(dr_xo), .q(dr_q), .bak(dr_bak), .slow(dr_slow),
        .put(dr_put), .free(dr_free), .r_v(dr_rv), .r_nar(dr_rnar), .r_t(dr_rt), .r_q(dr_rq), .r_ack(dr_rack), .busy_ld(dr_busy),
        .dclk, .dready, .wb_stb, .wb_we, .wb_addr, .wb_wdata, .wb_stall, .wb_ack, .wb_rdata
    );
`ifdef DRAM_CTRL
    dram_ctrl dram (
`else
    // LOW starts while the DRAM is not up yet; otherwise it is, as on the board once a program is loaded
    dram_model #(.UP(LOW ? 500 : 1)) dram (
`endif
        .clk(dclk), .ready(dready), .stb(wb_stb), .we(wb_we), .addr(wb_addr), .wdata(wb_wdata),
        .stall(wb_stall), .ack(wb_ack), .rdata(wb_rdata)
    );

    millet_core #(.DRAM(LOW ? 36'd0 : 36'd1), .CODE_AW(LOW ? 11 : 10)) dut (
        .clk, .aclk(fclk), .held, .rst,
        .out_valid, .out_byte, .out_err, .out_ready(1'b1),
        .in_valid(c >= 0), .in_byte(c[7:0]), .in_eof(c < 0), .in_ready,
        .done, .why, .code, .stop_pc, .user(),
        .dr_req, .dr_st, .dr_ask, .dr_bg, .dr_ea, .dr_cross, .dr_sd, .dr_swe, .dr_w1, .dr_dst, .dr_xw0, .dr_xw1, .dr_xo,
        .dr_q, .dr_bak, .dr_slow, .dr_put, .dr_free, .dr_rv, .dr_rnar, .dr_rt, .dr_rq, .dr_rack, .dr_busy
    );

    trace tr (.clk, .fclk, .go);

    int     fin = 0, sf = 0, of = 32'h8000_0001;
    longint maxcyc = 2_000_000_000, n = 0;
    logic   marks = $test$plusargs("marks") != 0, on = !marks;    // on: trace.sv counts this clock
    longint counted = 0;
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
        if ($test$plusargs("bht") != 0) foreach (dut.bht[i]) dut.bht[i] = 2'($urandom);
        rst = 0;
    end

    always @(posedge fclk) begin
        n++;
        if (on) counted++;
        if (n > maxcyc) stop("timeout");
    end
    always @(posedge clk) begin
        if (in_ready && c >= 0) c <= $fgetc(fin);
        if (out_valid) begin
            if (out_err && marks) on <= out_byte == "<";
            else if (out_err) $fwrite(32'h8000_0002, "%c", out_byte);
            else $fwrite(of, "%c", out_byte);
        end
        if (done) stop(why == 0 ? $sformatf("exit %0d", code) : why == 1 ? "halt"
                       : $sformatf("fault %0d at %0d", code, stop_pc));
    end

    task stop(string how);
        $fdisplay(sf, "%s", how);
        $fdisplay(32'h8000_0002, "rtl: %0d clocks", marks ? counted : n);
        $fclose(of);
        $finish(0);
    endtask
endmodule
