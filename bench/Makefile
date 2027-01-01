# Millet next to a RISC-V core: the same C programs, the same DRAM, clock by clock. docs/src/inside/riscv.md explains it.
#
#   make                 compile and run every program, and print the table
#   make PROGS="crc32 copy" STATS=--stats     only these, and where their clocks went
#   make MHZ=55,60       with other clocks than 50 MHz for Millet and the RISC-V core
#   make RV=fast         another RISC-V core: fast (a higher clock, but less per clock), single (one instruction per
#                        clock), direct (a data cache with only one place for each address)
#   make dram            check the DRAM of the simulations against the complete controller and Micron's chip (iverilog)
#   make fit             place and route both boards: how large they are, and how fast (docker, up to two hours)
#
# Needs Verilator, a JDK (17 or later) to generate the RISC-V core, and clang with lld, or GCC for RISC-V:
#   make RISCV_CC=riscv-none-elf-gcc

.NOTPARALLEL:                    # sbt cannot run twice in one directory; what takes long is parallel by itself
.DELETE_ON_ERROR:
.PHONY: all dram fit tools clean
RV    ?= dual
MHZ   ?= 50,50
PROGS ?=
STATS ?=
B     := build
HW    := ../hw

all: tools $(B)/obj_millet/Vtb_core $(B)/obj_$(RV)/Vtb_rv $(B)/embench/src $(B)/coremark/coremark.h
	./run.py --rv $(RV) --mhz $(MHZ) $(STATS) $(PROGS)

tools:
	cargo build --release --manifest-path ../Cargo.toml
	$(MAKE) -C ../cc llvm qbe

# ---- what is downloaded: always the same version, and none of it is kept in this repository ----

# $(call GET,<owner/repository>,<commit>,<directory>)
GET = mkdir -p $(3) && curl -sSfL https://github.com/$(1)/archive/$(2).tar.gz | tar -xz --strip-components 1 -C $(3)

$(B)/embench/src:                # GPL-3.0
	$(call GET,embench/embench-iot,09c2ed8c3b7008c95d08b038de4a3f6dc103ed70,$(B)/embench)
$(B)/coremark/coremark.h:
	$(call GET,eembc/coremark,96a71e474305e2ba177bcc5427a46f5429582bc8,$(B)/coremark)

VEX := $(B)/vexiiriscv
$(VEX)/.ok:
	$(call GET,SpinalHDL/VexiiRiscv,628629b82d4032db078b99da66b64d484de51042,$(VEX))
	$(call GET,SpinalHDL/SpinalHDL,d6adb711fdbb1bdb6c8a3db3ee3c836ac42cc40a,$(VEX)/ext/SpinalHDL)
	$(call GET,SpinalHDL/rvls,2b978b8393fc363a3efabbf686f28b14a8abcbc3,$(VEX)/ext/rvls)
	touch $@
$(B)/sbt/bin/sbt:
	mkdir -p $(B)
	curl -sSfL -o $(B)/sbt.tgz https://github.com/sbt/sbt/releases/download/v1.10.7/sbt-1.10.7.tgz
	echo "32c15233c636c233ee25a2c31879049db7021cfef70807c187515c39b96b0fe6  $(B)/sbt.tgz" | shasum -a 256 -c
	tar -xzf $(B)/sbt.tgz -C $(B)

# ---- the RISC-V core ----

# 16 KB of cache each for code and data, with lines of 64 bytes that come 16 bytes at a time: the data cache is as
# large as Millet's. The rest is what the authors recommend for speed, but nothing that makes the clock slower.
OPTS := --xlen 64 --with-rvm --reset-vector 0 --allow-bypass-from 0 --with-btb --with-ras --with-gshare \
	--relaxed-branch --relaxed-btb --with-lsu-bypass --div-radix 4 \
	--fetch-l1 --fetch-l1-sets 64 --fetch-l1-ways 4 --fetch-l1-mem-data-width-min 128 \
	--lsu-l1 --lsu-l1-mem-data-width-min 128 --lsu-l1-store-buffer-slots 4 --lsu-l1-store-buffer-ops 32 \
	--lsu-l1-refill-count 2 --lsu-l1-writeback-count 2 \
	--region base=0,size=10000000,main=1,exe=1 --region base=10000000,size=1000,main=0,exe=0
WAYS4 := --lsu-l1-sets 64 --lsu-l1-ways 4
DUAL  := --dual-issue --with-aligner-buffer --with-dispatcher-buffer
OPTS_dual   := $(WAYS4) $(DUAL) --with-late-alu
OPTS_fast   := $(WAYS4) $(DUAL) --relaxed-shift --relaxed-src --relaxed-div --relaxed-btb-hit
OPTS_single := $(WAYS4)
OPTS_direct := --lsu-l1-sets 256 --lsu-l1-ways 1 $(DUAL) --with-late-alu

# sbt keeps what it downloads in build/, too
SBT = ../sbt/bin/sbt -Dsbt.server.autostart=false $(foreach x,global.base boot.directory ivy.home coursier.home,-Dsbt.$(x)=$(abspath $(B))/sbt/$(x))
# yosys would make the data cache out of LUTs, because it is written byte by byte
.PRECIOUS: $(B)/%/VexiiRiscv.v
$(B)/%/VexiiRiscv.v: Makefile $(VEX)/.ok $(B)/sbt/bin/sbt
	cd $(VEX) && $(SBT) "runMain vexiiriscv.Generate $(OPTS) $(OPTS_$*)"
	mkdir -p $(@D)
	sed 's/^  reg \[7:0\] LsuL1Plugin_logic_banks_/  (* ram_style = "block" *) &/' $(VEX)/VexiiRiscv.v > $@

# ---- the simulations ----

DDR := build/UberDDR3-$(shell sed -n 's/^DDRREV := //p' $(HW)/Makefile)
DDROK := $(HW)/$(DDR)/.trefi-7000
$(DDROK):
	$(MAKE) -C $(HW) $(DDR)/.trefi-7000
DRAM := $(HW)/sim/dram_ctrl.sv $(HW)/$(DDR)/rtl/ddr3_controller.v
VFLAGS := --binary --timing -O3 -Wno-fatal -Wno-lint -Wno-style --default-language 1800-2017 --quiet -MAKEFLAGS OPT_FAST=-O2

MILLET := $(addprefix $(HW)/,rtl/millet_core.v rtl/alu.v rtl/divider.v rtl/dcache.v sim/tb_core.sv sim/trace.sv)
$(B)/obj_millet/Vtb_core: $(MILLET) $(HW)/sim/dram_ctrl.sv $(DDROK)
	mkdir -p $(B)
	verilator $(VFLAGS) -DDRAM_CTRL -GLOW=1 -GLW=6 --top-module tb_core $(MILLET) $(DRAM) --Mdir $(@D) -o $(@F)

RVSIM := rv/core.v rv/mem.v rv/tb_rv.sv
$(B)/obj_%/Vtb_rv: $(B)/%/VexiiRiscv.v $(RVSIM) $(HW)/sim/dram_ctrl.sv $(DDROK)
	verilator $(VFLAGS) --top-module tb_rv $(RVSIM) $< $(DRAM) --Mdir $(@D) -o $(@F)

# ---- is the DRAM right? ----

# The same random requests to dram_ctrl.sv and to the whole thing: controller, Xilinx' I/O cells, Micron's model of
# the chip. Every one has to be taken and answered at the same clock. The whole thing takes a minute per seed.
SEEDS ?= 1 2 3
$(B)/dram/Vtb_dram: tb_dram.sv $(HW)/sim/dram_ctrl.sv $(DDROK)
	mkdir -p $(B)
	verilator $(VFLAGS) --timescale 1ps/1ps --top-module tb_dram tb_dram.sv $(DRAM) --Mdir $(@D) -o $(@F)
$(B)/dram/real: tb_dram.sv $(DDROK)
	mkdir -p $(@D)
	cd $(HW) && iverilog -g2012 -DREAL -DNO_TEST_MODEL -DSIM_MODEL -s tb_dram -I sim/ddr -I $(DDR)/testbench \
	  -o $(abspath $@) $(abspath $<) $(DDR)/testbench/ddr3.sv $(DDR)/testbench/models/*.v \
	  $(DDR)/rtl/ddr3_top.v $(DDR)/rtl/ddr3_controller.v $(DDR)/rtl/ddr3_phy.v 2> $(CURDIR)/$(B)/dram/build.log
dram: $(B)/dram/Vtb_dram $(B)/dram/real
	@printf '%s\n' $(SEEDS) | xargs -P 4 -I{} ./dram.sh $(B)/dram {}

# ---- how large, how fast ----

fit: $(B)/$(RV)/VexiiRiscv.v
	$(MAKE) -C $(HW) fit P=../bench/$(B)/fit_millet CHPARAM="chparam -set CODE_AW 11 -set DRAM 0 millet_core; chparam -set LW 6 dcache;"
	$(MAKE) -C $(HW) fit P=../bench/$(B)/fit_$(RV) \
	  TOP="$(addprefix ../bench/,rv/core.v rv/mem.v rv/board.v $<) rtl/uart.v"

clean:
	rm -rf $(B)
