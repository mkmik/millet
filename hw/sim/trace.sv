// Watches the core inside tb_core from outside (simulation only).
//
// +trace=<file> gets one line per bundle, when the bundle can no longer be
// undone: its number, frame, address, the belt's live positions before and
// after, the positions that hold a NaR and a None, and b0..b15. trace2txt.py
// turns msim's trace into the same lines. A bundle with a call is written when
// the callee has returned.
//
// +stats prints where the clocks went: for every clock in which no bundle
// went from D to execution, why not. With +marks it does so for the part of
// the program between the marks (tb_core.sv).
//
// +clocks=<file> writes down every clock: see the end of this file.
`define C tb_core.dut
module trace(input logic clk, fclk, go);        // the core's clock; the one it is made from, and whether it runs
    typedef struct packed {
        logic        own, call, back;    // write this bundle; remember it; write the caller's
        logic        ret;                // it returns, or tries to
        logic        w0, w1, wm;         // its own results are written with it, and not before
        logic        pre;                // not a bundle: the first two of three copies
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
        li = `C.ds == `C.D_RUN && !`C.sent ? `C.el : li_q;
        d = '0;
        d.pc    = 16'(`C.ir_pc);
        d.depth = 16'(`C.depth);
        d.li    = li;
        d.call  = `C.fin_call;
        d.own   = `C.fin && !`C.fk_sys && !`C.fin_call || ends && `C.fk_sys;
        d.back  = `C.fin_ret && !`C.last || ends && `C.fk_ret;
        d.ret   = `C.fk_ret;
        d.pre   = `C.d_pre;
        {d.wm, d.w1, d.w0} = `C.fin && !`C.sent ? {`C.mres, `C.a1r, `C.a0r} : 3'd0;
        d.lo    = ends ? `C.ml : `C.shap;
        d.lc    = ends ? `C.ml : `C.retl;
        for (int i = 0; i < 16; i++) begin
            d.bo[i] = ends ? {`C.mv[i], `C.mt[i]} : `C.post2[i][8:0];
            d.bc[i] = ends ? {`C.mv[i], `C.mt[i]} : `C.retm[i][8:0];
        end
    end

    // A return's copies may go to registers the dying frame still names. What
    // was in them, for the copies made in clocks of their own before the rest.
    struct packed { logic v; logic [5:0] t0, t1; logic [65:0] o0, o1; } was;
    always @(posedge clk)
        if (z.pre) was <= {1'b1, `C.z_t0, `C.z_t1, `C.rf0[`C.z_t0], `C.rf1[`C.z_t1]};
        else if (z.own || z.call || z.back) was.v <= 0;

    // What a name stands for, while the results of the record in Z are being
    // written: `own` picks the bundle's own ones, otherwise what it copied.
    function automatic logic [65:0] val(logic [8:0] n, logic own);
        if (!n[8]) return {2'd1, 64'd0};
        if (own && n[7:0] == {2'd0, `C.z_t0} && z.w0) return `C.zr0;
        if (own && n[7:0] == {2'd1, `C.z_t1} && z.w1) return `C.zr1;
        if (own && z.ret && was.v && n[7:0] == {2'd0, was.t0}) return was.o0;
        if (own && z.ret && was.v && n[7:0] == {2'd1, was.t1}) return was.o1;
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

    // ---- the registers in reserve ----
    // Nothing may name one: a result that goes there would change a value that somebody still
    // needs, and no fault or stall would tell. Worked out here from the state alone, not with the
    // core's own `inuse`. It looks in every clock, also at bundles on a path that was guessed wrong.
    function automatic logic named(int b, logic [5:0] t);
        named = `C.lr_v && `C.lr_t == {2'(b), t};
        for (int i = 0; i < 16; i++) named |= `C.mv[i] && `C.mt[i] == {2'(b), t};
        if (b == 2) begin
            for (int i = 1; i <= 2; i++) named |= `C.pm_v[i] && `C.pm_t[i] == t;
            for (int i = 1; i <= 8; i++) named |= `C.ld_v[i] && `C.ld_t[i] == t;
            // A bundle that takes several steps sends its load first and takes the register at its
            // end. Until then f0p is still in reserve, and it is this load's: that is fine.
            named |= `C.bg_act && `C.pend[t] && !(`C.sent && `C.mres && t == `C.f0p[2]);
        end else begin
            for (int i = 1; i <= 2; i++)
                named |= b == 0 ? `C.pa_m0[i] && `C.pa_t0[i] == t : `C.pa_m1[i] && `C.pa_t1[i] == t;
            named |= `C.dq_v[b[0]] && `C.dq_t[b[0]] == t;
        end
    endfunction
    // The bank goes round: after this frame's registers come those of the oldest frame in it.
    function automatic logic beyond(int b, logic [5:0] t);
        logic [5:0] a = t - `C.st[b];
        return `C.below[b] + 7'(a) >= 64;
    endfunction
    always @(posedge clk) if (!`C.rst && `C.ds != `C.D_BOOT)
        for (int b = 0; b < 3; b++) begin
            if (`C.f0v[b] && named(b, `C.f0p[b]) || `C.f1v[b] && named(b, `C.f1p[b])
                || `C.f0v[b] && `C.f1v[b] && `C.f0p[b] == `C.f1p[b])
                tb_core.stop($sformatf("a register in reserve is in use: bank %0d, %0d or %0d, bundle %0d",
                                       b, `C.f0p[b], `C.f1p[b], `C.ir_pc));
            if (`C.f0v[b] && beyond(b, `C.f0p[b]) || `C.f1v[b] && beyond(b, `C.f1p[b]))
                tb_core.stop($sformatf("a register in reserve is an older frame's: bank %0d, %0d or %0d, bundle %0d",
                                       b, `C.f0p[b], `C.f1p[b], `C.ir_pc));
        end

    // ---- where the clocks went ----
    longint n [string];
    longint clocks = 0, bundles = 0;
    string  why;
    always_comb begin
        why = "?";
        if (`C.flush) why = "mispredicted branch";
        else if (`C.fin) why = "a bundle";
        else if (`C.ds == `C.D_BOOT || `C.ds == `C.D_HALT || `C.ds == `C.D_DONE) why = "start and stop";
        else if (`C.lr_bg && `C.bg_act && `C.ds inside {`C.D_RUN, `C.D_LRX}) why = "a load from the DRAM";
        else if (`C.ds != `C.D_RUN)
            why = `C.ds inside {`C.D_RTC, `C.D_RTP} ? "missing results (retire)"
                : `C.ds inside {`C.D_LRX, `C.D_LRN} ? "several old results at once, or a division"
                : `C.ds inside {`C.D_SPILL, `C.D_SPILL1, `C.D_SPILL2, `C.D_SPILL3, `C.D_ROOM} ? "spill"
                : `C.ds == `C.D_CALLI ? "calli"
                : `C.fk_ret ? "slow return" : "sys";
        else if (!`C.ir_v) why = `C.f_v ? "fetch: redirect" : "fetch: nothing there yet";
        else if (`C.d_rd) why = "calli";
        else if (`C.d_pre || `C.d_send && 32'(`C.ir_n) > 32'(!`C.a0r) + 32'(!`C.a1r) + 32'(`C.ir_n == 3)) why = "copies that do not fit the bundle";
        else if (`C.d_slow) why = "slow return";
        else if (`C.fk_call && `C.tight) why = "spill";
        else if (`C.d_held && `C.ir_rt) why = "missing results (retire)";
        else if (`C.d_held) why = "several old results at once, or a division";
        else if (`C.d_send) why = "an address or a copy of what lands in the bundle";
        else if ((`C.ir_dv || `C.lr_dv) && `C.div_act) why = "a division";
        else if (`C.jam) why = "a late result needs its slot";
        else if (`C.no_reg) why = "no free register";
        else if (`C.ret_new && `C.since != 2) why = "return right after a call";
        else if (`C.d_dead) why = "start and stop";
    end
    always @(posedge clk) if (!`C.rst && tb_core.on) begin
        clocks++;
        n[why]++;
        if (z.own || z.call) bundles++;
    end
    always @(posedge fclk) if (!`C.rst && !go && tb_core.on) begin
        clocks++;
        n["the DRAM: a load that is due too soon, or a full queue"]++;
    end
    final if ($test$plusargs("stats")) begin
        $display("%0d clocks, %0d bundles: %.3f", clocks, bundles, real'(clocks) / real'(bundles));
        foreach (n[w]) $display("%10d  %5.1f%%  %s", n[w], 100.0 * real'(n[w]) / real'(clocks), w);
    end

    // ---- +clocks=<file>: what the core did in every clock ----
    // For `mview --clocks`. JSON, a line each. First {"machine": ...}, what this
    // core is made of, read from its parameters. Then for every clock
    //   [go, why, F, its address, D, R, X, Y, Z, units]
    // F to Z: which bundle is in that stage. Bundles are numbered from 1 as they
    // are fetched, also the ones that will be thrown away; 0: none. `units`: a
    // bit per slot whose operation is done in X in this clock, and 256 and 512 for
    // values that a call or return copies through A0 and A1. `why`: see below, by number.
    // After it, what else happened in that clock:
    //   ["w", i, text]                a new number for `why`
    //   ["n", id, names, a0, a1, m]   D sent it on: the belt it saw, 9 bits per position
    //                                 {valid, bank, register}, and the registers for its results
    //   ["m", id, store, address, bytes, where]   an access in Y. where: 0 block RAM, 1 the cache
    //                                 had it, 2 put off, 3 the core waits for it, 4 no memory there
    //   ["e", id, store, address]     it goes into the cache's queue
    //   ["o"]                         the first in the queue is done
    //   ["q", line, place, changed]   the cache asks the DRAM for a line; what was there goes back
    //   ["l", line, place, changed]   the line is here
    //   ["d", place]                  a line now differs from the DRAM
    //   ["r", id]                     the result of a load that was put off is in its register
    //   ["v", id]  ["V"]              a division starts; it is done
    //   ["b", id, taken, predicted, counter]   a conditional branch in Y
    //   ["k", depth, oldest frame in the registers, used registers of each bank]
    //   ["z", id, cycle]              it is done for good: msim's bundle number `cycle`
    `define Q tb_core.cache
    int          cf = 0;
    int          nid = 0, fid = 0, did = 0, rid = 0, xid = 0, yid = 0, zid = 0;
    logic [9:0]  rm = 0, xm = 0;
    int          off [$];                       // loads that were put off
    int          whys [string];
    logic [32:0] kq = '1, k;
    logic [15:0][8:0] nm;
    initial begin
        string fn;
        if ($value$plusargs("clocks=%s", fn)) begin
            cf = $fopen(fn, "w");
            $fwrite(cf, "{\"machine\":{\"model\":\"millet_core\",");
            $fwrite(cf, "\"stages\":[[\"F\",\"Fetch\"],[\"D\",\"Decode\"],[\"R\",\"Read\"],[\"X\",\"Execute\"],[\"Y\",\"Memory\"],[\"Z\",\"Write\"]],");
            $fwrite(cf, "\"ram\":%0d,\"dram\":[%0d,%0d],", `C.DRAM == 0 ? 0 : 1 << `C.MEM_AW, 64'(`C.DRAM) << 28, 1 << 28);
            $fwrite(cf, "\"cache\":{\"lines\":%0d,\"line\":64},\"queue\":%0d,", 1 << `Q.LW, 1 << `Q.QD);
            $fwrite(cf, "\"banks\":[64,64,64],\"frames\":%0d,\"spill\":%0d,", (1 << `C.DEPTH_AW) - 1, 1 << `C.BK_AW);
            $fwrite(cf, "\"predictor\":%0d,\"history\":%0d}}\n", 1 << `C.CODE_AW, `C.HIST);
        end
    end
    always_comb begin
        k = {`C.depth, `C.lo, 7'(`C.below[2] + 7'(`C.ah[2])), 7'(`C.below[1] + 7'(`C.ah[1])), 7'(`C.below[0] + 7'(`C.ah[0]))};
        for (int i = 0; i < 16; i++) nm[i] = {`C.ev[i], `C.mt[i]};
    end
    always @(posedge fclk) if (cf != 0 && !`C.rst) begin
        automatic string w = go ? why : "the DRAM: a load that is due too soon, or a full queue";
        automatic bit    is_new = !whys.exists(w);
        if (is_new) whys[w] = whys.num();
        $fwrite(cf, "[%0d,%0d,%0d,%0d,%0d,%0d,%0d,%0d,%0d,%0d]\n", go, whys[w], `C.f_v ? fid : 0, `C.f_pc, `C.ir_v ? did : 0,
                `C.r_v ? rid : 0, `C.x_v ? xid : 0, `C.y_v ? yid : 0, `C.z_v ? zid : 0, go && `C.x_v ? xm : 10'd0);
        if (is_new) $fwrite(cf, "[\"w\",%0d,\"%s\"]\n", whys[w], w);
        // the cache, on a clock that does not stop
        if (`Q.enq) begin
            $fwrite(cf, "[\"e\",%0d,%0d,%0d]\n", `C.dr_ask ? did : yid, `Q.st, {8'(`C.DRAM), `Q.ea});
            if (`Q.enq_l) off.push_back(yid);
        end
        if (`Q.b_ok || `Q.b_go) $fwrite(cf, "[\"o\"]\n");
        if (`Q.s == `Q.CHECK && !`Q.dead && !`Q.busy && !`Q.b_ask && !`Q.chit && (`Q.b_st || `Q.pg_q[`Q.cpg[4:0]]))
            $fwrite(cf, "[\"q\",%0d,%0d,%0d]\n", {8'(`C.DRAM), `Q.cur, 6'd0}, `Q.ci, `Q.tag_q[`Q.TW] && `Q.dirty[`Q.ci]);
        if (`Q.fill_last) $fwrite(cf, "[\"l\",%0d,%0d,%0d]\n", {8'(`C.DRAM), `Q.cur, 6'd0}, `Q.ci, `Q.b_st && !`Q.dead);
        if (`Q.set_d && !`Q.dirty[`Q.dirty_wa]) $fwrite(cf, "[\"d\",%0d]\n", `Q.dirty_wa);
        if (`Q.r_v && `Q.r_ack && off.size() != 0) $fwrite(cf, "[\"r\",%0d]\n", off.pop_front());
        // an access starts in the first clock it is in Y
        if (`C.y_ok && !`C.held && (`C.y_st || `C.y_ld && !`C.y_mp))
            $fwrite(cf, "[\"m\",%0d,%0d,\"%0d\",%0d,%0d]\n", yid, `C.y_st, `C.y_ea, 1 << `C.y_w,
                    `C.y_dr ? (`Q.fast ? 1 : `C.dr_bg && `Q.room ? 2 : 3) : `C.y_in && (`C.y_st || `C.y_bak) ? 0 : 4);
        if (go) begin
            if (`C.snd && !`C.flush)
                $fwrite(cf, "[\"n\",%0d,\"%036h\",%0d,%0d,%0d]\n", did, nm, `C.f0p[0], `C.f0p[1], `C.f0p[2]);
            if (`C.go0 || `C.go1) $fwrite(cf, "[\"v\",%0d]\n", yid);
            if (`C.dv_run && (`C.dv_end && !`C.dv2_v || `C.dv_kill)) $fwrite(cf, "[\"V\"]\n");
            if (`C.y_cond && !`C.flush) $fwrite(cf, "[\"b\",%0d,%0d,%0d,%0d]\n", yid, `C.y_taken, `C.y_pred, `C.y_ctr);
            if (k != kq) $fwrite(cf, "[\"k\",%0d,%0d,%0d,%0d,%0d]\n", k[32:27], k[26:21], k[6:0], k[13:7], k[20:14]);
            kq = k;
            if (z.own || z.call) $fwrite(cf, "[\"z\",%0d,%0d]\n", zid, cyc);
            zid = yid; yid = xid; xid = rid; rid = did;
            xm = rm;
            rm = {`C.i_mv1, `C.i_mv0, 4'd0, `C.fin && `C.wf != 0, `C.snd && `C.mres || `C.fin && (`C.mst || `C.msp), `C.i_a1, `C.i_a0};
            if (`C.ir_take) did = fid;
            if (`C.f_go) begin nid++; fid = nid; end
        end
    end
endmodule
