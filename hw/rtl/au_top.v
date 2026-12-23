// Alchitry Au top level: the core with its monitor (mon.mil) in block RAM,
// and sys I/O on the USB UART (fd 1 and fd 2 both go out of it).
//
// The bitstream holds the monitor and no program. The monitor speaks the GDB
// remote protocol over the UART: the host writes a program into memory with
// it and tells it to run (mdb does both). The program's output and input
// then share the UART until it stops, the monitor reports how, and it waits
// for the next one. So that a program cannot write something that looks like
// the monitor's report, its '$' and '}' go out as GDB escapes them: '}', then
// the byte with bit 5 flipped.
//
// LEDs: the middle two blinking while the monitor waits, a running light
// while a program runs. Were the monitor itself to stop, the board sends a
// status line, "\n[fail 03 @0001]\n" (fault number, then the bundle, in
// hex), and blinks the fault number.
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
    // The core routes at about 54 MHz, short of the 100 MHz oscillator, so
    // everything runs on a divided clock: 25 MHz by default, for a 2x margin;
    // CLK_DIV_LOG2 = 1 gives 50 MHz with almost none.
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

    wire       out_valid, out_err, out_ready, rx_valid, in_ready, done, user;
    wire [7:0] out_byte, rx_byte, code;
    wire [1:0] why;
    wire [15:0] stop_pc;

    millet_core #(.MEM_AW(15), .HAS_MON(1), .MON("build/mon")) core (
        .clk(cclk), .rst(rst),
        .out_valid(out_valid), .out_byte(out_byte), .out_err(out_err), .out_ready(out_ready),
        .in_valid(rx_valid), .in_byte(rx_byte), .in_eof(1'b0), .in_ready(in_ready),
        .done(done), .why(why), .code(code), .stop_pc(stop_pc), .user(user)
    );

    // the status line, one byte per tx slot once the core is done
    reg  [4:0] ti = 0;
    wire       tail = done && ti != 5'd17;
    wire       special = user && (out_byte == "$" || out_byte == "}");
    reg        esc = 0;             // the '}' is out, the byte itself is next
    wire [7:0] tx_byte = done ? status_char(ti) : !special ? out_byte : esc ? out_byte ^ 8'h20 : "}";
    wire       tx_ready;
    assign out_ready = tx_ready && !done && (!special || esc);
    always @(posedge cclk)
        if (rst) esc <= 0;
        else if (out_valid && tx_ready && special) esc <= !esc;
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
        .clk(cclk), .rst(rst), .rx(usb_rx), .valid(rx_valid), .data(rx_byte),
        .take(in_ready && rx_valid)
    );

    reg [26:0] cnt = 0;
    always @(posedge cclk) cnt <= cnt + 1'b1;
    wire blink = cnt[24];
    assign led = done  ? (blink ? code : 8'd0)
               : user  ? 8'd1 << cnt[25:23]
               : blink ? 8'h18 : 8'h00;
endmodule
