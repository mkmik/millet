# Millet on the Alchitry Au (XC7A35T-1FTG256C), built with openXC7.
#
#   make test               core RTL vs msim on every program: stdout, status, belt trace;
#                           once more with all their data in the DRAM (test-low);
#                           the pages of some of them against their traces (test-page, needs node);
#                           random accesses to the DRAM's cache, at two sizes;
#                           and the monitor's protocol, on msim. Runs in parallel with -j4.
#   make top    PROG=x.mil  board-level RTL: load x through the monitor, run it, compare with msim
#   make page   PROG=x.mil  open the run of x as a web page, clock by clock, until Ctrl-C
#                           (LOW=1: on the core of test-low; CLOCKS=: how many at most)
#   make fuzz               core RTL vs msim on random programs (SEED=, N=), both ways too
#   make ddr                dcache.v and the DRAM controller on a model of the DDR3 chip (needs iverilog)
#   make reload             board-level RTL: two programs in a row, the second sees fresh memory
#   make pty                board-level RTL on a pseudo-terminal: run programs with mdb against it
#   make synth              yosys: the netlist + utilisation
#   make gls    PROG=x.mil  the same as top, on the synthesized netlist
#   make gls-all            the same for every program but io, byteio and fib
#   make gls-quick          the same for the eight programs CI runs
#   make fit                nextpnr-xilinx: how fast the core could run, with every seed (docker)
#   make bit                nextpnr-xilinx + prjxray: the bitstream (docker)
#   make load               put the bitstream on the board's FPGA over USB (until power-off)
#   make flash              write it to the board's configuration flash instead
#   make run    PROG=x.mil PORT=/dev/...  run x on the board over its serial port
#
# The bitstream holds the monitor (mon.mil) and no program: every program is
# loaded through the monitor over the UART, so one bitstream serves them all.

ROOT   := $(abspath ..)
B      := build
PROG   ?= $(ROOT)/examples/hello.mil
P      := $(B)/net
BIN    := $(ROOT)/target/release
CORE   := rtl/millet_core.v rtl/alu.v rtl/divider.v rtl/dcache.v
TOP    := $(CORE) rtl/uart.v rtl/board.v
SIMTOP := sim/tb_top.sv sim/dram_model.sv sim/pty.cpp
MONHEX := $(B)/mon/code.hex                # the monitor, which the board's block RAM starts out holding
# The DRAM controller, from GitHub. GPL-3.0, so it is downloaded and not kept here.
DDRREV := 8421f916c76f165d271704ad088f4a0ca7e4e3ca
DDRDIR := $(B)/UberDDR3-$(DDRREV)
DDROK  := $(DDRDIR)/.trefi-7000
DDR    := $(addprefix $(DDRDIR)/rtl/,ddr3_top.v ddr3_controller.v ddr3_phy.v)
VFLAGS := --binary --timing -O3 -Wno-fatal --default-language 1800-2017
PART   := xc7a35tftg256-1
CHIPDB := $(B)/chipdb/$(PART).bin
# core clock = 100 MHz >> CLKDIV; the DRAM's clocks stay what they are
CLKDIV ?= 1
FREQ   := $(shell awk 'BEGIN { print 100 / 2 ^ $(CLKDIV) }')
# regymm/openxc7 of 2026-10-01: nextpnr.patch is for the nextpnr in it
IMAGE  := regymm/openxc7@sha256:35c910739e3a4b40850b85de31ebc8954985a66e982009f09123b70dbb0e75da
DOCKER := docker run --rm --platform linux/amd64 -v $(ROOT):$(ROOT) -w $(CURDIR) $(IMAGE)
DB     := /nextpnr-xilinx/xilinx/external/prjxray-db/artix7

.PHONY: all test test-core test-low test-page page test-mon test-cache fuzz fuzz-core fuzz-low top reload ddr pty synth gls gls-all gls-quick fit bit load flash run chipdb tools clean
all: test top reload gls bit

tools:
	cargo build --release --manifest-path $(ROOT)/Cargo.toml

# ---- simulation ---------------------------------------------------------------

# The core reads it from build/mon, relative to hw/, in simulation and synthesis.
$(MONHEX): mon.mil | tools
	$(BIN)/mhex mon.mil $(B)/mon

SIMCORE := $(CORE) sim/tb_core.sv sim/trace.sv sim/dram_model.sv
$(B)/obj_core/Vtb_core: $(SIMCORE)
	mkdir -p $(B)
	verilator $(VFLAGS) --top-module tb_core $^ --Mdir $(B)/obj_core -o Vtb_core

# The same with DRAM in the place of the block RAM, behind a cache of eight lines, and with room for
# 2048 bundles. bench/ measures this core, with the board's cache.
# (dram*.mil, reload*.mil and miss.mil are left out: their addresses do not exist here.)
$(B)/obj_low/Vtb_core: $(SIMCORE)
	mkdir -p $(B)
	verilator $(VFLAGS) -GLOW=1 --top-module tb_core $^ --Mdir $(B)/obj_low -o Vtb_core

$(B)/obj_top/Vtb_top: $(TOP) $(SIMTOP)
	mkdir -p $(B)
	verilator $(VFLAGS) --top-module tb_top $^ --Mdir $(B)/obj_top -o Vtb_top

test: test-core test-low test-page test-mon test-cache
test-core: tools $(B)/obj_core/Vtb_core
	sim/run_tests.sh $(B)/obj_core/Vtb_core
	@$(BIN)/mhex sim/dram_end.mil $(B)/end      # msim has memory there
	@$(B)/obj_core/Vtb_core +verilator+quiet +prog=$(B)/end +status=$(B)/end/status > /dev/null 2>&1; \
	  if grep -qx 'fault 10 at 4' $(B)/end/status; then echo "ok   dram_end"; else echo "FAIL dram_end: $$(cat $(B)/end/status)"; exit 1; fi
test-low: tools $(B)/obj_low/Vtb_core
	LOW=1 WORK=$(CURDIR)/$(B)/tests_low sim/run_tests.sh $(B)/obj_low/Vtb_core \
	  $(filter-out tests/dram%.mil tests/reload%.mil %/miss.mil,$(wildcard ../examples/*.mil tests/*.mil))
CLOCKS ?= 200000
PAGESIM := $(B)/obj_$(if $(LOW),low,core)/Vtb_core
page: tools $(PAGESIM)
	@LOW=$(LOW) sim/run_page.sh $(PAGESIM) $(PROG) $(CLOCKS) --web

# The page works out by itself where every value came from and what is in memory and in the cache.
PAGES     := $(addprefix $(ROOT)/examples/,latency.mil miss.mil memcpy_pipelined.mil speculate.mil dispatch.mil) tests/exit_deep.mil
LOWPAGES  := $(filter-out %/miss.mil %/speculate.mil,$(PAGES))
test-page: tools $(B)/obj_core/Vtb_core $(B)/obj_low/Vtb_core
	@for p in $(PAGES); do sim/run_page.sh $(B)/obj_core/Vtb_core $$p $(CLOCKS) --html | node sim/check_page.js || exit 1; done
	@for p in $(LOWPAGES); do LOW=1 sim/run_page.sh $(B)/obj_low/Vtb_core $$p $(CLOCKS) --html | node sim/check_page.js || exit 1; done

test-mon: tools
	python3 sim/test_mon.py $(BIN)/msim mon.mil

# Random programs that also do what the assembler would refuse.
SEED ?= 1
N    ?= 300
fuzz: fuzz-core fuzz-low
fuzz-core: tools $(B)/obj_core/Vtb_core
	python3 sim/fuzz.py $(B)/obj_core/Vtb_core $(BIN) $(SEED) $(N)
fuzz-low: tools $(B)/obj_low/Vtb_core
	LOW=1 WORK=$(CURDIR)/$(B)/fuzz_low python3 sim/fuzz.py $(B)/obj_low/Vtb_core $(BIN) $(SEED) $(N)

top: tools $(MONHEX) $(B)/obj_top/Vtb_top
	sim/run_top.sh $(B)/obj_top/Vtb_top $(PROG)

# Two programs in a row on one board: the second must find memory as fresh
# as msim's, not what the first stored there.
R := $(B)/reload
reload: tools $(MONHEX) $(B)/obj_top/Vtb_top
	@mkdir -p $(R)
	@$(BIN)/mhex tests/reload_dirty.mil $(R)/a && $(BIN)/mhex tests/reload_clean.mil $(R)/b
	@$(B)/obj_top/Vtb_top +verilator+quiet +img=$(R)/a/prog.rsp +img2=$(R)/b/prog.rsp +out=$(R)/out > /dev/null
	@if grep -Eqx '.W00;pc:000b#...W00;pc:000a#..' $(R)/out; then echo "ok   reload"; \
	  else echo "FAIL reload:"; cat $(R)/out; exit 1; fi

# The board RTL with its serial port on a pseudo-terminal, until Ctrl-C:
# `mdb x.mil <the path it prints>` loads and runs x as on the board.
pty: tools $(MONHEX) $(B)/obj_top/Vtb_top
	$(B)/obj_top/Vtb_top +verilator+quiet +pty

# dcache.v with the real DRAM controller, against Micron's model of a DDR3 chip.
# Needs Icarus Verilog (OSS CAD Suite has it). A minute per seed, all at the same time.
DDRSEEDS ?= 1 2 3 4
$(B)/ddr/sim: sim/tb_ddr.sv sim/ddr/sim_defines.vh rtl/dcache.v $(DDROK)
	mkdir -p $(B)/ddr
	iverilog -g2012 -DNO_TEST_MODEL -DSIM_MODEL -s tb_ddr -I sim/ddr -I $(DDRDIR)/testbench -o $@ sim/tb_ddr.sv \
	  rtl/dcache.v $(DDRDIR)/testbench/ddr3.sv $(DDRDIR)/testbench/models/*.v $(DDR) 2> $(B)/ddr/build.log

# The same accesses, 300,000 of them, on dram_model.sv, ten seconds: with a cache of 2^1 sets of lines and with the board's 2^7.
$(B)/obj_cache%/Vtb_ddr: sim/tb_ddr.sv rtl/dcache.v sim/dram_model.sv
	mkdir -p $(B)
	verilator $(VFLAGS) -DFAST -GLW=$* --timescale 1ps/1ps --top-module tb_ddr $^ --Mdir $(@D) -o Vtb_ddr
test-cache%: $(B)/obj_cache%/Vtb_ddr
	$< +verilator+quiet +n=300000 | tee $(B)/cache$*.log
	@grep -Eq '^ddr: 300000 accesses, [1-9][0-9]* resets, [1-9][0-9]* loads checked, 0 wrong' $(B)/cache$*.log
test-cache: test-cache1 test-cache7

ddr: $(B)/ddr/sim
	@printf '%s\n' $(DDRSEEDS) | xargs -P 4 -I{} sim/run_ddr.sh $< {}

# ---- synthesis ------------------------------------------------------------------

# Holds the CLKDIV the netlist was made with; another value makes a new one.
$(P)/clkdiv: FORCE
	@mkdir -p $(P)
	@echo $(CLKDIV) | cmp -s - $@ || echo $(CLKDIV) > $@
FORCE:

# Adders and comparisons of 8 bits or less become plain logic instead of carry
# chains, so that abc can make them shallow. W is what abc takes a wire to
# cost, in ps: more than its default 300, for fewer LUTs in a row.
W     := 600
# $(call SYNTH,<options>,<what to do first>)
SYNTH  = scratchpad -set synth_xilinx.abc9.W $(W); $(2) synth_xilinx $(1) -run :fine; maccmap; \
	  techmap -map +/techmap.v t:\$$alu r:Y_WIDTH<=8 %i; synth_xilinx $(1) -run fine:;
# CHPARAM sets other parameters: bench/ makes the board with the core that it measures.
$(P)/au_top.json: $(TOP) rtl/au_top.v $(DDROK) $(MONHEX) $(P)/clkdiv
	yosys -q -l $(P)/synth.log -p "read_verilog -sv $(TOP) rtl/au_top.v $(DDR); \
	  $(call SYNTH,-flatten -abc9 -arch xc7 -top au_top,chparam -set CLKDIV $(CLKDIV) au_top; $(CHPARAM)) \
	  delete t:\$$scopeinfo; write_json $@; tee -q -o $(P)/util.txt stat"
	@grep -E ' (LUT|FD|RAMB|DSP|CARRY|MUXF|RAM)' $(P)/util.txt

# DDROK is there when the controller is, changed so that it refreshes the chip often enough.
# Another change needs another name for it.
$(DDROK):
	mkdir -p $(B)
	curl -sSfL https://github.com/AngeloJacobo/UberDDR3/archive/$(DDRREV).tar.gz | tar -xz -C $(B)
	sed 's/tREFI = 7_800_000/tREFI = 7_000_000/' $(DDRDIR)/rtl/ddr3_controller.v > $@.tmp
	grep -q 'tREFI = 7_000_000' $@.tmp && mv $@.tmp $(DDRDIR)/rtl/ddr3_controller.v && touch $@

# The same without the DRAM controller and the clocks, for simulation. Its serial
# port is 13 times as fast as the board's: a simulation mostly waits for it.
$(P)/board_syn.v: $(TOP) $(MONHEX)
	mkdir -p $(P)
	yosys -q -l $(P)/synth_board.log -p "read_verilog -sv $(TOP); \
	  $(call SYNTH,-flatten -abc9 -arch xc7 -noiopad -top board,chparam -set BAUD 1562500 board;) write_verilog -noattr $@"

synth: $(P)/au_top.json

# Gate level: the yosys netlist against yosys' Xilinx cell models, except the
# block RAMs, which yosys only declares, and BUFGCTRL, whose model has no
# glitch protection; sim/bram_models.v stands in for them.
$(B)/cells_sim.v: Makefile
	mkdir -p $(B)
	awk '/^module (RAMB(18|36)E1|BUFGCTRL)/{skip=1} !skip{print} /^endmodule/{skip=0}' \
	  $$(yosys-config --datdir)/xilinx/cells_sim.v > $@

$(P)/obj_gls/Vtb_top: $(P)/board_syn.v $(SIMTOP) sim/bram_models.v $(B)/cells_sim.v
	verilator $(VFLAGS) -GBIT=64 -Wno-lint -Wno-style --top-module tb_top $(SIMTOP) \
	  $(P)/board_syn.v $(B)/cells_sim.v sim/bram_models.v --Mdir $(P)/obj_gls -o Vtb_top

gls: tools $(P)/obj_gls/Vtb_top
	sim/run_top.sh $(P)/obj_gls/Vtb_top $(PROG)

# Every program but io.mil and byteio.mil, which need stdin and an end to it,
# and fib.mil, which takes about two minutes at this level and uses nothing the
# others don't.
GLS_PROGS ?= $(filter-out %/io.mil %/byteio.mil %/fib.mil,$(wildcard $(ROOT)/examples/*.mil $(CURDIR)/tests/*.mil))
# What CI runs: ALU and mul/div, loads and stores, calls and the scratchpad, phases,
# indirect branches and calls, escaped output, and a fault.
GLS_QUICK := tests/alu.mil tests/mem.mil tests/frames.mil tests/phases.mil $(ROOT)/examples/dispatch.mil \
             tests/dollar.mil tests/dram_edges.mil tests/sem_division_by_zero_faults.mil
JOBS ?= 4                                  # programs simulated at once
gls-all: tools $(P)/obj_gls/Vtb_top
	@printf '%s\n' $(GLS_PROGS) | xargs -P $(JOBS) -I{} sh -c 'l=$(B)/$$(basename {} .mil).gls.log; \
	  if sim/run_top.sh $(P)/obj_gls/Vtb_top {} > $$l 2>&1; then grep "^ok" $$l; else echo "FAIL {}"; tail -20 $$l; exit 1; fi'
gls-quick:
	@$(MAKE) -s gls-all GLS_PROGS="$(GLS_QUICK)"

# ---- place, route, bitstream (openXC7 in docker) --------------------------------

chipdb: $(CHIPDB)
$(CHIPDB):
	mkdir -p $(dir $@)
	docker run --rm --platform linux/amd64 -v $(abspath $(dir $@)):/out $(IMAGE) bash -c \
	  'cd /nextpnr-xilinx/xilinx && python3 python/bbaexport.py --device $(PART) --bba /out/$(PART).bba \
	   && bbasm -l /out/$(PART).bba /out/$(PART).bin && rm /out/$(PART).bba'

# nextpnr-xilinx, and the timing of block RAM, multipliers and I/O, which it leaves out
$(B)/nextpnr-xilinx: nextpnr.patch
	mkdir -p $(B)
	$(DOCKER) sh -c 'cd /nextpnr-xilinx && git apply $(CURDIR)/$< \
	  && { make -j4 nextpnr-xilinx > /tmp/log 2>&1 || { tail -20 /tmp/log; exit 1; }; } && cp nextpnr-xilinx $(CURDIR)/$@'

SEEDS ?= 1 2 3 4 5 6                       # one placement each, at the same time; the first to reach FREQ is used
$(P)/au_top.fasm: $(P)/au_top.json au.xdc $(CHIPDB) $(B)/nextpnr-xilinx pnr.sh
	$(DOCKER) ./pnr.sh $(B)/nextpnr-xilinx $(CHIPDB) $(P) $(FREQ) $(SEEDS)

# With a nextpnr of your own: DOCKER= NEXTPNR=/where/it/is CHIPDB=/where/it/is
NEXTPNR ?= $(B)/nextpnr-xilinx
fit: $(P)/au_top.json au.xdc $(CHIPDB) $(NEXTPNR) fit.py
	$(DOCKER) ./fit.py $(NEXTPNR) $(CHIPDB) $(P) $(SEEDS)

$(P)/au_top.bit: $(P)/au_top.fasm
	$(DOCKER) bash -c 'fasm2frames --part $(PART) --db-root $(DB) $< > $(P)/au_top.frames \
	  && xc7frames2bit --part_file $(DB)/$(PART)/part.yaml --part_name $(PART) \
	     --frm_file $(P)/au_top.frames --output_file $@'

bit: $(P)/au_top.bit

load: $(P)/au_top.bit
	openFPGALoader -b alchitry_au $<

flash: $(P)/au_top.bit
	openFPGALoader -b alchitry_au -f $<

run: tools
	@test -n "$(PORT)" || { echo "make run: set PORT, e.g. PORT=/dev/cu.usbserial-XXXX2"; exit 2; }
	$(BIN)/mdb $(PROG) $(PORT)

clean:
	rm -rf $(B)/obj_* $(B)/tests $(filter-out $(B)/chipdb,$(wildcard $(B)/*))
