// Board-level testbench: board.v, which is all of the design but the clocks and
// the DRAM controller, with sim/dram_model.sv in the place of the DRAM. It drives
// its ports only, so it runs the RTL and the synthesized netlist alike. It plays the host: it sends the monitor the
// packets in +img=<file> (mhex's prog.rsp, one per line), waiting for each
// reply, and writes what comes back after the final `c` — the program's own
// output, then the monitor's stop reply — to +out=<file>. With +img2=<file>
// it then loads and runs that program too.
//
// With +pty a host tool plays the host instead: the serial port becomes a
// pseudo-terminal (sim/pty.cpp), whose path the testbench prints, and the
// simulation runs until it is stopped.
`timescale 1ns / 1ps
module tb_top #(
    parameter BIT = 868    // clocks per bit at 100 MHz, 115200 baud
);

    logic       clk = 0, rst_n = 0;
    logic       tx, rx = 1;
    logic [7:0] led;
    always #5 clk = ~clk;

    import "DPI-C" function int pty_open();
    import "DPI-C" function int pty_getc();
    import "DPI-C" function void pty_putc(input int c);
    bit pty = $test$plusargs("pty");

    logic         cclk = 0, dclk = 0;     // the core's clock, 50 MHz, and the DRAM controller's, about 78
    always @(posedge clk) cclk <= !cclk;
    always #6 dclk = ~dclk;
    wire          dready, stb, we, stall, ack;
    wire  [23:0]  addr;
    wire  [127:0] wdata, rdata;
    board dut (
        .clk(cclk), .rst_n(rst_n), .usb_rx(rx), .usb_tx(tx), .led(led),
        .dclk(dclk), .dready(dready), .wb_stb(stb), .wb_we(we), .wb_addr(addr), .wb_wdata(wdata),
        .wb_stall(stall), .wb_ack(ack), .wb_rdata(rdata)
    );
    dram_model dram (.clk(dclk), .ready(dready), .stb, .we, .addr, .wdata, .stall, .ack, .rdata);

    int     of = 32'h8000_0001;
    longint maxcyc = 400_000_000;
    logic [7:0] rxq [$];            // bytes from the board, not looked at yet

    initial begin : host
        string fn;
        if ($value$plusargs("out=%s", fn)) of = $fopen(fn, "wb");
        void'($value$plusargs("maxcycles=%d", maxcyc));
        if (!pty && !$value$plusargs("img=%s", fn)) $fatal(1, "tb_top: need +img=<prog.rsp>");
        repeat (10) @(posedge clk);
        rst_n = 1;
        repeat (100) @(posedge clk);
        if (pty) begin
            if (pty_open() != 0) $fatal(1, "tb_top: no pseudo-terminal");
            forever begin : relay
                int c;
                c = pty_getc();
                if (c < 0) repeat (BIT) @(posedge clk);
                else send(c[7:0]);
            end
        end
        load(fn);
        if ($value$plusargs("img2=%s", fn)) load(fn);
        $fclose(of);
        $finish(0);
    end

    // Each packet gets + and then a reply packet, OK to all but `c`. After `c` the reply waits
    // for the program to stop, and everything before it is the program's.
    task automatic load(input string name);
        int f;
        string line, reply;
        logic [7:0] b;
        bit run;
        f = $fopen(name, "r");
        if (f == 0) $fatal(1, "tb_top: cannot open %s", name);
        while ($fgets(line, f) > 0) begin
            for (int i = 0; i < line.len() && line[i] != "\n"; i++) send(line[i]);
            run = line[1] == "c";
            get(b);
            if (b != "+") $fatal(1, "tb_top: the monitor answered '%c' to %s", b, line);
            // up to the start of the reply; the program's own '$' and '}'
            // come as '}' and the byte with bit 5 flipped
            get(b);
            while (b != "$") begin
                if (b == "}") begin
                    get(b);
                    b ^= 8'h20;
                end
                if (run) $fwrite(of, "%c", b);
                get(b);
            end
            if (run) $fwrite(of, "%c", b);
            reply = "";
            do begin
                get(b);
                if (run) $fwrite(of, "%c", b);
                reply = {reply, string'(b)};
            end while (b != "#");
            if (!run && reply != "OK#") $fatal(1, "tb_top: the monitor answered %s to %s", reply, line);
            repeat (2) begin
                get(b);
                if (run) $fwrite(of, "%c", b);
            end
        end
        $fclose(f);
    endtask

    task automatic send(input logic [7:0] c);
        rx = 0;                                  // start bit
        repeat (BIT) @(posedge clk);
        for (int i = 0; i < 8; i++) begin
            rx = c[i];
            repeat (BIT) @(posedge clk);
        end
        rx = 1;                                  // stop bit
        repeat (BIT) @(posedge clk);
    endtask

    task automatic get(output logic [7:0] b);
        while (rxq.size() == 0) @(posedge clk);
        b = rxq.pop_front();
    endtask

    initial begin : receive
        logic [7:0] b;
        forever begin
            @(negedge tx);
            repeat (BIT + BIT / 2) @(posedge clk);
            for (int i = 0; i < 8; i++) begin
                b[i] = tx;
                repeat (BIT) @(posedge clk);
            end
            if (pty) pty_putc(32'(b));
            else rxq.push_back(b);
        end
    end

    longint n = 0;
    always @(posedge clk) begin
        n++;
        if (n > maxcyc && !pty) begin
            $fwrite(of, "\n[timeout]\n");
            $fclose(of);
            $finish(0);
        end
    end
endmodule
