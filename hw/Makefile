# Millet on the Alchitry Au (XC7A35T-1FTG256C), built with openXC7.
#
#   make test               core RTL vs msim on every program: stdout, status, belt trace;
#                           and the monitor's protocol, on msim
#   make top    PROG=x.mil  board-level RTL: load x through the monitor, run it, compare with msim
#   make fuzz               core RTL vs msim on random programs (SEED=, N=)
#   make reload             board-level RTL: two programs in a row, the second sees fresh memory
#   make pty                board-level RTL on a pseudo-terminal: run programs with mdb against it
#   make synth              yosys: the netlist + utilisation
#   make gls    PROG=x.mil  the same as top, on the synthesized netlist
#   make gls-all            the same for every program but io, byteio and fib
#   make gls-quick          the same for the six programs CI runs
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
CORE   := rtl/millet_core.v rtl/alu.v rtl/divider.v
TOP    := $(CORE) rtl/uart.v rtl/au_top.v
MONHEX := $(B)/mon/code.hex                # the monitor, which au_top's block RAM starts out holding
VFLAGS := --binary --timing -O3 -Wno-fatal --default-language 1800-2017
PART   := xc7a35tftg256-1
CHIPDB := $(B)/chipdb/$(PART).bin
# core clock = 100 MHz >> CLKDIV
CLKDIV ?= 1
FREQ   := $(shell echo $$((100 >> $(CLKDIV))))
IMAGE  := regymm/openxc7
DOCKER := docker run --rm --platform linux/amd64 -v $(ROOT):$(ROOT) -w $(CURDIR) $(IMAGE)
DB     := /nextpnr-xilinx/xilinx/external/prjxray-db/artix7

.PHONY: all test fuzz top reload pty synth gls gls-all gls-quick bit load flash run chipdb tools clean
all: test top reload gls bit

tools:
	cargo build --release --manifest-path $(ROOT)/Cargo.toml

# ---- simulation ---------------------------------------------------------------

# au_top reads it from build/mon, relative to hw/, in simulation and synthesis.
$(MONHEX): mon.mil | tools
	$(BIN)/mhex mon.mil $(B)/mon

$(B)/obj_core/Vtb_core: $(CORE) sim/tb_core.sv sim/trace.sv
	mkdir -p $(B)
	verilator $(VFLAGS) --top-module tb_core $^ --Mdir $(B)/obj_core -o Vtb_core

$(B)/obj_top/Vtb_top: $(TOP) sim/tb_top.sv sim/pty.cpp
	mkdir -p $(B)
	verilator $(VFLAGS) --top-module tb_top $^ --Mdir $(B)/obj_top -o Vtb_top

test: tools $(B)/obj_core/Vtb_core
	sim/run_tests.sh $(B)/obj_core/Vtb_core
	python3 sim/test_mon.py $(BIN)/msim mon.mil

# Random programs that also do what the assembler would refuse.
SEED ?= 1
N    ?= 300
fuzz: tools $(B)/obj_core/Vtb_core
	python3 sim/fuzz.py $(B)/obj_core/Vtb_core $(BIN) $(SEED) $(N)

top: tools $(MONHEX) $(B)/obj_top/Vtb_top
	sim/run_top.sh $(B)/obj_top/Vtb_top $(PROG)

# Two programs in a row on one board: the second must find memory as fresh
# as msim's, not what the first stored there.
R := $(B)/reload
reload: tools $(MONHEX) $(B)/obj_top/Vtb_top
	@mkdir -p $(R)
	@$(BIN)/mhex tests/reload_dirty.mil $(R)/a && $(BIN)/mhex tests/reload_clean.mil $(R)/b
	@$(B)/obj_top/Vtb_top +verilator+quiet +img=$(R)/a/prog.rsp +img2=$(R)/b/prog.rsp +out=$(R)/out > /dev/null
	@if tail -c 15 $(R)/out | grep -q 'W00;pc:0006'; then echo "ok   reload"; \
	  else echo "FAIL reload:"; cat $(R)/out; exit 1; fi

# The board RTL with its serial port on a pseudo-terminal, until Ctrl-C:
# `mdb x.mil <the path it prints>` loads and runs x as on the board.
pty: tools $(MONHEX) $(B)/obj_top/Vtb_top
	$(B)/obj_top/Vtb_top +verilator+quiet +pty

# ---- synthesis ------------------------------------------------------------------

# Holds the CLKDIV the netlist was made with; another value makes a new one.
$(P)/clkdiv: FORCE
	@mkdir -p $(P)
	@echo $(CLKDIV) | cmp -s - $@ || echo $(CLKDIV) > $@
FORCE:

# Adders and comparisons of 8 bits or less become plain logic instead of carry
# chains, so that abc can make them shallow. W is what abc takes a wire to
# cost, in ps: more than its default 300, for fewer LUTs in a row.
SYNTH := -flatten -abc9 -arch xc7 -top au_top
W     := 600
$(P)/au_top.json: $(TOP) $(MONHEX) $(P)/clkdiv
	yosys -q -l $(P)/synth.log -p "read_verilog -sv $(TOP); \
	  chparam -set CLK_DIV_LOG2 $(CLKDIV) au_top; scratchpad -set synth_xilinx.abc9.W $(W); \
	  synth_xilinx $(SYNTH) -run :fine; maccmap; techmap -map +/techmap.v t:\$$alu r:Y_WIDTH<=8 %i; synth_xilinx $(SYNTH) -run fine:; \
	  write_json $@; write_verilog -noattr $(P)/au_top_syn.v; tee -q -o $(P)/util.txt stat"
	@grep -E ' (LUT|FD|RAMB|DSP|CARRY|MUXF|RAM)' $(P)/util.txt

synth: $(P)/au_top.json

# Gate level: the yosys netlist against yosys' Xilinx cell models, except the
# block RAMs, which yosys only declares; sim/bram_models.v stands in for them.
$(B)/cells_sim.v:
	mkdir -p $(B)
	awk '/^module RAMB(18|36)E1/{skip=1} !skip{print} /^endmodule/{skip=0}' \
	  $$(yosys-config --datdir)/xilinx/cells_sim.v > $@

$(P)/obj_gls/Vtb_top: $(P)/au_top.json sim/tb_top.sv sim/pty.cpp sim/bram_models.v $(B)/cells_sim.v
	verilator $(VFLAGS) -Wno-lint -Wno-style --top-module tb_top sim/tb_top.sv sim/pty.cpp \
	  $(P)/au_top_syn.v $(B)/cells_sim.v sim/bram_models.v --Mdir $(P)/obj_gls -o Vtb_top

gls: tools $(P)/obj_gls/Vtb_top
	sim/run_top.sh $(P)/obj_gls/Vtb_top $(PROG)

# Every program but io.mil and byteio.mil, which need stdin and an end to it,
# and fib.mil, which takes about two minutes at this level and uses nothing the
# others don't.
GLS_PROGS ?= $(filter-out %/io.mil %/byteio.mil %/fib.mil,$(wildcard $(ROOT)/examples/*.mil $(CURDIR)/tests/*.mil))
# What CI runs: ALU and mul/div, loads and stores, calls and the scratchpad,
# indirect branches and calls, escaped output, and a fault.
GLS_QUICK := tests/alu.mil tests/mem.mil tests/frames.mil $(ROOT)/examples/dispatch.mil \
             tests/dollar.mil tests/sem_division_by_zero_faults.mil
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

SEEDS ?= 1 2 3 4                          # one placement each, at the same time; the first to reach FREQ is used
$(P)/au_top.fasm: $(P)/au_top.json au.xdc $(CHIPDB) pnr.sh
	$(DOCKER) ./pnr.sh $(CHIPDB) $(P) $(FREQ) $(SEEDS)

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
