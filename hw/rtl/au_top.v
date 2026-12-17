// Alchitry Au top level: the core, its program baked into block RAM, sys
// read/write on the USB UART (fd 1 and fd 2 both go out of it).
//
// When the program stops, a status line follows its output on the UART:
//   "\n[exit 2a @0003]\n"   "\n[halt 00 @0005]\n"   "\n[fail 03 @0001]\n"
// — exit code or fault number (millet_core.v, F_*), then the bundle, in hex.
// LEDs: a running light while the program runs; the exit code once it exits;
// the fault number blinking on a fault; all eight blinking on `halt`.
// The reset button reruns the program, but memory keeps what it stored.
`default_nettype none
module au_top #(
    parameter CLK_HZ = 100_000_000,
    parameter BAUD   = 115_200,
    parameter CLK_DIV_LOG2 = 2      // the core runs at CLK_HZ / 2^CLK_DIV_LOG2
) (
    input  wire       clk,
    input  wire       rst_n,
    input  wire       usb_rx,
    output wire       usb_tx,
    output wire [7:0] led
);
    // The core routes at 50-70 MHz depending on the program, short of the
    // 100 MHz oscillator, so everything runs on a divided clock: 25 MHz by
    // default, for a 2x margin; CLK_DIV_LOG2 = 1 gives 50 MHz with little.
    // ponytail: a counter into a BUFG rather than a PLL — it simulates at gate
    // level with the stock cell models; use a PLLE2 for other ratios.
    localparam DIV = CLK_HZ / (1 << CLK_DIV_LOG2) / BAUD;
    reg  [CLK_DIV_LOG2-1:0] cdiv = 0;
    wire cclk;
    always @(posedge clk) cdiv <= cdiv + 1'b1;
`ifdef SYNTHESIS
    BUFG bufg (.I(cdiv[CLK_DIV_LOG2-1]), .O(cclk));
`else
    assign cclk = cdiv[CLK_DIV_LOG2-1];
`endif

    reg [3:0] rs = 4'hf;
    always @(posedge cclk) rs <= {rs[2:0], ~rst_n};
    wire rst = rs[3];

    wire       out_valid, out_err, out_ready, in_valid, in_ready, done;
    wire [7:0] out_byte, in_byte, code;
    wire [1:0] why;
    wire [15:0] stop_pc;

    millet_core core (
        .clk(cclk), .rst(rst),
        .out_valid(out_valid), .out_byte(out_byte), .out_err(out_err), .out_ready(out_ready),
        .in_valid(in_valid), .in_byte(in_byte), .in_eof(1'b0), .in_ready(in_ready),
        .done(done), .why(why), .code(code), .stop_pc(stop_pc)
    );

    // the status line, one byte per tx slot once the core is done
    reg  [4:0] ti = 0;
    wire       tail = done && ti != 5'd17;
    wire [7:0] tx_byte = done ? status_char(ti) : out_byte;
    wire       tx_ready;
    assign out_ready = tx_ready && !done;
    always @(posedge cclk)
        if (rst) ti <= 0;
        else if (tail && tx_ready) ti <= ti + 1'b1;

    function [7:0] hex(input [3:0] n);
        hex = n < 10 ? "0" + n : "a" + n - 10;
    endfunction
    function [7:0] status_char(input [4:0] i);
        reg [31:0] word;
        begin
            word = why == 2'd0 ? "exit" : why == 2'd1 ? "halt" : "fail";
            case (i)
                0, 16:  status_char = "\n";
                1:      status_char = "[";
                2:      status_char = word[31:24];
                3:      status_char = word[23:16];
                4:      status_char = word[15:8];
                5:      status_char = word[7:0];
                6, 9:   status_char = " ";
                7:      status_char = hex(code[7:4]);
                8:      status_char = hex(code[3:0]);
                10:     status_char = "@";
                11:     status_char = hex(stop_pc[15:12]);
                12:     status_char = hex(stop_pc[11:8]);
                13:     status_char = hex(stop_pc[7:4]);
                14:     status_char = hex(stop_pc[3:0]);
                default: status_char = "]";
            endcase
        end
    endfunction

    uart_tx #(.DIV(DIV)) utx (
        .clk(cclk), .rst(rst), .valid(done ? tail : out_valid), .data(tx_byte), .ready(tx_ready), .tx(usb_tx)
    );
    uart_rx #(.DIV(DIV)) urx (
        .clk(cclk), .rst(rst), .rx(usb_rx), .valid(in_valid), .data(in_byte), .take(in_ready && in_valid)
    );

    reg [26:0] cnt = 0;
    always @(posedge cclk) cnt <= cnt + 1'b1;
    wire blink = cnt[24];
    assign led = !done      ? 8'd1 << cnt[25:23]
               : why == 2'd0 ? code
               : !blink     ? 8'd0
               : why == 2'd1 ? 8'hff
               : code;
endmodule
