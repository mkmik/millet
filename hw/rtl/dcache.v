// dcache — makes 256 MB of DRAM look like memory that always answers in time.
//
// A write-back cache, direct mapped, 2^LW lines of 64 bytes, between
// millet_core and a DRAM controller with a 128-bit Wishbone port on a clock of
// its own (dclk). An access to a line that is here costs nothing, one to two
// lines that are here 3 clocks. For any other, `go` drops: the core's clock
// stops (clkgate below) until the line has come, so the core itself never has
// to know that DRAM is slow.
//
// It also keeps the promise that memory a program has not used yet is
// "unbacked", and reads as zero once it is: one bit per 4 KB page says whether
// anything was stored there. The first store to a page writes zeros over the
// whole page in the DRAM (about 4 us; the core goes on meanwhile, until it
// needs the DRAM again). `free` forgets all lines and all pages.
//
// `rst` lets the core go on, so that a reset reaches it while it waits, even
// for a DRAM that never comes up. The access it waited for is then given up
// at the next step where that is safe. If it was the first store to a page,
// the page may stay behind as used, and zero.
`default_nettype none
module dcache #(
    parameter LW = 8,
    parameter LOW = 0                 // tests: preload the program's block RAM contents instead (DRAM = 0 in the core)
) (
    input  wire        clk,           // runs always; the core's clock is this one, gated with go
    output wire        go,
    input  wire        rst,           // the core's; on clk
    // the core, see its dr_* ports
    input  wire        req, st, ask,
    input  wire [27:0] ea,
    input  wire        span,
    input  wire [63:0] sd,
    input  wire [7:0]  swe,
    input  wire [24:0] w1,
    input  wire [LW+2:0] xw0, xw1,
    input  wire [2:0]  xo,
    output wire [63:0] q,
    output wire        bak,
    output wire        slow,
    input  wire        free,
    // Wishbone, pipelined, 16 bytes per address
    input  wire        dclk,
    input  wire        dready,        // the DRAM is up
    output wire        wb_stb, wb_we,
    output wire [23:0] wb_addr,
    output wire [127:0] wb_wdata,
    input  wire        wb_stall, wb_ack,
    input  wire [127:0] wb_rdata
);
    localparam AW = LW + 3;           // 8-byte words in the cache
    localparam TW = 22 - LW;          // tag bits
    localparam [3:0] IDLE = 0, LOOK = 1, CHECK = 2, ZERO = 3, EVICT = 4, WAIT = 5, FILL = 6, NEXT = 7,
                     DONE = 8, CLEAR = 9, LEAVE = 10;
    (* fsm_encoding = "none" *) reg [3:0] s = IDLE;    // recoding it loses the initial value

    reg  [21:0]   cur;                // the line being looked at; ea's, then w1's
    reg           second;
    reg           backed;             // so far
    reg           z;                  // the page was unbacked: its lines are zeros, whatever the DRAM has
    reg           gone = 0;           // a reset took the core away from this access
    wire          live = req && !gone;
    reg           ev;                 // wbuf holds a line to write
    reg  [3:0]    n;                  // counts words, or pairs of them
    reg  [10:0]   zi = 0;             // counts what CLEAR clears
    wire [LW-1:0] ci  = cur[LW-1:0];
    wire [15:0]   cpg = cur[21:6];    // its page
    wire [24:0]   w0  = ea[27:3];
    wire          two = span && &ea[5:3];             // it goes on in the next line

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
    reg  [TW:0]   tags [0:(1<<LW)-1];                  // {valid, tag}
    reg  [TW:0]   tag_q;
    wire          looking = s != IDLE && s != DONE && s != LEAVE;    // the tag and page of cur, not X's
    wire          fill_last = s == FILL && n == 4'd3;
    wire [LW-1:0] tag_wa = s == CLEAR ? zi[LW-1:0] : ci;
    always @(posedge clk) begin
        tag_q <= tags[looking ? ci : xw0[AW-1:3]];
        if (s == CLEAR || fill_last) tags[tag_wa] <= {s != CLEAR, cur[21:LW]};
    end
    wire hit1 = tag_q == {1'b1, ea[27:6+LW]} && !ask;  // the first line, or all of it:
    wire hit  = hit1 && !two;
    wire chit = tag_q == {1'b1, cur[21:LW]};
    assign go   = !req || rst || s == DONE || s == IDLE && hit;
    assign slow = s == DONE;
    assign bak  = s != DONE || backed;                 // what is in the cache is backed

    // ---- the lines that differ from the DRAM ----
    (* ram_style = "distributed" *) reg dirty [0:(1<<LW)-1];
    wire          set_d = st && (req && s == IDLE && hit1 || live && (s == NEXT || s == CHECK && chit));
    wire [LW-1:0] dirty_wa = s == IDLE ? ea[6 +: LW] : ci;
    always @(posedge clk) if (set_d || fill_last) dirty[dirty_wa] <= set_d;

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

    // ---- data: eight byte lanes, as in the core ----
    // A line goes out a word at a time, while the new one is being read, and
    // comes in two at a time: the port that reads can also write.
    wire [127:0]   rb_q;
    wire           filling = s == FILL;
    wire [127:0]   fd = z ? 128'd0 : rb_q;
    wire [AW-1:0]  line_w = {ci, filling ? {n[1:0], 1'b0} : n[2:0]};
    genvar g;
    generate for (g = 0; g < 8; g = g + 1) begin : lane
        reg  [7:0] m [0:(1<<AW)-1];
        reg  [7:0] mq;
        wire       y1 = g < ea[2:0];                   // this lane is in the next word
        wire [AW-1:0] ya = y1 ? w1[AW-1:0] : w0[AW-1:0];
        wire [AW-1:0] ra = s == NEXT || s == CHECK ? ya : s == EVICT || filling ? line_w : g < xo ? xw1 : xw0;
        wire [AW-1:0] wa = filling ? line_w | 1'b1 : ya;
        wire       we = filling || req && st && swe[g] && (s == IDLE && hit || s == DONE);
        always @(posedge clk) begin
            mq <= m[ra];
            if (filling) m[ra] <= fd[8*g +: 8];
        end
        always @(posedge clk) if (we) m[wa] <= filling ? fd[64+8*g +: 8] : sd[8*g +: 8];
        assign q[8*g +: 8] = mq;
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

    reg          free_p = 0;                           // free came while an access was being given up
    always @(posedge clk) begin
        n <= n + 1'b1;
        gone <= s != IDLE && s != LEAVE && (gone || !req);
        free_p <= s != CLEAR && (free_p || free);
        case (s)
            // LEAVE: after an access that was given up. What tag_q and q hold is
            // not for the request that may be waiting by now, so that one looks.
            IDLE, LEAVE: begin
                second <= two && hit1 && s == IDLE;
                cur <= two && hit1 && s == IDLE ? w1[24:3] : ea[27:6];
                backed <= 1'b1;
                s <= free || free_p ? CLEAR : go ? IDLE : LOOK;
            end
            LOOK: s <= CHECK;                          // tag and page are being read
            CHECK: begin
                n <= 0;
                z <= !pg_q[cpg[4:0]];
                if (!live) s <= LEAVE;
                else if (chit) s <= ask || !two || second ? DONE : NEXT;   // the words are being read
                else if (!pg_q[cpg[4:0]] && !st) begin backed <= 1'b0; s <= DONE; end
                else if (ask) s <= DONE;
                else if (!busy) begin
                    // ask for the line, and save the one it replaces while waiting
                    if (pg_q[cpg[4:0]]) begin op <= O_READ; oa <= cur; t <= !t; end
                    ev <= tag_q[TW] && dirty[ci];
                    ev_a <= {tag_q[TW-1:0], ci};
                    s <= tag_q[TW] && dirty[ci] ? EVICT : pg_q[cpg[4:0]] ? WAIT : ZERO;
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
            FILL: if (fill_last) s <= NEXT;
            NEXT: begin                                // reads the words, in case this was the last line
                second <= 1'b1;
                cur <= w1[24:3];
                s <= !live ? LEAVE : two && !second ? LOOK : DONE;
            end
            DONE: s <= IDLE;                           // the core moves on
            CLEAR: begin zi <= zi + 1'b1; if (&zi) s <= IDLE; end
            default: s <= IDLE;
        endcase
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
        for (j = 0; j < (1<<LW); j = j + 1) begin tags[j] = 0; dirty[j] = 0; end
        for (j = 0; j < 2048; j = j + 1) pages[j] = 0;
        for (j = 0; j < 8; j = j + 1) wbuf[j] = 0;
    end
`ifndef SYNTHESIS
    // the pages of the program the core testbench preloads
    initial begin : preload
        string d;
        reg pg [0:7];
        if ($value$plusargs("prog=%s", d)) begin
            if (LOW == 0) $readmemh({d, "/dpages.hex"}, pages);
            else begin
                $readmemh({d, "/pages.hex"}, pg);
                for (int p = 0; p < 8; p = p + 1) pages[0][p] = pg[p];
            end
        end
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
