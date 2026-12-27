// A Millet target for LLVM, as a plugin: `llc -load` and `opt -load` get it
// from a library, so LLVM does not have to be built for it.
//
//   Millet.td   the operations, and the LLVM nodes they stand for
//   ISel.cpp    rewrites everything into nodes that Millet has; calls
//   Emit.cpp    prints `.gm`
//   Target.cpp  tells LLVM about it, and which passes to run
//
// LLVM turns a program into Millet operations on named values, and stops
// there: its scheduler and its register allocator do not run. There are no
// registers, and what goes where on the belt depends on the member of the
// family. That is what `mspec` is for.

#include "Millet.h"

#include "llvm/Analysis/LoopInfo.h"
#include "llvm/CodeGen/BasicTTIImpl.h"
#include "llvm/CodeGen/CodeGenTargetMachineImpl.h"
#include "llvm/CodeGen/Passes.h"
#include "llvm/CodeGen/TargetLoweringObjectFileImpl.h"
#include "llvm/CodeGen/TargetPassConfig.h"
#include "llvm/IR/Dominators.h"
#include "llvm/IR/LegacyPassManager.h"
#include "llvm/MC/MCAsmInfo.h"
#include "llvm/MC/MCInstrInfo.h"
#include "llvm/MC/MCRegisterInfo.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Transforms/Scalar.h"

#define DEBUG_TYPE "millet"
#define GET_REGINFO_MC_DESC
#include "MilletGenRegisterInfo.inc"
#define GET_REGINFO_TARGET_DESC
#include "MilletGenRegisterInfo.inc"
#define GET_INSTRINFO_MC_DESC
#define GET_INSTRINFO_CTOR_DTOR
#include "MilletGenInstrInfo.inc"
#define GET_SUBTARGETINFO_MC_DESC
#include "MilletGenSubtargetInfo.inc"
#define GET_SUBTARGETINFO_TARGET_DESC
#include "MilletGenSubtargetInfo.inc"
#define GET_SUBTARGETINFO_CTOR
#include "MilletGenSubtargetInfo.inc"

using namespace llvm;

const MCPhysReg *
MilletRegisterInfo::getCalleeSavedRegs(const MachineFunction *) const {
  static const MCPhysReg None[] = {0};
  return None;
}

BitVector MilletRegisterInfo::getReservedRegs(const MachineFunction &) const {
  BitVector R(getNumRegs());
  R.set(Millet::SP);
  return R;
}

MilletSubtarget::MilletSubtarget(const Triple &TT, StringRef CPU,
                                 StringRef Features, const TargetMachine &TM)
    : MilletGenSubtargetInfo(TT, CPU, CPU, Features), II(*this, RI),
      TL(TM, *this) {}

// To LLVM, a machine without a name has no library. Give it the one that
// others have.
void MilletSubtarget::initLibcallLoweringInfo(LibcallLoweringInfo &Info) const {
  RTLIB::RuntimeLibcallsInfo Usual(Triple("ve"));
  for (RTLIB::LibcallImpl I : RTLIB::libcall_impls())
    if (I != RTLIB::Unsupported && Usual.isAvailable(I))
      Info.setLibcallImpl(RTLIB::RuntimeLibcallsInfo::getLibcallFromImpl(I), I);
  // These are better done in place. LLVM likes to make a 128-bit product out of
  // code that computes one from its halves.
  for (RTLIB::Libcall Op : {RTLIB::SHL_I128, RTLIB::SRL_I128, RTLIB::SRA_I128,
                            RTLIB::MUL_I128})
    Info.setLibcallImpl(Op, RTLIB::Unsupported);
}

namespace {

// The same as riscv64: clang has no Millet, so mcc has it compile for that.
constexpr char Layout[] = "e-m:e-p:64:64-i64:64-i128:128-n32:64-S128";

// LLVM likes to replace each product of a loop's counter by one more counter.
// That is an addition in every iteration, and one more value that has to stay
// on the belt. It does not pay for a product that only some iterations need.
// So those get their factors from an `xor` with 0: LLVM does not look through
// that at first, and removes it later.
struct KeepProducts : FunctionPass {
  static char ID;
  KeepProducts() : FunctionPass(ID) {}
  StringRef getPassName() const override { return "Millet products"; }
  void getAnalysisUsage(AnalysisUsage &AU) const override {
    AU.addRequired<DominatorTreeWrapperPass>();
    AU.addRequired<LoopInfoWrapperPass>();
    AU.setPreservesCFG();
  }
  bool runOnFunction(Function &F) override {
    auto &DT = getAnalysis<DominatorTreeWrapperPass>().getDomTree();
    auto &LI = getAnalysis<LoopInfoWrapperPass>().getLoopInfo();
    bool Changed = false;
    for (BasicBlock &B : F) {
      const Loop *L = LI.getLoopFor(&B);
      const BasicBlock *End = L ? L->getLoopLatch() : nullptr;
      if (!End || DT.dominates(&B, End))
        continue;
      for (Instruction &I : B)
        if (I.getOpcode() == Instruction::Mul)
          for (Use &U : I.operands())
            if (!isa<Constant>(U)) {
              auto *Zero = Constant::getNullValue(I.getType());
              U = BinaryOperator::CreateXor(U, Zero, "", I.getIterator());
              Changed = true;
            }
    }
    return Changed;
  }
};
char KeepProducts::ID;

// The address of a label that no `goto *` leads to. A program can still have it
// in a table, and only a null pointer would be wrong there. LLVM has a number for
// each of the others by now.
struct DropLabels : ModulePass {
  static char ID;
  DropLabels() : ModulePass(ID) {}
  StringRef getPassName() const override { return "Millet labels"; }
  bool runOnModule(Module &M) override {
    auto *One = ConstantInt::get(Type::getInt64Ty(M.getContext()), 1);
    for (Function &F : M)
      for (BasicBlock &B : F)
        if (auto *A = BlockAddress::lookup(&B))
          A->replaceAllUsesWith(ConstantExpr::getIntToPtr(One, A->getType()));
    return true;
  }
};
char DropLabels::ID;

struct PassConfig : TargetPassConfig {
  PassConfig(TargetMachine &TM, PassManagerBase &PM)
      : TargetPassConfig(TM, PM) {}

  void addIRPasses() override {
    addPass(createLowerAtomicPass()); // there is one core
    addPass(createIndirectBrExpandPass());
    addPass(new DropLabels);
    if (getOptLevel() != CodeGenOptLevel::None)
      addPass(new KeepProducts);
    TargetPassConfig::addIRPasses();
  }

  bool addInstSelector() override {
    addPass(createMilletISel(*TM, getOptLevel()));
    return false;
  }

  // Only passes that keep the code in SSA form, which is what Emit.cpp takes.
  void addMachinePasses() override {
    if (getOptLevel() == CodeGenOptLevel::None)
      return;
    addPass(&OptimizePHIsLegacyID);
    addPass(&StackColoringLegacyID);
    addPass(&EarlyMachineLICMID);
    addPass(&MachineCSELegacyID);
    addPass(&MachineSinkingLegacyID);
    addPass(&DeadMachineInstructionElimID);
  }
};

// What LLVM's optimizer asks.
class CostModel final : public BasicTTIImplBase<CostModel> {
  using Base = BasicTTIImplBase<CostModel>;
  friend Base;
  const MilletSubtarget &ST;
  const TargetSubtargetInfo *getST() const { return &ST; }
  const TargetLoweringBase *getTLI() const { return &ST.TL; }

public:
  CostModel(const TargetMachine &TM, const MilletSubtarget &ST,
            const Function &F)
      : Base(&TM, F.getDataLayout()), ST(ST) {}

  // the quotient and the remainder of the same two numbers are one division
  bool hasDivRemOp(Type *T, bool) const override { return T->isIntegerTy(); }
};

struct Machine : CodeGenTargetMachineImpl {
  TargetLoweringObjectFileELF Sections; // not used, but LLVM asks for one
  MilletSubtarget ST;

  Machine(const Target &T, const Triple &TT, StringRef CPU, StringRef Features,
          const TargetOptions &Options, std::optional<Reloc::Model>,
          std::optional<CodeModel::Model> CM, CodeGenOptLevel OL, bool)
      : CodeGenTargetMachineImpl(T, Layout, TT, CPU, Features, Options,
                                 Reloc::Static,
                                 getEffectiveCodeModel(CM, CodeModel::Small),
                                 OL),
        ST(TT, CPU, Features, *this) {
    initAsmInfo();
  }

  // One for all: what clang says about riscv64 features does not matter.
  const TargetSubtargetInfo *getSubtargetImpl(const Function &) const override {
    return &ST;
  }
  TargetLoweringObjectFile *getObjFileLowering() const override {
    return const_cast<TargetLoweringObjectFileELF *>(&Sections);
  }
  TargetTransformInfo
  getTargetTransformInfo(const Function &F) const override {
    return TargetTransformInfo(std::make_unique<CostModel>(*this, ST, F));
  }
  MachineFunctionInfo *
  createMachineFunctionInfo(BumpPtrAllocator &A, const Function &F,
                            const TargetSubtargetInfo *STI) const override {
    return MilletFunctionInfo::create<MilletFunctionInfo>(A, F, STI);
  }
  TargetPassConfig *createPassConfig(PassManagerBase &PM) override {
    return new PassConfig(*this, PM);
  }
  bool addAsmPrinter(PassManagerBase &PM, raw_pwrite_stream &Out,
                     raw_pwrite_stream *, CodeGenFileType Type,
                     MCContext &) override {
    if (Type != CodeGenFileType::AssemblyFile)
      return true;
    PM.add(createMilletEmitter(Out));
    return false;
  }
};

struct AsmInfo : MCAsmInfo {
  AsmInfo() { CodePointerSize = 8; }
};

Target TheTarget;

struct Register {
  Register() {
    // LLVM's tools want a triple with a name that they know. This one was for
    // a target that is gone.
    TargetRegistry::RegisterTarget(
        TheTarget, "millet", "Millet, prints .gm for mspec", "Millet",
        [](Triple::ArchType A) { return A == Triple::renderscript64; });
    RegisterTargetMachine<Machine> TM(TheTarget);
    TargetRegistry::RegisterMCAsmInfo(
        TheTarget, [](const MCRegisterInfo &, const Triple &,
                      const MCTargetOptions &) -> MCAsmInfo * {
          return new AsmInfo;
        });
    TargetRegistry::RegisterMCInstrInfo(TheTarget, [] {
      auto *II = new MCInstrInfo;
      InitMilletMCInstrInfo(II);
      return II;
    });
    TargetRegistry::RegisterMCRegInfo(TheTarget, [](const Triple &) {
      auto *RI = new MCRegisterInfo;
      InitMilletMCRegisterInfo(RI, Millet::SP);
      return RI;
    });
    TargetRegistry::RegisterMCSubtargetInfo(
        TheTarget, [](const Triple &TT, StringRef CPU, StringRef Features) {
          return createMilletMCSubtargetInfoImpl(TT, CPU, CPU, Features);
        });
  }
} Registered;

} // namespace
