// Alchitry Au top level: pins, clocks, and the DRAM controller. The rest is
// in board.v.
//
// The DRAM (AS4C128M16D3LB, 256 MB, 16 bits wide) runs at 312.5 MHz, near the
// slowest a DDR3 chip may go (303 MHz), and its controller, UberDDR3, at a
// quarter of that. (github.com/AngeloJacobo/UberDDR3; the Makefile downloads
// it.) It sets itself up and tests the memory after power-on. The reset
// button leaves it alone, so that a loaded program stays.
`default_nettype none
module au_top #(
    parameter CLKDIV = 1              // the core runs at 100 MHz / 2^CLKDIV, 1 to 3
) (
    input  wire        clk,           // 100 MHz
    input  wire        rst_n,
    input  wire        usb_rx,
    output wire        usb_tx,
    output wire [7:0]  led,
    output wire        ddr3_clk_p, ddr3_clk_n, ddr3_reset_n, ddr3_cke, ddr3_cs_n,
    output wire        ddr3_ras_n, ddr3_cas_n, ddr3_we_n, ddr3_odt,
    output wire [13:0] ddr3_addr,
    output wire [2:0]  ddr3_ba,
    output wire [1:0]  ddr3_dm,
    inout  wire [15:0] ddr3_dq,
    inout  wire [1:0]  ddr3_dqs_p, ddr3_dqs_n
);
    wire fb, locked, core_p, dclk_p, ck_p, ck90_p, ref_p, dclk, ck, ck90, refclk;
    PLLE2_ADV #(
        .CLKIN1_PERIOD(10.0), .DIVCLK_DIVIDE(2), .CLKFBOUT_MULT(25),   // 1250 MHz
        .CLKOUT0_DIVIDE(16),                         // 78.1 MHz: the controller
        .CLKOUT1_DIVIDE(4),                          // 312.5 MHz: the DRAM
        .CLKOUT2_DIVIDE(6),                          // 208 MHz: what IDELAYCTRL measures by
        .CLKOUT3_DIVIDE(4), .CLKOUT3_PHASE(90.0),    // 312.5 MHz, a quarter later, for DQS
        .CLKOUT4_DIVIDE((25 << CLKDIV) / 2),         // the core
        .COMPENSATION("INTERNAL")
    ) pll (
        .CLKIN1(clk), .CLKFBIN(fb), .CLKFBOUT(fb), .RST(1'b0), .LOCKED(locked),
        .CLKOUT0(dclk_p), .CLKOUT1(ck_p), .CLKOUT2(ref_p), .CLKOUT3(ck90_p), .CLKOUT4(core_p)
    );
    BUFG b0 (.I(dclk_p), .O(dclk));
    BUFG b1 (.I(ck_p),   .O(ck));
    BUFG b2 (.I(ref_p),  .O(refclk));
    BUFG b3 (.I(ck90_p), .O(ck90));

    wire         wb_stb, wb_we, wb_stall, wb_ack, dready;
    wire [23:0]  wb_addr;
    wire [127:0] wb_wdata, wb_rdata;
    board #(.CLK_HZ(100_000_000 >> CLKDIV)) board (
        .clk(core_p), .rst_n(rst_n && locked), .usb_rx(usb_rx), .usb_tx(usb_tx), .led(led),
        .dclk(dclk), .dready(dready), .wb_stb(wb_stb), .wb_we(wb_we), .wb_addr(wb_addr), .wb_wdata(wb_wdata),
        .wb_stall(wb_stall), .wb_ack(wb_ack), .wb_rdata(wb_rdata)
    );

    // The controller and its IDELAYCTRL only see a reset that is on while dclk runs.
    reg [7:0] up = 0;
    always @(posedge dclk or negedge locked) if (!locked) up <= 0; else up <= {up[6:0], 1'b1};

    ddr3_top #(
        .CONTROLLER_CLK_PERIOD(12_800), .DDR3_CLK_PERIOD(3_200),       // ps
        .ROW_BITS(14), .COL_BITS(10), .BA_BITS(3), .BYTE_LANES(2),
        .SPEED_BIN(1),                               // the timing of the slowest DDR3, DDR3-1066
        .SDRAM_CAPACITY(3),                          // 2 Gbit
        .BIST_MODE(1), .BIST_TEST_DATAMASK(0)        // test most addresses once; dcache writes whole bursts only
    ) dram (
        .i_controller_clk(dclk), .i_ddr3_clk(ck), .i_ref_clk(refclk), .i_ddr3_clk_90(ck90), .i_rst_n(up[7]),
        .i_wb_cyc(1'b1), .i_wb_stb(wb_stb), .i_wb_we(wb_we), .i_wb_addr(wb_addr), .i_wb_data(wb_wdata),
        .i_wb_sel(16'hffff), .i_aux(4'd0),
        .o_wb_stall(wb_stall), .o_wb_ack(wb_ack), .o_wb_data(wb_rdata), .o_wb_err(), .o_aux(),
        .i_wb2_cyc(1'b0), .i_wb2_stb(1'b0), .i_wb2_we(1'b0), .i_wb2_addr(7'd0), .i_wb2_data(32'd0), .i_wb2_sel(4'd0),
        .o_wb2_stall(), .o_wb2_ack(), .o_wb2_data(),
        .o_ddr3_clk_p(ddr3_clk_p), .o_ddr3_clk_n(ddr3_clk_n), .o_ddr3_reset_n(ddr3_reset_n), .o_ddr3_cke(ddr3_cke),
        .o_ddr3_cs_n(ddr3_cs_n), .o_ddr3_ras_n(ddr3_ras_n), .o_ddr3_cas_n(ddr3_cas_n), .o_ddr3_we_n(ddr3_we_n),
        .o_ddr3_addr(ddr3_addr), .o_ddr3_ba_addr(ddr3_ba), .io_ddr3_dq(ddr3_dq),
        .io_ddr3_dqs(ddr3_dqs_p), .io_ddr3_dqs_n(ddr3_dqs_n), .o_ddr3_dm(ddr3_dm), .o_ddr3_odt(ddr3_odt),
        .o_calib_complete(dready), .o_debug1(), .i_user_self_refresh(1'b0), .uart_tx()
    );
endmodule
