// Everything on the board but its pins, clocks and DRAM controller (au_top.v
// has those): the core with its monitor (mon.mil) in block RAM, the DRAM's
// cache, and sys I/O on the USB UART (fd 1 and fd 2 both go out of it).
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
// while a program runs, the outer two while the DRAM is not up yet. Were the
// monitor itself to stop, the board sends a status line,
// "\n[fail 03 @0001]\n" (fault number, then the bundle, in hex), and blinks
// the fault number.
`default_nettype none
module board #(
    parameter CLK_HZ = 50_000_000,
    parameter BAUD   = 115_200
) (
    input  wire       clk,          // at CLK_HZ, not on a clock net yet
    input  wire       rst_n,
    input  wire       usb_rx,
    output wire       usb_tx,
    output wire [7:0] led,
    // the DRAM controller: 16 bytes per address, Wishbone, on dclk
    input  wire         dclk,
    input  wire         dready,     // the DRAM is up
    output wire         wb_stb, wb_we,
    output wire [23:0]  wb_addr,
    output wire [127:0] wb_wdata,
    input  wire         wb_stall, wb_ack,
    input  wire [127:0] wb_rdata
);
    localparam DIV = CLK_HZ / BAUD;
    // Two clocks from one source: gclk is cclk without the pulses in which the
    // core waits for the DRAM. What is outside the core must not take an
    // output of its twice, or give it an input it cannot see: hence `go` below.
    wire cclk, gclk, go, held;
    clkgate gate (.clk(clk), .go(go), .gclk(gclk));
`ifdef SYNTHESIS
    BUFG bufg (.I(clk), .O(cclk));
`else
    assign cclk = clk;
`endif

    (* keep *) reg [3:0] rs = 4'hf;       // four flip-flops, and not a LUT that shifts
    always @(posedge cclk) rs <= {rs[2:0], ~rst_n};
    wire rst = rs[3];

    wire       out_valid, out_err, out_ready, rx_valid, in_ready, done, user;
    wire [7:0] out_byte, rx_byte, code;
    wire [1:0] why;
    wire [15:0] stop_pc;

    wire         dr_req, dr_st, dr_ask, dr_bg, dr_cross, dr_bak, dr_slow, dr_put, dr_free;
    wire         dr_rv, dr_rnar, dr_rack, dr_busy;
    wire [5:0]   dr_rt;
    wire [8:0]   dr_dst;
    wire [27:0]  dr_ea;
    wire [63:0]  dr_sd, dr_q, dr_rq;
    wire [7:0]   dr_swe;
    wire [24:0]  dr_w1;
    wire [11:0]  dr_xw0, dr_xw1;
    wire [2:0]   dr_xo;
    dcache #(.LW(8)) cache (
        .clk(cclk), .go(go), .held(held), .rst(rst), .req(dr_req), .st(dr_st), .ask(dr_ask), .bg(dr_bg), .ea(dr_ea),
        .span(dr_cross), .sd(dr_sd), .swe(dr_swe), .w1(dr_w1), .dst(dr_dst), .xw0(dr_xw0[10:0]), .xw1(dr_xw1[10:0]), .xo(dr_xo), .q(dr_q), .bak(dr_bak),
        .slow(dr_slow), .put(dr_put), .free(dr_free),
        .r_v(dr_rv), .r_nar(dr_rnar), .r_t(dr_rt), .r_q(dr_rq), .r_ack(dr_rack), .busy_ld(dr_busy),
        .dclk(dclk), .dready(dready), .wb_stb(wb_stb), .wb_we(wb_we), .wb_addr(wb_addr), .wb_wdata(wb_wdata),
        .wb_stall(wb_stall), .wb_ack(wb_ack), .wb_rdata(wb_rdata)
    );

    millet_core #(.MEM_AW(15), .HAS_MON(1), .MON("build/mon")) core (
        .clk(gclk), .aclk(cclk), .held(held), .rst(rst),
        .out_valid(out_valid), .out_byte(out_byte), .out_err(out_err), .out_ready(out_ready),
        .in_valid(rx_valid), .in_byte(rx_byte), .in_eof(1'b0), .in_ready(in_ready),
        .done(done), .why(why), .code(code), .stop_pc(stop_pc), .user(user),
        .dr_req(dr_req), .dr_st(dr_st), .dr_ask(dr_ask), .dr_bg(dr_bg), .dr_ea(dr_ea), .dr_cross(dr_cross),
        .dr_sd(dr_sd), .dr_swe(dr_swe), .dr_w1(dr_w1), .dr_dst(dr_dst), .dr_xw0(dr_xw0), .dr_xw1(dr_xw1), .dr_xo(dr_xo),
        .dr_q(dr_q), .dr_bak(dr_bak), .dr_slow(dr_slow), .dr_put(dr_put), .dr_free(dr_free),
        .dr_rv(dr_rv), .dr_rnar(dr_rnar), .dr_rt(dr_rt), .dr_rq(dr_rq), .dr_rack(dr_rack), .dr_busy(dr_busy)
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
        else if (out_valid && go && tx_ready && special) esc <= !esc;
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
        .clk(cclk), .rst(rst), .valid(done ? tail : out_valid && go), .data(tx_byte), .ready(tx_ready), .tx(usb_tx)
    );
    uart_rx #(.DIV(DIV)) urx (
        .clk(cclk), .rst(rst), .rx(usb_rx), .valid(rx_valid), .data(rx_byte),
        .take(in_ready && go && rx_valid)
    );

    reg [26:0] cnt = 0;
    always @(posedge cclk) cnt <= cnt + 1'b1;
    wire blink = cnt[24];
    reg [1:0] up = 0;
    always @(posedge cclk) up <= {up[0], dready};
    assign led = !up[1] ? 8'h81
               : done  ? (blink ? code : 8'd0)
               : user  ? 8'd1 << cnt[25:23]
               : blink ? 8'h18 : 8'h00;
endmodule
