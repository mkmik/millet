// The DRAM as slow as it is on the board, clock by clock (simulation only).
// Same ports as dram_model.sv, which is quicker to simulate but only about
// right.
//
// When a request is taken and when its answer comes is up to the controller,
// UberDDR3, so that is the real one here. Its answer comes a fixed number of
// clocks after it sent the command: it never looks at the chip's pins for
// that. So the I/O cells and the chip can be left out, and the bytes are kept
// here. What is skipped is power-on, where the controller sets up the chip and
// finds out how long the wires are.
//
// `make -C bench dram` compares each request with the complete design (I/O
// cells and Micron's model of the chip).
`timescale 1ns / 1ps
module dram_ctrl #(
    parameter CAPACITY = 3,                          // 2 Gbit, as on the board; it says how long a refresh takes
    parameter ADDED = 0                              // clocks the calibration adds to a read: 1 if the wires are long
) (
    input  logic         clk,
    output logic         ready,
    input  logic         stb, we,
    input  logic [23:0]  addr,
    input  logic [127:0] wdata,
    output logic         stall, ack,
    output logic [127:0] rdata
);
    logic rst_n = 0;
    // as in au_top.v, but for AUX_WIDTH, which only carries something along: Verilator does not take 4
    ddr3_controller #(
        .CONTROLLER_CLK_PERIOD(12_800), .DDR3_CLK_PERIOD(3_200), .ROW_BITS(14), .COL_BITS(10), .BA_BITS(3),
        .DQ_BITS(8), .LANES(2), .AUX_WIDTH(6), .WB2_ADDR_BITS(7), .WB2_DATA_BITS(32), .ODELAY_SUPPORTED(0),
        .SPEED_BIN(1), .SDRAM_CAPACITY(CAPACITY), .BIST_MODE(1), .BIST_TEST_DATAMASK(0)
    ) c (
        .i_controller_clk(clk), .i_rst_n(rst_n),
        .i_wb_cyc(1'b1), .i_wb_stb(stb), .i_wb_we(we), .i_wb_addr(addr), .i_wb_data(wdata), .i_wb_sel(16'hffff),
        .i_aux(6'd0), .o_wb_stall(stall), .o_wb_ack(ack), .o_wb_err(), .o_wb_data(), .o_aux(),
        .i_wb2_cyc(1'b0), .i_wb2_stb(1'b0), .i_wb2_we(1'b0), .i_wb2_addr(7'd0), .i_wb2_data(32'd0), .i_wb2_sel(4'd0),
        .o_wb2_stall(), .o_wb2_ack(), .o_wb2_data(),
        .i_phy_iserdes_data('0), .i_phy_iserdes_dqs('0), .i_phy_iserdes_bitslip_reference('0), .i_phy_idelayctrl_rdy(1'b1),
        .o_phy_cmd(), .o_phy_dqs_tri_control(), .o_phy_dq_tri_control(), .o_phy_toggle_dqs(), .o_phy_data(), .o_phy_dm(),
        .o_phy_odelay_data_cntvaluein(), .o_phy_odelay_dqs_cntvaluein(), .o_phy_idelay_data_cntvaluein(),
        .o_phy_idelay_dqs_cntvaluein(), .o_phy_odelay_data_ld(), .o_phy_odelay_dqs_ld(), .o_phy_idelay_data_ld(),
        .o_phy_idelay_dqs_ld(), .o_phy_bitslip(), .o_phy_write_leveling_calib(), .o_phy_reset(),
        .o_calib_complete(ready), .o_debug1(), .i_user_self_refresh(1'b0), .uart_tx()
    );
    initial begin
        repeat (4) @(negedge clk);
        rst_n = 1;
        repeat (4) @(negedge clk);
        // power-on is over: the next thing it does is a refresh
        c.instruction_address = 19;
        c.delay_counter_is_zero = 1;
        c.reset_done = 1;
        c.pause_counter = 0;
        c.state_calibrate = 23;                      // DONE_CALIBRATE
        c.initial_calibration_done = 1;
        c.final_calibration_done = 1;
        c.added_read_pipe_max = ADDED[0];
    end

    // it does the requests in order
    logic [127:0] mem [logic [23:0]];
    logic [127:0] q [$];
    always @(posedge clk) begin
        if (stb && !stall && ready) begin
            if (we) mem[addr] = wdata;
            q.push_back(mem.exists(addr) ? mem[addr] : {4{8'hda, addr}});
        end
        if (ack) void'(q.pop_front());
    end
    initial begin : preload
        string p;
        if ($value$plusargs("prog=%s", p)) $readmemh({p, "/dram.hex"}, mem);
    end
    always @(negedge clk) rdata = ack && q.size() != 0 ? q[0] : 'x;
endmodule
