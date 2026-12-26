// Watches the core inside tb_core from outside (simulation only).
//
// +trace=<file> gets one line per bundle, when the bundle can no longer be
// undone: its number, frame, address, the belt's live positions before and
// after, the positions that hold a NaR and a None, and b0..b15. trace2txt.py
// turns msim's trace into the same lines. A bundle with a call is written when
// the callee has returned.
//
// +stats prints where the clocks went: for every clock in which no bundle
// went from D to execution, why not.
`define C tb_core.dut
module trace(input logic clk, fclk, go);        // the core's clock; the one it is made from, and whether it runs
    typedef struct packed {
        logic        own, call, back;    // write this bundle; remember it; write the caller's
        logic        ret;                // it returns, or tries to
        logic        w0, w1, wm;         // the bundle's own results
        logic [15:0] pc, depth;
        logic [15:0] li, lo, lc;         // live before, after; the caller's, after
        logic [15:0][8:0] bo, bc;        // the belts, as register names
    } rec_t;
    rec_t        d, r, x, y, z;
    logic [15:0] li, li_q;
    int          tf = 0;
    longint      max = 0;               // stop after this many bundles
    initial begin
        string fn;
        if ($value$plusargs("trace=%s", fn)) tf = $fopen(fn, "w");
        void'($value$plusargs("maxbundles=%d", max));
    end

    always_comb begin
        automatic logic ends = `C.step_done;
        li = `C.ds == `C.D_RUN ? `C.el : li_q;
        d = '0;
        d.pc    = 16'(`C.ir_pc);
        d.depth = 16'(`C.depth);
        d.li    = li;
        d.call  = `C.fin_call;
        d.own   = `C.fin && !`C.fk_sys && !`C.fin_call || ends && `C.fk_sys;
        d.back  = `C.fin_ret && !`C.last || ends && `C.fk_ret;
        d.ret   = `C.fk_ret;
        {d.wm, d.w1, d.w0} = `C.fin ? {`C.mres, `C.a1r, `C.a0r} : 3'd0;
        d.lo    = ends ? `C.ml : `C.shap;
        d.lc    = ends ? `C.ml : `C.retl;
        for (int i = 0; i < 16; i++) begin
            d.bo[i] = ends ? {`C.mv[i], `C.mt[i]} : `C.post2[i][8:0];
            d.bc[i] = ends ? {`C.mv[i], `C.mt[i]} : `C.retm[i][8:0];
        end
    end

    // A return's copies may go to registers the dying frame still names. What
    // was in them, for the copies made in clocks of their own before the rest.
    struct packed { logic v0, v1; logic [5:0] t0, t1; logic [65:0] o0, o1; } was1, was2;
    always @(posedge clk) begin
        if (z.own || z.call || z.back) {was1.v0, was1.v1, was2.v0, was2.v1} <= '0;
        else if (`C.z_we0 || `C.z_we1) begin
            was1 <= {`C.z_we0, `C.z_we1, `C.z_t0, `C.z_t1, `C.rf0[`C.z_t0], `C.rf1[`C.z_t1]};
            was2 <= was1;
        end
    end

    // What a name stands for, while the results of the record in Z are being
    // written: `own` picks the bundle's own ones, otherwise what it copied.
    function automatic logic [65:0] val(logic [8:0] n, logic own);
        if (!n[8]) return {2'd1, 64'd0};
        if (own && n[7:0] == {2'd0, `C.z_t0} && z.w0) return `C.zr0;
        if (own && n[7:0] == {2'd1, `C.z_t1} && z.w1) return `C.zr1;
        if (own && z.ret) begin
            if (was2.v0 && n[7:0] == {2'd0, was2.t0}) return was2.o0;
            if (was2.v1 && n[7:0] == {2'd1, was2.t1}) return was2.o1;
            if (was1.v0 && n[7:0] == {2'd0, was1.t0}) return was1.o0;
            if (was1.v1 && n[7:0] == {2'd1, was1.t1}) return was1.o1;
        end
        case (n[7:6])
            2'd0: return n[5:0] == `C.z_t0 && !own && `C.z_we0 ? `C.zr0 : `C.rf0[n[5:0]];
            2'd1: return n[5:0] == `C.z_t1 && !own && `C.z_we1 ? `C.zr1 : `C.rf1[n[5:0]];
            default: return n[5:0] == `C.z_tm && z.wm ? `C.zrm : `C.rf2[n[5:0]];
        endcase
    endfunction

    longint      cyc = 0;
    longint      c_cyc [64];
    logic [15:0] c_pc [64], c_li [64];
    task line(longint at, logic [15:0] depth, pc, li, lo, logic [15:0][8:0] b, logic own);
        logic [65:0] v;
        logic [15:0] nar, none;
        string s;
        nar = 0; none = 0; s = "";
        for (int i = 0; i < 16; i++) begin
            v = val(b[i], own);
            nar[i]  = lo[i] && v[65:64] == 2;
            none[i] = lo[i] && v[65:64] == 1;
            s = {s, $sformatf(" %0d", v[63:0])};
        end
        $fwrite(tf, "%0d %0d %0d %0d %0d %0d %0d%s\n", at, depth, pc, li, lo, nar, none, s);
    endtask

    always @(posedge clk) begin
        li_q <= li;
        r <= `C.rst || `C.flush ? '0 : d;
        x <= `C.flush ? '0 : r;
        y <= `C.flush ? '0 : x;
        z <= !`C.y_ok || `C.y_evs && !`C.y_after ? '0 : y;
        if (z.own || z.call) cyc <= cyc + 1;
        if (max != 0 && cyc == max) tb_core.stop("limit");
        if (z.call) begin
            c_cyc[z.depth[5:0]] <= cyc;
            c_pc[z.depth[5:0]]  <= z.pc;
            c_li[z.depth[5:0]]  <= z.li;
        end
        if (tf != 0 && z.own) line(cyc, z.depth, z.pc, z.li, z.lo, z.bo, 1);
        if (tf != 0 && z.back) begin
            // after a slow return D has gone back to the caller already
            automatic logic [5:0] c = z.own ? z.depth[5:0] - 6'd1 : z.depth[5:0];
            line(c_cyc[c], 16'(c), c_pc[c], c_li[c], z.lc, z.bc, 0);
        end
    end

    // ---- where the clocks went ----
    longint n [string];
    longint clocks = 0;
    string  why;
    always_comb begin
        why = "?";
        if (`C.flush) why = "mispredicted branch";
        else if (`C.fin) why = "a bundle";
        else if (`C.ds == `C.D_BOOT || `C.ds == `C.D_HALT || `C.ds == `C.D_DONE) why = "start and stop";
        else if (`C.lr_bg && `C.bg_act && `C.ds inside {`C.D_RUN, `C.D_HELD, `C.D_LRX}) why = "a load from the DRAM";
        else if (`C.ds != `C.D_RUN)
            why = `C.ds inside {`C.D_RTC, `C.D_RTP} || `C.ds == `C.D_HELD && `C.ir_rt ? "missing results (retire)"
                : `C.ds inside {`C.D_HELD, `C.D_LRX, `C.D_LRN} ? "several old results at once, or a division"
                : `C.ds inside {`C.D_SPILL, `C.D_SPILL1, `C.D_SPILL2, `C.D_SPILL3, `C.D_ROOM} ? "spill"
                : `C.ds == `C.D_CALLI ? "calli"
                : `C.fk_ret ? "slow return" : "sys";
        else if (!`C.ir_v) why = `C.f_v ? "fetch: redirect" : "fetch: nothing there yet";
        else if (`C.d_pre) why = "copies that do not fit the bundle";
        else if (`C.d_rd) why = "calli, sys";
        else if (`C.d_slow) why = "slow return";
        else if (`C.fk_call && `C.tight) why = "spill";
        else if (`C.d_held && `C.ir_rt) why = "missing results (retire)";
        else if (`C.d_held) why = "several old results at once, or a division";
        else if ((`C.ir_dv || `C.lr_dv) && `C.div_act) why = "a division";
        else if (`C.jam) why = "a late result needs its slot";
        else if (`C.no_reg) why = "no free register";
        else if (`C.ret_new && `C.since != 2) why = "return right after a call";
        else if (`C.d_dead) why = "start and stop";
    end
    always @(posedge clk) if (!`C.rst) begin
        clocks++;
        n[why]++;
    end
    always @(posedge fclk) if (!`C.rst && !go) begin
        clocks++;
        n["the DRAM: a load that is due too soon, or a full queue"]++;
    end
    final if ($test$plusargs("stats")) begin
        $display("%0d clocks, %0d bundles: %.3f", clocks, cyc, real'(clocks) / real'(cyc));
        foreach (n[w]) $display("%10d  %5.1f%%  %s", n[w], 100.0 * real'(n[w]) / real'(clocks), w);
    end
endmodule
