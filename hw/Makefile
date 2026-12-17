# Millet on the Alchitry Au (XC7A35T-1FTG256C), built with openXC7.
#
#   make test               core RTL vs msim on every program: stdout, status, belt trace
#   make top    PROG=x.mil  board-level RTL (UART and all) vs msim
#   make synth  PROG=x.mil  yosys: netlist + utilisation
#   make gls    PROG=x.mil  the synthesized netlist, simulated, vs msim
#   make gls-all            the same for every program but io and fib (one synthesis each)
#   make gls-quick          the same for the five programs CI runs
#   make bit    PROG=x.mil  nextpnr-xilinx + prjxray: bitstream (docker)
#   make load   PROG=x.mil  program the board's FPGA over USB (volatile)
#
# The program is baked into block RAM, so everything from synth on is per program.

ROOT   := $(abspath ..)
B      := build
PROG   ?= $(ROOT)/examples/hello.mil
NAME   := $(basename $(notdir $(PROG)))
P      := $(B)/$(NAME)
BIN    := $(ROOT)/target/release
CORE   := rtl/millet_core.v rtl/muldiv.v
TOP    := $(CORE) rtl/uart.v rtl/au_top.v
VFLAGS := --binary --timing -O3 -Wno-fatal
PART   := xc7a35tftg256-1
CHIPDB := $(B)/chipdb/$(PART).bin
CLKDIV ?= 2                                # core clock = 100 MHz >> CLKDIV
FREQ   := $(shell echo $$((100 >> $(CLKDIV))))
IMAGE  := regymm/openxc7
DOCKER := docker run --rm --platform linux/amd64 -v $(ROOT):$(ROOT) -w $(CURDIR) $(IMAGE)
DB     := /nextpnr-xilinx/xilinx/external/prjxray-db/artix7

.PHONY: all test top synth gls gls-all gls-quick bit load chipdb tools clean
all: test top gls bit

tools:
	cargo build --release --manifest-path $(ROOT)/Cargo.toml

# ---- simulation ---------------------------------------------------------------

$(B)/obj_core/Vtb_core: $(CORE) sim/tb_core.sv
	mkdir -p $(B)
	verilator $(VFLAGS) --top-module tb_core $^ --Mdir $(B)/obj_core -o Vtb_core

$(B)/obj_top/Vtb_top: $(TOP) sim/tb_top.sv
	mkdir -p $(B)
	verilator $(VFLAGS) --top-module tb_top $^ --Mdir $(B)/obj_top -o Vtb_top

test: tools $(B)/obj_core/Vtb_core
	sim/run_tests.sh $(B)/obj_core/Vtb_core

$(P)/prog/prog.vh: $(PROG) | tools
	$(BIN)/mhex $(PROG) $(P)/prog

top: tools $(B)/obj_top/Vtb_top $(P)/prog/prog.vh
	sim/run_top.sh $(B)/obj_top/Vtb_top $(PROG) +prog=$(P)/prog

# ---- synthesis ------------------------------------------------------------------

$(P)/au_top.json: $(TOP) $(P)/prog/prog.vh
	yosys -q -l $(P)/synth.log -p "read_verilog -I$(P)/prog $(TOP); \
	  chparam -set CLK_DIV_LOG2 $(CLKDIV) au_top; synth_xilinx -flatten -abc9 -arch xc7 -top au_top; \
	  write_json $@; write_verilog -noattr $(P)/au_top_syn.v; tee -q -o $(P)/util.txt stat"
	@grep -E ' (LUT|FD|RAMB|DSP|CARRY|MUXF|RAM)' $(P)/util.txt

synth: $(P)/au_top.json

# Gate level: the yosys netlist against yosys' Xilinx cell models, except the
# block RAMs, which yosys only declares; sim/bram_models.v stands in for them.
$(B)/cells_sim.v:
	mkdir -p $(B)
	awk '/^module RAMB(18|36)E1/{skip=1} !skip{print} /^endmodule/{skip=0}' \
	  $$(yosys-config --datdir)/xilinx/cells_sim.v > $@

$(P)/obj_gls/Vtb_top: $(P)/au_top.json sim/tb_top.sv sim/bram_models.v $(B)/cells_sim.v
	verilator $(VFLAGS) -Wno-lint -Wno-style --top-module tb_top sim/tb_top.sv \
	  $(P)/au_top_syn.v $(B)/cells_sim.v sim/bram_models.v --Mdir $(P)/obj_gls -o Vtb_top

gls: tools $(P)/obj_gls/Vtb_top
	sim/run_top.sh $(P)/obj_gls/Vtb_top $(PROG)

# Every program but io.mil, which needs stdin and fd 2 kept apart from fd 1,
# and fib.mil, which takes 91 s at this level and uses nothing the others don't.
GLS_PROGS ?= $(filter-out %/io.mil %/fib.mil,$(wildcard $(ROOT)/examples/*.mil $(CURDIR)/tests/*.mil))
# What CI runs: ALU and mul/div, loads and stores, calls and the scratchpad,
# indirect branches and calls, and a fault.
GLS_QUICK := tests/alu.mil tests/mem.mil tests/frames.mil $(ROOT)/examples/dispatch.mil \
             tests/sem_division_by_zero_faults.mil
JOBS ?= 4                                  # programs synthesized and simulated at once
gls-all: tools $(B)/cells_sim.v
	@printf '%s\n' $(GLS_PROGS) | xargs -P $(JOBS) -I{} sh -c 'l=$(B)/$$(basename {} .mil).gls.log; \
	  if $(MAKE) -s gls PROG={} > $$l 2>&1; then grep "^ok" $$l; else echo "FAIL {}"; tail -20 $$l; exit 1; fi'
gls-quick:
	@$(MAKE) -s gls-all GLS_PROGS="$(GLS_QUICK)"

# ---- place, route, bitstream (openXC7 in docker) --------------------------------

chipdb: $(CHIPDB)
$(CHIPDB):
	mkdir -p $(dir $@)
	docker run --rm --platform linux/amd64 -v $(abspath $(dir $@)):/out $(IMAGE) bash -c \
	  'cd /nextpnr-xilinx/xilinx && python3 python/bbaexport.py --device $(PART) --bba /out/$(PART).bba \
	   && bbasm -l /out/$(PART).bba /out/$(PART).bin && rm /out/$(PART).bba'

$(P)/au_top.fasm: $(P)/au_top.json au.xdc $(CHIPDB)
	$(DOCKER) nextpnr-xilinx --chipdb $(CHIPDB) --xdc au.xdc --json $< --fasm $@ \
	  --freq $(FREQ) --log $(P)/pnr.log --quiet
	@grep -E 'Max frequency|utilisation' -A0 $(P)/pnr.log | tail -1

$(P)/au_top.bit: $(P)/au_top.fasm
	$(DOCKER) bash -c 'fasm2frames --part $(PART) --db-root $(DB) $< > $(P)/au_top.frames \
	  && xc7frames2bit --part_file $(DB)/$(PART)/part.yaml --part_name $(PART) \
	     --frm_file $(P)/au_top.frames --output_file $@'

bit: $(P)/au_top.bit

load: $(P)/au_top.bit
	openFPGALoader -b alchitry_au $<

clean:
	rm -rf $(B)/obj_* $(B)/tests $(filter-out $(B)/chipdb,$(wildcard $(B)/*))
