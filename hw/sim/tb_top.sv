// Board-level testbench: drives au_top's pins only, so it runs the RTL and
// the synthesized netlist alike. Decodes the UART into +out=<file> and stops
// at the status line au_top sends when the program ends.
`timescale 1ns / 1ps
module tb_top;
    localparam BIT = 868;  // clocks per bit at 100 MHz, 115200 baud

    logic       clk = 0, rst_n = 0;
    logic       tx;
    logic [7:0] led;
    always #5 clk = ~clk;

    au_top dut (.clk(clk), .rst_n(rst_n), .usb_rx(1'b1), .usb_tx(tx), .led(led));

    int     of = 32'h8000_0001;
    longint maxcyc = 400_000_000;
    string  fn;
    logic [8*17-1:0] last = 0;      // the 17 most recent bytes

    initial begin
        if ($value$plusargs("out=%s", fn)) of = $fopen(fn, "wb");
        void'($value$plusargs("maxcycles=%d", maxcyc));
        repeat (10) @(posedge clk);
        rst_n = 1;
    end

    initial begin
        logic [7:0] b;
        forever begin
            @(negedge tx);
            repeat (BIT + BIT / 2) @(posedge clk);
            for (int i = 0; i < 8; i++) begin
                b[i] = tx;
                repeat (BIT) @(posedge clk);
            end
            $fwrite(of, "%c", b);
            last = {last[8*16-1:0], b};
            // "\n[exit 2a @0003]\n"
            if (last[8*17-1 -: 16] == "\n[" && last[15:0] == "]\n") begin
                $fclose(of);
                $finish(0);
            end
        end
    end

    longint n = 0;
    always @(posedge clk) if (++n > maxcyc) begin
        $fwrite(of, "\n[timeout]\n");
        $fclose(of);
        $finish(0);
    end
endmodule
