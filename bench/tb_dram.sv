// Is dram_ctrl.sv as slow as the complete DRAM, clock by clock? The same
// requests go to both, in two simulations that write when each one was taken
// and when its answer came. `make dram` compares the two files.
//
// REAL: UberDDR3 with Xilinx's I/O cells and Micron's model of a chip, in
// Icarus Verilog, wired as in hw/sim/tb_ddr.sv. Without it, dram_ctrl.sv.
`timescale 1ps / 1ps
module tb_dram;
    reg dclk = 1, ck = 1, ck90 = 1, refclk = 1, rst_n = 0;
    always #6400 dclk = !dclk;
    always #1600 ck = !ck;
    always #2400 refclk = !refclk;
    initial begin #800; forever #1600 ck90 = !ck90; end
    initial #100000 rst_n = 1;

    reg          stb = 0, we = 0;
    reg  [23:0]  addr = 0;
    wire [127:0] wdata = {4{8'h55, addr}}, rdata;
    wire         stall, ack, ready;
    // the only size there is a model of is 8 Gbit (CAPACITY 5)
`ifdef REAL
    wire        ck_p, ck_n, reset_n, cke, cs_n, ras_n, cas_n, we_n, odt;
    wire [13:0] a;
    wire [2:0]  ba;
    wire [1:0]  dm, dqs, dqs_n;
    wire [15:0] dq;
    ddr3_top #(
        .CONTROLLER_CLK_PERIOD(12_800), .DDR3_CLK_PERIOD(3_200), .ROW_BITS(14), .COL_BITS(10), .BA_BITS(3),
        .BYTE_LANES(2), .SPEED_BIN(1), .SDRAM_CAPACITY(5), .BIST_MODE(1), .BIST_TEST_DATAMASK(0), .MICRON_SIM(1)
    ) dram (
        .i_controller_clk(dclk), .i_ddr3_clk(ck), .i_ref_clk(refclk), .i_ddr3_clk_90(ck90), .i_rst_n(rst_n),
        .i_wb_cyc(1'b1), .i_wb_stb(stb), .i_wb_we(we), .i_wb_addr(addr), .i_wb_data(wdata), .i_wb_sel(16'hffff),
        .i_aux(4'd0), .o_wb_stall(stall), .o_wb_ack(ack), .o_wb_data(rdata), .o_wb_err(), .o_aux(),
        .i_wb2_cyc(1'b0), .i_wb2_stb(1'b0), .i_wb2_we(1'b0), .i_wb2_addr(7'd0), .i_wb2_data(32'd0), .i_wb2_sel(4'd0),
        .o_wb2_stall(), .o_wb2_ack(), .o_wb2_data(),
        .o_ddr3_clk_p(ck_p), .o_ddr3_clk_n(ck_n), .o_ddr3_reset_n(reset_n), .o_ddr3_cke(cke),
        .o_ddr3_cs_n(cs_n), .o_ddr3_ras_n(ras_n), .o_ddr3_cas_n(cas_n), .o_ddr3_we_n(we_n),
        .o_ddr3_addr(a), .o_ddr3_ba_addr(ba), .io_ddr3_dq(dq), .io_ddr3_dqs(dqs), .io_ddr3_dqs_n(dqs_n),
        .o_ddr3_dm(dm), .o_ddr3_odt(odt), .o_calib_complete(ready), .o_debug1(), .i_user_self_refresh(1'b0), .uart_tx()
    );
    ddr3 #(.MEM_BITS(13)) chip (
        .rst_n(reset_n), .ck(ck_p), .ck_n(ck_n), .cke(cke), .cs_n(cs_n), .ras_n(ras_n), .cas_n(cas_n), .we_n(we_n),
        .dm_tdqs(dm), .ba(ba), .addr({2'b00, a}), .dq(dq), .dqs(dqs), .dqs_n(dqs_n), .tdqs_n(), .odt(odt)
    );
    `define CTRL dram.ddr3_controller_inst
`else
    dram_ctrl #(.CAPACITY(5)) dram (.clk(dclk), .ready, .stb, .we, .addr, .wdata, .stall, .ack, .rdata);
    `define CTRL dram.c
`endif

    // Both start right after a refresh, which is the only long stall while nothing is asked for.
    integer      n = 0, asked = 0, answered = 0, gap = 0, idle = 0, bursts = 0, N = 3000, f;
    reg          on = 0;
    reg  [31:0]  r = 1;
    reg  [23:0]  line = 0;
    string       fn;
    initial begin
        void'($value$plusargs("seed=%d", r));
        void'($value$plusargs("n=%d", N));
        if (!$value$plusargs("log=%s", fn)) $finish;
        f = $fopen(fn, "w");
    end
    // what caches do: whole lines, near the last one or far away, reads or writes, at once or after a while
    always @(posedge dclk) if (ready) begin
        idle <= stall ? idle + 1 : 0;
        if (!on && idle > 10 && !stall) begin
            on <= 1;
            $display("added to a read: %0d, shifted: %0d, late: %b", `CTRL.added_read_pipe_max, `CTRL.shift_read_pipe, `CTRL.lane_write_dq_late);
        end
        if (on) begin
            n <= n + 1;
            if (stb && !stall) begin
                $fwrite(f, "%0d: %s %h taken\n", n, we ? "write" : "read", addr);
                asked <= asked + 1;
            end
            if (ack) begin
                $fwrite(f, "%0d: answer %0d\n", n, answered);
                answered <= answered + 1;
            end
            if (!stb || !stall) begin
                if (bursts != 0) begin
                    stb <= 1; addr <= {line[23:2], 2'(4 - bursts)}; bursts <= bursts - 1;
                end else begin
                    stb <= 0;
                    if (gap != 0) gap <= gap - 1;
                    else if (asked < N && asked - answered < 40) begin
                        // not $random: the two simulators draw from it in different orders
                        r = r * 32'd1664525 + 32'd1013904223;
                        line = r[31:28] < 8 ? line + 4 : r[31:28] < 12 ? line ^ (24'h1 << (r[27:25] + 8)) : r[27:4];
                        r = r * 32'd1664525 + 32'd1013904223;
                        we <= r[31:30] == 0;
                        bursts <= 4;
                        gap <= r[29:27] < 4 ? 0 : r[29:27] < 7 ? r[26:23] : r[26:20];
                    end
                end
            end
            if (asked >= N && asked == answered) begin
                $display("%0d requests in %0d clocks", asked, n);
                $fclose(f);
                $finish;
            end
        end
    end
endmodule
