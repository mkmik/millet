// From the RISC-V core's two caches to the DRAM controller: what dcache.v's
// other half does for Millet.
//
// The caches ask for lines of 64 bytes, in four pieces of 16. All requests go
// through one queue to the controller's clock, in order, so a line that is
// written back is in the DRAM before anything behind it reads. The pieces of
// a line that is read come back through a second queue, each as soon as it is
// there. Two lines for the data cache and one for the instruction cache can be
// on their way at the same time.
`default_nettype none
module rv_mem (
    input  wire         clk, rst,
    // a line for the instruction cache
    input  wire         f_valid,
    output wire         f_ready,
    input  wire [31:0]  f_addr,
    output wire         f_rvalid,
    // a line for the data cache
    input  wire         r_valid,
    output wire         r_ready,
    input  wire         r_id,
    input  wire [31:0]  r_addr,
    output wire         r_rvalid,
    output wire         r_rid,
    output wire [127:0] rdata,         // of both
    // a line from the data cache
    input  wire         w_valid,
    output wire         w_ready,
    input  wire         w_id,
    input  wire         w_last,
    input  wire [31:0]  w_addr,
    input  wire [127:0] w_data,
    output reg          w_done,
    output reg          w_done_id,
    // Wishbone, pipelined, 16 bytes per address, as in dcache.v
    input  wire         dclk,
    input  wire         dready,
    output wire         wb_stb, wb_we,
    output wire [23:0]  wb_addr,
    output wire [127:0] wb_wdata,
    input  wire         wb_stall, wb_ack,
    input  wire [127:0] wb_rdata
);
    // whose a request is: 0 a write, 1 the instruction cache, 2 and 3 the data cache
    localparam [1:0] WRITE = 0, FETCH = 1;

    // ---- requests: a read is one entry, a write is four ----
    wire         full, empty;
    wire         put = (r_valid || f_valid || w_valid) && !full;
    reg  [1:0]   wn = 0;
    wire [153:0] in = r_valid ? {1'b1, r_id, r_addr[27:4], w_data}
                    : f_valid ? {FETCH, f_addr[27:4], w_data}
                    :           {WRITE, w_addr[27:6], wn, w_data};
    assign r_ready = !full;
    assign f_ready = !full && !r_valid;
    assign w_ready = !full && !r_valid && !f_valid;
    always @(posedge clk) begin
        if (w_valid && w_ready) wn <= wn + 1'b1;
        // in the queue is as good as written
        w_done    <= w_valid && w_ready && w_last && !rst;
        w_done_id <= w_id;
    end
    wire [1:0]   who;
    wire [23:0]  a;
    reg  [1:0]   rn = 0;
    wire         sent = wb_stb && !wb_stall;
    rv_fifo #(.W(154), .AW(4)) req (
        .wclk(clk), .put(put), .in(in), .full(full),
        .rclk(dclk), .take(sent && (who == WRITE || rn == 2'd3)), .out({who, a, wb_wdata}), .empty(empty)
    );
    assign wb_stb  = !empty && dready;
    assign wb_we   = who == WRITE;
    assign wb_addr = who == WRITE ? a : {a[23:2], rn};
    always @(posedge dclk) if (sent && who != WRITE) rn <= rn + 1'b1;

    // ---- answers ----
    // whose the controller's next ones are
    reg  [1:0]   own [0:31];
    reg  [4:0]   oi = 0, oo = 0;
    always @(posedge dclk) begin
        if (sent) begin own[oi] <= who; oi <= oi + 1'b1; end
        if (wb_ack) oo <= oo + 1'b1;
    end
    // Never full: at most three lines are on their way, and the caches take a piece per clock.
    wire         none;
    wire [1:0]   to;
    rv_fifo #(.W(130), .AW(4)) ans (
        .wclk(dclk), .put(wb_ack && own[oo] != WRITE), .in({own[oo], wb_rdata}), .full(),
        .rclk(clk), .take(!none), .out({to, rdata}), .empty(none)
    );
    assign f_rvalid = !none && to == FETCH;
    assign r_rvalid = !none && to[1];
    assign r_rid    = to[0];
endmodule

// A queue between two clocks. What is put in can be seen on the other side two of its clocks later.
module rv_fifo #(parameter W = 8, AW = 4) (
    input  wire         wclk, put,
    input  wire [W-1:0] in,
    output wire         full,
    input  wire         rclk, take,
    output wire [W-1:0] out,
    output wire         empty
);
    (* ram_style = "distributed" *) reg [W-1:0] m [0:(1<<AW)-1];
    reg  [AW:0] w = 0, r = 0, wg = 0, rg = 0;          // where the next goes and comes from; the same as Gray codes
    (* ASYNC_REG = "TRUE" *) reg [AW:0] wg1 = 0, wg2 = 0, rg1 = 0, rg2 = 0;
    wire [AW:0] wn = w + 1'b1, rn = r + 1'b1;
    assign full  = wg == {~rg2[AW:AW-1], rg2[AW-2:0]};
    assign empty = rg == wg2;
    assign out   = m[r[AW-1:0]];
    always @(posedge wclk) begin
        {rg2, rg1} <= {rg1, rg};
        if (put && !full) begin m[w[AW-1:0]] <= in; w <= wn; wg <= wn ^ wn >> 1; end
    end
    always @(posedge rclk) begin
        {wg2, wg1} <= {wg1, wg};
        if (take && !empty) begin r <= rn; rg <= rn ^ rn >> 1; end
    end
endmodule
`default_nettype wire
