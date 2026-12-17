// Sequential 64-bit multiply / divide: one bit per clock, 64 clocks.
// op: 0 mul, 1 div, 2 divu, 3 rem, 4 remu. Division by zero and signed
// overflow are the caller's to catch: they never reach this unit.
`default_nettype none
module muldiv (
    input  wire        clk,
    input  wire        start,
    input  wire [2:0]  op,
    input  wire [63:0] a,
    input  wire [63:0] b,
    output reg         busy,
    output reg  [63:0] y
);
    reg [6:0]  n;
    reg [64:0] acc;          // product, or partial remainder (needs 65 bits)
    reg [63:0] x, d;         // shifted multiplicand / dividend-quotient, multiplier / divisor
    reg        is_mul, want_rem, neg_q, neg_r;
    reg [64:0] r2;
    wire       sgn = (op == 3'd1) || (op == 3'd3);

    initial busy = 1'b0;

    always @(posedge clk) begin
        if (start) begin
            is_mul   <= op == 3'd0;
            want_rem <= op[1:0] == 2'd3 || op == 3'd4;
            neg_q    <= sgn && (a[63] ^ b[63]);
            neg_r    <= sgn && a[63];
            acc      <= 65'd0;
            x        <= (sgn && a[63]) ? -a : a;
            d        <= (sgn && b[63]) ? -b : b;
            n        <= 7'd64;
            busy     <= 1'b1;
        end else if (busy) begin
            if (is_mul) begin
                if (d[0]) acc <= acc + {1'b0, x};
                x <= x << 1;
                d <= d >> 1;
            end else begin
                r2 = {acc[63:0], x[63]};
                if (r2 >= {1'b0, d}) begin
                    acc <= r2 - {1'b0, d};
                    x   <= {x[62:0], 1'b1};
                end else begin
                    acc <= r2;
                    x   <= {x[62:0], 1'b0};
                end
            end
            n <= n - 7'd1;
            if (n == 7'd1) busy <= 1'b0;
        end
    end

    // Valid once busy drops; the mul result needs the last add folded in, so
    // the outcome is read from the registers after the final step.
    always @* begin
        if (is_mul)        y = acc[63:0];
        else if (want_rem) y = neg_r ? -acc[63:0] : acc[63:0];
        else               y = neg_q ? -x : x;
    end
endmodule
