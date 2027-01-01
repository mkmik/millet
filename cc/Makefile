# Builds the C compiler for Millet:
#
#   make         all that mcc needs: the LLVM target, in build/, and the Rust tools
#   make test    the programs in tests/ and bench/, on this computer and on Millet
#   make bench   how fast the programs in bench/ are (MSIM=: msim's options)
#
#   make qbe, make test-qbe    the same for mcc --qbe
#
# qbe and cproc are not in this repository. The first `make qbe` fetches them.

QBE_URL      = https://c9x.me/compile/release/qbe-1.3.tar.xz
QBE_SHA256   = d587905d620dc5e1d2bfa7c2cc642b9b837aa89a3188c6e37b53d756cf66e320
CPROC_GIT    = https://github.com/michaelforney/cproc
CPROC_COMMIT = d1c53ddf56571573a7025324c8dd5c6d547a4d1f

# The LLVM target is for this version, and links to an LLVM that is installed.
LLVM_VERSION = 22
LLVM_CONFIG  = $(firstword $(wildcard \
	/opt/homebrew/opt/llvm@$(LLVM_VERSION)/bin/llvm-config \
	/usr/lib/llvm-$(LLVM_VERSION)/bin/llvm-config) llvm-config)

.PHONY: all llvm test bench qbe test-qbe rust clean
all: llvm
llvm: build/llvm/Millet.so rust
qbe: build/qbe/qbe build/cproc/cproc-qbe rust

rust:
	cd .. && cargo build --release -p millet-asm -p millet-sim

test: llvm
	for option in -O0 -O1 -O2 -O3 -Os -Oz --no-lto; do \
		echo "$$option"; ./run_tests.sh $$option || exit; \
	done

test-qbe: qbe
	./run_tests.sh --qbe

# another memory: make bench MSIM="--cache 16k,1 --mem-latency 60"
MSIM = --cache 32k
bench: llvm
	@for f in bench/*.c; do \
	  echo "== $$f" && ./mcc -o build/bench.mimg $$f && \
	  ../target/release/msim $(MSIM) build/bench.mimg || exit 1; \
	done

clean:
	rm -rf build

build/llvm/bin:
	@case $$($(LLVM_CONFIG) --version) in $(LLVM_VERSION).*) ;; \
	*) echo "This needs LLVM $(LLVM_VERSION): make llvm LLVM_CONFIG=.../bin/llvm-config"; exit 1 ;; esac
	mkdir -p build/llvm && ln -sfn $$($(LLVM_CONFIG) --bindir) $@

GENERATED = RegisterInfo InstrInfo SubtargetInfo DAGISel
build/llvm/MilletGenRegisterInfo.inc: GEN = register-info
build/llvm/MilletGenInstrInfo.inc: GEN = instr-info
build/llvm/MilletGenSubtargetInfo.inc: GEN = subtarget
build/llvm/MilletGenDAGISel.inc: GEN = dag-isel
build/llvm/MilletGen%.inc: llvm/Millet.td | build/llvm/bin
	build/llvm/bin/llvm-tblgen -gen-$(GEN) -I $$($(LLVM_CONFIG) --includedir) -o $@ $<

build/llvm/%.o: llvm/%.cpp llvm/Millet.h $(GENERATED:%=build/llvm/MilletGen%.inc)
	$(CXX) $$($(LLVM_CONFIG) --cxxflags) -O2 -fPIC -Wall -Ibuild/llvm -c -o $@ $<

# what it needs from LLVM is in the program that loads it
build/llvm/Millet.so: build/llvm/Target.o build/llvm/ISel.o build/llvm/Emit.o
	$(CXX) -shared $(if $(filter Darwin,$(shell uname)),-undefined dynamic_lookup) -o $@ $^

build/qbe/.fetched: qbe/qbe.patch
	rm -rf build/qbe && mkdir -p build/qbe
	curl -fsSL -o build/qbe.tar.xz $(QBE_URL)
	echo "$(QBE_SHA256)  build/qbe.tar.xz" | shasum -a 256 -c -
	tar -xJf build/qbe.tar.xz -C build/qbe --strip-components 1
	patch -d build/qbe -p1 < qbe/qbe.patch
	touch $@

build/qbe/qbe: build/qbe/.fetched $(wildcard qbe/millet/*.[ch])
	mkdir -p build/qbe/millet && cp qbe/millet/*.[ch] build/qbe/millet
	$(MAKE) -C build/qbe qbe CFLAGS="-std=c99 -O2 -w"

build/cproc/cproc-qbe: cproc.patch
	rm -rf build/cproc && git init -q build/cproc
	git -C build/cproc fetch -q --depth 1 $(CPROC_GIT) $(CPROC_COMMIT)
	git -C build/cproc checkout -q FETCH_HEAD
	patch -d build/cproc -p1 < cproc.patch
	$(MAKE) -C build/cproc ./cproc-qbe CC=cc CFLAGS="-std=c11 -O2 -w"
