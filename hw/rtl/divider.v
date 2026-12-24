// 64-bit division, two quotient bits per clock, both results at once.
// Leading zeros of the dividend go 16 or 4 at a time, so small numbers are
// quick. The ALU has already dealt with zero divisors and overflow.
`default_nettype none
module divider (
    input  wire        clk,
    input  wire        kill,
    input  wire        load,       // take the operands
    input  wire        start,      // divide what was, or is just being, loaded
    input  wire        sgn,
    input  wire [63:0] a, b,
    output reg         busy,       // from the clock after start until q and r are good
    output reg  [63:0] q, r
);
    reg [2:0]  st;                 // 0 idle, 1 signs off, 4 thrice the divisor, 2 divide, 3 signs on
    reg [5:0]  n;                  // bit pairs left
    reg        lead, nq, nr, nd;       // still in the leading zeros; signs of the results
    reg [63:0] d;
    reg [65:0] d3;
    initial begin st = 0; busy = 0; end

    wire [65:0] p  = {r, q[63:62]};
    wire [66:0] t1 = {1'b0, p} - {3'd0, d};
    wire [66:0] t2 = {1'b0, p} - {2'd0, d, 1'b0};
    wire [66:0] t3 = {1'b0, p} - {1'b0, d3};

    always @(posedge clk) begin
        case (st)
            3'd1: begin
                if (nr) q <= -q;
                if (nd) d <= -d;
                st <= 3'd4;
            end
            3'd4: begin
                d3 <= {2'd0, d} + {1'b0, d, 1'b0};
                st <= 3'd2;
            end
            3'd2: begin
                if (lead && q[63:48] == 0 && n > 6'd8) begin
                    q <= q << 16;
                    n <= n - 6'd8;
                end else if (lead && q[63:60] == 0 && n > 6'd2) begin
                    q <= q << 4;
                    n <= n - 6'd2;
                end else begin
                    lead <= 1'b0;
                    r <= !t3[66] ? t3[63:0] : !t2[66] ? t2[63:0] : !t1[66] ? t1[63:0] : p[63:0];
                    q <= {q[61:0], !t2[66], !t3[66] || t2[66] && !t1[66]};
                    n <= n - 6'd1;
                    if (n == 6'd1) st <= 3'd3;
                end
            end
            3'd3: begin
                if (nq) q <= -q;
                if (nr) r <= -r;
                busy <= 1'b0;
                st <= 3'd0;
            end
            default: ;
        endcase
        if (load) begin
            q    <= a;
            d    <= b;
            nd   <= sgn && b[63];
            nq   <= sgn && (a[63] ^ b[63]);
            nr   <= sgn && a[63];
            r    <= 64'd0;
            n    <= 6'd32;
            lead <= 1'b1;
        end
        if (start) begin
            busy <= 1'b1;
            st   <= 3'd1;
        end
        if (kill) begin
            busy <= 1'b0;
            st   <= 3'd0;
        end
    end
endmodule
