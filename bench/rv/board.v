// What hw/rtl/board.v is for Millet: goes into the same au_top.v, with the same
// pins, clocks and DRAM controller. `make fit` uses it to find out how large
// the RISC-V core is on the board's FPGA, and how fast.
//
// Stores to the addresses of tb_rv.sv go out of the UART, and a load reads a
// byte from it (or -1). There is no way to load a program: that would be a boot ROM.
`default_nettype none
module board #(
    parameter CLK_HZ = 50_000_000,
    parameter BAUD   = 115_200
) (
    input  wire       clk,
    input  wire       rst_n,
    input  wire       usb_rx,
    output wire       usb_tx,
    output reg  [7:0] led,
    input  wire         dclk,
    input  wire         dready,
    output wire         wb_stb, wb_we,
    output wire [23:0]  wb_addr,
    output wire [127:0] wb_wdata,
    input  wire         wb_stall, wb_ack,
    input  wire [127:0] wb_rdata
);
    localparam DIV = CLK_HZ / BAUD;
    wire cclk;
`ifdef SYNTHESIS
    BUFG bufg (.I(clk), .O(cclk));
`else
    assign cclk = clk;
`endif
    reg [1:0] up = 0;
    (* keep *) reg [3:0] rs = 4'hf;
    always @(posedge cclk) begin
        up <= {up[0], dready};
        rs <= {rs[2:0], !rst_n || !up[1]};
    end

    wire        io_v, io_we, tx_ready, rx_valid;
    wire [31:0] io_a;
    wire [63:0] io_d;
    wire [7:0]  rx;
    reg         io_rv = 0;
    reg  [63:0] io_q;
    wire        text = io_we && !io_a[4];              // fd 1 and fd 2
    wire        io_ready = !text || tx_ready;
    always @(posedge cclk) begin
        io_rv <= io_v && io_ready;
        io_q  <= rx_valid ? {56'd0, rx} : ~64'd0;
        if (io_v && io_we && io_a[4]) led <= io_d[7:0];
    end
    uart_tx #(.DIV(DIV)) utx (.clk(cclk), .rst(rs[3]), .valid(io_v && text), .data(io_d[7:0]), .ready(tx_ready), .tx(usb_tx));
    uart_rx #(.DIV(DIV)) urx (.clk(cclk), .rst(rs[3]), .rx(usb_rx), .valid(rx_valid), .data(rx), .take(io_v && !io_we));

    rv_core core (
        .clk(cclk), .rst(rs[3]),
        .io_valid(io_v), .io_we(io_we), .io_addr(io_a), .io_wdata(io_d),
        .io_ready(io_ready), .io_rvalid(io_rv), .io_rdata(io_q),
        .dclk(dclk), .dready(dready), .wb_stb(wb_stb), .wb_we(wb_we), .wb_addr(wb_addr), .wb_wdata(wb_wdata),
        .wb_stall(wb_stall), .wb_ack(wb_ack), .wb_rdata(wb_rdata)
    );
endmodule
`default_nettype wire
