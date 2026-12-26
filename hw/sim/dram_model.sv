// The DRAM and its controller as dcache.v sees them (simulation only): about
// as slow as UberDDR3, with stalls. What was never written reads as garbage,
// as in a real DRAM, so a page that is not cleared shows.
`timescale 1ns / 1ps
module dram_model #(parameter LOW = 0, UP = 500) (
    input  logic         clk,
    output logic         ready = 0,
    input  logic         stb, we,
    input  logic [23:0]  addr,
    input  logic [127:0] wdata,
    output logic         stall = 1, ack = 0,
    output logic [127:0] rdata
);
    localparam LAT = 14;
    logic [127:0] mem [logic [23:0]];
    logic [LAT:0] v = 0;
    logic [127:0] d [LAT+1];
    int           n = 0;
    logic         down = 0;                          // tb_ddr.sv sets it: what is on its way is lost, and it starts again

    always @(posedge clk) begin
        n++;
        if (n == UP) ready <= 1;                     // calibration takes a while
        // refresh every 650 clocks, and now and then a busy bank
        stall <= n < UP || n % 650 < 20 || $urandom_range(15) == 0;
        v <= {v[LAT-1:0], stb && !stall};
        for (int i = LAT; i > 0; i--) d[i] <= d[i-1];
        if (stb && !stall) begin
            if (we) mem[addr] = wdata;
            d[0] <= mem.exists(addr) ? mem[addr] : {4{8'hda, addr}};
        end
        ack   <= v[LAT];
        rdata <= d[LAT];
        if (down) begin n = 0; ready <= 0; v <= 0; ack <= 0; end
    end

    initial begin : preload
        string p;
        logic [7:0] b [32768];
        if ($value$plusargs("prog=%s", p)) begin
            if (LOW == 0) $readmemh({p, "/dram.hex"}, mem);
            else begin
                $readmemh({p, "/mem.hex"}, b);
                for (int i = 0; i < 32768; i++) mem[24'(i / 16)][8*(i % 16) +: 8] = b[i];
            end
        end
    end
endmodule
