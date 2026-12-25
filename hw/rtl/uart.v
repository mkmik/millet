// 8N1 UART. DIV = clock cycles per bit.
`default_nettype none
module uart_tx #(parameter DIV = 868) (
    input  wire       clk,
    input  wire       rst,
    input  wire       valid,
    input  wire [7:0] data,
    output wire       ready,
    output wire       tx
);
    reg [9:0]  sh = 10'h3ff;     // stop, data[7:0], start — LSB goes out first
    reg [3:0]  n = 0;            // bits left
    reg [15:0] cnt = 0;
    assign tx = sh[0];
    assign ready = n == 0;
    always @(posedge clk) begin
        if (rst) begin
            sh <= 10'h3ff; n <= 0; cnt <= 0;
        end else if (n == 0) begin
            if (valid) begin
                sh <= {1'b1, data, 1'b0};
                n <= 10;
                cnt <= DIV - 1;
            end
        end else if (cnt != 0) cnt <= cnt - 1'b1;
        else begin
            sh <= {1'b1, sh[9:1]};
            n <= n - 1'b1;
            cnt <= DIV - 1;
        end
    end
endmodule

// Keeps up to 63 received bytes until they are taken; bytes that arrive
// while it is full are lost.
module uart_rx #(parameter DIV = 868) (
    input  wire       clk,
    input  wire       rst,
    input  wire       rx,
    output wire       valid,
    output wire [7:0] data,
    input  wire       take
);
    (* keep *) reg [2:0] sync = 3'b111;    // flip-flops, and not a LUT that shifts
    reg [3:0]  n = 0;            // 0 idle, else bits still to sample (incl. stop)
    reg [15:0] cnt = 0;
    reg [7:0]  sh = 0;
    wire       r = sync[2];
    reg [7:0]  q [0:63];
    reg [5:0]  wp = 0, rp = 0;
    assign valid = wp != rp;
    assign data = q[rp];
    always @(posedge clk) begin
        sync <= {sync[1:0], rx};
        if (rst) begin
            n <= 0; wp <= 0; rp <= 0;
        end else begin
            if (take && valid) rp <= rp + 1'b1;
            if (n == 0) begin
                if (!r) begin            // start bit: sample its middle first
                    n <= 10;
                    cnt <= DIV / 2;
                end
            end else if (cnt != 0) cnt <= cnt - 1'b1;
            else begin
                cnt <= DIV - 1;
                n <= n - 1'b1;
                if (n == 10 && r) n <= 0;            // glitch, not a start bit
                else if (n >= 2) sh <= {r, sh[7:1]};
                else if (r && wp + 1'b1 != rp) begin // n == 1: stop bit
                    q[wp] <= sh;
                    wp <= wp + 1'b1;
                end
            end
        end
    end
endmodule
