// millet_core — a multi-cycle implementation of the Millet ISA (docs/ISA.md).
//
// Architectural semantics are bundle-level and exactly those of millet-sim;
// the implementation spends as many clocks per bundle as it likes. Each
// bundle runs as a fixed sequence:
//
//   FETCH  read the bundle; truncate the belt if it starts an EBB
//   A0 A1 M  read operands from the entry belt, compute, append each result
//          to the pending list with its due time (frame-local, mod 16)
//   F      gather operands, act: branch / call / retn / sys / halt
//   RETIRE scan the pending list in issue order and drop what is due — one
//          belt shift per value, so issue order *is* the PRD §3.1 drop order;
//          what is not due yet moves down over the dropped ones
//   RESHAPE conform / rescue on the post-drop belt
//   CONTROL exit, return, branch or fall through
//
// Nothing modifies the belt before RETIRE, so every read sees the entry belt
// without a snapshot. A call runs the callee to completion inside the F step:
// the caller's belt, scalars and scratch-valid mask go to a frame stack; its
// in-flight results stay put in the pending list, frozen, and the callee's
// region starts above them. Latencies count frame bundles only (PRD §6.2)
// because each frame has its own clock `t`.
//
// A value is 66 bits: {tag[1:0], data[63:0]}, tag 0 plain, 1 None, 2 NaR.
//
// The program memories have two halves. With HAS_MON the lower one holds the
// monitor (mon.mil, from the hex files in MON) and the core starts there; the
// monitor writes a program into the upper half through the address windows
// below, `sys 6` runs it, and when it stops the monitor starts again. Without
// HAS_MON the testbench preloads the upper half and the core runs only that.
`default_nettype none
module millet_core #(
    parameter CODE_AW  = 10,
    parameter EBB_AW   = 10,
    parameter FUNC_AW  = 10,
    parameter MEM_AW   = 15,   // data memory window [0, 2^MEM_AW); 16 needs BRAM cascades nextpnr-xilinx cannot route
    parameter DEPTH_AW = 6,    // 2^DEPTH_AW - 1 nested calls
    parameter PEND_AW  = 9,
    parameter HAS_MON  = 0,
    parameter MON      = ""    // directory of the monitor's hex files (mhex)
) (
    input  wire        clk,
    input  wire        rst,
    // sys write: one byte at a time, fd 1 (out_err=0) or fd 2 (out_err=1)
    output reg         out_valid,
    output reg  [7:0]  out_byte,
    output reg         out_err,
    input  wire        out_ready,
    // sys read from fd 0
    input  wire        in_valid,
    input  wire [7:0]  in_byte,
    input  wire        in_eof,
    output wire        in_ready,
    // final status, held once done rises
    output reg         done,
    output reg  [1:0]  why,      // 0 exit, 1 halt, 2 fault
    output reg  [7:0]  code,     // exit code, or fault number (F_* below)
    output reg  [15:0] stop_pc,  // bundle that stopped
    output wire        user      // a program the monitor loaded is running
);
    // ---- encodings ----------------------------------------------------------
    localparam [1:0] T_VAL = 2'd0, T_NONE = 2'd1, T_NAR = 2'd2;
    localparam [65:0] NONEV = {T_NONE, 64'd0};

    localparam [7:0] OP_PICK = 8'h14, OP_CON = 8'h15, OP_NONE = 8'h16,
                     OP_ISNAR = 8'h17, OP_ISNONE = 8'h18,
                     OP_LOAD = 8'h20, OP_STORE = 8'h21, OP_SPILL = 8'h22, OP_FILL = 8'h23,
                     OP_BR = 8'h30, OP_BRT = 8'h31, OP_BRF = 8'h32, OP_CALL = 8'h33,
                     OP_RETN = 8'h34, OP_CONF1 = 8'h35, OP_CONF6 = 8'h3a, OP_RESCUE = 8'h3b,
                     OP_SYS = 8'h3c, OP_HALT = 8'h3d, OP_BRI = 8'h3e, OP_CALLI = 8'h3f;

    // Fault numbers, reported in `code` when why == 2.
    localparam [7:0] F_RUNOFF = 1,   // pc past the end of the code
                     F_ILL    = 2,   // unknown opcode, op in the wrong slot, load delay below 3
                     F_POISON = 3,   // store / branch / sys / indirect target realized a NaR or None
                     F_BRANGE = 4,   // branch target out of range
                     F_CRANGE = 5,   // call target out of range
                     F_ARITY  = 6,   // call argument count != callee arity
                     F_NRES   = 7,   // calli / retn result count mismatch
                     F_DEPTH  = 8,   // frame stack exhausted
                     F_PEND   = 9,   // pending list exhausted
                     F_MEM    = 10,  // store / sys read outside the memory window
                     F_SYS    = 11,  // unknown sys code or fd
                     F_UNBACK = 12,  // sys write from an unbacked address
                     F_BRI    = 13;  // indirect branch without the entry arity live

    // ---- program memories -----------------------------------------------------
    // Index {usr, i}: the monitor's half, then the loaded program's.
    reg [127:0] code_mem [0:(2<<CODE_AW)-1];  // {F, M, A1, A0}
    reg [7:0]   meta_mem [0:(2<<CODE_AW)-1];  // 0x20 | arity where an EBB starts
    reg [31:0]  ebb_mem  [0:(2<<EBB_AW)-1];   // {arity[4:0] @16, bundle[15:0]}
    reg [31:0]  func_mem [0:(2<<FUNC_AW)-1];  // {nres @20, arity @16, bundle[15:0]}
    reg [15:0]  mcfg     [0:3];               // n_bundles, n_ebbs, n_funcs, entry bundle
    reg [15:0]  ucfg     [0:3];               // the same for the loaded program
    reg [7:0]   dmem     [0:(1<<MEM_AW)-1];
    reg [(1<<(MEM_AW-12))-1:0] pages;       // 4 KB pages that are backed
    reg         mon;                        // running the monitor
    wire        usr = !mon;
    assign      user = usr;

    generate if (HAS_MON) begin : rom
        initial begin
            $readmemh({MON, "/code.hex"}, code_mem);
            $readmemh({MON, "/meta.hex"}, meta_mem);
            $readmemh({MON, "/ebb.hex"}, ebb_mem);
            $readmemh({MON, "/func.hex"}, func_mem);
            $readmemh({MON, "/cfg.hex"}, mcfg);
        end
    end endgenerate
`ifndef SYNTHESIS
    // The core testbench preloads a program, from mhex's hex files.
    initial begin : preload
        string d;
        reg pg [0:(1<<(MEM_AW-12))-1];
        integer j;
        if ($value$plusargs("prog=%s", d)) begin
            $readmemh({d, "/code.hex"}, code_mem, 1<<CODE_AW);
            $readmemh({d, "/meta.hex"}, meta_mem, 1<<CODE_AW);
            $readmemh({d, "/ebb.hex"}, ebb_mem, 1<<EBB_AW);
            $readmemh({d, "/func.hex"}, func_mem, 1<<FUNC_AW);
            $readmemh({d, "/cfg.hex"}, ucfg);
            $readmemh({d, "/mem.hex"}, dmem);
            $readmemh({d, "/pages.hex"}, pg);
            for (j = 0; j < (1<<(MEM_AW-12)); j = j + 1) pages[j] = pg[j];
        end
    end
`endif

    wire [15:0] n_bundles = mon ? mcfg[0] : ucfg[0];
    wire [15:0] n_ebbs    = mon ? mcfg[1] : ucfg[1];
    wire [15:0] n_funcs   = mon ? mcfg[2] : ucfg[2];
    wire [15:0] entry_pc  = mon ? mcfg[3] : ucfg[3];

    // ---- machine state --------------------------------------------------------
    reg [16*66-1:0] belt;          // b0 in the low bits
    reg [15:0]      live;
    reg [15:0]      pc;
    reg [3:0]       t;             // frame clock, mod 16 (latency <= 15)
    reg [DEPTH_AW-1:0] depth;
    reg [63:0]      smask;         // scratchpad slots written in this frame
    reg [1:0]       exp_nres;      // this frame's declared result count
    reg [PEND_AW-1:0] pbase, ptail;  // this frame's entries: pbase <= i < ptail

    // Frame stack: 32 words per frame — belt b0..b15, the scratch mask, scalars.
    reg [65:0] cst [0:(1<<(DEPTH_AW+5))-1];
    reg [65:0] scr [0:(1<<(DEPTH_AW+6))-1];
    reg [69:0] pend [0:(1<<PEND_AW)-1];        // {due[3:0], value[65:0]}

    // ---- bundle being executed ---------------------------------------------
    reg [127:0] bun;
    reg [1:0]   s;                 // current slot A0, A1, M
    wire [31:0] w  = bun[s*32 +: 32];
    wire [7:0]  op = w[31:24];
    wire [31:0] fw = bun[127:96];
    wire [7:0]  fop = fw[31:24];

    // ---- belt read ports -------------------------------------------------
    function [65:0] bget(input [3:0] i);
        integer k;
        begin
            bget = 66'd0;
            for (k = 0; k < 16; k = k + 1)
                bget = bget | (belt[k*66 +: 66] & {66{i == k}});
        end
    endfunction

    function [15:0] mask(input [4:0] k);
        mask = (k >= 5'd16) ? 16'hffff : ((16'd1 << k) - 16'd1);
    endfunction

    function poisoned(input [65:0] v);
        poisoned = v[65:64] != T_VAL;
    endfunction

    // None wins over NaR; otherwise the first NaR, payload intact (PRD §8.6).
    function [65:0] poison2(input [65:0] a, input [65:0] b);
        if (a[65:64] == T_NONE || b[65:64] == T_NONE) poison2 = NONEV;
        else if (a[65:64] == T_NAR) poison2 = a;
        else poison2 = b;
    endfunction

    function [65:0] nar(input [1:0] kind, input [15:0] at);
        nar = {T_NAR, 30'd0, kind, 16'd0, at};
    endfunction

    // ---- state machine ------------------------------------------------------
    localparam [5:0]
        S_BOOT = 0, S_FETCH = 1, S_FETCH2 = 2, S_DEC = 3, S_ISSUE = 4, S_EXEC = 5,
        S_MD = 6, S_LD = 7, S_LD2 = 8, S_LD3 = 9, S_ST = 10, S_FILL = 11, S_PEND = 12,
        S_NEXT = 13, S_FISSUE = 14, S_GATHER = 15, S_FEXEC = 16, S_BR1 = 17, S_BR2 = 18,
        S_CALL1 = 19, S_CALL2 = 20, S_PUSH = 21, S_ARGS = 22, S_SWC = 23, S_SW = 24,
        S_SW2 = 25, S_SW3 = 26, S_SR = 27, S_RET0 = 28, S_RET1 = 29, S_RET2 = 30,
        S_RET3 = 31, S_RESHAPE = 32, S_CONFW = 33, S_RESC = 34, S_RECORD = 35,
        S_CONTROL = 36, S_POP0 = 37, S_POP1 = 38, S_POP2 = 39, S_POPB = 40, S_POPB2 = 41,
        S_RES = 42, S_DONE = 43, S_ZF = 44, S_GC = 45, S_PC = 46;

    reg [5:0]  state, after_pend, after_gather;
    reg [65:0] xr, yr, zr;          // registered operands of the current A/M op
    reg [65:0] res;                 // value headed for the pending list
    reg [3:0]  res_due;
    reg [6*66-1:0] g;               // gathered F operands (also retn results)
    reg [2:0]  gi, gn;
    reg [4:0]  k;                   // loop counter: push/pop words, rescue scan
    reg [4:0]  kk;                  // rescue write position
    reg [PEND_AW-1:0] ri, wi;       // retire scan: entry read, place for the next one kept
    reg [63:0] mptr, mcnt, mlen;    // memory loops: load, store, sys
    reg [63:0] lval, sval;
    reg        do_br, br_ind, br_bad, do_exit, do_ret;
    reg [1:0]  reshape;             // 0 none, 1 conform, 2 rescue
    reg [15:0] br_pc;
    reg [4:0]  br_arity;
    reg [15:0] c_pc;
    reg [1:0]  c_nres, c_nargs;
    reg [15:0] cst_live;            // the caller's live mask, while its belt refills
    reg        stopped;             // a program the monitor ran has stopped since reset

    // Synchronous-read memories, addressed combinationally from the state.
    reg [127:0] code_q;
    reg [7:0]   meta_q;
    reg [31:0]  ebb_q, func_q;
    reg [EBB_AW-1:0]  ebb_a;
    reg [FUNC_AW-1:0] func_a;
    always @(posedge clk) begin
        code_q <= code_mem[{usr, pc[CODE_AW-1:0]}];
        meta_q <= meta_mem[{usr, pc[CODE_AW-1:0]}];
        ebb_q  <= ebb_mem[{usr, ebb_a}];
        func_q <= func_mem[{usr, func_a}];
    end

    // The monitor writes the loaded program's half, a byte per store, at
    //   0x10000 + 16*bundle   0x20000 + bundle (its EBB byte)
    //   0x30000 + 4*EBB       0x40000 + 4*function
    //   0x50000 n_bundles, n_ebbs, n_funcs, entry (u16 each); 0x50008 pages
    // 0x60000 + a is the monitor's own 256-byte packet buffer.
    wire [2:0]  region = mptr[18:16];
    wire        pwin   = mon && mptr[63:19] == 0 && region != 0 && region <= 3'd5;
    wire        pw_we  = state == S_ST && pwin;
    wire [7:0]  pb     = sval[7:0];
    wire [3:0]  lane   = region == 3'd1 ? mptr[3:0] : {2'b0, mptr[1:0]};
    integer l;
    always @(posedge clk) if (pw_we) begin
        for (l = 0; l < 16; l = l + 1)
            if (region == 3'd1 && lane == l) code_mem[{1'b1, mptr[CODE_AW+3:4]}][l*8 +: 8] <= pb;
        for (l = 0; l < 4; l = l + 1) begin
            if (region == 3'd3 && lane == l) ebb_mem[{1'b1, mptr[EBB_AW+1:2]}][l*8 +: 8] <= pb;
            if (region == 3'd4 && lane == l) func_mem[{1'b1, mptr[FUNC_AW+1:2]}][l*8 +: 8] <= pb;
        end
        case (region)
            3'd1, 3'd3, 3'd4: ;
            3'd2: meta_mem[{1'b1, mptr[CODE_AW-1:0]}] <= pb;
            default: if (!mptr[3]) begin
                if (mptr[0]) ucfg[mptr[2:1]][15:8] <= pb;
                else ucfg[mptr[2:1]][7:0] <= pb;
            end
        endcase
    end

    // data memory: one port, shared by every memory loop. A page reads as
    // unbacked until something is stored to it, and the first store zeroes it
    // (S_ZF), so it reads as zero then whatever ran before.
    reg  [11:0] zp;
    reg  [5:0]  zf_ret;
    wire [MEM_AW-1:0] dm_a = state == S_ZF ? {mptr[MEM_AW-1:12], zp} : mptr[MEM_AW-1:0];
    wire        inwin  = mptr[63:MEM_AW] == 0;
    wire        bwin   = mon && mptr[63:19] == 0 && region == 3'd6;
    wire        backed = bwin || inwin && pages[mptr[MEM_AW-1:12]];
    reg         dm_we;
    reg  [7:0]  dm_wd;
    (* ram_style = "block" *)
    reg  [7:0]  pbuf [0:255];
    reg  [7:0]  dmem_q, pbuf_q;
    reg         pbuf_sel;
    wire [7:0]  dm_q = pbuf_sel ? pbuf_q : dmem_q;
    always @(posedge clk) begin
        if (dm_we && bwin) pbuf[mptr[7:0]] <= dm_wd;
        if (dm_we && !bwin) begin
            dmem[dm_a] <= dm_wd;
            pages[mptr[MEM_AW-1:12]] <= 1'b1;
        end
        if (pw_we && region == 3'd5 && mptr[3:0] == 4'd8) pages <= pb;
        dmem_q <= dmem[dm_a];
        pbuf_q <= pbuf[mptr[7:0]];
        pbuf_sel <= bwin;
    end

    assign in_ready = state == S_SR && mcnt != mlen && backed || state == S_GC;

    always @* begin
        dm_we = 1'b0;
        dm_wd = sval[7:0];
        if (state == S_ST && backed) dm_we = 1'b1;
        if (state == S_SR && mcnt != mlen && in_valid && backed) begin
            dm_we = 1'b1;
            dm_wd = in_byte;
        end
        if (state == S_ZF) begin
            dm_we = 1'b1;
            dm_wd = 8'd0;
        end
    end

    // pending list
    reg  [69:0] pend_q;
    wire        due = pend_q[69:66] == t;
    wire        pend_we = state == S_PEND || (state == S_RET2 && !due);
    wire [PEND_AW-1:0] pend_wa = state == S_PEND ? ptail : wi;
    wire [69:0] pend_wd = state == S_PEND ? {res_due, res} : pend_q;
    always @(posedge clk) begin
        if (pend_we) pend[pend_wa] <= pend_wd;
        pend_q <= pend[ri];
    end

    // scratchpad
    wire [5:0]  sslot = w[23:18];
    reg  [65:0] scr_q;
    always @(posedge clk) begin
        if (state == S_EXEC && op == OP_SPILL) scr[{depth, sslot}] <= yr;
        scr_q <= scr[{depth, sslot}];
    end

    // frame stack
    wire [DEPTH_AW-1:0] cdep = (state == S_PUSH) ? depth : depth - 1'b1;
    wire [DEPTH_AW+4:0] cst_a = {cdep, k};
    wire [65:0] scalars = {pc, t, exp_nres, live, ptail, pbase};
    reg  [65:0] cst_q;
    always @(posedge clk) begin
        if (state == S_PUSH)
            cst[cst_a] <= k < 16 ? bx : (k == 16 ? {2'b0, smask} : scalars);
        cst_q <= cst[cst_a];
    end

    // ---- operand fetch --------------------------------------------------------
    // F-slot gather: which belt position the gi-th operand comes from.
    // (cases, not fw[21 - 4*gi -: 4]: that index arithmetic was the critical path)
    reg [3:0] gpos;
    always @* begin
        case (fop)
            OP_CALL, OP_RETN: case (gi)
                3'd0: gpos = fw[21:18];
                3'd1: gpos = fw[17:14];
                default: gpos = fw[13:10];
            endcase
            OP_CALLI: case (gi)
                3'd0: gpos = fw[19:16];
                3'd1: gpos = fw[15:12];
                3'd2: gpos = fw[11:8];
                default: gpos = fw[7:4];   // the target
            endcase
            OP_SYS: gpos = {1'b0, gi};
            default: case (gi)             // conform, brt/brf, bri
                3'd0: gpos = fw[23:20];
                3'd1: gpos = fw[19:16];
                3'd2: gpos = fw[15:12];
                3'd3: gpos = fw[11:8];
                3'd4: gpos = fw[7:4];
                default: gpos = fw[3:0];
            endcase
        endcase
    end
    wire [3:0] ix = state == S_GATHER ? gpos : (state == S_PUSH || state == S_RESC) ? k[3:0] : w[23:20];
    wire [3:0] iy = op == OP_SPILL ? w[17:14] : w[19:16];
    wire [65:0] bx = bget(ix);
    wire [65:0] g0 = g[65:0], g1 = g[131:66], g2 = g[197:132], g3 = g[263:198];

    // ---- ALU ------------------------------------------------------------------
    wire [63:0] x = xr[63:0], y = yr[63:0];
    wire [5:0]  sh = y[5:0];
    reg  [63:0] alu_v;
    always @* begin
        case (op)
            8'h01: alu_v = x + y;
            8'h02: alu_v = x - y;
            8'h03: alu_v = x & y;
            8'h04: alu_v = x | y;
            8'h05: alu_v = x ^ y;
            8'h06: alu_v = x << sh;
            8'h07: alu_v = x >> sh;
            8'h08: alu_v = $signed(x) >>> sh;
            8'h0e: alu_v = {63'd0, x == y};
            8'h0f: alu_v = {63'd0, x != y};
            8'h10: alu_v = {63'd0, $signed(x) < $signed(y)};
            8'h11: alu_v = {63'd0, $signed(x) <= $signed(y)};
            8'h12: alu_v = {63'd0, x < y};
            8'h13: alu_v = {63'd0, x <= y};
            default: alu_v = 64'd0;
        endcase
    end
    wire is_alu2 = (op >= 8'h01 && op <= 8'h13);
    wire is_md   = (op >= 8'h09 && op <= 8'h0d);
    wire is_aslot = is_alu2 || (op >= OP_PICK && op <= OP_ISNONE);
    wire is_mslot = op >= OP_LOAD && op <= OP_FILL;
    wire either_poison = poisoned(xr) || poisoned(yr);

    reg [65:0] simple_v;  // every A-slot op except mul/div, latency 1
    always @* begin
        case (op)
            OP_PICK:   simple_v = xr[65:64] != T_VAL ? xr : (x != 0 ? yr : zr);
            OP_CON:    simple_v = {T_VAL, {40{w[23]}}, w[23:0]};
            OP_NONE:   simple_v = NONEV;
            OP_ISNAR:  simple_v = {T_VAL, 63'd0, xr[65:64] == T_NAR};
            OP_ISNONE: simple_v = {T_VAL, 63'd0, xr[65:64] == T_NONE};
            default:   simple_v = either_poison ? poison2(xr, yr) : {T_VAL, alu_v};
        endcase
    end

    // mul 0x09, div 0x0a, divu 0x0b, rem 0x0c, remu 0x0d
    wire        md_busy;
    wire [63:0] md_y;
    wire        div_zero = op != 8'h09 && y == 0;
    wire        div_ovf  = (op == 8'h0a || op == 8'h0c) && x == 64'h8000_0000_0000_0000 && y == {64{1'b1}};
    wire        md_start = state == S_EXEC && is_md && !either_poison && !div_zero && !div_ovf;
    muldiv md (.clk(clk), .start(md_start), .op(op[2:0] - 3'd1), .a(x), .b(y), .busy(md_busy), .y(md_y));

    // ---- load result -----------------------------------------------------------
    wire [1:0]  lw = w[15:14];
    // after n bytes shifted in from the top, the value sits in lval[63:64-8n]
    wire [5:0]  lshift = lw == 2'd3 ? 6'd0 : (lw == 2'd2 ? 6'd32 : (lw == 2'd1 ? 6'd48 : 6'd56));
    // two wires: inside one ?: the unsigned arm would make >>> logical
    wire signed [63:0] load_s = $signed(lval) >>> lshift;
    wire [63:0] load_z = lval >> lshift;
    wire [63:0] load_v = w[13] ? load_s : load_z;
    wire [3:0]  nbytes = 4'd1 << lw;

    // ---- trace (simulation only) ------------------------------------------
`ifndef SYNTHESIS
    integer tf = 0;
    reg [63:0] cyc = 0;
    reg [63:0] tr_cyc [0:(1<<DEPTH_AW)-1];
    reg [15:0] tr_live [0:(1<<DEPTH_AW)-1];
    initial begin : trace_open
        string fn;
        if ($value$plusargs("trace=%s", fn)) tf = $fopen(fn, "w");
    end
    task record;
        integer i;
        reg [15:0] nm, nn;
        begin
            nm = 0; nn = 0;
            for (i = 0; i < 16; i = i + 1) begin
                if (live[i] && belt[i*66+64 +: 2] == T_NAR) nm[i] = 1'b1;
                if (live[i] && belt[i*66+64 +: 2] == T_NONE) nn[i] = 1'b1;
            end
            $fwrite(tf, "%0d %0d %0d %0d %0d %0d %0d", tr_cyc[depth], depth, pc,
                    tr_live[depth], live, nm, nn);
            for (i = 0; i < 16; i = i + 1) $fwrite(tf, " %0d", belt[i*66 +: 64]);
            $fwrite(tf, "\n");
        end
    endtask
`endif

    // ---- the sequencer --------------------------------------------------------
    integer i;
    always @(posedge clk) begin
        if (rst) begin
            state     <= S_BOOT;
            done      <= 1'b0;
            out_valid <= 1'b0;
            mon       <= HAS_MON != 0;
            stopped   <= 1'b0;
        end else case (state)
        S_BOOT: begin
            belt <= {16{NONEV}};
            live <= 0;
            pc <= entry_pc;
            t <= 0;
            depth <= 0;
            smask <= 0;
            exp_nres <= 0;
            pbase <= 0; ptail <= 0;
            state <= S_FETCH;
        end

        S_FETCH: begin
            if (pc >= n_bundles) fault(F_RUNOFF);
            else state <= S_FETCH2;
        end
        S_FETCH2: begin
            bun <= code_q;
            // Every edge into an EBB truncates the belt to its arity (PRD §4).
            if (meta_q[5]) truncate(meta_q[4:0]);
            s <= 0;
            do_br <= 0; br_ind <= 0; br_bad <= 0; do_exit <= 0; do_ret <= 0; reshape <= 0;
            state <= S_DEC;
        end
        S_DEC: begin
`ifndef SYNTHESIS
            tr_cyc[depth] <= cyc;
            tr_live[depth] <= live;
            cyc <= cyc + 1;
`endif
            state <= S_ISSUE;
        end

        // ---- slots A0, A1, M ----
        S_ISSUE: begin
            xr <= bx;
            yr <= bget(iy);
            zr <= bget(w[15:12]);
            if (op == 8'h00) state <= S_NEXT;
            else if (s == 2'd2 ? !is_mslot : !is_aslot) fault(F_ILL);
            else if (op == OP_LOAD && w[19:16] < 4'd3) fault(F_ILL);  // the ISA's shortest delay
            else state <= S_EXEC;
        end
        S_EXEC: begin
            if (is_md) begin
                res_due <= t + (op == 8'h09 ? 4'd2 : 4'd7);
                if (either_poison) begin
                    res <= poison2(xr, yr);
                    pend_then(S_NEXT);
                end else if (div_zero) begin
                    res <= nar(2'd2, pc);
                    pend_then(S_NEXT);
                end else if (div_ovf) begin
                    res <= nar(2'd3, pc);
                    pend_then(S_NEXT);
                end else state <= S_MD;
            end else if (is_aslot) begin
                res <= simple_v;
                res_due <= t;
                pend_then(S_NEXT);
            end else case (op)
                OP_LOAD: begin
                    res_due <= t + w[19:16] - 4'd1;
                    if (poisoned(xr)) begin
                        res <= xr[65:64] == T_NONE ? NONEV : xr;
                        pend_then(S_NEXT);
                    end else begin
                        mptr <= x + {{51{w[12]}}, w[12:0]};
                        mcnt <= 0;
                        state <= S_LD;
                    end
                end
                OP_STORE: begin
                    // A None suppresses the store, a NaR is realized here.
                    if (either_poison) begin
                        if (poison2(xr, yr) == NONEV) state <= S_NEXT;
                        else fault(F_POISON);
                    end else begin
                        mptr <= x + {{51{w[13]}}, w[13:1]};
                        sval <= y;
                        mcnt <= 0;
                        state <= S_ST;
                    end
                end
                OP_SPILL: begin
                    smask[sslot] <= 1'b1;
                    state <= S_NEXT;
                end
                default: begin  // fill
                    res_due <= t + 4'd2;
                    state <= S_FILL;
                end
            endcase
        end
        S_MD: if (!md_busy) begin
            res <= {T_VAL, md_y};
            pend_then(S_NEXT);
        end
        S_LD: begin
            if (!backed) begin
                res <= nar(2'd1, pc);
                pend_then(S_NEXT);
            end else state <= S_LD2;
        end
        S_LD2: begin
            lval <= {dm_q, lval[63:8]};
            mptr <= mptr + 1;
            mcnt <= mcnt + 1;
            state <= (mcnt[3:0] + 4'd1 == nbytes) ? S_LD3 : S_LD;
        end
        S_LD3: begin
            res <= {T_VAL, load_v};
            pend_then(S_NEXT);
        end
        S_ST: begin
            if (inwin && !backed) zfill(S_ST);
            else if (!inwin && !pwin && !bwin) fault(F_MEM);
            else begin
                sval <= sval >> 8;
                mptr <= mptr + 1;
                mcnt <= mcnt + 1;
                if (mcnt[3:0] + 4'd1 == nbytes) state <= S_NEXT;
            end
        end
        S_ZF: begin
            zp <= zp + 1'b1;
            if (&zp) state <= zf_ret;
        end
        S_FILL: begin
            res <= smask[sslot] ? scr_q : NONEV;
            pend_then(S_NEXT);
        end
        S_PEND: begin
            ptail <= ptail + 1'b1;
            if (&ptail) fault(F_PEND);
            else state <= after_pend;
        end
        S_NEXT: begin
            s <= s + 1'b1;
            state <= s == 2'd2 ? S_FISSUE : S_ISSUE;
        end

        // ---- slot F ----
        S_FISSUE: begin
            gi <= 0;
            after_gather <= S_FEXEC;
            case (fop)
                8'h00, OP_BR, OP_HALT: begin gn <= 0; state <= S_FEXEC; end
                OP_BRT, OP_BRF, OP_BRI: begin gn <= 1; state <= S_GATHER; end
                OP_CALL, OP_RETN, OP_SYS: begin gn <= 3; state <= S_GATHER; end
                OP_CALLI: begin gn <= 4; state <= S_GATHER; end
                default: begin
                    gn <= 0;
                    // conform and rescue act on the post-drop belt
                    if (fop >= OP_CONF1 && fop <= OP_RESCUE) state <= S_FEXEC;
                    else fault(F_ILL);
                end
            endcase
        end
        S_GATHER: begin
            for (i = 0; i < 6; i = i + 1)
                if (gi == i) g[i*66 +: 66] <= bx;
            gi <= gi + 1'b1;
            if (gi + 1'b1 == gn) state <= after_gather;
        end
        S_FEXEC: case (fop)
            8'h00: state <= S_RET0;
            OP_BR: brange(fw[19:0], 1'b0);
            OP_BRT, OP_BRF: begin
                if (poisoned(g0)) fault(F_POISON);
                else if ((g0[63:0] != 0) == (fop == OP_BRT)) brange(fw[19:0], 1'b0);
                else state <= S_RET0;
            end
            OP_BRI: begin
                if (poisoned(g0)) fault(F_POISON);
                else brange(g0[19:0] | {20{g0[63:20] != 0}}, 1'b1);
            end
            OP_CALL, OP_CALLI: begin
                c_nargs <= fw[23:22];
                if (fop == OP_CALLI && poisoned(g3)) fault(F_POISON);
                else if (fop == OP_CALLI ? g3[63:0] >= {48'd0, n_funcs} : {6'd0, fw[9:0]} >= n_funcs) fault(F_CRANGE);
                else begin
                    func_a <= fop == OP_CALLI ? g3[FUNC_AW-1:0] : fw[FUNC_AW-1:0];
                    state <= S_CALL1;
                end
            end
            OP_RETN: begin
                do_ret <= 1;
                state <= S_RET0;
            end
            OP_SYS: begin
                if (fw[23:16] == 8'd0) begin
                    if (poisoned(g0)) fault(F_POISON);
                    else begin
                        do_exit <= 1;
                        state <= S_RET0;
                    end
                end else if (fw[23:16] == 8'd3) begin     // getc
                    res_due <= t;
                    state <= S_GC;
                end else if (fw[23:16] == 8'd4) begin     // putc
                    if (poisoned(g0)) fault(F_POISON);
                    else begin
                        out_byte <= g0[7:0];
                        out_err <= 1'b0;
                        out_valid <= 1'b1;
                        state <= S_PC;
                    end
                end else if (fw[23:16] == 8'd5) begin     // how the last program stopped
                    res <= stopped ? {T_VAL, 38'd0, why + 2'd1, code, stop_pc} : {T_VAL, 64'd0};
                    res_due <= t;
                    pend_then(S_RET0);
                end else if (fw[23:16] == 8'd6) begin     // run the loaded program
                    if (!mon) fault(F_SYS);
                    else begin
                        mon <= 1'b0;
                        state <= S_BOOT;
                    end
                end else if (fw[23:16] == 8'd1 || fw[23:16] == 8'd2) begin
                    if (poisoned(g0) || poisoned(g1) || poisoned(g2)) fault(F_POISON);
                    else if (fw[23:16] == 8'd1 ? (g0[63:0] != 1 && g0[63:0] != 2) : g0[63:0] != 0) fault(F_SYS);
                    else begin
                        mptr <= g1[63:0];
                        mlen <= g2[63:0];
                        mcnt <= 0;
                        out_err <= g0[1];
                        res_due <= t;
                        state <= fw[23:16] == 8'd1 ? S_SWC : S_SR;
                    end
                end else fault(F_SYS);
            end
            OP_HALT: stop(2'd1, 8'd0);
            default: begin  // conform / rescue
                reshape <= fop == OP_RESCUE ? 2'd2 : 2'd1;
                state <= S_RET0;
            end
        endcase
        S_BR1: state <= S_BR2;
        S_BR2: begin
            br_pc <= ebb_q[15:0];
            br_arity <= ebb_q[20:16];
            do_br <= 1;
            state <= S_RET0;
        end

        // ---- call ----
        S_CALL1: state <= S_CALL2;
        S_CALL2: begin
            c_pc <= func_q[15:0];
            c_nres <= func_q[21:20];
            if (func_q[19:16] != {2'd0, c_nargs}) fault(F_ARITY);
            else if (fop == OP_CALLI && func_q[21:20] != fw[21:20]) fault(F_NRES);
            else if (&depth) fault(F_DEPTH);
            else begin
                k <= 0;
                state <= S_PUSH;
            end
        end
        S_PUSH: begin
            k <= k + 1'b1;
            if (k == 5'd17) begin
                // a fresh frame: empty belt, empty scratchpad, own clock
                belt <= {16{NONEV}};
                live <= 0;
                smask <= 0;
                t <= 0;
                depth <= depth + 1'b1;
                pbase <= ptail;
                exp_nres <= c_nres;
                pc <= c_pc;
                gi <= 0;
                state <= S_ARGS;
            end
        end
        S_ARGS: begin
            // arguments drop in listed order: the last-listed lands at b0
            if (gi == {1'b0, c_nargs}) state <= S_FETCH;
            else begin
                drop(gi == 0 ? g0 : (gi == 1 ? g1 : g2));
                gi <= gi + 1'b1;
            end
        end

        // ---- sys write: check every byte is backed first, then emit ----
        S_SWC: begin
            if (mcnt == mlen) begin
                mptr <= g1[63:0];
                mcnt <= 0;
                state <= S_SW;
            end else if (!backed) fault(F_UNBACK);
            else begin
                mptr <= mptr + 1;
                mcnt <= mcnt + 1;
            end
        end
        S_SW: begin
            if (mcnt == mlen) begin
                res <= {T_VAL, mlen};
                pend_then(S_RET0);
            end else state <= S_SW2;
        end
        S_SW2: begin
            out_byte <= dm_q;
            out_valid <= 1;
            state <= S_SW3;
        end
        S_PC: if (out_ready) begin
            out_valid <= 0;
            state <= S_RET0;
        end
        S_GC: begin
            if (in_valid) begin
                res <= {T_VAL, 56'd0, in_byte};
                pend_then(S_RET0);
            end else if (in_eof) begin
                res <= {T_VAL, {64{1'b1}}};
                pend_then(S_RET0);
            end
        end
        S_SW3: if (out_ready) begin
            out_valid <= 0;
            mptr <= mptr + 1;
            mcnt <= mcnt + 1;
            state <= S_SW;
        end

        // ---- sys read: take what is there, blocking only for the first byte ----
        S_SR: begin
            if (mcnt != mlen && in_valid) begin
                if (!inwin) fault(F_MEM);
                else if (!backed) zfill(S_SR);
                else begin
                    mptr <= mptr + 1;
                    mcnt <= mcnt + 1;
                end
            end else if (mcnt == mlen || in_eof || mcnt != 0) begin
                res <= {T_VAL, mcnt};
                pend_then(S_RET0);
            end
        end

        // ---- retire: drop everything due, in issue order, and close the gaps ----
        S_RET0: begin
            ri <= pbase;
            wi <= pbase;
            state <= pbase == ptail ? S_RESHAPE : S_RET1;
        end
        S_RET1: state <= S_RET2;
        S_RET2: begin
            if (due) drop(pend_q[65:0]);
            else wi <= wi + 1'b1;
            ri <= ri + 1'b1;
            state <= (ri + 1'b1 == ptail) ? S_RET3 : S_RET1;
        end
        S_RET3: begin
            ptail <= wi;
            state <= S_RESHAPE;
        end

        // ---- reshape, on the post-drop belt ----
        S_RESHAPE: begin
            gi <= 0;
            k <= 0;
            kk <= 0;
            if (reshape == 2'd1) begin
                gn <= fop[2:0] - 3'd4;   // 0x35..0x3a -> 1..6
                after_gather <= S_CONFW;
                state <= S_GATHER;
            end else if (reshape == 2'd2) state <= S_RESC;
            else state <= S_RECORD;
        end
        S_CONFW: begin
            for (i = 0; i < 16; i = i + 1)
                belt[i*66 +: 66] <= i < gn ? g[(i%6)*66 +: 66] : NONEV;
            live <= mask({2'b0, gn});
            state <= S_RECORD;
        end
        S_RESC: begin
            // in place: the write position never passes the read position
            if (fw[8 + k]) begin
                for (i = 0; i < 16; i = i + 1)
                    if (kk == i) belt[i*66 +: 66] <= bx;
                kk <= kk + 1'b1;
            end
            k <= k + 1'b1;
            if (k == 5'd15) state <= S_RECORD;
        end
        S_RECORD: begin
            if (reshape == 2'd2) begin
                truncate(kk);
                live <= mask(kk);
            end
            state <= S_CONTROL;
        end

        S_CONTROL: begin
`ifndef SYNTHESIS
            if (tf != 0) record();
`endif
            if (do_exit) stop(2'd0, g0[7:0]);
            else if (do_ret) begin
                if (depth == 0) stop(2'd0, 8'd0);
                else if (fw[23:22] != exp_nres) fault(F_NRES);
                else begin
                    k <= 5'd17;
                    state <= S_POP0;
                end
            end else if (do_br) begin
                if (br_bad) fault(F_BRANGE);
                else if (br_ind && (live & mask(br_arity)) != mask(br_arity)) fault(F_BRI);
                else begin
                    pc <= br_pc;
                    t <= t + 1'b1;
                    state <= S_FETCH;
                end
            end else begin
                pc <= pc + 1'b1;
                t <= t + 1'b1;
                state <= S_FETCH;
            end
        end

        // ---- return: restore the caller, then retire its call bundle ----
        S_POP0: begin          // read scalars (k = 17)
            c_nargs <= fw[23:22];  // result count, reused as a counter bound
            state <= S_POP1;
        end
        S_POP1: begin
            {pc, t, exp_nres, cst_live, ptail, pbase} <= cst_q[38+2*PEND_AW-1:0];
            k <= 5'd16;
            state <= S_POP2;
        end
        S_POP2: state <= S_POPB;     // scratch mask word in flight
        S_POPB: begin
            if (k == 5'd16) smask <= cst_q[63:0];
            else drop(cst_q);
            if (k == 5'd0) begin
                state <= S_RES;
                gi <= 0;
                depth <= depth - 1'b1;
            end else begin
                k <= k - 1'b1;
                state <= S_POPB2;
            end
        end
        S_POPB2: state <= S_POPB;
        S_RES: begin
            // The callee's results retire at the end of the call bundle, after
            // everything else that bundle issued (PRD §6.2).
            if (gi == {1'b0, c_nargs}) begin
                live <= cst_live;
                do_br <= 0; do_exit <= 0; do_ret <= 0; reshape <= 0;
                state <= S_RET0;
            end else begin
                res <= gi == 0 ? g0 : (gi == 1 ? g1 : g2);
                res_due <= t;
                gi <= gi + 1'b1;
                pend_then(S_RES);
            end
        end

        S_DONE: ;
        default: fault(F_ILL);
        endcase
    end


    // ---- sequencer helpers --------------------------------------------------
    task fault(input [7:0] f);
        stop(2'd2, f);
    endtask

    // A program the monitor ran hands back to it; anything else just stops.
    task stop(input [1:0] how, input [7:0] num);
        begin
            why <= how; code <= num; stop_pc <= pc;
            if (mon || HAS_MON == 0) begin
                done <= 1'b1;
                state <= S_DONE;
            end else begin
                stopped <= 1'b1;
                mon <= 1'b1;
                state <= S_BOOT;
            end
        end
    endtask

    task zfill(input [5:0] ret);
        begin
            zp <= 0;
            zf_ret <= ret;
            state <= S_ZF;
        end
    endtask

    task pend_then(input [5:0] nxt);
        begin
            after_pend <= nxt;
            state <= S_PEND;
        end
    endtask

    task brange(input [19:0] idx, input ind);
        begin
            if (idx >= {4'd0, n_ebbs}) begin
                // the bundle still finishes, as in msim
                br_bad <= 1;
                do_br <= 1;
                state <= S_RET0;
            end else begin
                ebb_a <= idx[EBB_AW-1:0];
                br_ind <= ind;
                state <= S_BR1;
            end
        end
    endtask

    task drop(input [65:0] v);
        begin
            belt <= {belt[15*66-1:0], v};
            live <= {live[14:0], 1'b1};
        end
    endtask

    task truncate(input [4:0] n);
        integer j;
        begin
            for (j = 0; j < 16; j = j + 1)
                if (j >= n) belt[j*66 +: 66] <= NONEV;
            live <= live & mask(n);
        end
    endtask
endmodule
