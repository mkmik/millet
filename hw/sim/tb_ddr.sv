// The way to the DRAM as it is on the board: dcache.v, UberDDR3 with Xilinx's
// I/O cells, and Micron's model of a DDR3 chip, which checks the timing of every
// command. The testbench plays the core: random loads and stores, of all
// widths and at all offsets, against a copy of its own. Half of the loads may
// be put off; it checks those when their results come. Now and then it asks
// for a page only, frees all of the memory, or resets the core for a few
// clocks. Icarus Verilog runs it (make ddr); UberDDR3's repository has the
// models. With FAST defined dram_model.sv is in the place of the controller and
// the chip, and Verilator runs it (make test-cache): a thousand times faster,
// for many more accesses.
`timescale 1ps / 1ps
module tb_ddr #(
    parameter LW = 2                  // 4 lines, so that they push each other out; 8 is the board's
);
    reg cclk = 0, dclk = 1, ck = 1, ck90 = 1, refclk = 1, rst_n = 0;
    always #10000 cclk = !cclk;
    always #6400 dclk = !dclk;
    always #1600 ck = !ck;
    always #2400 refclk = !refclk;
    initial begin #800; forever #1600 ck90 = !ck90; end
    initial #100000 rst_n = 1;

    wire go, gclk;
    clkgate gate (.clk(cclk), .go(go), .gclk(gclk));

    // X: the access that comes next; Y: the one being made
    reg         xv = 0, xst = 0, xask = 0, xfree = 0, yv = 0, yst = 0, yask = 0, yfree = 0, rst = 0,
                xbg = 0, ybg = 0, xext = 0, yext = 0;
    reg  [27:0] xea = 0, yea = 0;
    reg  [1:0]  xw = 0, yw = 0;
    reg  [63:0] xd = 0, yd = 0;
    wire [24:0] xw0 = xask ? yea[27:3] : xea[27:3], xw1 = xw0 + 1;   // the core asks for a page while X is elsewhere
    reg  [63:0] sd;
    reg  [7:0]  swe;
    integer l;
    always @* for (l = 0; l < 8; l = l + 1) begin
        sd[8*l +: 8] = yd[8*((l - yea[2:0]) & 7) +: 8];
        swe[l] = ((l - yea[2:0]) & 7) < (1 << yw);
    end
    // the loads that were put off, in order: {backed, value}
    reg [64:0] late [0:63];
    integer    pw = 0, pr = 0, puts = 0;
    reg [5:0]  yt = 0;                // the number of the one in Y
    wire [63:0]  q;
    wire         held, put, r_v, r_nar, busy_ld;
    wire [5:0]   r_t;
    wire [63:0]  r_q;
    reg          r_ack = 0;
    wire         bak, slow, wb_stb, wb_we, wb_stall, wb_ack, dready;
    wire [23:0]  wb_addr;
    wire [127:0] wb_wdata, wb_rdata;
    dcache #(.LW(LW)) cache (
        .clk(cclk), .go(go), .held(held), .rst(rst), .req(yv), .st(yst), .ask(yask), .bg((ybg || yst) && !yask),
        .dst({yext, yw, yt}), .put(put), .r_v(r_v), .r_nar(r_nar), .r_t(r_t), .r_q(r_q), .r_ack(r_ack), .busy_ld(busy_ld),
        .ea(yea), .span(yea[2:0] + (1 << yw) > 8), .sd(sd), .swe(swe), .w1(yea[27:3] + 25'd1),
        .xw0(xw0[LW+2:0]), .xw1(xw1[LW+2:0]), .xo(xea[2:0]),
        .q(q), .bak(bak), .slow(slow), .free(yfree),
        .dclk(dclk), .dready(dready), .wb_stb(wb_stb), .wb_we(wb_we), .wb_addr(wb_addr), .wb_wdata(wb_wdata),
        .wb_stall(wb_stall), .wb_ack(wb_ack), .wb_rdata(wb_rdata)
    );

`ifdef FAST
    dram_model dram (
        .clk(dclk), .ready(dready), .stb(wb_stb), .we(wb_we), .addr(wb_addr), .wdata(wb_wdata),
        .stall(wb_stall), .ack(wb_ack), .rdata(wb_rdata)
    );
`else
    wire        ck_p, ck_n, reset_n, cke, cs_n, ras_n, cas_n, we_n, odt;
    wire [13:0] a;
    wire [2:0]  ba;
    wire [1:0]  dm, dqs, dqs_n;
    wire [15:0] dq;
    // as in au_top.v, but for a chip of 8 Gbit, the only one there is a
    // model of (it is slower to refresh), and with a short start (MICRON_SIM)
    ddr3_top #(
        .CONTROLLER_CLK_PERIOD(12_800), .DDR3_CLK_PERIOD(3_200), .ROW_BITS(14), .COL_BITS(10), .BA_BITS(3),
        .BYTE_LANES(2), .SPEED_BIN(1), .SDRAM_CAPACITY(5), .BIST_MODE(1), .BIST_TEST_DATAMASK(0), .MICRON_SIM(1)
    ) dram (
        .i_controller_clk(dclk), .i_ddr3_clk(ck), .i_ref_clk(refclk), .i_ddr3_clk_90(ck90), .i_rst_n(rst_n),
        .i_wb_cyc(1'b1), .i_wb_stb(wb_stb), .i_wb_we(wb_we), .i_wb_addr(wb_addr), .i_wb_data(wb_wdata),
        .i_wb_sel(16'hffff), .i_aux(4'd0),
        .o_wb_stall(wb_stall), .o_wb_ack(wb_ack), .o_wb_data(wb_rdata), .o_wb_err(), .o_aux(),
        .i_wb2_cyc(1'b0), .i_wb2_stb(1'b0), .i_wb2_we(1'b0), .i_wb2_addr(7'd0), .i_wb2_data(32'd0), .i_wb2_sel(4'd0),
        .o_wb2_stall(), .o_wb2_ack(), .o_wb2_data(),
        .o_ddr3_clk_p(ck_p), .o_ddr3_clk_n(ck_n), .o_ddr3_reset_n(reset_n), .o_ddr3_cke(cke),
        .o_ddr3_cs_n(cs_n), .o_ddr3_ras_n(ras_n), .o_ddr3_cas_n(cas_n), .o_ddr3_we_n(we_n),
        .o_ddr3_addr(a), .o_ddr3_ba_addr(ba), .io_ddr3_dq(dq), .io_ddr3_dqs(dqs), .io_ddr3_dqs_n(dqs_n),
        .o_ddr3_dm(dm), .o_ddr3_odt(odt), .o_calib_complete(dready), .o_debug1(), .i_user_self_refresh(1'b0), .uart_tx()
    );
    ddr3 #(.MEM_BITS(13)) chip (
        .rst_n(reset_n), .ck(ck_p), .ck_n(ck_n), .cke(cke), .cs_n(cs_n), .ras_n(ras_n), .cas_n(cas_n), .we_n(we_n),
        .dm_tdqs(dm), .ba(ba), .addr({2'b00, a}), .dq(dq), .dqs(dqs), .dqs_n(dqs_n), .tdqs_n(), .odt(odt)
    );

    // the average time between refreshes, which the chip's model does not check
    integer refs = 0;
    time    ref_t0 = 0;
    always @(posedge ck_p) if (dready) begin
        if (ref_t0 == 0) ref_t0 = $time;
        if (!cs_n && !ras_n && !cas_n && we_n) refs = refs + 1;
    end
    initial #3_000_000_000 stop(1);
`endif

    // the core's own part: a load right behind a store takes the bytes from it
    reg         zst = 0;
    reg  [63:0] zsd, qf;
    reg  [7:0]  zswe;
    reg  [27:0] zea;
    function [24:0] row(input [27:0] ea, input integer g);
        row = (ea[27:3] + (g < ea[2:0])) & 25'hfff;  // all that millet_core compares
    endfunction
    always @* for (l = 0; l < 8; l = l + 1)
        qf[8*l +: 8] = zst && zswe[l] && !slow && row(yea, l) == row(zea, l) ? zsd[8*l +: 8] : q[8*l +: 8];

    // six pages all over the DRAM; what they hold, and whether anything does
    localparam PAGES = 6;
    reg [7:0]  ref_m [0:PAGES*4096-1];
    reg        used [0:PAGES-1];
    function [27:0] place(input integer p);
        case (p)
            0: place = 28'h0000000; 1: place = 28'h0001000; 2: place = 28'h7fff000;
            3: place = 28'h8000000; 4: place = 28'hfffe000; default: place = 28'hffff000;
        endcase
    endfunction
    integer    n = 0, bad = 0, loads = 0, i, p, off, w, seed = 1, xp = 0, xoff = 0, yp = 0, yoff = 0, N = 2000;
    integer    rseed = 7, hold = 0;
    integer    quiet = 0, resets = 0;
    reg [63:0] want;
    reg        wbak, oxf, lost = 0;      // lost: a store or a free, to a reset
    initial begin
        if (!$value$plusargs("seed=%d", seed)) seed = 1;
        if (!$value$plusargs("n=%d", N)) N = 2000;
    end
    initial for (i = 0; i < PAGES*4096; i = i + 1) begin ref_m[i] = 0; used[i / 4096] = 0; end

    reg started = 0;
    always @(posedge dclk) if (dready) started <= 1;
    always @(posedge gclk) if (started) begin
        // Y is done: stores take effect, loads are checked
        if (yv && yask && !rst && bak !== used[yp]) begin
            bad = bad + 1;
            $display("%h: asked, backed %b, not %b", yea, bak, used[yp]);
        end
        if (yfree) begin
            for (i = 0; i < PAGES*4096; i = i + 1) ref_m[i] = 0;
            for (i = 0; i < PAGES; i = i + 1) used[i] = 0;
        end
        if (yv && !yst && !yask && !rst) begin
            loads = loads + 1;
            wbak = used[yp];
            for (i = 0; i < (1 << yw); i = i + 1) begin
                want[8*i +: 8] = ref_m[yp*4096 + yoff + i];
                if (yoff + i >= 4096) wbak = wbak && used[yp + 1];
            end
            if (put) begin
                for (i = 8 << yw; i < 64; i = i + 1) want[i] = yext && want[(8 << yw) - 1];
                late[pw & 63] = {wbak, want};
                pw = pw + 1; puts = puts + 1;
            end
            else if (bak !== wbak) begin bad = bad + 1; $display("%h: backed %b, not %b", yea, bak, wbak); end
            for (i = 0; i < (1 << yw) && wbak && !put; i = i + 1)
                if (qf[8*((yea[2:0] + i) & 7) +: 8] !== want[8*i +: 8]) begin
                    bad = bad + 1;
                    $display("%h+%0d: read %h, not %h", yea, i, qf[8*((yea[2:0] + i) & 7) +: 8], want[8*i +: 8]);
                end
        end
        if (yv && yst && !rst) for (i = 0; i < (1 << yw); i = i + 1) begin
            ref_m[yp*4096 + yoff + i] = yd[8*i +: 8];
            used[(yp*4096 + yoff + i) / 4096] = 1;
        end
        zst <= yv && yst && !rst; zsd <= sd; zswe <= swe; zea <= yea;
        {yv, yst, yask, yfree, yea, yw, yd, ybg, yext} <= {xv, xst, xask, xfree, xea, xw, xd, xbg, xext};
        yp <= xp; yoff <= xoff; yt <= pw[5:0];
        n = n + 1;
        oxf = xfree;
        // the next one: often near the last, often a store and then a load
        w = $random(seed) & 3;
        if ($random(seed) & 3) off = (xoff + ($random(seed) & 31) - 12) & 4095;
        else begin                               // or at one of eight places in a page, so as to come back to it
            xp = $unsigned($random(seed)) % PAGES;
            off = ($random(seed) & 7) * 576 + ($random(seed) & 63);
        end
        if (xp % 2 == 1 && off + (1 << w) > 4096) off = 4096 - (1 << w);      // the page after is not ours
        xoff = off;
        xea <= place(xp) + off; xw <= w; xd <= {$random(seed), $random(seed)};
        xask  = ($random(seed) & 15) == 0;
        xfree = ($random(seed) & 511) == 0;
        xst <= !xask && ($random(seed) & 1);
        {xbg, xext} <= $random(seed);
        xv <= ($random(seed) & 7) != 0 && n < N;
        // after a reset, nothing for a while. If it hit a store, the memory is
        // freed then, as the monitor does for the next program: whether the
        // store was made, and whether its page is used now, is not known here
        if (rst) begin
            quiet = $random(seed) & ($random(seed) & 1 ? 63 : 3);
            lost = yv && yst || cache.st_p || oxf || yfree || lost;     // st_p: one that was put off
            yv <= 0; yfree <= 0;
            if (lost) quiet = quiet + 1;
        end
        if (quiet != 0) begin quiet = quiet - 1; xv <= 0; xfree = lost && quiet == 0; end
        if (xfree) begin xv <= 0; lost = 0; end
        if (n >= N + 4 && !busy_ld) begin
            if (pr != pw) begin bad = bad + 1; $display("%0d loads without a result", pw - pr); end
`ifndef FAST
            if (($time - ref_t0) / (refs + 1) > 7_800_000) begin bad = bad + 1; $display("%0d refreshes in %0d ps", refs, $time - ref_t0); end
`endif
            stop(0);
        end
    end
    // run_ddr.sh reads this line
    task stop(input timeout);
        begin
            $display("ddr: %0s%0d accesses, %0d resets, %0d loads checked, %0d wrong; %0d loads put off", timeout ? "timeout, " : "", timeout ? n : N, resets, loads, bad, puts);
            $finish;
        end
    endtask
    // A reset gets the core out of any wait, so this is what notices waits that do not end by themselves.
    // Clearing all pages takes 2048 clocks, and up to 15 accesses can be before it. The last third of the accesses
    // has no resets.
    integer waited = 0;
    always @(posedge cclk) begin
        waited = go && n < N + 4 || r_v && r_ack ? 0 : waited + 1;
        if (waited == 6000) stop(1);
    end
    always @(posedge cclk) begin
        r_ack <= $random(rseed) & 1;
        if (rst) pr = pw;
        else if (r_v && r_ack) begin
            if (pr == pw || r_t !== pr[5:0] || r_nar === late[pr & 63][64] || !r_nar && r_q !== late[pr & 63][63:0]) begin
                bad = bad + 1;
                $display("load %0d, put off: got %h for %0d, backed %b, not %h", pr, r_q, r_t, !r_nar, late[pr & 63]);
            end
            pr = pr + 1;
        end
        rst <= 0;
`ifdef FAST
        dram.down <= 0;
`endif
        if (hold != 0) begin rst <= 1; hold <= hold - 1; end
        else if (n < N - N / 3 && ($random(rseed) & 4095) == 0) begin
            rst <= 1; hold <= resets & 3; resets = resets + 1;
`ifdef FAST
            dram.down <= resets % 7 == 0;    // the board's PLL lost its lock
`endif
        end
    end

endmodule
