// dcache — the way to 256 MB of DRAM, which may take 25 clocks or more to answer.
//
// A write-back cache, 2^LW sets of four lines of 64 bytes, between
// millet_core and a DRAM controller with a 128-bit Wishbone port on a clock of
// its own (dclk). A line can be in any of the four places (ways) of its set.
// They take turns: the one that was filled first is the next to go.
//
// A load or store whose line is here is done at once. Any other is put off:
// it goes into a queue, and the core goes on. The queue is worked through in
// order, one access per clock if their lines are here, so a load still
// reads what memory held when it was issued. A load that is done waits for a
// clock in which the core does not write to the M registers, and then writes
// its result (r_*); the core knows which registers are still to come.
//
// A load that is due so soon that the core could not wait for it later is
// not put off (`bg` low). For such a one, and when the queue is full, `go`
// drops: the core's clock stops (clkgate below) until the access is done, so
// the core has to know nothing about it.
//
// The cache also keeps the promise that memory a program has not used yet is
// "unbacked", and reads as zero once it is: one bit per 4 KB page says whether
// anything was stored there. The first store to a page writes zeros over the
// whole page in the DRAM (about 4 us; it delays only what needs the DRAM
// again before that is done). `free` forgets all lines and all pages.
//
// `rst` empties the queue and lets the core go on, so that a reset reaches it
// while it waits, even for a DRAM that never comes up. What was being done for
// the first in the queue is then given up at the next step where that is safe.
`default_nettype none
module dcache #(
    parameter LW = 7                  // at least 1: an access over two lines needs two sets
) (
    input  wire        clk,           // runs always; the core's clock is this one, gated with go
    output wire        go,
    output reg         held,          // go was low at the last edge
    input  wire        rst,           // the core's; on clk
    // the access in the core's stage Y, see its dr_* ports
    input  wire        req, st, ask, bg,
    input  wire [27:0] ea,
    input  wire        span,
    input  wire [63:0] sd,
    input  wire [7:0]  swe,
    input  wire [24:0] w1,
    input  wire [8:0]  dst,           // a load's {sign, width, register}, for when it is put off
    input  wire [LW+2:0] xw0, xw1,
    input  wire [2:0]  xo,
    output wire [63:0] q,
    output wire        bak,
    output wire        slow,
    output wire        put,           // it is put off
    input  wire        free,
    // a result that was put off
    output reg         r_v,
    output reg         r_nar,         // its page is not backed
    output reg  [5:0]  r_t,
    output wire [63:0] r_q,
    input  wire        r_ack,
    output wire        busy_ld,       // there are more to come
    // Wishbone, pipelined, 16 bytes per address
    input  wire        dclk,
    input  wire        dready,        // the DRAM is up
    output wire        wb_stb, wb_we,
    output wire [23:0] wb_addr,
    output wire [127:0] wb_wdata,
    input  wire        wb_stall, wb_ack,
    input  wire [127:0] wb_rdata
);
    localparam WAYS = 4;
    localparam AW = LW + 3;           // 8-byte words in a way
    localparam TW = 22 - LW;          // tag bits
    localparam [3:0] RUN = 0, LOOK = 1, CHECK = 2, ZERO = 3, EVICT = 4, WAIT = 5, FILL = 6, CLEAR = 7;
    (* fsm_encoding = "none" *) reg [3:0] s = RUN;     // recoding it loses the initial value

    // ---- the queue ----
    // h: the next one to start. b: the one whose tag and data have been read.
    // If its line is not here, b fetches it and then starts again, `sure`.
    localparam QD = 4;
    (* ram_style = "distributed" *) reg [112:0] que [0:(1<<QD)-1];
    reg  [QD:0]   wp = 0, rp = 0;
    wire          qe = wp == rp;
    wire [QD:0]   qn = wp - rp;
    wire          h_st, h_ask, h_blk, h_two;
    wire [27:0]   h_ea;   wire [8:0] h_dst;   wire [7:0] h_swe;   wire [63:0] h_sd;
    assign {h_st, h_ask, h_blk, h_two, h_ea, h_dst, h_swe, h_sd} = que[rp[QD-1:0]];
    wire [AW-1:0] h_w0 = h_ea[3 +: AW], h_w1 = h_w0 + 1'b1;
    reg           b_v = 0, b_sure;
    reg           b_st, b_ask, b_blk, b_two;           // blk: the core waits for it; two: it goes on in the next line
    reg  [27:0]   b_ea;   reg [8:0] b_dst;    reg [7:0] b_swe;    reg [63:0] b_sd;
    reg  [AW-1:0] b_w1;
    reg  [1:0]    b_y0, b_y1;                          // `sure`: the ways of its line and of the next
    reg           sure = 0;                            // the next to start is
    reg           b_bak;                               // ... and whether its pages are backed
    reg           dead = 0;                            // a reset took the core away from what b fetches
    reg           free_p = 0;                          // free is to be done, once the queue is empty

    reg  [21:0]   cur;                // the line being looked at: b's, or the next
    reg           second;
    reg           z;                  // the page was unbacked: its lines are zeros, whatever the DRAM has
    reg           ev;                 // wbuf holds a line to write
    reg  [3:0]    n;                  // counts words, or pairs of them
    reg  [10:0]   zi = 0;             // counts what CLEAR clears
    wire [LW-1:0] ci  = cur[LW-1:0];
    wire [15:0]   cpg = cur[21:6];    // its page

    // The dclk side does one request at a time: op and oa stay as they are from
    // the change of t until done_t follows it.
    localparam [1:0] O_READ = 0, O_WRITE = 1, O_ZERO = 2;     // a line, a line, a page
    reg           t = 0;
    reg  [1:0]    op;
    reg  [21:0]   oa;
    reg           done_t = 0;                          // dclk's
    (* ASYNC_REG = "TRUE" *) reg [1:0] done_s = 0;
    wire          busy = t != done_s[1];

    // ---- tags: read with the address in X, so that Y knows at once ----
    reg  [WAYS*(TW+1)-1:0] tags [0:(1<<LW)-1];         // {valid, tag} of each way
    reg  [WAYS*(TW+1)-1:0] tag_q;
    (* ram_style = "distributed" *) reg [1:0] turn [0:(1<<LW)-1];
    wire [1:0]    vy = turn[ci];                       // the way that cur's line goes into
    // The memories are X's to read when b does not need them, also while b
    // waits for the DRAM. While b cannot give its result away they stand still.
    wire          b_full = s == RUN && b_v && !b_st && !b_blk && r_v && !r_ack;
    wire          for_x = (s == RUN && qe && !(b_v && b_st) && !b_full || s == WAIT) && !free_p;
    reg           fresh = 0;                           // what was read is for the access now in Y
    wire          fill_last = s == FILL && n == 4'd3;
    wire [LW-1:0] tag_ra = s == RUN ? h_w0[AW-1:3] : ci;
    wire [LW-1:0] tag_wa = s == CLEAR ? zi[LW-1:0] : ci;
    always @(posedge clk) begin
        if (!b_full) tag_q <= tags[for_x ? xw0[AW-1:3] : tag_ra];
        for (int w = 0; w < WAYS; w = w + 1)
            if (s == CLEAR || fill_last && vy == w) tags[tag_wa][w*(TW+1) +: TW+1] <= {s != CLEAR, cur[21:LW]};
        if (fill_last) turn[ci] <= vy + 1'b1;
    end
    // which way has Y's line, and which cur's: one of them at most
    reg  [WAYS-1:0] hy, hc;
    always @* for (int w = 0; w < WAYS; w = w + 1) begin
        hy[w] = tag_q[w*(TW+1) +: TW+1] == {1'b1, ea[27:6+LW]};
        hc[w] = tag_q[w*(TW+1) +: TW+1] == {1'b1, cur[21:LW]};
    end
    wire [1:0]    yy = {hy[3] | hy[2], hy[3] | hy[1]}, cy = {hc[3] | hc[2], hc[3] | hc[1]};
    wire [TW:0]   vtag = tag_q[vy*(TW+1) +: TW+1];
    wire          two  = span && &ea[5:3];             // it goes on in the next line
    reg           st_p = 0;                            // a store is in the queue, the last one right before st_at
    reg  [QD:0]   st_at;
    wire          idle = s == RUN && qe && !b_v;
    // done at once: a store if nothing is before it, a load if no store is
    wire          fast = fresh && hy != 0 && !two && !ask && (st ? idle : !st_p);
    wire          chit = hc != 0;
    wire          b_hit = b_sure || chit && !b_two && !b_ask;
    wire          b_ok  = s == RUN && b_v && b_hit && !b_full;
    wire          b_go  = s == RUN && b_v && b_hit && b_blk;
    wire          take  = s == RUN && !qe && (!b_v || b_ok && !b_st);   // not right behind a store: it reads what that writes

    // ---- Y's access ----
    wire          room = qn < (1<<QD) - 1 && !free_p;  // b's place may be needed again
    reg           blk_q = 0;                           // Y's access, which the core waits for, is in the queue
    wire          enq  = req && !fast && room && !blk_q && !rst;
    assign        go   = !req || rst || fast || bg && room || b_go;
    assign        put  = bg && !fast;
    assign        slow = blk_q;                        // go is high: b has it
    assign        bak  = blk_q ? !b_sure || b_bak : fast;        // what is in the cache is backed
    always @(posedge clk) begin
        held  <= !go;
        fresh <= for_x && go && !free;
        if (enq) begin
            que[wp[QD-1:0]] <= {st, ask, !bg, two, ea, dst, swe, sd};
            wp <= wp + 1'b1;
        end
        blk_q <= !go && (blk_q || enq);
        if (b_ok && b_st && st_at == rp) st_p <= 1'b0;
        if (enq && st) begin st_p <= 1'b1; st_at <= wp + 1'b1; end
        if (rst) begin wp <= 0; st_p <= 1'b0; blk_q <= 1'b0; end
    end

    // ---- a result for the core ----
    reg  [63:0]   r_raw;
    reg  [2:0]    r_o, r_sw;                           // {sign, width}
    reg  [QD:0]   nl = 0;                              // loads put off and not written yet
    wire          enq_l = enq && bg && !st;
    assign        busy_ld = nl != 0;
    always @(posedge clk) begin
        if (r_ack) r_v <= 1'b0;
        if (b_ok && !b_st && !b_blk) begin
            r_v <= 1'b1;
            r_nar <= b_sure && !b_bak;
            r_raw <= q;
            {r_o, r_sw, r_t} <= {b_ea[2:0], b_dst};
        end
        nl <= nl + {{QD{1'b0}}, enq_l} - {{QD{1'b0}}, r_v && r_ack};
        if (rst) begin r_v <= 1'b0; nl <= 0; end
    end
    initial r_v = 1'b0;
    reg  [63:0]   rot;
    always @* for (int i = 0; i < 8; i = i + 1) rot[8*i +: 8] = r_raw[8*((r_o + i) & 7) +: 8];
    wire          sx = r_sw[2] && (r_sw[1:0] == 2'd0 ? rot[7] : r_sw[1:0] == 2'd1 ? rot[15] : rot[31]);
    assign r_q = {r_sw[1:0] == 2'd3 ? rot[63:32] : {32{sx}}, r_sw[1] ? rot[31:16] : {16{sx}},
                  r_sw[1:0] != 2'd0 ? rot[15:8] : {8{sx}}, rot[7:0]};

    // ---- the lines that differ from the DRAM ----
    wire [1:0]    by = b_sure ? b_y0 : cy;             // the way of b's line
    (* ram_style = "distributed" *) reg dirty [0:(WAYS<<LW)-1];
    wire          set_d = req && st && fast || b_ok && b_st || s == CHECK && chit && b_st;
    wire [LW+1:0] dirty_wa = idle ? {yy, ea[6 +: LW]} : {fill_last ? vy : by, ci};
    always @(posedge clk) if (set_d || fill_last) dirty[dirty_wa] <= set_d || b_st && !dead;

    // ---- pages ----
    reg  [31:0]   pages [0:2047];
    reg  [31:0]   pg_q;
    wire          pg_we = s == CLEAR || s == ZERO && !busy && !ev;
    wire [10:0]   pg_wa = s == CLEAR ? zi : cpg[15:5];
    wire [31:0]   pg_wd = s == CLEAR ? 32'd0 : pg_q | 32'd1 << cpg[4:0];
    always @(posedge clk) begin
        pg_q <= pages[cpg[15:5]];
        if (pg_we) pages[pg_wa] <= pg_wd;
    end

    // ---- data: eight byte lanes, as in the core, and in each the byte of every way ----
    // A line goes out a word at a time, while the new one is being read, and
    // comes in two at a time: the port that reads can also write.
    wire [127:0]   rb_q;
    wire           filling = s == FILL;
    wire [127:0]   fd = z ? 128'd0 : rb_q;
    wire [AW-1:0]  line_w = {ci, filling ? {n[1:0], 1'b0} : n[2:0]};
    // who stores: b, or Y
    wire [2:0]     c_o   = idle ? ea[2:0] : b_ea[2:0];
    wire [AW-1:0]  c_w0  = idle ? ea[3 +: AW] : b_ea[3 +: AW], c_w1 = idle ? w1[AW-1:0] : b_w1;
    wire [7:0]     c_swe = idle ? swe : b_swe;
    wire [63:0]    c_sd  = idle ? sd : b_sd;
    wire           c_we  = req && st && fast || b_ok && b_st;
    genvar g;
    generate for (g = 0; g < 8; g = g + 1) begin : lane
        reg  [8*WAYS-1:0] m [0:(1<<AW)-1];
        reg  [8*WAYS-1:0] mq;
        // this lane may be in the next word
        wire [AW-1:0] ra = for_x ? (g < xo ? xw1 : xw0) : s == EVICT || filling ? line_w : g < h_ea[2:0] ? h_w1 : h_w0;
        wire [AW-1:0] wa = filling ? line_w | 1'b1 : g < c_o ? c_w1 : c_w0;
        wire [1:0] bgy = b_two && g < b_ea[2:0] ? b_y1 : by;                   // and there in another way
        wire [1:0] wy = filling ? vy : idle ? yy : bgy;
        wire       we = filling || c_we && c_swe[g];
        always @(posedge clk) if (!b_full) begin
            mq <= m[ra];
            for (int w = 0; w < WAYS; w = w + 1) if (filling && vy == w) m[ra][8*w +: 8] <= fd[8*g +: 8];
        end
        always @(posedge clk) for (int w = 0; w < WAYS; w = w + 1)
            if (we && wy == w) m[wa][8*w +: 8] <= filling ? fd[64+8*g +: 8] : c_sd[8*g +: 8];
        assign q[8*g +: 8] = mq[8*(fresh ? yy : s == EVICT ? vy : bgy) +: 8];
    end endgenerate

    // ---- to the dclk side and back ----
    always @(posedge clk) done_s <= {done_s[0], done_t};
    (* ram_style = "distributed" *) reg [127:0] wbuf [0:7];   // a line on its way out, and one of zeros
    (* ram_style = "distributed" *) reg [127:0] rbuf [0:3];   // ... and in
    assign rb_q = rbuf[n[1:0]];
    // EVICT: word n-1 has been read
    reg  [63:0]  ev_lo;
    reg  [21:0]  ev_a;
    wire [2:0]   ev_n = n[2:0] - 3'd1;
    always @(posedge clk) if (s == EVICT) begin
        if (!ev_n[0]) ev_lo <= q;
        if (n != 0 && ev_n[0]) wbuf[{1'b0, ev_n[2:1]}] <= {q, ev_lo};
    end

    // The line of b that is `cur` is here, in this way: on to its next one, or b starts again.
    task line_done(input [1:0] way);
        begin
            if (second) b_y1 <= way; else b_y0 <= way;
            second <= 1'b1;
            cur <= cur + 1'b1;
            if (dead) s <= RUN;
            else if (b_two && !second) s <= LOOK;
            else again(1'b1);
        end
    endtask
    task again(input backed);
        begin
            s <= RUN;
            b_v <= 1'b0; rp <= rp - 1'b1;
            sure <= 1'b1; b_bak <= backed;
        end
    endtask
    always @(posedge clk) begin
        n <= n + 1'b1;
        dead <= s != RUN && s != CLEAR && (dead || rst);
        free_p <= free || free_p && !idle;
        case (s)
            RUN: begin
                if (b_ok) b_v <= 1'b0;
                if (take) begin
                    {b_st, b_ask, b_blk, b_two, b_ea, b_dst, b_swe, b_sd} <= {h_st, h_ask, h_blk, h_two, h_ea, h_dst, h_swe, h_sd};
                    b_w1 <= h_w1;
                    b_v <= 1'b1; b_sure <= sure;
                    sure <= 1'b0;
                    rp  <= rp + 1'b1;
                    cur <= h_ea[27:6];
                end
                second <= chit && !b_ask;              // then it is only the second line that is in question
                if (b_v && !b_hit && !rst) begin
                    if (chit && !b_ask) cur <= cur + 1'b1;
                    b_y0 <= cy;
                    s <= LOOK;
                end
                if (free_p && idle) s <= CLEAR;
            end
            LOOK: s <= CHECK;                          // tag and page are being read
            CHECK: begin
                n <= 0;
                z <= !pg_q[cpg[4:0]];
                if (dead) s <= RUN;
                else if (chit && !b_ask) line_done(cy);
                else if (chit || b_ask || !b_st && !pg_q[cpg[4:0]]) again(chit || pg_q[cpg[4:0]]);
                else if (!busy) begin
                    // ask for the line, and save the one it replaces while waiting
                    if (pg_q[cpg[4:0]]) begin op <= O_READ; oa <= cur; t <= !t; end
                    ev <= vtag[TW] && dirty[{vy, ci}];
                    ev_a <= {vtag[TW-1:0], ci};
                    s <= vtag[TW] && dirty[{vy, ci}] ? EVICT : pg_q[cpg[4:0]] ? WAIT : ZERO;
                end
            end
            EVICT: if (n == 4'd8) s <= z ? ZERO : WAIT;
            // the saved line first, as zeroing takes long
            ZERO: begin
                n <= 0;
                if (!busy) begin
                    op <= ev ? O_WRITE : O_ZERO; oa <= ev ? ev_a : cur; t <= !t;
                    ev <= 1'b0;
                    if (!ev) s <= FILL;
                end
            end
            WAIT: begin
                n <= 0;
                if (!busy) begin
                    if (ev) begin op <= O_WRITE; oa <= ev_a; t <= !t; end
                    s <= FILL;
                end
            end
            FILL: if (fill_last) line_done(vy);
            CLEAR: begin zi <= zi + 1'b1; if (&zi) s <= RUN; end
            default: s <= RUN;
        endcase
        if (rst) begin rp <= 0; b_v <= 1'b0; sure <= 1'b0; end
    end

    // ==== dclk ==================================================================
    (* ASYNC_REG = "TRUE" *) reg [1:0] ts = 0;
    reg          run = 0;
    reg          stb = 0;
    reg  [7:0]   i = 0, k = 0;                         // bursts asked for; answered
    wire [7:0]   last = op == O_ZERO ? 8'd255 : 8'd3;
    wire         start = ts[1] != done_t && dready;
    assign wb_stb   = stb;
    assign wb_we    = op != O_READ;
    assign wb_addr  = op == O_ZERO ? {oa[21:6], i} : {oa, i[1:0]};
    assign wb_wdata = wbuf[{op == O_ZERO, i[1:0]}];
    always @(posedge dclk) begin
        ts <= {ts[0], t};
        if (!run || !dready) begin                     // were the DRAM to start again, so would the request
            i <= 0; k <= 0;
            run <= start; stb <= start;
        end else begin
            if (stb && !wb_stall) begin
                i <= i + 1'b1;
                if (i == last) stb <= 1'b0;
            end
            if (wb_ack) begin
                k <= k + 1'b1;
                if (k == last) begin run <= 1'b0; done_t <= ts[1]; end
            end
        end
        if (run && wb_ack && op == O_READ) rbuf[k[1:0]] <= wb_rdata;
    end

    integer j;
    initial begin
        for (j = 0; j < (1<<LW); j = j + 1) begin tags[j] = 0; turn[j] = 0; end
        for (j = 0; j < (WAYS<<LW); j = j + 1) dirty[j] = 0;
        for (j = 0; j < 2048; j = j + 1) pages[j] = 0;
        for (j = 0; j < 8; j = j + 1) wbuf[j] = 0;
    end
`ifndef SYNTHESIS
    // the pages of the program the core testbench preloads
    initial begin : preload
        string d;
        if ($value$plusargs("prog=%s", d)) $readmemh({d, "/dpages.hex"}, pages);
    end
`endif
endmodule

// The core's clock: a pulse of clk for every clk edge with go high before it.
module clkgate(input wire clk, input wire go, output wire gclk);
`ifdef SYNTHESIS
    // Not BUFGCE: nextpnr-xilinx makes that a BUFGCTRL with IGNORE0 high,
    // which switches at once when CE does, in the middle of a pulse.
    BUFGCTRL #(.IS_IGNORE0_INVERTED(1'b1), .INIT_OUT(1'b0)) g (
        .O(gclk), .I0(clk), .I1(1'b1), .CE0(go), .CE1(1'b0), .S0(1'b1), .S1(1'b0),
        .IGNORE0(1'b1), .IGNORE1(1'b1));
`else
    reg q = 1'b1;
    always @(negedge clk) q <= go;
    assign gclk = clk & q;
`endif
endmodule
