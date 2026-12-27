// Prints `.gm` code.
//
// There is not much left to do here. LLVM's blocks are EBBs, its registers are
// names, and what its PHIs say goes on the branches. Where a value waits until
// it is needed is up to `mspec`; so are bundles, the belt and the scratchpad.
// `mld` gives data their addresses.
//
// A function that needs memory of its own asks for it with `frame`. What is in
// there, from its lowest address: `Out` bytes for the arguments of the calls it
// makes, then its local variables. The stack pointer itself, at `@__sp`, only
// matters if there is an alloca().

#include "Millet.h"

#include "llvm/ADT/StringExtras.h"
#include "llvm/Analysis/ConstantFolding.h"
#include "llvm/CodeGen/MachineBranchProbabilityInfo.h"
#include "llvm/CodeGen/MachineConstantPool.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunctionPass.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/IR/Constants.h"
#include "llvm/IR/GlobalAlias.h"
#include "llvm/IR/Module.h"
#include <set>

using namespace llvm;

namespace {

// Other characters become `$` and two digits, so that no two names get the same.
std::string label(StringRef Name) {
  std::string S;
  for (unsigned char C : Name)
    if (isAlnum(C) || C == '_' || C == '.')
      S += C;
    else
      S += (Twine('$') + Twine(hexdigit(C >> 4, true)) +
            Twine(hexdigit(C & 15, true)))
               .str();
  return S;
}

std::string label(const GlobalValue *G) {
  return label(G->getName()); // doInitialization() has given it one
}

// The address of a symbol, or of what is Off bytes after it.
std::string address(const Twine &Name, int64_t Off) {
  return ("@" + Name + (Off > 0 ? "+" : "") + (Off ? Twine(Off) : "")).str();
}

class Printer {
  const MachineFunction &MF;
  const MachineFrameInfo &MFI;
  const MachineRegisterInfo &MRI;
  const MachineBranchProbabilityInfo &MBPI;
  const MilletFunctionInfo &Info;
  raw_ostream &OS;
  std::string Label;

  int64_t Out = 0, Total = 0;  // the frame
  std::vector<int64_t> Offset; // of each local variable
  unsigned Temps = 0;

public:
  Printer(const MachineFunction &MF, const MachineBranchProbabilityInfo &MBPI,
          raw_ostream &OS)
      : MF(MF), MFI(MF.getFrameInfo()), MRI(MF.getRegInfo()), MBPI(MBPI),
        Info(*MF.getInfo<MilletFunctionInfo>()), OS(OS),
        Label(label(&MF.getFunction())) {}

  void run() {
    layOutFrame();
    std::vector<std::string> Args;
    for (unsigned I = 0; I < Info.Args; I++)
      Args.push_back(("unused" + Twine(I)).str());
    for (const MachineBasicBlock &B : MF)
      for (const MachineInstr &MI : B)
        if (MI.getOpcode() == Millet::ARG)
          Args[MI.getOperand(1).getImm()] = name(MI.getOperand(0));
    OS << "\n.func " << Label << "(" << (Args.empty() ? "0" : join(Args, ", "))
       << ") -> " << Info.Results << "\n";
    if (needsFrame())
      OS << "    frame " << Total << " -> sp, old\n";
    for (const MachineBasicBlock &B : MF)
      block(B);
  }

private:
  // ---- values ---------------------------------------------------------------

  // Registers that hold the same have the same name.
  std::string name(Register R) const {
    const MachineInstr &Def = *MRI.getVRegDef(R);
    switch (Def.getOpcode()) {
    case TargetOpcode::COPY:
    case Millet::RESULT:
      return name(Def.getOperand(1).getReg());
    case Millet::GETSP:
      if (!MFI.hasVarSizedObjects())
        return "sp";
      break;
    case TargetOpcode::INLINEASM: { // out comes what went in
      unsigned Use, I = Def.findRegisterDefOperandIdx(R, nullptr);
      if (Def.isRegTiedToUseOperand(I, &Use))
        return name(Def.getOperand(Use).getReg());
    }
    }
    return ("t" + Twine(R.virtRegIndex())).str();
  }
  std::string name(const MachineOperand &Op) const {
    if (Op.isFI())
      return MFI.isFixedObjectIndex(Op.getIndex()) ? "old" : "sp";
    return name(Op.getReg());
  }
  template <class Range> std::string list(Range &&Ops) const {
    std::string S;
    ListSeparator Comma;
    for (const MachineOperand &Op : Ops)
      S += (StringRef(Comma) + "%" + name(Op)).str();
    return S;
  }

  std::string con(const Twine &N) {
    std::string X = ("x" + Twine(Temps++)).str();
    OS << "    con " << N << " -> " << X << "\n";
    return X;
  }

  std::string constant(const MachineOperand &Op) const {
    if (Op.isImm())
      return Twine(Op.getImm()).str();
    if (Op.isGlobal())
      return address(label(Op.getGlobal()), Op.getOffset());
    if (Op.isCPI())
      return address(".L" + Label + "." + Twine(Op.getIndex()), Op.getOffset());
    if (Op.isSymbol())
      return address(Op.getSymbolName(), 0);
    report_fatal_error("millet: a constant of an unknown kind");
  }

  // ---- the frame ------------------------------------------------------------

  void layOutFrame() {
    Out = alignTo(MFI.getMaxCallFrameSize(), 16);
    int64_t End = Out;
    Offset.resize(MFI.getObjectIndexEnd());
    for (int I = 0; I < MFI.getObjectIndexEnd(); I++) {
      if (MFI.isDeadObjectIndex(I) || MFI.isVariableSizedObjectIndex(I))
        continue;
      End = alignTo(End, MFI.getObjectAlign(I));
      Offset[I] = End;
      End += MFI.getObjectSize(I);
    }
    Total = alignTo(End, 16);
  }

  int64_t frameOffset(int FI) const {
    return MFI.isFixedObjectIndex(FI) ? MFI.getObjectOffset(FI) : Offset[FI];
  }

  bool needsFrame() const {
    if (Total || MFI.hasVarSizedObjects())
      return true;
    for (const MachineBasicBlock &B : MF)
      for (const MachineInstr &MI : B)
        if (MI.getOpcode() == Millet::GETSP ||
            any_of(MI.operands(), [](auto &Op) { return Op.isFI(); }))
          return true;
    return false;
  }

  // the address of the stack pointer
  std::string cell() {
    std::string Cell = ("x" + Twine(Temps++)).str();
    OS << "    con @__sp -> " << Cell << "\n";
    return Cell;
  }

  // ---- code -----------------------------------------------------------------

  void block(const MachineBasicBlock &B) {
    if (!B.isEntryBlock()) {
      OS << "\n.ebb " << ebb(B) << "(";
      ListSeparator Comma;
      for (const MachineInstr &MI : B.phis())
        OS << Comma << name(MI.getOperand(0));
      OS << (B.phis().empty() ? "0)\n" : ")\n");
    }
    const MachineInstr *If = nullptr;
    auto Next = std::next(B.getIterator());
    const MachineBasicBlock *To = Next == MF.end() ? nullptr : &*Next;
    for (const MachineInstr &MI : B)
      switch (MI.getOpcode()) {
      case Millet::BRT:
      case Millet::BRF:
        If = &MI;
        break;
      case Millet::BR:
        To = MI.getOperand(0).getMBB();
        break;
      default:
        instruction(MI);
        if (MI.isReturn() || MI.getOpcode() == Millet::HALT ||
            // exit()
            (MI.getOpcode() == Millet::SYS0 && !MI.getOperand(0).getImm()))
          return;
      }
    if (B.succ_empty() || !To) {
      OS << "    halt\n";
      return;
    }
    if (If && If->getOperand(1).getMBB() != To) {
      // the last one is for the way that it goes most of the time
      const MachineBasicBlock *Side = If->getOperand(1).getMBB();
      bool True = If->getOpcode() == Millet::BRT;
      if (MBPI.getEdgeProbability(&B, Side) > MBPI.getEdgeProbability(&B, To)) {
        std::swap(Side, To);
        True = !True;
      }
      OS << (True ? "    brt %" : "    brf %") << name(If->getOperand(0)) << ", "
         << edge(B, *Side) << "\n";
    }
    OS << "    br " << edge(B, *To) << "\n";
  }

  // `:` is in no name of a function
  std::string ebb(const MachineBasicBlock &B) const {
    return (Label + ":" + Twine(B.getNumber())).str();
  }

  std::string edge(const MachineBasicBlock &From, const MachineBasicBlock &To) {
    std::string S = ebb(To);
    const char *Comma = "(";
    for (const MachineInstr &MI : To.phis())
      for (unsigned I = 1; I < MI.getNumOperands(); I += 2)
        if (MI.getOperand(I + 1).getMBB() == &From) {
          S += Comma + ("%" + name(MI.getOperand(I)));
          Comma = ", ";
          break;
        }
    return *Comma == '(' ? S : S + ")";
  }

  void instruction(const MachineInstr &MI) {
    auto Op = [&](unsigned I) -> const MachineOperand & {
      return MI.getOperand(I);
    };
    // `base, offset`, for an offset that has Bits bits in the instruction
    auto Address = [&](unsigned I, unsigned Bits) {
      std::string Base = name(Op(I));
      int64_t Off = Op(I + 1).getImm();
      if (Op(I).isFI())
        Off += frameOffset(Op(I).getIndex());
      if (!isIntN(Bits, Off)) {
        std::string By = con(Twine(Off)), X = ("x" + Twine(Temps++)).str();
        OS << "    add %" << Base << ", %" << By << " -> " << X << "\n";
        Base = X;
        Off = 0;
      }
      return ("%" + Base + ", " + Twine(Off)).str();
    };
    switch (unsigned Opc = MI.getOpcode()) {
    case TargetOpcode::COPY:
    case TargetOpcode::PHI:
    case Millet::RESULT:
    case Millet::ARG:
    case Millet::CALLSTART:
    case Millet::CALLEND:
      return;
    case TargetOpcode::INLINEASM:
    case TargetOpcode::INLINEASM_BR:
      if (*Op(0).getSymbolName())
        reportFatalUsageError("inline assembly is not supported on millet");
      for (const MachineOperand &D : MI.all_defs())
        if (!D.isTied())
          OS << "    con 0 -> " << name(D) << "\n";
      return;
    case TargetOpcode::IMPLICIT_DEF:
      OS << "    con 0";
      break;
    case Millet::CON:
      OS << "    con " << constant(Op(1));
      break;
    case Millet::OUTSIZE:
      OS << "    con " << Out;
      break;
    case Millet::CALL1:
    case Millet::CALL2:
    case Millet::CALL3: {
      const MachineOperand &To = Op(MI.getNumExplicitDefs());
      if (To.isReg())
        OS << "    calli %" << name(To);
      else if (To.isGlobal() && To.getGlobal()->hasExternalWeakLinkage()) {
        std::string At = con(constant(To)); // 0 if there is none
        OS << "    calli %" << At;
      } else
        OS << "    call " << StringRef(constant(To)).drop_front();
      // the last one lands on b0
      SmallVector<MachineOperand, 4> Args(drop_begin(MI.explicit_uses()));
      if (!Args.empty())
        OS << ", " << list(reverse(Args));
      break;
    }
    case Millet::SYS0:
    case Millet::SYS1:
      OS << "    sys " << Op(MI.getNumExplicitDefs()).getImm();
      if (MI.getNumExplicitOperands() > MI.getNumExplicitDefs() + 1)
        OS << ", " << list(drop_begin(MI.explicit_uses()));
      break;
    case Millet::STORE: {
      std::string A = Address(1, 13);
      OS << "    store " << A << ", " << Op(3).getImm() << ", %" << name(Op(0));
      break;
    }
    case Millet::LOAD: {
      std::string A = Address(1, 11);
      OS << "    load " << A << ", " << Op(3).getImm()
         << (Op(4).getImm() ? ", sign, 3" : ", zero, 3");
      break;
    }
    case Millet::SETSP: {
      std::string Cell = cell();
      OS << "    store %" << Cell << ", 0, 8, %" << name(Op(0));
      break;
    }
    case Millet::GETSP: {
      if (!MFI.hasVarSizedObjects())
        return;
      std::string Cell = cell();
      OS << "    load %" << Cell << ", 0, 8, zero, 3";
      break;
    }
    case Millet::LEA: {
      std::string By = con(Twine(Op(2).getImm() + frameOffset(Op(1).getIndex())));
      OS << "    add %" << name(Op(1)) << ", %" << By;
      break;
    }
    case Millet::RETN:
      OS << "    retn " << list(MI.explicit_uses());
      break;
    default:
      if (MI.isMetaInstruction())
        return;
      OS << "    " << MF.getSubtarget().getInstrInfo()->getName(Opc).lower()
         << " " << list(MI.explicit_uses());
      // the shortest delay it can have; mspec makes it longer
      if (Opc == Millet::DIV || Opc == Millet::DIVU || Opc == Millet::REM ||
          Opc == Millet::REMU)
        OS << ", 4";
    }
    ListSeparator Comma;
    for (const MachineOperand &D : MI.all_defs())
      OS << (&D == &Op(0) ? " -> " : "") << Comma << name(D);
    OS << "\n";
  }
};

// ---- the module -----------------------------------------------------------

class Emitter : public MachineFunctionPass {
  raw_ostream &OS;

public:
  static char ID;
  explicit Emitter(raw_ostream &OS) : MachineFunctionPass(ID), OS(OS) {}
  StringRef getPassName() const override { return "Millet .gm printer"; }

  void getAnalysisUsage(AnalysisUsage &AU) const override {
    AU.addRequired<MachineBranchProbabilityInfoWrapperPass>();
    AU.setPreservesAll();
    MachineFunctionPass::getAnalysisUsage(AU);
  }

  bool doInitialization(Module &M) override {
    OS << "; Generated by LLVM's Millet target.\n";
    for (GlobalValue &G : M.global_values()) {
      if (!G.hasName())
        G.setName("unnamed");
    }
    for (GlobalValue &G : M.global_values()) {
      if (G.hasLocalLinkage())
        OS << ".local " << label(&G) << "\n";
      if (G.isWeakForLinker())
        OS << ".weak " << label(&G) << "\n";
      // C++ tells a virtual function from others by the lowest bit of a pointer
      if (auto *F = dyn_cast<Function>(&G);
          F && !F->isDeclarationForLinker() && F->getAlign() &&
          (F->hasAddressTaken() || !F->hasLocalLinkage()))
        OS << ".align " << label(F) << " " << F->getAlign()->value() << "\n";
      if (auto *A = dyn_cast<GlobalAlias>(&G)) {
        auto *To = dyn_cast<GlobalValue>(A->getAliasee()->stripPointerCasts());
        if (!To)
          reportFatalUsageError("an alias for a part of something is not "
                                "supported on millet");
        OS << ".alias " << label(A) << " " << label(To) << "\n";
      }
    }
    constructors(M);
    return true;
  }

  bool runOnMachineFunction(MachineFunction &MF) override {
    MF.getFrameInfo().computeMaxCallFrameSize(MF);
    auto &MBPI =
        getAnalysis<MachineBranchProbabilityInfoWrapperPass>().getMBPI();
    Printer(MF, MBPI, OS).run();
    auto &Pool = MF.getConstantPool()->getConstants();
    for (unsigned I = 0; I < Pool.size(); I++) {
      if (Pool[I].isMachineConstantPoolEntry())
        report_fatal_error("millet: a constant of an unknown kind");
      std::string Name =
          (".L" + label(&MF.getFunction()) + "." + Twine(I)).str();
      OS << "\n.local " << Name;
      data(Name, Pool[I].Val.ConstVal, Pool[I].Alignment, MF.getDataLayout());
    }
    return false;
  }

  bool doFinalization(Module &M) override {
    const DataLayout &DL = M.getDataLayout();
    for (const GlobalVariable &G : M.globals())
      if (!G.isDeclarationForLinker() && !G.getName().starts_with("llvm."))
        data(label(&G), G.getInitializer(), DL.getPreferredAlign(&G), DL);
    return false;
  }

private:
  // The data that is being printed: how many bytes there are so far, and how
  // many zeros at their end are not printed yet.
  uint64_t Pos = 0, Zeros = 0;

  void data(std::string Name, const Constant *Init, Align Al,
            const DataLayout &DL) {
    OS << "\n.data @" << Name << " " << Al.value() << "\n";
    Pos = Zeros = 0;
    value(Name, Init, DL);
    line(0);
  }

  // A line for the next Size bytes begins.
  raw_ostream &line(uint64_t Size) {
    if (Zeros)
      OS << "    .zero " << Zeros << "\n";
    Zeros = 0;
    Pos += Size;
    return OS;
  }

  void zeros(uint64_t N) {
    Pos += N;
    Zeros += N;
  }

  void value(StringRef Name, const Constant *C, const DataLayout &DL) {
    const uint64_t Start = Pos, Size = DL.getTypeAllocSize(C->getType());
    if (isa<ConstantFP, ConstantExpr>(C)) { // is it a number?
      auto *Int = Type::getIntNTy(C->getContext(), Size * 8);
      auto *N = ConstantFoldLoadFromConst(const_cast<Constant *>(C), Int, DL);
      C = isa_and_nonnull<ConstantInt>(N) ? N : C;
    }
    if (C->isNullValue() || isa<UndefValue>(C)) {
      zeros(Size);
    } else if (auto *I = dyn_cast<ConstantInt>(C)) {
      APInt V = I->getValue().zext(Size * 8);
      for (uint64_t At = 0, Width; At < Size; At += Width) {
        Width = bit_floor(std::min<uint64_t>(Size - At, 8));
        line(Width) << "    .u" << Width * 8 << " 0x"
                    << utohexstr(V.extractBitsAsZExtValue(Width * 8, At * 8),
                                 true)
                    << "\n";
      }
    } else if (auto *S = dyn_cast<ConstantDataSequential>(C)) {
      if (!S->isString(8)) {
        for (unsigned I = 0; I < S->getNumElements(); I++)
          value(Name, S->getElementAsConstant(I), DL);
        return;
      }
      StringRef Str = S->getRawDataValues().rtrim('\0');
      line(Str.size()) << "    .ascii \"";
      for (unsigned char C : Str)
        if (isPrint(C) && C != '"' && C != '\\')
          OS << C;
        else
          OS << "\\x" << hexdigit(C >> 4, true) << hexdigit(C & 15, true);
      OS << "\"\n";
      zeros(Size - Str.size());
    } else if (isa<ConstantAggregate>(C)) {
      auto *S = dyn_cast<StructType>(C->getType());
      for (unsigned I = 0; I < C->getNumOperands(); I++) {
        if (S) // there can be a gap
          zeros(Start + DL.getStructLayout(S)->getElementOffset(I) - Pos);
        value(Name, cast<Constant>(C->getOperand(I)), DL);
      }
      zeros(Start + Size - Pos);
    } else {
      GlobalValue *G;
      APInt Plus;
      if (Size != 8 ||
          !IsConstantOffsetFromGlobal(const_cast<Constant *>(C), G, Plus, DL))
        reportFatalUsageError("the initial value of " + Name +
                              " is of a kind that is not supported on millet");
      line(8) << "    .u64 " << address(label(G), Plus.getSExtValue()) << "\n";
    }
  }

  // What runs before main: constructors of C++ objects.
  void constructors(const Module &M) {
    auto *G = M.getNamedGlobal("llvm.global_ctors");
    if (auto *A = G ? dyn_cast<ConstantArray>(G->getInitializer()) : nullptr)
      for (const Use &U : A->operands()) {
        auto *S = cast<ConstantStruct>(U);
        auto *F = dyn_cast<Function>(S->getOperand(1)->stripPointerCasts());
        if (F)
          OS << ".init " << label(F) << " "
             << cast<ConstantInt>(S->getOperand(0))->getZExtValue() << "\n";
      }
    if (M.getNamedGlobal("llvm.global_dtors"))
      reportFatalUsageError("nothing runs after main() on millet, so a "
                            "function cannot be a destructor");
  }
};
char Emitter::ID;

} // namespace

FunctionPass *llvm::createMilletEmitter(raw_ostream &OS) {
  return new Emitter(OS);
}
