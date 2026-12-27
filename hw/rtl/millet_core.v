// millet_core — a pipelined implementation of the Millet ISA (docs/ISA.md).
//
// Up to one bundle per clock, all four slots at once, in order:
//
//   F  fetch    read a bundle and its link word; predict the next address
//   D  decode   belt positions become register names; drops, conform, rescue,
//               calls and returns happen here, on names only
//   R  read     operands from the registers or from the results on their way
//   X  execute  both ALUs; the memory address; the operands of stores, spills
//               and slot F
//   Y  memory   data memory and scratchpad answer; branches resolve; stores
//               and faults happen
//   Z  write    results go to the registers
//
// The bundles say what runs in parallel and when each result lands, so there
// are no dependency checks and nothing is reordered: the hardware only has to
// deliver each result by the bundle the ISA promises it in. A result that is
// ready goes straight to the reader (1 bundle for an ALU op, 3 for mul, load
// and fill). A division, or a load from DRAM, takes longer. The program says in
// how many bundles it lands, and bundles go on behind it meanwhile. Only one
// that was given too few is late; the bundle it lands in waits.
//
// The operations of a bundle can use each other's results (docs/ISA.md,
// "Phases"). The bundle's own constants go to its ALUs and its load as names of
// a fourth bank, which stands for the constants themselves. A store, a spill
// and slot F get their operands a stage after the ALUs did, so they can take
// what the ALUs of their own bundle just computed. The address of a store and
// the values a call or return copies are needed earlier. When one of those
// lands in the bundle itself, D takes two steps for the bundle: first the ALU
// ops, the load and the fill, then the rest.
//
// The belt holds no values. It is 16 names of registers: an op gets a fresh
// register at D, a drop shifts the names, conform and rescue permute them. The
// registers are three banks of 64, one per result-producing slot (A0, A1, M),
// so each bank has one writer.
//
// A frame owns a run of registers in each bank. A call saves the 16 names and
// the results in flight as one record and starts the callee's run after the
// caller's; a return drops the callee's. Arguments and results are copied to
// the other frame by whichever A slots the bundle leaves empty. When a bank is
// full, the oldest frame's values go to block RAM (`spill`), and they come
// back when a return reaches that frame (`restore`).
//
// Branches are predicted at F. Y finds a misprediction and D goes back to the
// state it had after the branch; that costs 5 clocks. A fault, a store and
// everything else that cannot be undone also happens in Y or later, and the
// bundles behind a wrong guess have not come that far yet.
//
// Slow path: sys, and returns that need a restore, stop D until the pipeline is
// empty and then run as a sequence of steps. The bundle behind a bri, and the
// call of a calli, wait until the target has been read and looked up.
//
// The program memories have two halves. With HAS_MON the lower one holds the
// monitor (mon.mil, from the hex files in MON) and the core starts there; the
// monitor writes a program into the upper half through the address windows
// below, `sys 6` runs it, and when it stops the monitor starts again. Without
// HAS_MON the testbench preloads the upper half and the core runs only that.
//
// Data memory is block RAM at address 0, always there in time, and DRAM at
// DRAM << 28 (256 MB), which is not. The core says in Y what it wants from the
// DRAM (dr_*). If dcache.v does not have it, it puts the access off (dr_put) and
// writes a load's result to its register later; `pend` says which registers
// wait for one. A load of a delay below 8 cannot be put off, as D may have let
// the bundle it lands in go by then: dcache.v stops this module's clock until
// the answer is there.
`default_nettype none
module millet_core #(
    parameter CODE_AW  = 10,
    parameter EBB_AW   = 10,
    parameter FUNC_AW  = 10,
    parameter MEM_AW   = 15,   // data memory window [0, 2^MEM_AW)
    parameter DEPTH_AW = 6,    // 2^DEPTH_AW - 1 nested calls
    parameter BK_AW    = 11,   // values the spilled frames can hold
    parameter [35:0] DRAM = 36'd1, // address bits 63:28 of the DRAM; 0: it takes the place of the block RAM (a test)
    parameter HAS_MON  = 0,
    parameter MON      = ""    // directory of the monitor's hex files (mhex)
) (
    input  wire        clk,
    input  wire        aclk,     // clk, but never stopped; and whether clk had no edge at its last one
    input  wire        held,
    input  wire        rst,
    // sys write: one byte at a time, fd 1 (out_err=0) or fd 2 (out_err=1)
    output wire        out_valid,
    output wire [7:0]  out_byte,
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
    output wire        user,     // a program the monitor loaded is running
    // DRAM. An access in Y, or (dr_ask) the question whether a page is backed;
    // what comes back must be there at the next edge of clk, or dr_put.
    output wire        dr_req, dr_st, dr_ask,
    output wire        dr_bg,      // it may be put off
    output wire [27:0] dr_ea,
    output wire        dr_cross,   // it goes on in the next 8-byte word
    output wire [63:0] dr_sd,      // store data, by byte lane, and which lanes
    output wire [7:0]  dr_swe,
    output wire [24:0] dr_w1,      // the next word
    output wire [8:0]  dr_dst,     // a load's {sign, width, register}
    output wire [MEM_AW-4:0] dr_xw0, dr_xw1,   // the words the access now in X will want, and
    output wire [2:0]  dr_xo,      // its byte offset: lanes below it are in xw1
    input  wire [63:0] dr_q,       // the bytes, by lane
    input  wire        dr_bak,     // the pages are backed
    input  wire        dr_slow,    // it had to wait: dr_q has the last store in it already
    input  wire        dr_put,     // it is put off
    // the result of a load that was put off: on aclk, until dr_rack
    input  wire        dr_rv,
    input  wire        dr_rnar,    // the page is not backed: the register holds the NaR already
    input  wire [5:0]  dr_rt,
    input  wire [63:0] dr_rq,
    output wire        dr_rack,
    input  wire        dr_busy,    // there are more to come
    output wire        dr_free     // forget everything
);
    // ---- encodings ----------------------------------------------------------
    localparam [1:0] T_VAL = 2'd0, T_NONE = 2'd1, T_NAR = 2'd2;
    localparam [65:0] NONEV = {T_NONE, 64'd0};
    localparam [7:0] OP_CON = 8'h15, OP_NONE = 8'h16, OP_MOV = 8'h1f,   // OP_MOV: internal, not in the ISA
                     OP_RETIRE = 8'h19, OP_LOAD = 8'h20, OP_STORE = 8'h21, OP_SPILL = 8'h22, OP_FILL = 8'h23;

    // Fault numbers, reported in `code` when why == 2.
    localparam [7:0] F_RUNOFF = 1,   // pc past the end of the code
                     F_ILL    = 2,   // unknown opcode, op in the wrong slot, load delay below 3, division below 4
                     F_POISON = 3,   // store / branch / sys / indirect target realized a NaR or None
                     F_BRANGE = 4,   // branch target out of range
                     F_CRANGE = 5,   // call target out of range
                     F_ARITY  = 6,   // call argument count != callee arity
                     F_NRES   = 7,   // calli / retn result count mismatch
                     F_DEPTH  = 8,   // too many nested calls, or too much for the spill memory
                     F_MEM    = 10,  // store / sys read outside the memory window
                     F_SYS    = 11,  // unknown sys code or fd
                     F_UNBACK = 12,  // sys write from an unbacked address
                     F_BRI    = 13;  // indirect branch without the entry arity live

    localparam PCW = CODE_AW, HIST = 8;

    // ---- program memories -----------------------------------------------------
    // Index {usr, i}: the monitor's half, then the loaded program's.
    reg [127:0] code_mem [0:(2<<CODE_AW)-1];  // {F, M, A1, A0}
    reg [31:0]  link_mem [0:(2<<CODE_AW)-1];  // the loader's link word, see below
    reg [31:0]  ebb_mem  [0:(2<<EBB_AW)-1];   // {arity[4:0] @16, bundle[15:0]}, for bri
    reg [31:0]  func_mem [0:(2<<FUNC_AW)-1];  // {nres @20, arity @16, bundle[15:0]}, for calli
    reg [15:0]  mcfg     [0:3];               // n_bundles, n_ebbs, n_funcs, entry bundle
    reg [15:0]  ucfg     [0:3];               // the same for the loaded program
    reg [(1<<(MEM_AW-12))-1:0] pages;         // 4 KB pages that are backed
    reg         mon;                          // running the monitor
    wire        usr = !mon;
    assign      user = usr;
    // Link word: [4:0] arity and [5] set if an EBB starts at this bundle;
    // [31:16] the bundle this one's direct branch or call goes to, [7:6] what
    // is wrong with it (1 no such target, 2 argument count), [9:8] the
    // callee's result count. The loader (mhex) fills it in, so that fetch can
    // follow a branch without looking anything up.

    generate if (HAS_MON) begin : rom
        initial begin
            $readmemh({MON, "/code.hex"}, code_mem);
            $readmemh({MON, "/link.hex"}, link_mem);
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
        if ($value$plusargs("prog=%s", d)) begin
            $readmemh({d, "/code.hex"}, code_mem, 1<<CODE_AW);
            $readmemh({d, "/link.hex"}, link_mem, 1<<CODE_AW);
            $readmemh({d, "/ebb.hex"}, ebb_mem, 1<<EBB_AW);
            $readmemh({d, "/func.hex"}, func_mem, 1<<FUNC_AW);
            $readmemh({d, "/cfg.hex"}, ucfg);
            $readmemh({d, "/pages.hex"}, pg);
            for (int j = 0; j < (1<<(MEM_AW-12)); j = j + 1) pages[j] = pg[j];
        end
    end
`endif
    wire [15:0] n_bundles = mon ? mcfg[0] : ucfg[0];
    wire [15:0] n_ebbs    = mon ? mcfg[1] : ucfg[1];
    wire [15:0] n_funcs   = mon ? mcfg[2] : ucfg[2];
    wire [15:0] entry_pc  = mon ? mcfg[3] : ucfg[3];

    // ---- small functions ------------------------------------------------------
    function [15:0] mask(input [4:0] k);
        integer j;
        for (j = 0; j < 16; j = j + 1) mask[j] = k > j;
    endfunction
    function [1:0] older(input [1:0] a);       // an age one clock on; 0: in the registers
        older = a == 2'd0 ? 2'd0 : a + 2'd1;
    endfunction
    function [65:0] nar(input [1:0] kind, input [15:0] at);
        nar = {T_NAR, 30'd0, kind, 16'd0, at};
    endfunction

    // A belt entry, the name of a value: {age, valid, bank, register}. Not
    // valid means None. The age says where the value is when the bundle now in
    // D gets to R: 1 leaving X, 2 in Y, 3 in Z, 0 in the registers.
    localparam EW = 11;
    localparam [EW-1:0] NOENT = 0;

    // ---- pipeline-wide control ------------------------------------------------
    reg            rd_v;          // fetch goes to rd_pc
    reg [PCW-1:0]  rd_pc;
    reg            rd_x;          // ... because a branch, now in Z, was mispredicted
    reg            rd_dep;        // ... and the return stack is at `depth` again
    reg            stop_q;        // the program stopped: everything in the pipeline is void
    wire           flush = rd_x || stop_q;

    // ==== F: fetch ==============================================================
    reg            f_v;           // code_q holds the bundle at f_pc
    reg [PCW-1:0]  f_pc;
    reg [127:0]    code_q;
    reg [31:0]     link_q;
    // Two-bit counters, by bundle and by which way the last branches went.
    // What a bundle's own fetch did not know yet (the branch right before it)
    // is left out, always, so the same path finds the same counter.
    (* ram_style = "block" *) reg [1:0] bht [0:(1<<CODE_AW)-1];
    reg [1:0]      bht_q;
    reg [HIST-1:0] hist;
    reg [PCW-1:0]  f_bi;                     // which counter
    integer bi;
    initial for (bi = 0; bi < (1<<CODE_AW); bi = bi + 1) bht[bi] = 2'b10;

    reg [PCW-1:0]  ras [0:(1<<DEPTH_AW)-1];  // where calls return to; only a prediction
    reg [DEPTH_AW-1:0] f_dep, f_top;         // f_top = f_dep - 1
    wire [PCW-1:0] f_next = f_pc + 1'b1;

    wire        ir_take;          // D can take the fetched bundle
    wire [5:0]  fo      = code_q[125:120];
    wire        f_cond  = fo == 6'h31 || fo == 6'h32;
    wire        f_call  = fo == 6'h33;
    wire        f_ret   = fo == 6'h34;
    wire        f_calli = fo == 6'h3f;
    wire        f_bri   = fo == 6'h3e;
    wire        f_jump  = fo == 6'h30 || f_call || f_cond && bht_q[1];
    wire [PCW-1:0] npc  = rd_v ? rd_pc : f_jump ? link_q[16 +: PCW] : f_ret ? ras[f_top] : f_next;
    wire        f_go    = rd_v || ir_take;
    wire [PCW-1:0] bix  = npc ^ {hist, {(PCW-HIST){1'b0}}};

    always @(posedge clk) begin
        if (f_go) begin
            code_q <= code_mem[{usr, npc}];
            link_q <= link_mem[{usr, npc}];
            bht_q  <= bht[bix];
            f_bi   <= bix;
        end
        if (rst || stop_q) f_v <= 1'b0;
        else if (rd_v) f_v <= 1'b1;
        else if (ir_take && (f_bri || f_calli)) f_v <= 1'b0;   // wait for the target
        if (f_go) f_pc <= npc;
        if (y_mis) hist <= y_hist;
        else if (rd_x) hist <= {hist[HIST-2:0], z_taken};
        else if (!rd_v && ir_take && f_v && f_cond) hist <= {hist[HIST-2:0], bht_q[1]};
        if (rd_v) begin
            if (rd_x) begin f_dep <= z_dep; f_top <= z_dep - 1'b1; end
            else if (rd_dep) begin f_dep <= depth; f_top <= depth - 1'b1; end
        end else if (ir_take && f_v) begin
            if (f_call || f_calli) begin
                ras[f_dep] <= f_next;
                f_dep <= f_dep + 1'b1; f_top <= f_dep;
            end else if (f_ret) begin
                f_dep <= f_top; f_top <= f_top - 1'b1;
            end
        end
    end

    // ---- decode, on the way into the bundle register ----
    wire [31:0] q0 = code_q[31:0], q1 = code_q[63:32], qm = code_q[95:64], qf = code_q[127:96];
    wire        q0rt = q0[31:24] == OP_RETIRE, q1rt = q1[31:24] == OP_RETIRE;
    wire        q0r = q0[31:24] != 0 && !q0rt, q1r = q1[31:24] != 0 && !q1rt;     // it has a result
    wire        qmld = qm[31:24] == OP_LOAD, qmfi = qm[31:24] == OP_FILL;
    wire        q0dv = q0[31:24] >= 8'h0a && q0[31:24] <= 8'h0d, q1dv = q1[31:24] >= 8'h0a && q1[31:24] <= 8'h0d;
    wire [3:0]  qrn  = q0rt ? q0[23:20] : q1[23:20];
    wire        qill = q0[31:29] != 0 || &q0[28:27] && q0[26:25] != 0          // above 0x19
                    || q1[31:29] != 0 || &q1[28:27] && q1[26:25] != 0
                    || q0rt && q1rt || (q0rt || q1rt) && qrn == 0
                    || q0dv && q0[15:12] == 0 || q1dv && q1[15:12] == 0
                    || qm[31:24] != 0 && qm[31:26] != 6'b001000 || qmld && qm[19:14] < 6'd3
                    || qf[31:24] != 0 && qf[31:28] != 4'h3;
    // Copies to another frame, by calls and returns. They fit in the A slots
    // the bundle leaves empty, or go after its ops.
    wire        qcr  = &fo[5:4] && (&fo[3:0] || !fo[3] && fo[2] != fo[1] && fo[1] == fo[0]);  // 33, 34, 3f
    wire [1:0]  qc   = qcr ? qf[23:22] : 2'd0;              // how many operands, if so
    wire        qa1  = q0r && !q1r;                         // only A1 is empty
    wire        qfit = qc == 0 || qc == 1 && !(q0r && q1r) || !q0r && !q1r;
    wire        qmv0 = qc[1] || qc[0] && !qa1;              // the first through A0
    wire        qmv1 = qc[1] || qc[0] && qa1;               // the second through A1, or the only one
    // The bundle's own constants. Its ALU ops and its load see them on the
    // belt, so every other position is that many further up than it says.
    wire        q0k  = q0[31:24] == OP_CON, q1k = q1[31:24] == OP_CON;
    wire        q0c  = q0k || q0[31:24] == OP_NONE, q1c = q1k || q1[31:24] == OP_NONE;
    wire [1:0]  qnk  = {1'b0, q0c} + {1'b0, q1c};
    // A store, a spill and slot F see all that lands in the bundle. The store's
    // address and the operands to copy are read as early as the ALU's: too
    // early for the result of an op beside them, unless it is a constant.
    wire        q0nl = q0r && !(q0[31:24] >= 8'h09 && q0[31:24] <= 8'h0d);     // the result drops in this very bundle
    wire        q1nl = q1r && !(q1[31:24] >= 8'h09 && q1[31:24] <= 8'h0d);
    wire [1:0]  qown = {1'b0, q0nl} + {1'b0, q1nl};
    wire        qst  = qm[31:24] == OP_STORE;
    wire [3:0]  qg0  = f_calli ? qf[19:16] : qf[21:18], qg1 = f_calli ? qf[15:12] : qf[17:14], qg2 = f_calli ? qf[11:8] : qf[13:10];
    wire        qsk  = own_k(qm[23:20]), qgk = own_k(qg0);
    function own_k(input [3:0] p);                          // position p is an own constant
        own_k = p == 0 ? (q1nl ? q1c : q0c) : p == 1 && q1nl && q0c;
    endfunction
    function own(input [3:0] p);
        own = p < {2'd0, qown};
    endfunction
    wire        qspl = !qfit || qst && own(qm[23:20]) && !qsk || qc == 1 && own(qg0) && !qgk;
    wire        qshape = qf[31:28] == 4'h3 && qf[27:24] >= 4'h5 && qf[27:24] <= 4'hb;
    wire        qresc  = qf[27:24] == 4'hb;
    wire        qsys   = fo == 6'h3c;
    wire        qrun   = {{(16-PCW){1'b0}}, f_pc} >= n_bundles;

    // conform1..6 name their positions; rescue keeps position i if its bit is
    // set, at the place that says how many set bits are below it: those since
    // position 0, 5 or 10 (or 15) are counted here, D adds the rest
    wire [15:0] qm16 = qf[23:8];
    reg [15:0][2:0] qpart;
    always @* for (int i = 0; i < 16; i = i + 1) begin
        qpart[i] = 0;
        for (int j = 0; j < 16; j = j + 1)
            if (j < i && j >= (i == 15 ? 10 : i - i % 5)) qpart[i] = qpart[i] + {2'd0, qm16[j]};
    end
    wire [2:0]  qp5 = ones5(qm16[4:0]), qp10 = ones5(qm16[9:5]);
    function [2:0] ones5(input [4:0] v);
        ones5 = {1'b0, {1'b0, v[0]} + {1'b0, v[1]}} + {1'b0, {1'b0, v[2]} + {1'b0, v[3]}} + {2'd0, v[4]};
    endfunction

    // ==== D: decode =============================================================
    reg            ir_v;
    reg [PCW-1:0]  ir_pc;
    reg [127:0]    ir_w;
    reg [15:0]     ir_em;                    // belt positions that survive entering the EBB
    reg [PCW-1:0]  ir_tpc;                   // direct target
    reg [1:0]      ir_tst, ir_tnres;
    reg [1:0]      ir_ctr;                   // the prediction, its counter, the history before it
    reg [PCW-1:0]  ir_bi;
    reg [HIST-1:0] ir_hist;
    reg            ir_ok;                    // there is a bundle, and nothing wrong with it
    reg            ir_bad;                   // an op that is not one, or past the end
    reg            ir_spl;                   // it takes two steps: the ALU ops, a load and a fill; then the rest
    reg            sent;                     // the first is done
    reg            ir_run;
    reg            a0r, a1r, a0md, a1md, a0dv, a1dv, dfuse, mres, mld, mst, msp, mfi;
    reg            mfar, mbg;                // a load of delay 4 or more; 8 or more: it may be put off
    reg            fk_br, fk_cond, fk_brf, fk_call, fk_calli, fk_ret, fk_shape, fk_sys, fk_halt, fk_bri;
    reg [1:0]      ir_n;                     // operands to copy
    reg            ir_alt;
    reg            ir_n3, ir_3rd;            // three: two in a step before the last; that is done
    reg            ir_u0, ir_u0b, ir_u1;     // registers the copies take: one in bank 0, two, one in bank 1
    reg            mv0, mv1;                 // copies in the last step
    reg            ir_sret;                  // return the slow way
    reg [7:0]      ir_cf;                    // calli: what is wrong with the target
    reg [15:0][2:0] ir_part;                 // see qpart
    reg [2:0]      ir_p5;                    // set bits below position 5, below 10
    reg [3:0]      ir_p10;
    reg [15:0][3:0] ir_rank;
    always @* for (int i = 0; i < 16; i = i + 1)
        ir_rank[i] = {1'b0, ir_part[i]} + (i < 5 ? 4'd0 : i < 10 ? {1'b0, ir_p5} : ir_p10);
    reg            ir_resc;
    reg            a0nl, a1nl;               // an op that drops its result in this very bundle
    reg            ir_dv, ir_mls;            // has a division; a load or store
    reg            ir_rt;                    // has a retire: ir_rn results of earlier bundles should land
    reg [3:0]      ir_rn;
    reg [3:0]      pmx, pmy, pfx;            // belt positions, for this step
    wire [31:0]    w0 = ir_w[31:0], w1 = ir_w[63:32], wm = ir_w[95:64], wf = ir_w[127:96];
    reg            ir_cis;                   // it was a calli
    reg [2:0][3:0] arg;                      // positions to copy
    // Operands that are constants of the same bundle: x, y, z of A0 (they are
    // A1's then) and A1 (A0's); the memory address and the first to copy, and
    // which slot's the address is. The last two only until those are sent.
    reg [2:0]      k0, k1;
    reg            kk0, kk1;                 // that slot's is a con, not a none
    reg            km, kms, kg;
    // the four that are read early: position less what the bundle's own ops
    // drop, so how many older results have to land for it to be one of them
    reg [3:0][3:0] eq;
    reg [3:0]      eq_v;
    wire [11:0]    arg_f = {arg[0], arg[1], arg[2]};

    // ---- the frame's state: everything a misprediction has to bring back ----
    reg [15:0]       mv, ml;                 // belt: valid, live (dropped, though maybe None)
    reg [15:0][7:0]  mt;                     // belt: {bank, register}
    reg [15:0][1:0]  ma;                     // belt: age
    // results in flight that land two bundles after their issue, by how many
    // bundles ago that was: loads of delay 3 and fills, muls
    reg [2:1]        pm_v, pa_m0, pa_m1;
    reg [2:1][5:0]   pm_t, pa_t0, pa_t1;
    // The others, by the bundle they land in: they are counted from the call,
    // and `due` is the number of the bundle after this one.
    reg [5:0]        due;
    // loads, the youngest first; a new one behind eight takes the oldest's place
    reg [8:1]        ld_v;
    reg [8:1][5:0]   ld_n, ld_t;
    // the division each A slot has under way: a new one takes its place
    reg [1:0]        dq_v;
    reg [1:0][5:0]   dq_n, dq_t;
    reg [1:0][8:1]   dq_y;                   // which of the loads are older
    reg              dq_1st;                 // A1's is older than A0's
    reg [1:0]        age1, age2;             // of the ops one and two bundles ago
    reg [1:0]        age0;                   // of this bundle's, once they are sent
    // the result due in this bundle that was issued three or more bundles ago
    reg              lr_v, lr_more, lr_div;  // more: there is another
    reg [7:0]        lr_t;
    reg [8:1]        lr_oh;                  // which of the loads, if it is not a division
    reg              lr_d1;                  // the div is A1's
    // registers: this frame's start, its size, and two that are free to use
    reg [2:0][5:0]   st, ah, vh, f0p, f1p;   // vh: how far free registers were handed out
    reg [2:0][4:0]   ap;                     // the next one to look at, counted from st
    reg [2:0][5:0]   vp;                     // ... and which register that is
    reg [2:0]        f0v, f0n, f1v, f1n;     // n: never used, using it makes the frame bigger
    reg [2:0][6:0]   below;                  // registers of the callers, in the banks
    reg [DEPTH_AW-1:0] depth;
    reg [1:0]        xn;                     // this frame's declared result count

    localparam FLW = 6+36 + 6 + 8+48+48 + 2+12+12+16+1;       // the results in flight
    wire [FLW-1:0] fly = {pm_v, pa_m0, pa_m1, pm_t, pa_t0, pa_t1, due, ld_v, ld_n, ld_t, dq_v, dq_n, dq_t, dq_y, dq_1st};
    localparam SW = 16+16+128 + FLW + 1+1+1+8+8+1 + 18*6+15+12 + 21 + DEPTH_AW + 2;
    wire [SW-1:0] state = {mv, ml, mt, fly,
                           lr_v, lr_more, lr_div, lr_t, lr_oh, lr_d1,
                           st, ah, vh, vp, f0p, f1p, ap, f0v, f0n, f1v, f1n, below, depth, xn};
    reg  [SW-1:0] snap1, snap2, snap3;       // after the bundles in X, in Y and in Z
    always @(posedge clk) begin snap1 <= state; snap2 <= snap1; snap3 <= snap2; end

    // not brought back: only ever changed when nothing is speculative
    reg [DEPTH_AW-1:0] lo;                   // the oldest frame whose values are in the banks
    reg [BK_AW-1:0]    bsp;                  // spill memory in use
    reg [1:0]          since;                // clocks since the last call, up to 2

    // ---- D's own steps ----
    localparam [4:0]
        D_BOOT = 0, D_RUN = 1, D_LRX = 3, D_LRN = 4, D_CALLI = 5, D_LAST = 7,
        D_RETW = 8, D_REST2 = 10, D_POP = 11, D_RES = 12, D_END = 13, D_SPILL = 14, D_SPILL1 = 15,
        D_SPILL2 = 16, D_SPILL3 = 17, D_SYS = 18, D_PAGE = 19, D_WRITE = 20, D_READ = 21, D_GETC = 22, D_PUTC = 23,
        D_ROOM = 24, D_HALT = 25, D_DONE = 26, D_PAGE2 = 27, D_RTC = 28, D_RTP = 29;
    (* fsm_encoding = "one-hot" *) reg [4:0] ds;

    // ---- drops: which results land at the end of this bundle, oldest first ----
    wire [15:0] ev = mv & ir_em, el = ml & ir_em;     // the belt as this bundle sees it
    wire [5:0]  cv = {a1nl, a0nl, pm_v[2], pa_m1[2], pa_m0[2], lr_v};
    // The ages are those for the next bundle, or for an operand of this one
    // that is read a stage later, in X. The bit in front is for one that is
    // read in R: the value is in Z then, and not in the registers yet.
    wire [EW:0]      own_e = !sent ? {1'b0, 2'd1, 9'd0} : {&age0, older(age0), 9'd0};
    wire [EW:0]      two_e = {&age2, older(age2), 9'd0};
    wire [5:0][EW:0] ce = {own_e | {4'b0001, 2'd1, f0p[1]}, own_e | {4'b0001, 2'd0, f0p[0]},
                           two_e | {4'b0001, 2'd2, pm_t[2]}, two_e | {4'b0001, 2'd1, pa_t1[2]},
                           two_e | {4'b0001, 2'd0, pa_t0[2]}, {4'b0001, lr_t}};
    reg [6:0]  nd;                                    // how many, one bit per possible count
    reg [5:0][EW:0]    nl;                            // the new b0, b1, ...
    reg [15:0][EW:0]   ent, post;
    reg [15:0][EW-1:0] post2, retm, argm;
    reg [15:0]         postl, cliv, shap;             // live after the drops; if reshaped; after that too
    wire [2:0]         cfn = wf[26:24] - 3'd4;        // conform1..6 is 0x35..0x3a
    reg [15:0][15:0]   keep;                          // keep[j][i]: position i goes to j
    always @* begin
        nd = 7'd1;
        nl = 0;
        for (int i = 5; i >= 0; i = i - 1) begin              // the youngest becomes b0
            for (int j = 0; j < 6; j = j + 1) nl[j] = nl[j] | (ce[i] & {(EW+1){cv[i] && nd[j]}});
            nd = cv[i] ? nd << 1 : nd;
        end
        for (int i = 0; i < 16; i = i + 1) ent[i] = {&ma[i], older(ma[i]), ev[i], mt[i]};
        for (int i = 0; i < 16; i = i + 1) begin
            post[i]  = i < 6 ? nl[i % 6] : 0;
            postl[i] = 0;
            for (int j = 0; j <= 6; j = j + 1) begin
                if (i >= j) post[i] = post[i] | (ent[(i - j) & 15] & {(EW+1){nd[j]}});
                postl[i] = postl[i] | nd[j] & (i < j || el[(i - j) & 15]);
            end
        end
        for (int j = 0; j < 16; j = j + 1) begin
            cliv[j] = 0;
            post2[j] = NOENT;
            for (int i = 0; i < 16; i = i + 1) begin
                keep[j][i] = !fk_shape ? i == j
                           : ir_resc ? wf[8 + i] && ir_rank[i] == j : j < 6 && j[2:0] < cfn && wf[(20 - 4*j) & 31 +: 4] == i;
                if (i >= j || j < 6) begin
                    post2[j] = post2[j] | (post[i][EW-1:0] & {EW{keep[j][i]}});
                    cliv[j]  = cliv[j] | keep[j][i];
                end
            end
        end
        shap = fk_shape ? cliv : postl;
    end
    // ---- the results in flight, one bundle on ----
    // A load goes in at row 1, and the rows up to the first empty one move up.
    wire [8:1]       ld_l = ld_v & ~lr_oh;            // without the one that lands now
    reg  [8:1]       ld_up;                           // this row takes the one below, or the new load
    always @* begin
        ld_up[1] = mfar;
        for (int i = 2; i <= 8; i = i + 1) ld_up[i] = ld_up[i-1] && ld_l[i-1];
    end
    // lr for the bundle after this one (next) or, after dropping one of
    // several, for this one again: `due` says which
    reg [8:1]        due_m;
    reg [1:0]        due_d, d_late;                   // a division; a load due with it is older
    wire             lr_next = ds != D_LRN && ds != D_RTC;
    wire             dq_j = due_d[dq_1st] ? dq_1st : !dq_1st;     // the older one of those due
    reg              ln_v, ln_more, ln_div, ln_d1;
    reg [7:0]        ln_t;
    reg [8:1]        ln_oh;
    always @* begin
        for (int i = 1; i <= 8; i = i + 1)
            due_m[i] = ld_v[i] && ld_n[i] == due && !(i == 8 && lr_next && ld_up[8] && ld_l[8]);
        for (int j = 0; j < 2; j = j + 1) begin
            due_d[j]  = dq_v[j] && dq_n[j] == due && !(lr_next && (j == 0 ? a0dv : a1dv));
            d_late[j] = (due_m & dq_y[j]) != 0;
        end
        // the oldest load
        ln_v = 0; ln_more = 0; ln_t = 0; ln_oh = 0;
        for (int i = 1; i <= 8; i = i + 1)
            if (due_m[i]) begin
                ln_more = ln_v; ln_v = 1;
                ln_t = {2'd2, ld_t[i]};
                ln_oh = 0; ln_oh[i] = 1;
            end
        // or the oldest division; one issued with a load is before it
        ln_more = ln_more || ln_v && due_d != 0 || &due_d;
        ln_v    = ln_v || due_d != 0;
        ln_div  = due_d != 0 && !d_late[dq_j];
        ln_d1   = dq_j;
        if (ln_div) begin
            ln_t = {1'b0, dq_j, dq_t[dq_j]};
            ln_oh = 0;
        end
    end
    wire [8:1]       ln_ohn = ln_oh & ~ld_up | {ln_oh[7:1], 1'b0} & ld_up;     // where it is after this bundle

    // ---- retire: how many results are missing ----
    // Most often none, and then it does nothing. Otherwise Nones drop first, one
    // per clock: the missing results are older than all that land.
    wire [2:0]       rt_few = {2'd0, lr_v} + {2'd0, pm_v[2]} + {2'd0, pa_m0[2]} + {2'd0, pa_m1[2]};   // if not lr_more
    wire             rt_short = ir_rt && {1'b0, rt_few} < ir_rn;
    reg [3:0]        rt_left;
    reg [4:0]        rt_all;                          // the same with lr_more, in D_RTC
    always @* begin
        rt_all = {4'd0, due_d[0]} + {4'd0, due_d[1]} + {4'd0, pm_v[2]} + {4'd0, pa_m0[2]} + {4'd0, pa_m1[2]};
        for (int i = 1; i <= 8; i = i + 1) rt_all = rt_all + {4'd0, due_m[i]};
    end
    always @(posedge clk)
        if (ds == D_RTC) rt_left <= {1'b0, ir_rn} > rt_all ? ir_rn - rt_all[3:0] : 4'd0;
        else if (rt_left != 0) rt_left <= rt_left - 1'b1;

    // ---- a caller's record ----
    localparam RW = 16+16+128 + FLW + 1+1+1+8+8+1 + 18*6+15+12 + 2 + PCW;
    reg [RW-1:0] rec_mem [0:(1<<DEPTH_AW)-1];
    reg [DEPTH_AW-1:0] ra;                            // the caller's, or the oldest frame's for a spill
    always @(posedge clk)
        if (rd_x) ra <= snap3[2 +: DEPTH_AW] - 1'b1;
        else if (fin_call) ra <= depth;
        else if (fin_ret || ds == D_POP) ra <= ra - 1'b1;
        else if (ds == D_SPILL || ds == D_SPILL1 || ds == D_SPILL2) ra <= lo;
        else ra <= depth - 1'b1;
    wire [RW-1:0] rec = rec_mem[ra];
    wire [15:0]      c_mv, c_ml;
    wire [15:0][7:0] c_mt;
    wire [FLW-1:0]   c_fly;
    wire [2:1]       c_pm_v, c_pa_m0, c_pa_m1;
    wire [2:1][5:0]  c_pm_t, c_pa_t0, c_pa_t1;
    wire [5:0]       c_due;
    wire [8:1]       c_ld_v;   wire [8:1][5:0]  c_ld_n, c_ld_t;
    wire [1:0]       c_dq_v;   wire [1:0][5:0]  c_dq_n, c_dq_t;   wire [1:0][8:1] c_dq_y;   wire c_dq_1st;
    assign {c_pm_v, c_pa_m0, c_pa_m1, c_pm_t, c_pa_t0, c_pa_t1, c_due, c_ld_v, c_ld_n, c_ld_t,
            c_dq_v, c_dq_n, c_dq_t, c_dq_y, c_dq_1st} = c_fly;
    wire             c_lr_v, c_lr_more, c_lr_div, c_lr_d1;
    wire [7:0]       c_lr_t;   wire [8:1]       c_lr_oh;
    wire [2:0][5:0]  c_st, c_ah, c_vh, c_vp, c_f0p, c_f1p;
    wire [2:0][4:0]  c_ap;
    wire [2:0]       c_f0v, c_f0n, c_f1v, c_f1n;
    wire [1:0]       c_xn;
    wire [PCW-1:0]   c_rpc;
    assign {c_mv, c_ml, c_mt, c_fly,
            c_lr_v, c_lr_more, c_lr_div, c_lr_t, c_lr_oh, c_lr_d1,
            c_st, c_ah, c_vh, c_vp, c_f0p, c_f1p, c_ap, c_f0v, c_f0n, c_f1v, c_f1n, c_xn, c_rpc} = rec;

    // the same, as they are after this bundle
    reg [15:0][7:0]  postt;  reg [15:0] postv;
    wire [2:1]       pm_vn  = {pm_v[1], mres && !mfar};
    wire [2:1]       pa_m0n = {pa_m0[1], a0md && !a0dv}, pa_m1n = {pa_m1[1], a1md && !a1dv};
    wire [2:1][5:0]  pm_tn = {pm_t[1], f0p[2]}, pa_t0n = {pa_t0[1], f0p[0]}, pa_t1n = {pa_t1[1], f0p[1]};
    // what is given d bundles lands in the d-1st after its own
    wire [8:1]       ld_vn = ld_l | ld_up;
    reg  [8:1][5:0]  ld_nn, ld_tn;
    wire [1:0]       dq_go = {a1dv, a0dv};
    wire [1:0]       dq_vn = dq_go | dq_v & ~{lr_v && lr_div && lr_d1, lr_v && lr_div && !lr_d1};
    wire [1:0][5:0]  dq_nn = {a1dv ? due + (w1[15:10] - 6'd2) : dq_n[1], a0dv ? due + (w0[15:10] - 6'd2) : dq_n[0]};
    wire [1:0][5:0]  dq_tn = {a1dv ? f0p[1] : dq_t[1], a0dv ? f0p[0] : dq_t[0]};
    reg  [1:0][8:1]  dq_yn;                           // a load of the same bundle is younger
    wire             dq_1stn = dq_go == 0 ? dq_1st : !a1dv;
    always @* begin
        for (int i = 1; i <= 8; i = i + 1) begin
            ld_nn[i] = !ld_up[i] ? ld_n[i] : i == 1 ? due + (wm[19:14] - 6'd2) : ld_n[(i + 6) % 8 + 1];
            ld_tn[i] = !ld_up[i] ? ld_t[i] : i == 1 ? f0p[2] : ld_t[(i + 6) % 8 + 1];
            for (int j = 0; j < 2; j = j + 1)
                dq_yn[j][i] = !(ld_up[i] && i == 1) && (dq_go[j] || (ld_up[i] ? dq_y[j][(i + 6) % 8 + 1] : dq_y[j][i]));
        end
    end
    wire [FLW-1:0]   flyn = {pm_vn, pa_m0n, pa_m1n, pm_tn, pa_t0n, pa_t1n, due + 6'd1, ld_vn, ld_nn, ld_tn,
                             dq_vn, dq_nn, dq_tn, dq_yn, dq_1stn};
    wire [2:0]       pop = {mres, a1r, a0r};          // registers this bundle's results take
    reg [2:0][5:0]   ahn, cst;                        // the frame's size after them; a callee's start
    // the free registers after a bundle that goes (G) and in a clock where none does (H)
    localparam FW = 6+5+6+4 + 8+8;                    // vh, ap, vp, skips; two of valid, never used, which
    reg [2:0][FW-1:0] fg, fh;
    reg [2:0][5:0]   vhn, vpn, f0pn, f1pn;
    reg [2:0][4:0]   apn;
    reg [2:0]        f0vn, f0nn, f1vn, f1nn;
    reg [2:0][3:0]   skn;
    always @* begin
        for (int i = 0; i < 16; i = i + 1) begin
            postt[i] = post[i][7:0];
            postv[i] = post[i][8];
        end
        for (int i = 0; i < 3; i = i + 1) begin
            ahn[i] = ah[i] + {5'd0, pop[i] && f0n[i]};
            cst[i] = st[i] + ahn[i];
            {vhn[i], apn[i], vpn[i], skn[i], f0vn[i], f0nn[i], f0pn[i], f1vn[i], f1nn[i], f1pn[i]} = fg[i];
        end
    end
    wire [RW-1:0] rec_w = {postv, postl, postt, flyn,
                           ln_v, ln_more, ln_div, ln_t, ln_ohn, ln_d1,
                           st, ahn, vhn, vpn, f0pn, f1pn, apn, f0vn, f0nn, f1vn, f1nn, xn, ir_pc + 1'b1};
    // Written a clock late: by then a branch two bundles before it has resolved.
    // (On a wrong path, a return and then a call would overwrite a live record.)
    reg              rec_we;
    reg [RW-1:0]     rec_q;
    reg [DEPTH_AW-1:0] rec_wa;
    always @(posedge clk) begin
        rec_we <= fin_call && !flush;
        rec_q  <= rec_w;
        rec_wa <= depth;
        if (rec_we && !flush && !y_mis) begin
            rec_mem[rec_wa] <= rec_q;
            cs_mem[rec_wa]  <= {f0v_q, rec_q[PCW-1:0]};
        end
    end
    // What a return has to know early, read a clock ahead: where it goes, and
    // whether the caller has free registers for the results.
    localparam CW = 3 + PCW;
    (* ram_style = "distributed" *) reg [CW-1:0] cs_mem [0:(1<<DEPTH_AW)-1];
    reg [2:0]        f0v_q;                           // two of bank 0, one of bank 1
    wire [2:0]       cs_f;
    wire [PCW-1:0]   cs_pc;
    reg              cs_full;                         // no register for a result of the bundle now in D
    reg [PCW-1:0]    cs_rpc;
    reg              resident;                        // the caller's values are in the banks
    wire [DEPTH_AW-1:0] rb = ra - 1'b1;
    assign {cs_f, cs_pc} = fin_ret ? cs_mem[rb] : cs_mem[ra];
    always @(posedge clk) begin
        f0v_q <= {f0vn[1], f1vn[0], f0vn[0]};
        cs_rpc <= cs_pc;
        cs_full <= (~cs_f & (ir_take ? {qmv1, qcr && qc == 2'd3, qmv0} : {ir_u1, ir_u0b, ir_u0})) != 0;
        resident <= fin_call || lo != (fin_ret || ds == D_POP ? ra : depth);
    end

    // ---- copies to the other frame ----
    // The first goes through A0 (or A1 when only that is empty), the second
    // through A1, the third through A0 again.
    wire [5:0]  dst0 = fk_ret ? (ir_3rd ? c_f1p[0] : c_f0p[0]) : cst[0] + {5'd0, ir_3rd};
    wire [5:0]  dst1 = fk_ret ? c_f0p[1] : cst[1];
    reg  [1:0]  cg;                                                  // age of the two made earlier
    always @(posedge clk) cg <= d_pre ? 2'd1 : older(cg);
    wire [1:0]  xage = ir_3rd ? older(cg) : 2'd1;
    reg [2:0][EW-1:0] cop;                                           // the copies, first to last
    always @* begin
        cop[0] = {xage, 1'b1, 1'b0, ir_alt, ir_alt ? (fk_ret ? c_f0p[1] : cst[1]) : (fk_ret ? c_f0p[0] : cst[0])};
        cop[1] = {xage, 1'b1, 2'd1, fk_ret ? c_f0p[1] : cst[1]};
        cop[2] = {2'd1, 1'b1, 2'd0, fk_ret ? c_f1p[0] : cst[0] + 6'd1};
        for (int i = 0; i < 16; i = i + 1) begin
            argm[i] = NOENT;
            retm[i] = {2'd0, c_mv[i], c_mt[i]};
        end
        case (ir_n)
            2'd0: ;
            2'd1: begin argm[0] = cop[0]; retm[0] = cop[0]; end
            2'd2: begin argm[1] = cop[0]; retm[1] = cop[0]; argm[0] = cop[1]; retm[0] = cop[1]; end
            2'd3: begin argm[2] = cop[0]; retm[2] = cop[0]; argm[1] = cop[1]; retm[1] = cop[1];
                        argm[0] = cop[2]; retm[0] = cop[2]; end
        endcase
        for (int i = 0; i < 16; i = i + 1)
            for (int j = 1; j <= 3; j = j + 1)
                if (ir_n == j && i >= j) retm[i] = {2'd0, c_mv[(i-j) & 15], c_mt[(i-j) & 15]};
    end
    wire [15:0] retl = c_ml << ir_n | mask({3'd0, ir_n});

    // ---- can this bundle go? ----
    reg         div_act;                                             // a division is on its way
    reg         div_mine;                                            // ... and it is this frame's
    reg         bg_act, bg_mine;                                     // the same for loads that are put off, or may be
    reg         jam;                                                 // a late result is there, but every bundle writes its bank
    reg         lr_dv;                                               // lr_v && lr_div
    reg         lr_bg;                                               // lr's register waits for a load that was put off
    wire        lr_wait  = lr_dv && div_act || lr_bg && bg_act;
    reg         zeroing;
    reg         tight;                                               // some bank has no room for a callee
    wire [7:0]  call_f   = ir_cis ? ir_cf : ir_tst == 2'd1 ? F_CRANGE : ir_tst == 2'd2 ? F_ARITY : 8'd0;
    wire        ret0     = fk_ret && depth == 0;                     // the program's end
    wire        ret_bad  = fk_ret && depth != 0 && wf[23:22] != xn;
    wire        call_bad = fk_call && (call_f != 0 || &depth);
    // after this bundle nothing runs
    wire        last     = ret0 || ret_bad || call_bad || fk_halt || fk_br && ir_tst != 0;

    wire        ret_new  = fk_ret && !ir_sret;
    wire        ret_slow = !resident || div_mine || bg_mine || cs_full;
    wire        no_reg   = (pop & ~f0v) != 0 || fk_sys && !f1v[0];
    wire        stall    = no_reg || ir_dv && div_act && !sent || lr_wait || jam || ir_mls && zeroing || fk_call && tight
                         || ret_new && (ret_slow || since != 2'd2);

    // Most bundles take one step. The others first send the ops that do not
    // need what lands in the bundle (ALU, load, fill):
    //  - if several old results land, or Nones do: those drop one at a time;
    //  - if the store's address or an operand to copy is something that lands:
    //    a clock later it can be read;
    //  - if there are not enough A slots left for the copies;
    //  - calli, which has to find out first where it goes.
    wire        d_apart = lr_more || rt_short;
    reg         e_land;
    always @* begin
        e_land = 0;
        for (int i = 0; i < 4; i = i + 1)
            e_land = e_land || eq_v[i] && eq[i] < {1'b0, rt_few};
    end
    wire        d_two = !sent && (ir_spl || e_land || d_apart);

    wire d_run  = ds == D_RUN;
    wire d_dead = d_run && ir_v && ir_bad;                           // nothing in it may run
    wire d_slow = d_run && ir_ok && ret_new && ret_slow && since == 2'd2;
    wire d_step = d_run && ir_ok && !stall;                          // one of these four:
    wire d_send = d_step && d_two;
    wire d_rd   = d_step && !d_two && fk_calli;                      // read the target
    wire d_pre  = d_step && !d_two && !fk_calli && ir_n3;            // copy two of three
    wire fin    = d_step && !d_two && !fk_calli && !ir_n3;           // the bundle is done
    wire snd    = d_step && !sent;                                   // in the first of them the ops go
    wire snd_dv = snd && ir_dv && !fk_ret;                           // results that take long die with a frame that returns
    wire snd_bg = snd && mbg && !fk_ret;
    wire d_held = d_send && d_apart;
    wire fin_call = fin && fk_call;
    wire fin_ret  = fin && ret_new;
    wire fin_seq  = fin && (fk_sys || ir_sret);                      // the rest is a sequence of steps
    wire ret_mis  = fin_ret && !(f_v && f_pc == cs_rpc);
    always @(posedge clk)
        // counts what the bundle in D may add to it
        tight <= below[0] + {1'b0, ahn[0]} > 7'd57 || below[1] + {1'b0, ahn[1]} > 7'd57 || below[2] + {1'b0, ahn[2]} > 7'd57;

    wire drop1;                                                      // drop one value: lr or a sys or slow result
    wire step_done;                                                  // a sequence of steps is over
    assign ir_take = !ir_v || fin && !fin_seq || step_done;

    // ---- the bundle register ----
    always @(posedge clk) begin
        if (rst || flush || ds == D_BOOT) {ir_v, ir_ok} <= 2'd0;
        else if (ir_take) begin
            ir_v   <= f_v && !rd_v && !ret_mis && !(step_done && fk_ret);
            ir_ok  <= f_v && !rd_v && !ret_mis && !(step_done && fk_ret) && !qill && !qrun;
        end
        sent <= !ir_take && (sent || snd);
        if (ir_take) begin
            ir_pc    <= f_pc;
            ir_w     <= code_q;
            // ALU ops do not count the bundle's own constants
            if (q1c && !q0c) {ir_w[23:20], ir_w[19:16]} <= {q0[23:20] - 4'd1, q0[19:16] - 4'd1};
            if (q1c && q0[31:24] == 8'h14) ir_w[15:12] <= q0[15:12] - 4'd1;
            if (q0c && !q1c) {ir_w[55:52], ir_w[51:48]} <= {q1[23:20] - 4'd1, q1[19:16] - 4'd1};
            if (q0c && q1[31:24] == 8'h14) ir_w[47:44] <= q1[15:12] - 4'd1;
            k0       <= {3{q1c}} & {q0[15:12] == 0, q0[19:16] == 0, q0[23:20] == 0};
            k1       <= {3{q0c}} & {q1[15:12] == 0, q1[19:16] == 0, q1[23:20] == 0};
            {kk1, kk0} <= {q1k, q0k};
            km       <= qmld ? qm[23:20] < {2'd0, qnk} : qst && qsk;
            kms      <= q1c && qm[23:20] == 0;
            kg       <= qgk;
            arg      <= {qg2, qg1, qg0};
            eq       <= {qm[23:20] - {2'd0, qown}, qg2 - {2'd0, qown}, qg1 - {2'd0, qown}, qg0 - {2'd0, qown}};
            eq_v     <= {qst, qc == 2'd3, qc >= 2'd2, qc != 0};
            ir_spl   <= qspl;
            ir_em    <= link_q[5] ? mask(link_q[4:0]) : 16'hffff;
            ir_tpc   <= link_q[16 +: PCW];
            ir_tst   <= link_q[7:6];
            ir_tnres <= link_q[9:8];
            ir_ctr   <= bht_q;
            ir_bi    <= f_bi;
            ir_hist  <= hist;
            ir_run   <= qrun;
            ir_bad   <= qill || qrun;
            ir_u0    <= qmv0;
            ir_u0b   <= qcr && qc == 2'd3;
            ir_u1    <= qmv1;
            a0nl     <= q0nl;
            a1nl     <= q1nl;
            ir_dv    <= q0dv || q1dv;
            ir_mls   <= qm[31:25] == 7'b0010000;
            ir_rt    <= q0rt || q1rt;
            ir_rn    <= qrn;
            a0r      <= q0r;
            a1r      <= q1r;
            a0md     <= q0[31:24] >= 8'h09 && q0[31:24] <= 8'h0d;
            a1md     <= q1[31:24] >= 8'h09 && q1[31:24] <= 8'h0d;
            a0dv     <= q0dv;
            a1dv     <= q1dv;
            // quotient and remainder of the same numbers: one division
            dfuse    <= q0[23:16] == q1[23:16] && q0[24] == q1[24];
            mres     <= qmld || qmfi;
            mld      <= qmld;
            mfi      <= qmfi;
            mfar     <= qmld && qm[19:14] != 6'd3;
            mbg      <= qmld && qm[19:17] != 3'd0;
            mst      <= qst;
            msp      <= qm[31:24] == OP_SPILL;
            fk_br    <= fo == 6'h30;
            fk_cond  <= f_cond;
            fk_brf   <= fo == 6'h32;
            fk_call  <= f_call;
            fk_calli <= f_calli;
            fk_ret   <= f_ret;
            fk_shape <= qshape;
            fk_sys   <= qsys;
            fk_halt  <= fo == 6'h3d;
            fk_bri   <= f_bri;
            ir_cis   <= f_calli;
            ir_cf    <= 8'd0;
            ir_n     <= qc;
            ir_alt   <= qc == 2'd1 && qa1;
            ir_n3    <= qc == 2'd3;
            ir_3rd   <= 1'b0;
            mv0      <= qmv0;
            mv1      <= qmv1 && qc != 2'd3;
            ir_sret  <= 1'b0;
            ir_part  <= qpart;
            ir_p5    <= qp5;
            ir_p10   <= {1'b0, qp5} + {1'b0, qp10};
            ir_resc  <= qresc;
            pmx      <= qmld ? qm[23:20] - {2'd0, qnk} : qm[23:20];
            pmy      <= qm[31:24] == OP_SPILL ? qm[17:14] : qm[19:16];
            pfx      <= f_calli ? qf[7:4] : qf[23:20];
        end else begin
            if (snd) {km, kg} <= 2'd0;
            if (drop1 || fin) ir_em <= 16'hffff;     // it has been applied
            if (ds == D_RTC) ir_rt <= 1'b0;
            if (d_pre) {ir_n3, ir_3rd} <= 2'b01;
            if (d_slow) begin
                ir_sret <= 1'b1;
                {mv0, mv1, ir_n3, ir_spl, eq_v} <= 0;
            end
            if (fin) {pfx, pmx, pmy} <= fk_sys ? 12'h012 : arg_f;     // for D_LAST
            if (ds == D_CALLI && z_v && z_rd) begin
                ir_tpc   <= func_q[0 +: PCW];
                ir_tnres <= func_q[21:20];
                ir_cf    <= z_fp ? F_POISON : z_frng ? F_CRANGE : func_q[21:20] != wf[21:20] ? F_NRES
                          : func_q[19:16] != {2'd0, wf[23:22]} ? F_ARITY : 8'd0;
                fk_call  <= 1'b1;
                fk_calli <= 1'b0;
            end
        end
    end

    // ---- free registers: look at two per bank and clock ----
    // A register is free if the frame never used it, or if nothing names it:
    // not the belt, not a result in flight, not the two already found.
    // The two are p, where the search is, and p+1 if p is even. They differ in
    // the lowest bit only, so one comparison of the others does for both. From
    // an odd p the search looks at that one alone, and is on an even one then.
    reg [2:0]      fresh, vok, inuse;
    reg [2:0]      fresh2, vok2, inuse2, look2;      // the same for p+1; whether to look at it at all
    reg [2:0][3:0] skips;                            // found in use, this time round
    // which of the two a name is, if v says it is one: {p+1, p}
    function [1:0] names(input v, input [5:0] name, input [5:0] p);
        names = {2{v && name[5:1] == p[5:1]}} & {name[0], name[0] == p[0]};
    endfunction
    always @* begin
        for (int i = 0; i < 3; i = i + 1) begin
            {inuse2[i], inuse[i]} = names(f0v[i], f0p[i], vp[i]) | names(f1v[i], f1p[i], vp[i]);
            for (int j = 0; j < 16; j = j + 1)
                {inuse2[i], inuse[i]} = {inuse2[i], inuse[i]} | names(mv[j] && mt[j][7:6] == i[1:0], mt[j][5:0], vp[i]);
            if (i == 2) begin
                for (int j = 1; j <= 2; j = j + 1) {inuse2[i], inuse[i]} = {inuse2[i], inuse[i]} | names(pm_v[j], pm_t[j], vp[i]);
                for (int j = 1; j <= 8; j = j + 1) {inuse2[i], inuse[i]} = {inuse2[i], inuse[i]} | names(ld_v[j], ld_t[j], vp[i]);
                // a load that was put off, and pushed out by a younger one
                if (bg_act && pend[vp[2]])              inuse[i]  = 1;
                if (bg_act && pend[{vp[2][5:1], 1'b1}]) inuse2[i] = 1;
            end
            for (int j = 1; j <= 2; j = j + 1) begin
                if (i == 0) {inuse2[i], inuse[i]} = {inuse2[i], inuse[i]} | names(pa_m0[j], pa_t0[j], vp[i]);
                if (i == 1) {inuse2[i], inuse[i]} = {inuse2[i], inuse[i]} | names(pa_m1[j], pa_t1[j], vp[i]);
            end
            if (i < 2) {inuse2[i], inuse[i]} = {inuse2[i], inuse[i]} | names(dq_v[i & 1], dq_t[i & 1], vp[i]);
            fresh[i]  = {1'b0, ap[i]} == vh[i];
            fresh2[i] = fresh[i] || {1'b0, ap[i]} + 6'd1 == vh[i];
            vok[i]    = fresh[i]  ? below[i] + {2'd0, ap[i]} < 7'd64 : !inuse[i];
            vok2[i]   = fresh2[i] ? below[i] + {2'd0, ap[i]} < 7'd63 : !inuse2[i];
            // Not across the end of a round of 16. And if there is no room for p+1, the search
            // stops in front of it, so that vblock sees it in the next clock.
            look2[i]  = !vp[i][0] && ap[i][3:0] != 4'd15 && !(fresh[i] && !vok[i]) && !(fresh2[i] && !vok2[i]);
        end
    end
    wire [2:0] vblock = fresh & ~vok;                // only a spill can help
    wire       starved = (pop & ~f0v & vblock) != 0 || fk_sys && !f1v[0] && vblock[0];

    // The two found and the search for more, after n of the two are used.
    // isnew, ok: p was never used, can be taken; isnew2, ok2: p+1.
    function [FW-1:0] refill(input n, input [7:0] f0, input [7:0] f1, input [5:0] v, input [4:0] a, input [5:0] p,
                             input [3:0] sk, input [5:0] start, input isnew, input ok, input block,
                             input both, input isnew2, input ok2);
        reg [7:0] g0, g1;
        reg       two, done, wrap;                   // goes on by two; to the end of a round of 16; and back to the start
        reg [3:0] sk1, sk2;
        begin
            g0 = n ? f1 : f0;
            g1 = {f1[7] && !n, f1[6:0]};
            two  = both && (!g0[7] || !ok);          // with room for one only, p+1 is not looked at if p is free
            sk1  = sk + {3'd0, !ok && !(&sk)};
            sk2  = sk1 + {3'd0, !ok2 && !(&sk1)};
            done = a[3:0] == 4'd15 || two && a[3:0] == 4'd14;
            // round and round in 16 registers, or in 32 if many of 16 are in use
            wrap = done && !a[4] && v <= 6'd16 && (two ? isnew2 || sk1 < 4'd6 : isnew || sk < 4'd6);
            if (g1[7]) refill = {v, a, p, sk, g0, g1};
            else begin
                if (ok && !g0[7]) g0 = {1'b1, isnew, p};
                else if (ok)      g1 = {1'b1, isnew, p};
                if (two && ok2 && !g0[7]) g0 = {1'b1, isnew2, p[5:1], 1'b1};
                else if (two && ok2)      g1 = {1'b1, isnew2, p[5:1], 1'b1};
                refill = {v + {5'd0, ok && isnew} + {5'd0, two && ok2 && isnew2},
                          block ? a : wrap ? 5'd0 : two ? a + 5'd2 : a + 5'd1,
                          block ? p : wrap || done && a[4] ? start : two ? p + 6'd2 : p + 6'd1,
                          block ? sk : done ? 4'd0 : two ? sk2 : sk1, g0, g1};
            end
        end
    endfunction
    wire [2:0] popx = ds == D_RES ? 3'b001 : pop;    // a step's own result
    always @* for (int b = 0; b < 3; b = b + 1) begin
        fg[b] = refill(popx[b], {f0v[b], f0n[b], f0p[b]}, {f1v[b], f1n[b], f1p[b]}, vh[b], ap[b], vp[b], skips[b],
                       st[b], fresh[b], vok[b], vblock[b], look2[b], fresh2[b], vok2[b]);
        fh[b] = refill(1'b0, {f0v[b], f0n[b], f0p[b]}, {f1v[b], f1n[b], f1p[b]}, vh[b], ap[b], vp[b], skips[b],
                       st[b], fresh[b], vok[b], vblock[b], look2[b], fresh2[b], vok2[b]);
    end

    // ---- the state's next value ----
    wire [EW-1:0] drop_e = ds == D_RES ? {2'd0, 1'b1, 2'd0, f0p[0]} : {2'd0, ds == D_LRX, lr_t};
    // what the belt becomes if it changes
    reg [15:0][EW-1:0] belt_n;
    reg [15:0]         ml_n;
    always @* begin
        for (int i = 0; i < 16; i = i + 1)
            belt_n[i] = ds == D_BOOT ? NOENT
                      : ds == D_POP ? {2'd0, c_mv[i], c_mt[i]}
                      : ds == D_LRX || ds == D_RTP || ds == D_RES
                        ? (i == 0 ? drop_e : {older(ma[(i-1) & 15]), ds == D_RES ? mv[(i-1) & 15] : ev[(i-1) & 15], mt[(i-1) & 15]})
                      : fk_call ? argm[i] : ret_new ? retm[i] : post2[i];
        ml_n = ds == D_BOOT ? 16'd0 : ds == D_POP ? c_ml
             : ds == D_LRX || ds == D_RTP ? {el[14:0], 1'b1} : ds == D_RES ? {ml[14:0], 1'b1}
             : fk_call ? mask({3'd0, ir_n}) : ret_new ? retl : shap;
    end
    wire belt_we = fin || drop1 || ds == D_BOOT || ds == D_POP;
    always @(posedge clk) begin
        // time passes for the names whether or not a bundle goes
        for (int i = 0; i < 16; i = i + 1) ma[i] <= older(ma[i]);
        age0 <= snd ? 2'd1 : older(age0);
        age1 <= older(age1);
        age2 <= older(age2);
        since <= since == 2'd2 ? 2'd2 : since + 2'd1;
        lr_dv <= lr_v && lr_div;
        lr_bg <= lr_v && !lr_div && pend[lr_t[5:0]];

        for (int b = 0; b < 3; b = b + 1) begin
            {vh[b], ap[b], vp[b], skips[b], f0v[b], f0n[b], f0p[b], f1v[b], f1n[b], f1p[b]}
                <= fin || ds == D_RES && f0v[0] ? fg[b] : fh[b];
            if ((fin || ds == D_RES && f0v[0]) && popx[b] && f0n[b]) ah[b] <= ah[b] + 1'b1;
        end

        if (belt_we) begin
            for (int i = 0; i < 16; i = i + 1) {ma[i], mv[i], mt[i]} <= belt_n[i];
            ml <= ml_n;
        end
        if (ds == D_LRX && drop1) begin
            ld_v <= ld_l;
            if (lr_div) dq_v <= dq_v & {!lr_d1, lr_d1};
            due  <= due - 6'd1;                      // look for this bundle's once more
        end
        if (d_held && ir_rt) due <= due - 6'd1;      // D_RTC counts this bundle's
        if (ds == D_LRN || ds == D_RTC) due <= due + 6'd1;
        if (ds == D_LRN || fin) begin
            lr_v <= ln_v; lr_dv <= ln_v && ln_div; lr_more <= ln_more; lr_div <= ln_div; lr_d1 <= ln_d1; lr_t <= ln_t;
            lr_oh <= fin ? ln_ohn : ln_oh;
            lr_bg <= ln_v && !ln_div && pend[ln_t[5:0]];
        end

        if (fin) begin
            {pm_v, pa_m0, pa_m1, pm_t, pa_t0, pa_t1, due, ld_v, ld_n, ld_t, dq_v, dq_n, dq_t, dq_y, dq_1st} <= flyn;
            age1 <= sent ? older(age0) : 2'd1;
            age2 <= older(age1);
        end
        if (fin_call || ds == D_BOOT) begin
            ld_v <= 0; dq_v <= 0; pm_v <= 0; pa_m0 <= 0; pa_m1 <= 0;
            lr_v <= 0; lr_dv <= 0; lr_bg <= 0; lr_more <= 0; lr_div <= 0; lr_oh <= 0;
            since <= 0;
            depth <= ds == D_BOOT ? 0 : depth + 1'b1;
            xn <= ir_tnres;
            for (int b = 0; b < 3; b = b + 1) begin
                // the first two registers after the arguments are free
                st[b]    <= ds == D_BOOT ? 6'd0 : cst[b];
                below[b] <= ds == D_BOOT ? 7'd0 : below[b] + {1'b0, ahn[b]};
                ah[b]    <= nargs(b);
                vh[b]    <= nargs(b) + 6'd2;
                ap[b]    <= nargs(b) + 6'd2;
                f0p[b]   <= (ds == D_BOOT ? 6'd0 : cst[b]) + nargs(b);
                f1p[b]   <= (ds == D_BOOT ? 6'd1 : cst[b] + 6'd1) + nargs(b);
                vp[b]    <= (ds == D_BOOT ? 6'd2 : cst[b] + 6'd2) + nargs(b);
            end
            f0v <= 3'b111; f0n <= 3'b111; f1v <= 3'b111; f1n <= 3'b111;
            skips <= 0;
        end
        if (fin_ret || ds == D_POP) begin
            {pm_v, pa_m0, pa_m1, pm_t, pa_t0, pa_t1, due, ld_v, ld_n, ld_t, dq_v, dq_n, dq_t, dq_y, dq_1st} <= c_fly;
            lr_dv <= c_lr_v && c_lr_div;
            lr_bg <= c_lr_v && !c_lr_div;            // may be: a clock later it is right
            {lr_v, lr_more, lr_div, lr_t, lr_oh, lr_d1} <= {c_lr_v, c_lr_more, c_lr_div, c_lr_t, c_lr_oh, c_lr_d1};
            age1 <= 0; age2 <= 0;
            depth <= depth - 1'b1;
            xn <= c_xn;
            st <= c_st; vh <= c_vh; ap <= c_ap; vp <= c_vp;
            {f1p, f1n} <= {c_f1p, c_f1n};
            for (int b = 0; b < 3; b = b + 1) begin
                below[b] <= below[b] - {1'b0, c_ah[b]};
                if (ds == D_POP || nres(b) == 0) begin
                    f0v[b] <= c_f0v[b]; f0n[b] <= c_f0n[b]; f0p[b] <= c_f0p[b]; f1v[b] <= c_f1v[b];
                    ah[b] <= c_ah[b];
                end else begin
                    f0v[b] <= c_f1v[b] && nres(b) == 1; f0n[b] <= c_f1n[b]; f0p[b] <= c_f1p[b]; f1v[b] <= 1'b0;
                    ah[b] <= c_ah[b] + {5'd0, c_f0n[b]} + {5'd0, c_f1n[b] && nres(b) == 2};
                end
            end
            skips <= 0;
        end
        if (ds == D_SPILL3) for (int b = 0; b < 3; b = b + 1) below[b] <= below[b] - {1'b0, c_ah[b]};
        if (ds == D_REST2)  for (int b = 0; b < 3; b = b + 1) below[b] <= {1'b0, c_ah[b]};

        if (rd_x) begin
            {mv, ml, mt, pm_v, pa_m0, pa_m1, pm_t, pa_t0, pa_t1, due, ld_v, ld_n, ld_t, dq_v, dq_n, dq_t, dq_y, dq_1st,
             lr_v, lr_more, lr_div, lr_t, lr_oh, lr_d1,
             st, ah, vh, vp, f0p, f1p, ap, f0v, f0n, f1v, f1n, below, depth, xn} <= snap3;
            {lr_dv, lr_bg} <= 2'b11;                 // may be: a clock later they are right
            for (int i = 0; i < 16; i = i + 1) ma[i] <= 2'd0;    // by the time D runs again
            age1 <= 0; age2 <= 0;
            skips <= 0;
        end
    end
    function [5:0] nargs(input integer b);
        nargs = ds == D_BOOT || b == 2 ? 6'd0 : b == 1 ? {5'd0, ir_u1} : {4'd0, ir_u0b, ir_u0 && !ir_u0b};
    endfunction
    function [1:0] nres(input integer b);
        nres = b == 2 ? 2'd0 : b == 1 ? {1'b0, ir_u1} : {ir_u0b, ir_u0 && !ir_u0b};
    endfunction

    // ==== the sequences of steps ================================================
    wire        pipe_empty = !r_v && !x_v && !y_v && !z_v;
    reg  [65:0] sop0, sop1, sop2;                    // F's operands (sys, a slow return)
    reg  [65:0] sres;                                // the value to drop
    reg  [1:0]  rk;                                  // which result
    reg  [63:0] sptr;                                // memory address
    reg  [63:0] scnt;                                // bytes left
    reg  [63:0] wbuf, wnxt;                          // bytes on their way out
    reg  [3:0]  wn, wnn;                             // how many
    reg         wfly;                                // more are being read
    reg  [31:0] wk;                                  // names still to spill or restore
    reg  [BK_AW-1:0] bp;
    reg  [BK_AW-1:0] bspm [0:(1<<DEPTH_AW)-1];       // where a frame's values are
    reg         stopped;                             // a program the monitor ran has stopped since reset
    wire [7:0]  scode = wf[23:16];
    wire        sp0 = sop0[65:64] != T_VAL, sp1 = sop1[65:64] != T_VAL, sp2 = sop2[65:64] != T_VAL;
    wire        s_dr  = sptr[63:28] == DRAM;
    wire        s_ram = DRAM != 0 && sptr[63:MEM_AW] == 0;
    wire        s_in  = s_ram || s_dr;
    wire        s_bak = s_ram && pages[sptr[MEM_AW-1:12]] || s_dr && dr_bak;   // dr_bak: in D_PAGE only
    reg  [64:0] s_end;                               // where the bytes end, from the start of the page; a clock later
    wire        s_last = s_end <= 65'd4096;          // in this page
    reg         s_bak_q, scnt_0;
    reg         s_gap;                               // ... which is not known yet in this clock of D_READ
    always @(posedge clk) begin
        s_gap   <= s_accept || ds != D_READ;
        s_bak_q <= s_bak;
        s_end   <= {1'b0, scnt} + {53'd0, sptr[11:0]};
        scnt_0  <= scnt == 0;
    end

    // names of a frame's values, in the order they are spilled
    wire [31:0] wk_all = {c_dq_v, c_pa_m1, c_pa_m0, c_pm_v, c_ld_v, c_mv};
    reg  [7:0]  wt;
    reg  [31:0] w1h;                                 // the first of them
    always @* begin
        w1h = 0;
        for (int i = 31; i >= 0; i = i - 1) if (wk[i]) w1h = 32'd1 << i;
    end
    reg  [31:0] wsel;                                // a clock later
    reg         wsel_v;
    reg  [BK_AW-1:0] wsel_a;
    always @(posedge clk) begin
        wsel   <= w1h;
        wsel_v <= (ds == D_SPILL2 || ds == D_REST2) && wk != 0;
        wsel_a <= bp;
    end
    always @* begin
        wt = 0;
        for (int i = 0; i < 16; i = i + 1) if (wsel[i])      wt = wt | c_mt[i];
        for (int i = 1; i <= 8; i = i + 1) if (wsel[15 + i]) wt = wt | {2'd2, c_ld_t[i]};
        for (int i = 1; i <= 2; i = i + 1) if (wsel[23 + i]) wt = wt | {2'd2, c_pm_t[i]};
        for (int i = 1; i <= 2; i = i + 1) if (wsel[25 + i]) wt = wt | {2'd0, c_pa_t0[i]};
        for (int i = 1; i <= 2; i = i + 1) if (wsel[27 + i]) wt = wt | {2'd1, c_pa_t1[i]};
        for (int i = 0; i < 2; i = i + 1)  if (wsel[30 + i]) wt = wt | {2'(i), c_dq_t[i]};
    end
    reg  [65:0] bk_mem [0:(1<<BK_AW)-1];
    reg  [65:0] bk_q;
    reg         bk_we, bk_rv;
    reg  [BK_AW-1:0] bk_wa;
    reg  [7:0]  bk_t;
    always @(posedge clk) begin
        if (bk_we) bk_mem[bk_wa] <= o0x;             // the name went to A0's first read port
        bk_q  <= bk_mem[wsel_a];
        bk_we <= ds == D_SPILL2 && wsel_v;
        bk_wa <= wsel_a;
        bk_rv <= ds == D_REST2 && wsel_v;
        bk_t  <= wt;
    end

    assign drop1 = ds == D_LRX && !lr_wait || ds == D_RTP && rt_left != 0 || ds == D_RES && f0v[0];
    assign step_done = ds == D_END;
    wire   s_more   = ds == D_READ && !s_gap && !scnt_0 && in_valid;
    wire   s_accept = s_more && s_in;
    assign in_ready = s_accept || ds == D_GETC;
    assign out_valid = wn != 0;
    assign out_byte  = wbuf[7:0];
    wire   wfetch = ds == D_WRITE && !wfly && wnn == 0 && !scnt_0;
    // no byte past the last: it may be in a page that is not there
    wire [1:0] wfw = scnt[63:3] != 0 ? 2'd3 : scnt[2] ? 2'd2 : {1'b0, scnt[1]};

    reg       halt_req;                              // stop now, from a step
    reg [1:0] halt_why;
    reg [7:0] halt_code;
    task s_stop(input [1:0] how, input [7:0] num);
        begin
            halt_req <= 1'b1; halt_why <= how; halt_code <= num;
            ds <= D_HALT;
        end
    endtask

    always @(posedge clk) begin
        halt_req <= 1'b0;
        if (y_ok && y_rd) begin sop0 <= y_f; sop1 <= y_mx; sop2 <= y_my; end
        // bytes out
        if (wn != 0 && out_ready) begin wbuf <= wbuf >> 8; wn <= wn - 1'b1; end
        if (wn == 0 && wnn != 0) begin wbuf <= wnxt; wn <= wnn; wnn <= 0; end
        if (z_v && z_seq) begin wnxt <= z_raw; wfly <= 1'b0; end

        case (ds)
            D_RUN: if (d_dead) ds <= D_HALT;
                else if (d_held) ds <= ir_rt ? D_RTC : D_LRX;
                else if (d_rd) ds <= D_CALLI;
                else if (fin) ds <= last ? D_HALT : fin_seq ? D_LAST : D_RUN;
                // `tight` is a clock late. After a return it may still count what that frame had, so if no older
                // frame has anything left to spill, wait: there is room.
                else if (ir_ok && (starved || fk_call && tight && lo != depth)) ds <= D_SPILL;
            // a retire: count what is missing, and drop Nones for it
            D_RTC: ds <= D_RTP;
            D_RTP: if (rt_left <= 4'd1) ds <= lr_more ? D_LRX : D_RUN;
            // several old results land in this bundle: its ops are on their
            // way already, so drop all but the last here
            D_LRX: if (drop1) ds <= D_LRN;
            D_LRN: ds <= ln_more ? D_LRX : D_RUN;
            D_CALLI: if (z_v && z_rd) ds <= D_RUN;

            // sys, or a return that has to wait. The rest of the bundle is
            // done: read F's operands.
            D_LAST: ds <= fk_sys ? D_SYS : D_RETW;
            // let everything complete, then bring the caller back
            D_RETW: if (pipe_empty && !div_mine && !bg_mine) begin
                rk <= 2'd0;
                if (resident) ds <= D_POP;
                else if (!div_act && !bg_act) begin
                    wk <= wk_all;
                    bp <= bspm[ra];
                    bsp <= bspm[ra];
                    ds <= D_REST2;
                end
            end
            D_REST2: if (wk != 0) begin wk <= wk & ~w1h; bp <= bp + 1'b1; end
                else if (!wsel_v && !bk_rv) begin lo <= depth - 1'b1; ds <= D_POP; end
            D_POP: begin sres <= sop0; ds <= ir_n == 0 ? D_END : D_RES; end
            D_RES: if (f0v[0]) begin
                rk <= rk + 1'b1;
                sres <= rk == 2'd0 ? sop1 : sop2;
                if (fk_sys || rk + 2'd1 == ir_n) ds <= D_END;
            end
            D_END: ds <= D_RUN;

            // the oldest frame's values go to block RAM
            D_SPILL: if (pipe_empty && !div_act && !bg_act) ds <= D_SPILL1;
            D_SPILL1: begin
                wk <= wk_all;
                bp <= bsp;
                if (bsp > (1<<BK_AW) - 33) s_stop(2'd2, F_DEPTH);
                else ds <= D_SPILL2;
            end
            D_SPILL2: if (wk != 0) begin wk <= wk & ~w1h; bp <= bp + 1'b1; end
                else if (!wsel_v) begin
                    bspm[lo] <= bsp;
                    bsp <= bp;
                    ds <= D_SPILL3;
                end
            D_SPILL3: begin lo <= lo + 1'b1; ds <= D_ROOM; end
            D_ROOM: ds <= D_RUN;                     // `tight` and what is known of the caller catch up

            D_SYS: if (pipe_empty) begin
                sptr <= sop1[63:0];
                scnt <= sop2[63:0];
                sres <= {T_VAL, 64'd0};
                out_err <= sop0[1];
                rk <= 2'd0;
                case (scode)
                    8'd0: if (sp0) s_stop(2'd2, F_POISON); else ds <= D_END;
                    8'd1: if (sp0 || sp1 || sp2) s_stop(2'd2, F_POISON);
                          else ds <= D_PAGE;
                    8'd2: if (sp0 || sp1 || sp2) s_stop(2'd2, F_POISON);
                          else if (sop0[63:0] != 0) s_stop(2'd2, F_SYS);
                          else ds <= D_READ;
                    8'd3: ds <= D_GETC;
                    8'd4: if (sp0) s_stop(2'd2, F_POISON);
                          else begin
                              wbuf <= sop0[63:0]; wn <= 4'd1; out_err <= 1'b0;
                              ds <= D_PUTC;
                          end
                    8'd5: begin
                        if (stopped) sres <= {T_VAL, 38'd0, why + 2'd1, code, stop_pc};
                        ds <= D_RES;
                    end
                    8'd6: if (!mon) s_stop(2'd2, F_SYS);
                          else begin mon <= 1'b0; ds <= D_BOOT; end
                    default: s_stop(2'd2, F_SYS);
                endcase
            end
            // every byte must be backed before the first one goes out
            D_PAGE: ds <= D_PAGE2;
            D_PAGE2: if (scnt_0 || s_bak_q && s_last) begin
                    sptr <= sop1[63:0];
                    scnt <= sop2[63:0];
                    if (sop0[63:0] != 1 && sop0[63:0] != 2) s_stop(2'd2, F_SYS);
                    else ds <= D_WRITE;
                end else if (!s_bak_q) s_stop(2'd2, F_UNBACK);
                else begin
                    sptr <= {sptr[63:12] + 1'b1, 12'd0};
                    scnt <= {s_end[63:12] - 1'b1, s_end[11:0]};
                    ds <= D_PAGE;
                end
            D_WRITE: begin
                if (wfetch) begin                    // eight bytes, then four, two and one of what is left
                    wfly <= 1'b1;
                    wnn  <= 0;
                    sptr <= sptr + (64'd1 << wfw);
                    scnt <= scnt - (64'd1 << wfw);
                    wtake <= 4'd1 << wfw;
                end
                if (z_v && z_seq) wnn <= wtake;
                if (scnt_0 && !wfly && wnn == 0 && wn == 0) begin
                    sres <= {T_VAL, sop2[63:0]};
                    ds <= D_RES;
                end
            end
            // take what is there, waiting only for the first byte
            D_READ: if (s_more) begin
                    if (!s_in) s_stop(2'd2, F_MEM);
                    else begin
                        sptr <= sptr + 1'b1;
                        scnt <= scnt - 1'b1;
                        rk   <= 2'd1;                // there was one
                    end
                end else if (!s_gap && (scnt_0 || in_eof || rk != 0)) begin
                    sres <= {T_VAL, sop2[63:0] - scnt};
                    if (pipe_empty) ds <= D_RES;
                end
            D_GETC: if (in_valid || in_eof) begin
                sres <= {T_VAL, in_valid ? {56'd0, in_byte} : {64{1'b1}}};
                ds <= D_RES;
            end
            D_PUTC: if (wn == 0) ds <= D_END;

            D_BOOT: if (!zeroing && !bg_act) begin   // no result of the program before may come any more
                lo <= 0; bsp <= 0;
                ds <= D_RUN;
            end
            D_HALT: ;                                // until a redirect or the stop itself
            D_DONE: ;
            default: ds <= D_HALT;
        endcase

        if (rd_x) ds <= D_RUN;
        if (stop_q) begin
            wn <= 0; wnn <= 0; wfly <= 0;
            if (mon || HAS_MON == 0) ds <= D_DONE;
            else begin
                stopped <= 1'b1;
                mon <= 1'b1;
                ds <= D_BOOT;
            end
        end
        if (rst) begin
            ds <= D_BOOT;
            mon <= HAS_MON != 0;
            stopped <= 1'b0;
            wn <= 0; wnn <= 0; wfly <= 0;
        end
    end
    reg [3:0] wtake;

    // ==== D to R ================================================================
    wire i_seq   = wfetch || s_accept;               // a load or store of a step's own
    wire i_any   = d_dead || d_step || ds == D_LAST || i_seq || step_done;
    wire i_mv0   = d_pre || fin && mv0;
    wire i_mv1   = d_pre || fin && mv1;
    wire i_a0    = snd && a0r;
    wire i_a1    = snd && a1r;

    reg              r_v;
    reg [PCW-1:0]    r_pc;
    reg [DEPTH_AW-1:0] r_dep;
    reg [7:0]        r_op0, r_op1;
    reg              r_we0, r_we1, r_wem;
    reg [5:0]        r_t0, r_t1, r_tm;
    reg [23:0]       r_im0, r_im1;
    reg              r_ld, r_st, r_sp, r_fi, r_seq, r_ext, r_fuse;
    reg [1:0]        r_w;
    reg [12:0]       r_off;
    reg              r_bg;
    reg [5:0]        r_slot;
    reg [63:0]       r_sptr;
    reg [7:0]        r_sbyte;
    reg              r_rd, r_cond, r_brf, r_pred, r_tbad, r_bri, r_call, r_ret;
    reg [1:0]        r_ctr;
    reg [PCW-1:0]    r_bi;
    reg [HIST-1:0]   r_hist;
    reg [PCW-1:0]    r_alt;
    reg              r_ev, r_eva;                    // it stops the program; after it has finished
    reg [1:0]        r_evw;
    reg [7:0]        r_evc;
    // Names of the operands: the ALUs', a memory address, what a store or a
    // spill writes, slot F's. The last two are read in X: so they can be what
    // an op beside them has just computed there.
    reg [8:0][EW-1:0] r_n;
    localparam O0X = 0, O0Y = 1, O0Z = 2, O1X = 3, O1Y = 4, O1Z = 5, OMX = 6, OMY = 7, OF = 8;

    // Bank 3 is the constant of the other A slot, or for the address of the
    // slot in the last bit.
    function [EW-1:0] kon(input v, input slot);
        kon = {2'd0, v, 2'd3, 5'd0, slot};
    endfunction
    function [EW-1:0] name(input [3:0] p);           // the belt before the bundle
        name = {ma[p], ev[p], mt[p]};
    endfunction
    function [EW-1:0] soon(input [3:0] p);           // after it, but read in R
        soon = {post[p][EW] ? 2'd3 : post[p][EW-1] ? {1'b0, post[p][EW-2]} + 2'd1 : 2'd0, post[p][EW-3:0]};
    endfunction
    function [EW-1:0] last_n(input [3:0] p);         // the belt before, but read in X
        last_n = {older(ma[p]), mv[p], mt[p]};
    endfunction

    always @(posedge clk) begin
        r_v    <= i_any && !rst && !flush;
        r_pc   <= ir_pc;
        r_dep  <= depth;
        r_op0  <= i_a0 ? w0[31:24] : i_mv0 ? OP_MOV : 8'd0;
        r_op1  <= i_a1 ? w1[31:24] : i_mv1 ? OP_MOV : 8'd0;
        // a returning bundle's quotient would come when its register may be
        // the caller's already
        r_we0  <= i_a0 && !(fk_ret && a0md) || i_mv0;
        r_we1  <= i_a1 && !(fk_ret && a1md) || i_mv1;
        r_wem  <= snd && mres;
        r_t0   <= i_a0 ? f0p[0] : dst0;
        r_t1   <= i_a1 ? f0p[1] : dst1;
        r_tm   <= f0p[2];
        r_im0  <= w0[23:0];
        r_im1  <= w1[23:0];
        r_fuse <= dfuse;
        r_ld   <= snd && mld || wfetch;
        r_st   <= fin && mst || s_accept;
        r_sp   <= fin && msp;
        r_fi   <= snd && mfi;
        r_seq  <= i_seq;
        r_bg   <= snd_bg;
        r_w    <= i_seq ? (wfetch ? wfw : 2'd0) : mst ? wm[15:14] : wm[13:12];
        r_ext  <= wm[11];
        r_off  <= i_seq ? 13'd0 : mst ? wm[13:1] : {{2{wm[10]}}, wm[10:0]};
        r_slot <= wm[23:18];
        r_sptr <= sptr;
        r_sbyte <= in_byte;
        r_rd   <= d_rd || ds == D_LAST;
        r_cond <= fin && fk_cond;
        r_brf  <= fk_brf;
        r_pred <= ir_ctr[1];
        r_ctr  <= ir_ctr;
        r_bi   <= ir_bi;
        r_hist <= ir_hist;
        r_tbad <= ir_tst != 0;
        r_alt  <= ir_ctr[1] ? ir_pc + 1'b1 : ir_tpc;
        r_bri  <= fin && fk_bri;
        r_call <= fin_call;
        r_ret  <= fin && fk_ret;
        // what stops the program, unless something earlier does
        r_ev   <= d_dead || fin && last || step_done && fk_sys && scode == 8'd0;
        r_eva  <= !d_dead && !(fin && (call_bad || fk_halt));
        r_evw  <= d_dead || fin && (call_bad || ret_bad || fk_br) ? 2'd2 : fin && fk_halt ? 2'd1 : 2'd0;
        r_evc  <= d_dead ? (ir_run ? F_RUNOFF : F_ILL) : step_done ? sop0[7:0]
                : fk_halt || ret0 ? 8'd0 : ret_bad ? F_NRES : fk_br ? F_BRANGE : call_f != 0 ? call_f : F_DEPTH;
        r_n[O0X] <= wsel_v ? {2'd0, 1'b1, wt} : a0r && !sent ? (k0[0] ? kon(kk1, 1'b1) : name(w0[23:20]))
                  : kg ? kon(kk1, 1'b1) : soon(ir_3rd ? arg[2] : arg[0]);
        r_n[O0Y] <= k0[1] ? kon(kk1, 1'b1) : name(w0[19:16]);
        r_n[O0Z] <= k0[2] ? kon(kk1, 1'b1) : name(w0[15:12]);
        r_n[O1X] <= a1r && !sent ? (k1[0] ? kon(kk0, 1'b0) : name(w1[23:20]))
                  : kg ? kon(kk0, 1'b0) : soon(ir_alt ? arg[0] : arg[1]);
        r_n[O1Y] <= k1[1] ? kon(kk0, 1'b0) : name(w1[19:16]);
        r_n[O1Z] <= k1[2] ? kon(kk0, 1'b0) : name(w1[15:12]);
        r_n[OMX] <= km ? kon(kms ? kk1 : kk0, kms) : mst && ds != D_LAST ? soon(pmx) : name(pmx);
        r_n[OMY] <= ds == D_LAST ? last_n(pmy) : post[pmy][EW-1:0];
        r_n[OF]  <= ds == D_LAST ? last_n(pfx) : post[pfx][EW-1:0];
    end

    // ==== R: read ===============================================================
    (* ram_style = "distributed" *) reg [65:0] rf0 [0:63];
    (* ram_style = "distributed" *) reg [65:0] rf1 [0:63];
    (* ram_style = "distributed" *) reg [65:0] rf2 [0:63];
    wire [65:0] xr0, xr1;                            // leaving X
    reg  [65:0] y_r0, y_r1;
    wire [65:0] zr0, zr1, zrm;                       // leaving Z

    // The first steps of the choice are early, the results leaving X come last.
    function [65:0] far(input [EW-1:0] e, input [65:0] a, input [65:0] b, input [65:0] c);
        case ({e[7:6], e[10:9]})                     // {bank, age}
            4'b0010: far = y_r0;
            4'b0011: far = zr0;
            4'b0000: far = a;
            4'b0110: far = y_r1;
            4'b0111: far = zr1;
            4'b0100: far = b;
            4'b1011: far = zrm;
            default: far = c;
        endcase
    endfunction
    function [65:0] near(input [EW-1:0] e, input [65:0] other, input [65:0] sp, input use_sp);
        near = use_sp ? sp
             : !e[8] ? NONEV
             : e[10:9] == 2'd1 ? (e[6] ? xr1 : xr0) : other;
    endfunction
    wire [65:0] im0 = {T_VAL, {40{r_im0[23]}}, r_im0}, im1 = {T_VAL, {40{r_im1[23]}}, r_im1};
    reg  [8:7][EW-1:0] x_n;                          // the names of the two that are read in X
    wire [8:0][65:0] far_v;
    genvar g;
    generate for (g = 0; g < 9; g = g + 1) begin : port
        wire [EW-1:0] e = g < OMY ? r_n[g] : x_n[g < OMY ? OMY : g];
        wire [65:0]   k = g < O1X || g == OMX && e[0] ? im1 : im0;
        assign far_v[g] = far(e, rf0[e[5:0]], rf1[e[5:0]], g < OMY && e[7:6] == 2'd3 ? k : rf2[e[5:0]]);
    end endgenerate
    wire [65:0] o0x = near(r_n[O0X], far_v[O0X], 66'd0, 1'b0);
    wire [65:0] o0y = near(r_n[O0Y], far_v[O0Y], im0, r_op0 == OP_CON);
    wire [65:0] o0z = near(r_n[O0Z], far_v[O0Z], 66'd0, 1'b0);
    wire [65:0] o1x = near(r_n[O1X], far_v[O1X], 66'd0, 1'b0);
    wire [65:0] o1y = near(r_n[O1Y], far_v[O1Y], im1, r_op1 == OP_CON);
    wire [65:0] o1z = near(r_n[O1Z], far_v[O1Z], 66'd0, 1'b0);
    wire [65:0] omx = near(r_n[OMX], far_v[OMX], {T_VAL, r_sptr}, r_seq);

    // ==== X: execute ============================================================
    reg              x_v;
    reg [PCW-1:0]    x_pc, x_alt, x_bi;
    reg [7:0]        x_sbyte;
    reg [HIST-1:0]   x_hist;
    reg [DEPTH_AW-1:0] x_dep;
    reg [65:0]       x_0x, x_0y, x_0z, x_1x, x_1y, x_1z, x_mx;
    reg              x_we0, x_we1, x_wem, x_ld, x_st, x_sp, x_fi, x_seq, x_ext, x_fuse;
    reg [5:0]        x_t0, x_t1, x_tm, x_slot;
    reg [1:0]        x_w, x_ctr;
    reg [12:0]       x_off;
    reg              x_bg;
    reg              x_rd, x_cond, x_brf, x_pred, x_tbad, x_bri, x_call, x_ret, x_ev, x_eva;
    reg [1:0]        x_evw;
    reg [7:0]        x_evc;
    always @(posedge clk) begin
        x_v <= r_v && !flush && !rst;
        {x_0x, x_0y, x_0z, x_1x, x_1y, x_1z, x_mx} <= {o0x, o0y, o0z, o1x, o1y, o1z, omx};
        x_n <= r_n[8:7];
        x_sbyte <= r_sbyte;
        {x_bi, x_hist} <= {r_bi, r_hist};
        {x_pc, x_alt, x_dep, x_t0, x_t1, x_tm, x_slot, x_w, x_ctr, x_off, x_ext, x_fuse} <=
            {r_pc, r_alt, r_dep, r_t0, r_t1, r_tm, r_slot, r_w, r_ctr, r_off, r_ext, r_fuse};
        {x_we0, x_we1, x_wem, x_ld, x_st, x_sp, x_fi, x_seq} <= {r_we0, r_we1, r_wem, r_ld, r_st, r_sp, r_fi, r_seq};
        {x_rd, x_brf, x_pred, x_tbad, x_bri, x_call, x_ret} <= {r_rd, r_brf, r_pred, r_tbad, r_bri, r_call, r_ret};
        {x_ev, x_eva, x_evw, x_evc} <= {r_ev, r_eva, r_evw, r_evc};
        x_cond <= r_cond && r_v && !flush && !rst;
        x_bg <= r_bg;
    end

    wire        mul0, mul1;
    wire        y_dg0, y_dg1, y_nar0, y_nar1;         // the divider answers; a NaR is the answer
    wire [1:0]  y_nc0, y_nc1;
    wire [63:0] mr0, mr1;
    alu alu0 (.clk(clk), .op_d(r_op0), .x(x_0x), .y(x_0y), .z(x_0z), .r(xr0), .is_mul(mul0),
              .y_div(y_dg0), .y_nar(y_nar0), .y_code(y_nc0), .mul(mr0));
    alu alu1 (.clk(clk), .op_d(r_op1), .x(x_1x), .y(x_1y), .z(x_1z), .r(xr1), .is_mul(mul1),
              .y_div(y_dg1), .y_nar(y_nar1), .y_code(y_nc1), .mul(mr1));

    // the operands that are read here
    wire x_ok = x_v && !flush;
    wire [65:0] omy = near(x_n[OMY], far_v[OMY], {T_VAL, 56'd0, x_sbyte}, x_seq);
    wire [65:0] ofx = near(x_n[OF], far_v[OF], 66'd0, 1'b0);

    // ---- branches, in Y ----
    reg  [65:0]      y_my, y_f;
    reg              y_cond, y_brf, y_pred, y_tbad;
    reg  [1:0]       y_ctr;
    reg  [PCW-1:0]   y_alt, y_bi;
    reg  [HIST-1:0]  y_hist;
    always @(posedge clk) begin
        {y_my, y_f} <= {omy, ofx};
        y_cond <= x_cond && !flush && !rst;
        {y_brf, y_pred, y_tbad, y_ctr, y_alt, y_bi, y_hist} <= {x_brf, x_pred, x_tbad, x_ctr, x_alt, x_bi, x_hist};
    end
    wire y_fp    = y_f[65:64] != T_VAL;
    wire y_taken = (y_f[63:0] != 0) != y_brf;
    wire y_mis   = y_cond && !flush && y_taken != y_pred;
    reg  z_taken;
    always @(posedge clk) z_taken <= y_taken;
    always @(posedge clk) if (y_cond && !flush)
        bht[y_bi] <= y_taken ? (&y_ctr ? 2'd3 : y_ctr + 2'd1) : (y_ctr == 0 ? 2'd0 : y_ctr - 2'd1);
    always @(posedge clk) begin
        rd_v <= 1'b0; rd_x <= 1'b0; rd_dep <= 1'b0;
        if (!flush && (ret_mis || step_done && fk_ret)) begin
            rd_v <= 1'b1; rd_dep <= 1'b1; rd_pc <= ret_mis ? c_rpc : rpc_q;
        end
        if (ds == D_CALLI && z_v && z_rd) begin rd_v <= 1'b1; rd_pc <= func_q[0 +: PCW]; end
        if (z_v && z_bri) begin rd_v <= 1'b1; rd_pc <= ebb_q[0 +: PCW]; end
        if (ds == D_BOOT) begin rd_v <= !zeroing && !bg_act; rd_dep <= 1'b1; rd_pc <= entry_pc[0 +: PCW]; end
        if (y_mis) begin rd_v <= 1'b1; rd_x <= 1'b1; rd_dep <= 1'b0; rd_pc <= y_alt; end
        if (rst || stop_q) begin rd_v <= 1'b0; rd_x <= 1'b0; end
    end
    reg [PCW-1:0] rpc_q;
    always @(posedge clk) if (ds == D_POP) rpc_q <= c_rpc;

    // the tables behind indirect targets
    reg [31:0] ebb_q, func_q;
    always @(posedge clk) begin
        ebb_q  <= ebb_mem[{usr, y_f[EBB_AW-1:0]}];
        func_q <= func_mem[{usr, y_f[FUNC_AW-1:0]}];
    end

    // ---- scratchpad: which slots this frame has written ----
    // Written at the end of Y and read at the end of X, so a fill right behind
    // a spill takes the value from it.
    reg              y_sp, y_call, y_ret;
    reg  [5:0]       y_slot;
    always @(posedge clk) {y_sp, y_call, y_ret, y_slot} <= {x_sp, x_call, x_ret, x_slot};
    reg  [63:0] smask;
    reg  [63:0] smask_st [0:(1<<DEPTH_AW)-1];
    wire [63:0] smask_n = smask | (y_sp ? 64'd1 << y_slot : 64'd0);
    wire [DEPTH_AW-1:0] y_dep1 = y_dep - 1'b1;
    wire [63:0] smask_c = smask_st[y_dep1];
    always @(posedge clk) begin
        if (y_ok && y_call) smask_st[y_dep] <= smask_n;
        if (ds == D_BOOT) smask <= 0;
        else if (y_ok) smask <= y_call ? 64'd0 : y_ret ? smask_c : smask_n;
    end
    reg [65:0] scr [0:(1<<(DEPTH_AW+6))-1];
    reg [65:0] scr_q, z_my;
    reg        scr_h;
    always @(posedge clk) begin
        if (y_ok && y_sp) scr[{y_dep, y_slot}] <= y_my;
        scr_q <= scr[{x_dep, x_slot}];
        scr_h <= y_sp && y_dep == x_dep && y_slot == x_slot;
        z_my  <= y_my;
    end

    // ---- memory address ----
    wire [63:0] ea  = x_mx[63:0] + {{51{x_off[12]}}, x_off};
    wire [12:0] xw0 = {1'b0, ea[MEM_AW-1:3]};
    wire [12:0] xw1 = xw0 + 13'd1;
    wire [2:0]  xo  = ea[2:0];
    wire [3:0]  xnb = 4'd1 << x_w;

    // ==== Y: memory =============================================================
    reg              y_v;
    reg [PCW-1:0]    y_pc;
    reg [DEPTH_AW-1:0] y_dep;
    reg              y_we0, y_we1, y_wem, y_mul0, y_mul1;
    reg [5:0]        y_t0, y_t1, y_tm;
    reg              y_ld, y_str, y_fi, y_seq, y_ext, y_bg;
    reg [1:0]        y_w;
    reg [63:0]       y_ea, y_sd;                      // y_sd: the value stored, by byte lane
    reg [7:0]        y_swe;
    reg [12:0]       y_w0, y_w1;
    reg [2:0]        y_o;
    reg              y_cross;
    reg [65:0]       y_mx;
    reg              y_rd, y_bri, y_ev, y_eva;
    reg [1:0]        y_evw;
    reg [7:0]        y_evc;
    always @(posedge clk) begin
        y_v <= x_ok && !rst;
        {y_pc, y_dep, y_t0, y_t1, y_tm, y_w, y_ext} <= {x_pc, x_dep, x_t0, x_t1, x_tm, x_w, x_ext};
        {y_r0, y_r1} <= {xr0, xr1};
        {y_we0, y_we1, y_wem} <= {x_we0, x_we1, x_wem};
        {y_mul0, y_mul1} <= {mul0, mul1};
        {y_seq, y_fi, y_rd, y_bri} <= {x_seq, x_fi, x_rd, x_bri};
        y_ld <= x_ld;
        y_bg <= x_bg;
        y_str <= x_st;
        y_mx <= x_mx;
        y_ea <= ea;
        y_w0 <= xw0; y_w1 <= xw1; y_o <= xo;
        y_cross <= {1'b0, xo} + xnb > 4'd8;
        for (int i = 0; i < 8; i = i + 1) y_swe[i] <= ((i - xo) & 7) < xnb;   // byte lane i
        {y_ev, y_eva, y_evw, y_evc} <= {x_ev, x_eva, x_evw, x_evc};
    end
    always @* for (int i = 0; i < 8; i = i + 1) y_sd[8*i +: 8] = y_my[8*((i - y_o) & 7) +: 8];
    wire        y_ok = y_v && !flush;
    wire        y_mp = y_mx[65:64] != T_VAL, y_vp = y_my[65:64] != T_VAL;    // the address, the value is poison
    wire        y_st = y_str && !y_mp && !y_vp;
    wire        y_mf = y_str && (y_mp || y_vp) && y_mx[65:64] != T_NONE && y_my[65:64] != T_NONE;   // it realizes a NaR
    wire        y_frng = y_f[63:0] >= {48'd0, y_rd ? n_funcs : n_ebbs};

    // Data memory: eight byte lanes, so that any address works in one access.
    // Loads read at the end of X, stores write at the end of Y; a load right
    // behind a store takes the bytes from it.
    wire        y_in   = DRAM != 0 && y_ea[63:MEM_AW] == 0 && !(y_cross && y_w1[12]);
    wire        y_dr   = y_ea[63:28] == DRAM && !(y_cross && &y_ea[27:3]);
    wire        y_sel  = DRAM == 0 || y_ea[28];     // which of the two, if it is one of them
    assign dr_ask   = ds == D_PAGE && s_dr;
    assign dr_req   = y_ok && y_dr && (y_st || y_ld && !y_mp) || dr_ask;
    assign dr_st    = y_st && !dr_ask;
    assign dr_bg    = (y_st || y_bg) && !dr_ask;
    assign dr_dst   = {y_ext, y_w, y_tm};
    assign dr_ea    = dr_ask ? sptr[27:0] : y_ea[27:0];
    assign dr_cross = y_cross && !dr_ask;
    assign dr_w1    = y_ea[27:3] + 25'd1;
    assign {dr_sd, dr_swe} = {y_sd, y_swe};
    assign {dr_xw0, dr_xw1, dr_xo} = {xw0[MEM_AW-4:0], xw1[MEM_AW-4:0], xo};
    wire        y_bak  = y_in && pages[y_w0[11:9]] && (!y_cross || pages[y_w1[11:9]]);
    // The monitor writes the loaded program's half, a byte per store, at
    //   0x10000 + 16*bundle   0x20000 + 4*bundle (its link word)
    //   0x30000 + 4*EBB       0x40000 + 4*function
    //   0x50000 n_bundles, n_ebbs, n_funcs, entry (u16 each); 0x50008 pages
    // 0x60000 + a is the monitor's own 256-byte packet buffer.
    wire [2:0]  region = y_ea[18:16];
    wire        pwin   = mon && y_ea[63:19] == 0 && region != 0 && region <= 3'd5;
    wire        bwin   = mon && y_ea[63:19] == 0 && region == 3'd6;
    wire        pw_we  = y_ok && y_st && pwin;
    wire [7:0]  pb     = y_my[7:0];
    wire        pg_we  = pw_we && region == 3'd5 && y_ea[15:0] == 16'h0008;
    assign dr_free = pg_we && pb == 0;
    wire [3:0]  lane   = region == 3'd1 ? y_ea[3:0] : {2'b0, y_ea[1:0]};
    always @(posedge clk) if (pw_we) begin
        for (int l = 0; l < 16; l = l + 1)
            if (region == 3'd1 && lane == l) code_mem[{1'b1, y_ea[CODE_AW+3:4]}][l*8 +: 8] <= pb;
        for (int l = 0; l < 4; l = l + 1) begin
            if (region == 3'd2 && lane == l) link_mem[{1'b1, y_ea[CODE_AW+1:2]}][l*8 +: 8] <= pb;
            if (region == 3'd3 && lane == l) ebb_mem[{1'b1, y_ea[EBB_AW+1:2]}][l*8 +: 8] <= pb;
            if (region == 3'd4 && lane == l) func_mem[{1'b1, y_ea[FUNC_AW+1:2]}][l*8 +: 8] <= pb;
        end
        if (region == 3'd5 && !y_ea[3]) begin
            if (y_ea[0]) ucfg[y_ea[2:1]][15:8] <= pb;
            else ucfg[y_ea[2:1]][7:0] <= pb;
        end
    end

    // Freeing all pages zeroes the memory, so that a page reads as zero when
    // the next program first stores to it. 4096 clocks; the monitor's next
    // packet takes far longer to arrive.
    reg  [11:0] zp;
    initial zeroing = 1'b0;
    always @(posedge clk) begin
        if (y_ok && y_st && y_in) begin
            pages[y_w0[11:9]] <= 1'b1;
            if (y_cross) pages[y_w1[11:9]] <= 1'b1;
        end
        zp <= zp + 1'b1;
        if (&zp) zeroing <= 1'b0;
        if (pg_we) begin
            pages <= pb;
            zeroing <= pb == 0;
            zp <= 0;
        end
    end

    reg  [63:0] z_sd;                                // the store before, for a load right behind it
    reg  [7:0]  z_swe;
    reg  [11:0] z_w0, z_w1;                          // without the carry: DRAM goes on at the next 32 KB
    reg  [2:0]  z_o;
    reg         z_dr;
    wire [63:0] lanes;
    wire        same00 = y_w0[11:0] == z_w0, same01 = y_w0[11:0] == z_w1, same10 = y_w1[11:0] == z_w0;
    generate for (g = 0; g < 8; g = g + 1) begin : mem
        reg [7:0] m [0:(1<<(MEM_AW-3))-1];
        reg [7:0] q;
        wire [MEM_AW-4:0] ra = g < xo ? xw1[MEM_AW-4:0] : xw0[MEM_AW-4:0];
        wire [MEM_AW-4:0] wa = zeroing ? zp : g < y_o ? y_w1[MEM_AW-4:0] : y_w0[MEM_AW-4:0];
        wire        we = zeroing || y_ok && y_st && y_in && y_swe[g];
        wire [7:0]  wd = zeroing ? 8'd0 : y_sd[8*g +: 8];
        always @(posedge clk) begin
            q <= m[ra];
            if (we) m[wa] <= wd;
        end
        wire hit = z_swe[g] && z_dr == y_sel && !(y_sel && dr_slow) && ((g < y_o) == (g < z_o) ? same00 : g < y_o ? same10 : same01);
        assign lanes[8*g +: 8] = hit ? z_sd[8*g +: 8] : y_sel ? dr_q[8*g +: 8] : q;
`ifndef SYNTHESIS
        initial begin : preload
            string d;
            reg [7:0] all [0:(1<<MEM_AW)-1];
            for (int j = 0; j < (1<<(MEM_AW-3)); j = j + 1) m[j] = 0;
            if ($value$plusargs("prog=%s", d)) begin
                $readmemh({d, "/mem.hex"}, all);
                for (int j = 0; j < (1<<(MEM_AW-3)); j = j + 1) m[j] = all[8*j + g];
            end
        end
`endif
    end endgenerate
    (* ram_style = "block" *)
    reg [7:0] pbuf [0:255];
    reg [7:0] pbuf_q;
    always @(posedge clk) begin
        if (y_ok && y_st && bwin) pbuf[y_ea[7:0]] <= pb;
        pbuf_q <= pbuf[ea[7:0]];
    end

    // ---- what stops the program ----
    wire y_mem  = y_st && !y_in && !y_dr && !pwin && !bwin;   // a store to nowhere
    // a conditional branch: a poisoned condition, or taken to nowhere
    wire y_cbad = y_cond && (y_fp || y_taken && y_tbad);
    wire y_evs  = y_mf || y_mem || y_ev || y_cbad || y_bri && (y_fp || y_frng);
    wire y_after = !y_mf && !y_mem && (y_bri || y_cond ? !y_fp : y_eva);   // for sim/trace.sv: the bundle itself has finished
    // the tables' answer for bri and calli is there in Z
    reg  z_rd, z_bri, z_fp, z_frng;
    reg  [PCW-1:0] z_pc;
    reg  [DEPTH_AW-1:0] z_dep;
    always @(posedge clk) begin
        z_rd  <= y_ok && y_rd;
        z_bri <= y_ok && y_bri && !y_evs;
        {z_fp, z_frng, z_pc, z_dep} <= {y_fp, y_frng, y_pc, y_dep};
    end
    wire z_brib = z_bri && (ml & mask(ebb_q[20:16])) != mask(ebb_q[20:16]);
    always @(posedge clk) begin
        stop_q <= 1'b0;
        if (y_ok && y_evs || z_brib || halt_req) stop_q <= !rst;
        if (y_ok && y_evs) begin
            why     <= y_mf || y_mem || y_bri || y_cond ? 2'd2 : y_evw;
            code    <= y_mf ? F_POISON : y_mem ? F_MEM
                     : y_bri || y_cond ? (y_fp ? F_POISON : F_BRANGE) : y_evc;
            stop_pc <= {{(16-PCW){1'b0}}, y_pc};
        end else if (z_brib) begin
            why <= 2'd2; code <= F_BRI; stop_pc <= {{(16-PCW){1'b0}}, z_pc};
        end else if (halt_req) begin
            why <= halt_why; code <= halt_code; stop_pc <= {{(16-PCW){1'b0}}, ir_pc};
        end
        done <= !rst && (done || ds == D_DONE);
    end

    // ==== Z: write ==============================================================
    reg              z_v, z_seq, z_we0, z_we1, z_wem, z_mul0, z_mul1;
    reg              z_put;                          // a load that was put off
    reg [5:0]        z_t0, z_t1, z_tm;
    reg [65:0]       z_r0, z_r1, z_alt;
    reg [63:0]       z_raw;
    reg [1:0]        z_w;
    reg              z_s, z_mem;                     // the sign to extend with; memory answered
    reg [63:0]       y_raw;
    always @* for (int i = 0; i < 8; i = i + 1) y_raw[8*i +: 8] = lanes[8*((y_o + i) & 7) +: 8];
    always @(posedge clk) begin
        z_v   <= y_ok && !rst;
        z_seq <= y_seq && y_ld;
        z_we0 <= y_ok && y_we0 && !y_dg0;
        z_we1 <= y_ok && y_we1 && !y_dg1;
        z_wem <= y_ok && y_wem;
        z_put <= dr_req && !dr_st && dr_put;
        {z_mul0, z_mul1, z_t0, z_t1, z_tm} <= {y_mul0, y_mul1, y_t0, y_t1, y_tm};
        z_r0 <= y_nar0 ? nar(y_nc0, {{(16-PCW){1'b0}}, y_pc}) : y_r0;
        z_r1 <= y_nar1 ? nar(y_nc1, {{(16-PCW){1'b0}}, y_pc}) : y_r1;
        z_raw <= y_raw;
        if (bwin) z_raw[7:0] <= pbuf_q;
        z_w   <= y_w;
        z_s   <= y_ext && !bwin && (y_w == 2'd0 ? y_raw[7] : y_w == 2'd1 ? y_raw[15] : y_raw[31]);
        z_mem <= !y_fi && !y_mp && (y_bak || y_dr && dr_bak || bwin);
        z_alt <= y_fi ? (!smask[y_slot] ? NONEV : scr_h ? z_my : scr_q) : y_mp ? y_mx : nar(2'd1, {{(16-PCW){1'b0}}, y_pc});
        z_sd <= y_sd; z_w0 <= y_w0[11:0]; z_w1 <= y_w1[11:0]; z_o <= y_o;
        z_swe <= y_swe & {8{y_ok && y_st && (y_in || y_dr)}};
        z_dr <= y_sel;
    end
    assign zrm = !z_mem ? z_alt
               : {T_VAL, z_w == 2'd3 ? z_raw[63:32] : {32{z_s}},
                         z_w[1] ? z_raw[31:16] : {16{z_s}},
                         z_w != 2'd0 ? z_raw[15:8] : {8{z_s}}, z_raw[7:0]};
    assign zr0 = z_mul0 ? {T_VAL, mr0} : z_r0;
    assign zr1 = z_mul1 ? {T_VAL, mr1} : z_r1;

    // ---- division: one at a time, beside the pipeline ----
    // Its operands are taken from X in any clock in which nothing is being
    // divided; whether that was a division to do is known in Y.
    reg         dv_run, dv_v0, dv_v1, dv_r0, dv_r1;  // which banks wait for it, and for the remainder
    reg  [5:0]  dv_t0, dv_t1;
    reg         dv2_v, dv2_s, dv2_r;                 // A1's, when it is another division than A0's
    reg  [63:0] dv2_a, dv2_b;
    wire        dv_busy;
    wire [63:0] dv_q, dv_r;
    reg  [1:0]  x_r, x_s;                            // remainder wanted; signed
    reg         x_d0, y_d0, y_fuse;                  // A0's is a division; A1's is the same one
    always @(posedge clk) begin
        x_r <= {r_op1[2], r_op0[2]};                 // 0a div, 0b divu, 0c rem, 0d remu
        x_s <= {!r_op1[0], !r_op0[0]};
        x_d0 <= r_op0 >= 8'h0a && r_op0 <= 8'h0d;
        {y_d0, y_fuse} <= {x_d0, x_fuse};
    end
    reg         r_div, x_div, y_div;                 // there may be one in R, in X, in Y
    reg  [DEPTH_AW-1:0] div_dep;                     // the frame it belongs to
    wire        res_we = ds == D_RES && f0v[0];
    wire        go0  = y_ok && y_we0 && y_dg0, go1 = y_ok && y_we1 && y_dg1;
    wire        both = y_d0 && !y_fuse;              // A1's waits for A0's
    wire        dv_ready = dv_run && !dv_busy;
    wire        dw0  = dv_ready && dv_v0 && !z_we0 && !res_we, dw1 = dv_ready && dv_v1 && !z_we1;
    wire        dv_end = dv_ready && (!dv_v0 || dw0) && (!dv_v1 || dw1);
    wire        dv_kill = stop_q || rst || ds == D_RETW && pipe_empty && div_dep == depth;
    wire        dv_next = dv_end && dv2_v;
    wire        dv_load = !dv_run && !y_div;
    always @(posedge clk) begin
        if (snd_dv) div_dep <= depth;
        div_act  <= div_n;
        div_mine <= div_n && !fin_call && (fin_ret || ds == D_POP ? div_dep == ra : snd_dv || div_dep == depth);
    end
    wire        div_n = snd_dv || r_div || x_div || go0 || go1 || dv_run && (!dv_end || dv2_v);
    always @(posedge clk) begin
        // the bank has one write port: leave one clock free for the result
        jam <= !jam && !flush && r_v && (dv_ready && dv_v0 && r_we0 && x_we0 && y_we0 && z_we0
                                      || dv_ready && dv_v1 && r_we1 && x_we1 && y_we1 && z_we1
                                      || dr_rv && r_wem && x_wem && y_wem && z_wem);
        r_div <= snd_dv && !flush;
        x_div <= r_div && !flush;
        y_div <= x_div && !flush;
        if (dw0) dv_v0 <= 1'b0;
        if (dw1) dv_v1 <= 1'b0;
        if (dv_end) dv_run <= 1'b0;
        if (dv_next) begin
            dv_run <= 1'b1; dv_v1 <= 1'b1; dv_r1 <= dv2_r; dv2_v <= 1'b0;
        end
        if (dv_load) begin
            {dv2_a, dv2_b, dv2_s, dv2_r} <= {x_1x[63:0], x_1y[63:0], x_s[1], x_r[1]};
            {dv_r1, dv_r0, dv_t1, dv_t0} <= {x_r, x_t1, x_t0};
        end
        if (go0 || go1) begin
            dv_run <= 1'b1;
            dv_v0  <= go0;
            dv_v1  <= go1 && !both;
            dv2_v  <= go1 && both;
        end
        if (dv_kill) begin dv_run <= 1'b0; dv2_v <= 1'b0; end
    end
    divider div (
        .clk(clk), .kill(dv_kill), .load(dv_load || dv_next), .start(go0 || go1 && !both || dv_next),
        .sgn(!dv_load ? dv2_s : x_d0 ? x_s[0] : x_s[1]),
        .a(!dv_load ? dv2_a : x_d0 ? x_0x[63:0] : x_1x[63:0]),
        .b(!dv_load ? dv2_b : x_d0 ? x_0y[63:0] : x_1y[63:0]),
        .busy(dv_busy), .q(dv_q), .r(dv_r)
    );

    // ---- register write ports: the pipeline, or a division or a step ----
    always @(posedge clk) begin
        if (z_we0) rf0[z_t0] <= zr0;
        else if (dw0 || res_we || bk_rv && bk_t[7:6] == 2'd0)
            rf0[dw0 ? dv_t0 : res_we ? f0p[0] : bk_t[5:0]] <=
                dw0 ? {T_VAL, dv_r0 ? dv_r : dv_q} : res_we ? sres : bk_q;
        if (z_we1) rf1[z_t1] <= zr1;
        else if (dw1 || bk_rv && bk_t[7:6] == 2'd1)
            rf1[dw1 ? dv_t1 : bk_t[5:0]] <= dw1 ? {T_VAL, dv_r1 ? dv_r : dv_q} : bk_q;
    end

    // ---- loads that were put off ----
    // M's registers are written on aclk, so that a result can come in while clk
    // is stopped for a load behind it. What the pipeline writes has been
    // written at the first edge of aclk, if clk had none.
    // `pend`: this register's value is still to come. Zero in a register that
    // is free, or else no load is on its way (after a reset).
    (* ram_style = "distributed" *) reg pend [0:63];
    integer pi;
    initial for (pi = 0; pi < 64; pi = pi + 1) pend[pi] = 1'b0;
    wire        zm_we = z_wem && !held;
    wire        bk_we2 = bk_rv && bk_t[7:6] == 2'd2;
    wire [5:0]  rm_wa = zm_we ? z_tm : dr_rv ? dr_rt : bk_t[5:0];
    assign      dr_rack = !zm_we;
    always @(posedge aclk) begin
        if (zm_we || dr_rv && !dr_rnar || bk_we2) rf2[rm_wa] <= zm_we ? zrm : dr_rv ? {T_VAL, dr_rq} : bk_q;
        if (zm_we || dr_rv || bk_we2) pend[rm_wa] <= zm_we && z_put;
    end
    reg  [DEPTH_AW-1:0] bg_dep;                      // the frame the youngest belongs to
    always @(posedge clk) begin
        if (snd_bg) bg_dep <= depth;
        // they come in in order, so a frame that waits for its last one has all
        bg_act  <= bg_n;
        bg_mine <= bg_n && !fin_call && (fin_ret || ds == D_POP ? bg_dep >= ra : snd_bg || bg_dep >= depth);
    end
    wire        bg_n = snd_bg || r_v && r_bg || x_v && x_bg || y_v && y_bg || dr_busy;
endmodule
