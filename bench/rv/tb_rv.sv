// The RISC-V core with the board's DRAM: what hw/sim/tb_core.sv is for Millet,
// with the same plusargs (+prog +out +status +maxcycles +marks +mhz +stats).
//
// The core has everything in the DRAM, code too. These addresses are not
// memory: a store writes to fd 1 at 10000000, to fd 2 at 10000008, and ends the
// program at 10000010.
`timescale 1ns / 1ps
module tb_rv;
    logic clk = 0, dclk = 0, rst = 1;
    real  mhz = 50;
    initial void'($value$plusargs("mhz=%f", mhz));
    always #(500 / mhz) clk = ~clk;
    always #6.4 dclk = ~dclk;

    wire         dready, wb_stb, wb_we, wb_stall, wb_ack;
    wire [23:0]  wb_addr;
    wire [127:0] wb_wdata, wb_rdata;
    dram_ctrl dram (
        .clk(dclk), .ready(dready), .stb(wb_stb), .we(wb_we), .addr(wb_addr), .wdata(wb_wdata),
        .stall(wb_stall), .ack(wb_ack), .rdata(wb_rdata)
    );

    wire         io_v, io_we;
    wire [31:0]  io_a;
    wire [63:0]  io_d;
    logic        io_rv = 0;
    rv_core cpu (
        .clk, .rst(rst || !dready),
        .io_valid(io_v), .io_we, .io_addr(io_a), .io_wdata(io_d), .io_ready(1'b1), .io_rvalid(io_rv), .io_rdata('0),
        .dclk, .dready, .wb_stb, .wb_we, .wb_addr, .wb_wdata, .wb_stall, .wb_ack, .wb_rdata
    );

    int     sf = 0, of = 32'h8000_0001;
    longint maxcyc = 2_000_000_000, n = 0, counted = 0, instrs = 0, lines [3] = '{0, 0, 0};
    logic   marks = $test$plusargs("marks") != 0, on = !marks;
    string  fn;
    initial begin
        if ($value$plusargs("status=%s", fn)) sf = $fopen(fn, "w");
        if ($value$plusargs("out=%s", fn)) of = $fopen(fn, "wb");
        void'($value$plusargs("maxcycles=%d", maxcyc));
        repeat (8) @(negedge clk);
        rst = 0;
    end
    always @(posedge clk) begin
        n++;
        if (on) begin
            counted++;
            instrs += $countones(cpu.cpu.PrivilegedPlugin_logic_harts_0_commitMask);
            lines[0] += (cpu.f_valid && cpu.f_ready);
            lines[1] += (cpu.r_valid && cpu.r_ready);
            lines[2] += (cpu.w_valid && cpu.w_ready && cpu.w_last);
        end
        if (n > maxcyc) stop("timeout");
        io_rv <= io_v && !rst;
        if (io_v && io_we && !rst) case (io_a[4:3])
            0: $fwrite(of, "%c", io_d[7:0]);
            1: if (marks) on <= io_d[7:0] == "<"; else $fwrite(32'h8000_0002, "%c", io_d[7:0]);
            default: stop($sformatf("exit %0d", io_d[7:0]));
        endcase
    end
    task stop(string how);
        $fdisplay(sf, "%s", how);
        $fdisplay(32'h8000_0002, "rtl: %0d clocks", counted);
        if ($test$plusargs("stats"))
            $display("%0d clocks, %0d instructions: %.3f; lines: %0d of code, %0d of data, %0d written back",
                counted, instrs, real'(counted) / real'(instrs), lines[0], lines[1], lines[2]);
        $fclose(of);
        $finish(0);
    endtask
endmodule
