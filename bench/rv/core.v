// VexiiRiscv, with the names the generator gave its ports, and its way to the
// DRAM.
`default_nettype none
module rv_core (
    input  wire         clk, rst,
    // loads and stores that are not memory
    output wire         io_valid, io_we,
    output wire [31:0]  io_addr,
    output wire [63:0]  io_wdata,
    input  wire         io_ready, io_rvalid,
    input  wire [63:0]  io_rdata,
    // the DRAM controller
    input  wire         dclk, dready,
    output wire         wb_stb, wb_we,
    output wire [23:0]  wb_addr,
    output wire [127:0] wb_wdata,
    input  wire         wb_stall, wb_ack,
    input  wire [127:0] wb_rdata
);
    wire         f_valid, f_ready, f_rvalid;
    wire         r_valid, r_ready, r_id, r_rvalid, r_rid;
    wire         w_valid, w_ready, w_last, w_id, w_done, w_done_id;
    wire [31:0]  f_addr, r_addr, w_addr;
    wire [127:0] w_data, rdata;

    VexiiRiscv cpu (
        .clk(clk), .reset(rst),
        .FetchL1Plugin_logic_bus_cmd_valid(f_valid),
        .FetchL1Plugin_logic_bus_cmd_ready(f_ready),
        .FetchL1Plugin_logic_bus_cmd_payload_address(f_addr),
        .FetchL1Plugin_logic_bus_cmd_payload_io(),
        .FetchL1Plugin_logic_bus_rsp_valid(f_rvalid),
        .FetchL1Plugin_logic_bus_rsp_ready(),
        .FetchL1Plugin_logic_bus_rsp_payload_data(rdata),
        .FetchL1Plugin_logic_bus_rsp_payload_error(1'b0),
        .LsuL1Plugin_logic_bus_read_cmd_valid(r_valid),
        .LsuL1Plugin_logic_bus_read_cmd_ready(r_ready),
        .LsuL1Plugin_logic_bus_read_cmd_payload_id(r_id),
        .LsuL1Plugin_logic_bus_read_cmd_payload_address(r_addr),
        .LsuL1Plugin_logic_bus_read_rsp_valid(r_rvalid),
        .LsuL1Plugin_logic_bus_read_rsp_ready(),
        .LsuL1Plugin_logic_bus_read_rsp_payload_id(r_rid),
        .LsuL1Plugin_logic_bus_read_rsp_payload_data(rdata),
        .LsuL1Plugin_logic_bus_read_rsp_payload_error(1'b0),
        .LsuL1Plugin_logic_bus_write_cmd_valid(w_valid),
        .LsuL1Plugin_logic_bus_write_cmd_ready(w_ready),
        .LsuL1Plugin_logic_bus_write_cmd_payload_last(w_last),
        .LsuL1Plugin_logic_bus_write_cmd_payload_fragment_address(w_addr),
        .LsuL1Plugin_logic_bus_write_cmd_payload_fragment_data(w_data),
        .LsuL1Plugin_logic_bus_write_cmd_payload_fragment_id(w_id),
        .LsuL1Plugin_logic_bus_write_rsp_valid(w_done),
        .LsuL1Plugin_logic_bus_write_rsp_payload_error(1'b0),
        .LsuL1Plugin_logic_bus_write_rsp_payload_id(w_done_id),
        .PrivilegedPlugin_logic_rdtime(64'd0),
        .PrivilegedPlugin_logic_harts_0_int_m_timer(1'b0),
        .PrivilegedPlugin_logic_harts_0_int_m_software(1'b0),
        .PrivilegedPlugin_logic_harts_0_int_m_external(1'b0),
        .LsuPlugin_logic_bus_cmd_valid(io_valid),
        .LsuPlugin_logic_bus_cmd_ready(io_ready),
        .LsuPlugin_logic_bus_cmd_payload_write(io_we),
        .LsuPlugin_logic_bus_cmd_payload_address(io_addr),
        .LsuPlugin_logic_bus_cmd_payload_data(io_wdata),
        .LsuPlugin_logic_bus_cmd_payload_size(),
        .LsuPlugin_logic_bus_cmd_payload_mask(),
        .LsuPlugin_logic_bus_cmd_payload_io(),
        .LsuPlugin_logic_bus_cmd_payload_fromHart(),
        .LsuPlugin_logic_bus_cmd_payload_uopId(),
        .LsuPlugin_logic_bus_rsp_valid(io_rvalid),
        .LsuPlugin_logic_bus_rsp_payload_error(1'b0),
        .LsuPlugin_logic_bus_rsp_payload_data(io_rdata)
    );
    rv_mem mem (
        .clk(clk), .rst(rst),
        .f_valid(f_valid), .f_ready(f_ready), .f_addr(f_addr), .f_rvalid(f_rvalid),
        .r_valid(r_valid), .r_ready(r_ready), .r_id(r_id), .r_addr(r_addr), .r_rvalid(r_rvalid), .r_rid(r_rid), .rdata(rdata),
        .w_valid(w_valid), .w_ready(w_ready), .w_id(w_id), .w_last(w_last), .w_addr(w_addr), .w_data(w_data),
        .w_done(w_done), .w_done_id(w_done_id),
        .dclk(dclk), .dready(dready), .wb_stb(wb_stb), .wb_we(wb_we), .wb_addr(wb_addr), .wb_wdata(wb_wdata),
        .wb_stall(wb_stall), .wb_ack(wb_ack), .wb_rdata(wb_rdata)
    );
endmodule
`default_nettype wire
