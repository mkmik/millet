// One A slot. Everything but mul and div answers in the clock its operands
// arrive (`r`), so the next bundle can use the result. mul has the answer
// in a register two clocks after that (`mul`). div and rem go to divider.v unless the answer is a None or
// an operand's poison, which is in `r`, or a NaR, which is known in the
// second clock (`y_nar`).
//
// A value is {tag[1:0], data[63:0]}: tag 0 plain, 1 None, 2 NaR.
`default_nettype none
module alu (
    input  wire        clk,
    input  wire [7:0]  op_d,       // the operation, one clock early: decoded into registers here
    input  wire [65:0] x, y, z,
    output wire [65:0] r,
    output wire        is_mul,     // r is not the answer: mul will be
    output wire        y_div,      // one clock later: r was not the answer, the divider's will be
    output wire        y_nar,      // one clock later: r was not the answer, NaR is, with this code
    output wire [1:0]  y_code,
    output reg  [63:0] mul         // two clocks later: the product
);
    localparam [1:0] T_VAL = 2'd0, T_NONE = 2'd1, T_NAR = 2'd2;

    reg c_add, c_sub, c_and, c_or, c_xor, c_sh, c_left, c_arith, c_eq, c_ne, c_lt, c_le, c_sgn,
        c_pick, c_movx, c_movy, c_none, c_isnar, c_isnone, c_mul, c_div, c_two;
    always @(posedge clk) begin
        c_add    <= op_d == 8'h01 || op_d == 8'h02;
        c_sub    <= op_d == 8'h02;
        c_and    <= op_d == 8'h03;
        c_or     <= op_d == 8'h04;
        c_xor    <= op_d == 8'h05;
        c_sh     <= op_d == 8'h06 || op_d == 8'h07 || op_d == 8'h08;
        c_left   <= op_d == 8'h06;
        c_arith  <= op_d == 8'h08;
        c_mul    <= op_d == 8'h09;
        c_div    <= op_d >= 8'h0a && op_d <= 8'h0d;
        c_eq     <= op_d == 8'h0e;
        c_ne     <= op_d == 8'h0f;
        c_lt     <= op_d == 8'h10 || op_d == 8'h12;
        c_le     <= op_d == 8'h11 || op_d == 8'h13;
        c_sgn    <= op_d == 8'h10 || op_d == 8'h11 || op_d == 8'h0a || op_d == 8'h0c;
        c_pick   <= op_d == 8'h14;
        c_movy   <= op_d == 8'h15;           // con: the core puts the constant in y
        c_none   <= op_d == 8'h16;
        c_isnar  <= op_d == 8'h17;
        c_isnone <= op_d == 8'h18;
        c_movx   <= op_d == 8'h1f;           // the core's own: an argument or a result on its way
        c_two    <= op_d >= 8'h01 && op_d <= 8'h13;
    end

    // ---- poison: None wins over NaR, otherwise the first NaR (docs: None and NaR) ----
    wire xp = x[65:64] != T_VAL, yp = y[65:64] != T_VAL;
    wire bad  = c_two && (xp || yp);
    wire none = c_none || bad && (x[65:64] == T_NONE || y[65:64] == T_NONE);
    wire xnz  = x[63:0] != 0;
    wire px   = c_movx || c_pick && xp || bad && !none && x[65:64] == T_NAR;
    wire py   = c_movy || c_pick && !xp && xnz || bad && !none && x[65:64] != T_NAR;
    wire pz   = c_pick && !xp && !xnz;

    // A division that has no answer. Its results take far longer than one
    // clock, so there is time to look at the operands here.
    reg y_d, y_y0, y_y1, y_xm;
    always @(posedge clk) begin
        y_d  <= c_div && !bad;
        y_y0 <= y[63:0] == 0;
        y_y1 <= &y[63:0];
        y_xm <= c_sgn && x[63] && !xlow;
    end
    wire   xlow   = x[62:0] != 0;
    assign y_nar  = y_d && (y_y0 || y_y1 && y_xm);
    assign y_div  = y_d && !y_nar;
    assign y_code = y_y0 ? 2'd2 : 2'd3;
    assign is_mul = c_mul && !bad;

    // ---- the arithmetic ----
    // One carry chain. Bit 0 is done beside it: as part of the chain it is
    // x ^ y as well, which yosys then takes from there for the comparisons,
    // and those would wait for the chain.
    wire [63:0] ys   = y[63:0] ^ {64{c_sub}};
    wire        c0   = x[0] && ys[0] || x[0] && c_sub || ys[0] && c_sub;
    wire [63:0] sum1 = {x[63:1], 1'b1} + {ys[63:1], c0};
    wire [63:0] sum  = {sum1[63:1], x[0] ^ y[0]};

    // Shifts: turn right by the amount, or by its opposite to go left. Then
    // `kept` says which bits stay (turned right by a, bit i is one that came
    // around if i + a > 63; going left it is those that stay), and the sign or
    // zeros take the place of the others.
    wire [5:0]  amt = c_left ? -y[5:0] : y[5:0];
    wire [63:0] t0  = {x[63:0], x[63:0]} >> amt[1:0];
    wire [63:0] t1  = {t0, t0} >> {amt[3:2], 2'd0};
    wire [63:0] rot = {t1, t1} >> {amt[5:4], 4'd0};
    wire        turn = c_left && y[5:0] != 0;
    wire        sh   = c_sh && !bad, ext = sh && c_arith && x[63];
    wire [63:0] kept, fill;
    genvar i;
    generate for (i = 0; i < 64; i = i + 1) begin : keep
        wire k = (amt <= 63 - i) ^ turn;
        assign kept[i] = sh && k, fill[i] = ext && !k;
    end endgenerate

    wire eq = x[63:0] == y[63:0];
    wire lt = {x[63] ^ c_sgn, x[62:0]} < {y[63] ^ c_sgn, y[62:0]};
    wire flag = c_eq && eq || c_ne && !eq || c_lt && lt || c_le && (lt || eq);
    wire bit0 = !bad && flag || c_isnar && x[65:64] == T_NAR || c_isnone && x[65:64] == T_NONE;

    wire [63:0] early = (x[63:0] & y[63:0] & {64{c_and && !bad}})
                      | ((x[63:0] | y[63:0]) & {64{c_or && !bad}})
                      | ((x[63:0] ^ y[63:0]) & {64{c_xor && !bad}})
                      | (x[63:0] & {64{px}}) | (y[63:0] & {64{py}}) | (z[63:0] & {64{pz}})
                      | {63'd0, bit0};
    wire [1:0]  tag  = none ? T_NONE
                     : (x[65:64] & {2{px}}) | (y[65:64] & {2{py}}) | (z[65:64] & {2{pz}});
    assign r = {tag, (sum & {64{c_add && !bad}}) | (rot & kept) | fill | early};

    // ---- mul: the low 64 bits, from 24 x 17 bit products ----
    reg [40:0] p00, p01, p02, p10, p11, p12, p20, p03;
    always @(posedge clk) begin
        p00 <= x[23:0]  * y[16:0];
        p01 <= x[23:0]  * y[33:17];
        p02 <= x[23:0]  * y[50:34];
        p03 <= x[23:0]  * y[63:51];
        p10 <= x[47:24] * y[16:0];
        p11 <= x[47:24] * y[33:17];
        p12 <= x[47:24] * y[50:34];
        p20 <= x[63:48] * y[16:0];
    end
    wire [63:0] a1 = {p11[22:0], p00}, a2 = {p12[5:0], p01, 17'd0}, a3 = {p10[39:0], 24'd0};
    wire [29:0] b1 = p02[29:0], b2 = {p03[12:0], 17'd0}, b3 = {p20[15:0], 14'd0};
    // Three numbers into two, without carries, until one addition is left.
    wire [63:0] as = a1 ^ a2 ^ a3, ac = {a1[62:0] & a2[62:0] | a1[62:0] & a3[62:0] | a2[62:0] & a3[62:0], 1'b0};
    wire [29:0] bs = b1 ^ b2 ^ b3, bc = {b1[28:0] & b2[28:0] | b1[28:0] & b3[28:0] | b2[28:0] & b3[28:0], 1'b0};
    wire [29:0] h1 = as[63:34], h2 = ac[63:34];
    wire [29:0] cs = h1 ^ h2 ^ bs, cc = {h1[28:0] & h2[28:0] | h1[28:0] & bs[28:0] | h2[28:0] & bs[28:0], 1'b0};
    wire [29:0] es = cs ^ cc ^ bc, ec = {cs[28:0] & cc[28:0] | cs[28:0] & bc[28:0] | cc[28:0] & bc[28:0], 1'b0};
    always @(posedge clk) mul <= {es, as[33:0]} + {ec, ac[33:0]};
endmodule
