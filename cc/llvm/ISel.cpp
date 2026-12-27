// Instruction selection: turns LLVM's code, one block at a time, into
// operations that Millet has.
//
// All of Millet's operations work on 64 bits, so i64 is the only type LLVM
// may use. It turns smaller numbers into i64 by itself, and extends them only
// where the upper bits matter. Millet has no instruction to extend a number,
// it takes two shifts; much of what is written here by hand is about saving
// one of them. Floating point becomes calls to a library (`__adddf3`).
//
// The calling convention is the one of qbe's Millet target (qbe/millet/abi.c):
//
// - The first three arguments go on the belt. The rest, and everything after
//   the `...` of a variadic call, go in memory: eight bytes each, the first
//   one where the caller's stack pointer points.
// - A function returns one to three values, 0 if it has none to return. An
//   indirect call has to know that number without knowing the function, and C
//   programs like to mix up `void` and `int`.
// - A call to __sysN is not a call: it is the instruction `sys N`.
// - The belt and the scratchpad are private to a call, so there is nothing to
//   save. The stack pointer is in memory; Emit.cpp has more about it.

#include "Millet.h"

#include "llvm/CodeGen/CallingConvLower.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/SelectionDAGISel.h"

using namespace llvm;

namespace MilletISD {
enum NodeType : unsigned {
  FIRST_NUMBER = ISD::BUILTIN_OP_END,
  ADDR,    // the address of a symbol
  ARG,     // argument number n
  CALL,    // chain, function, arguments
  RESULT,  // chain, one of the values of a call
  SYS,     // chain, code, what it reads
  RETN,    // chain, results
  GETSP,   // chain
  SETSP,   // chain, value
  OUTSIZE, // see Millet.td
};
}

const char *MilletLowering::getTargetNodeName(unsigned Op) const {
  static const char *const Names[] = {
      "MilletISD::ADDR", "MilletISD::ARG",   "MilletISD::CALL",
      "MilletISD::RESULT", "MilletISD::SYS",   "MilletISD::RETN",
      "MilletISD::GETSP", "MilletISD::SETSP", "MilletISD::OUTSIZE"};
  unsigned N = Op - MilletISD::ADDR;
  return N < std::size(Names) ? Names[N] : nullptr;
}

MilletLowering::MilletLowering(const TargetMachine &TM,
                               const TargetSubtargetInfo &ST)
    : TargetLowering(TM, ST) {
  addRegisterClass(MVT::i64, &Millet::BeltRegClass);
  computeRegisterProperties(ST.getRegisterInfo());
  setBooleanContents(ZeroOrOneBooleanContent);
  // mspec finds the order that counts. With another one here, LLVM can take
  // forever for a block with many calls: to keep the arguments of two calls
  // apart, it follows all ways through the loads and stores before them.
  setSchedulingPreference(Sched::Source);

  // LLVM writes these with the operations that Millet has.
  // ponytail: a switch becomes a tree of branches. `bri` and a table of EBBs
  // would be faster for a big one, but all its targets have to take the same
  // values from the belt.
  for (unsigned Op :
       {ISD::SIGN_EXTEND_INREG, ISD::ROTL, ISD::ROTR, ISD::BSWAP, ISD::CTPOP,
        ISD::CTLZ, ISD::CTTZ, ISD::CTLZ_ZERO_UNDEF, ISD::CTTZ_ZERO_UNDEF,
        ISD::MULHS, ISD::MULHU, ISD::SMUL_LOHI, ISD::UMUL_LOHI,
        ISD::SHL_PARTS, ISD::SRA_PARTS, ISD::SRL_PARTS, ISD::SELECT_CC,
        ISD::BR_CC})
    setOperationAction(Op, MVT::i64, Expand);
  for (MVT VT : {MVT::i1, MVT::i8, MVT::i16, MVT::i32})
    setOperationAction(ISD::SIGN_EXTEND_INREG, VT, Expand);
  for (unsigned Op : {ISD::BR_JT, ISD::BRIND, ISD::VAARG, ISD::VACOPY,
                      ISD::VAEND})
    setOperationAction(Op, MVT::Other, Expand);
  setCondCodeAction({ISD::SETGT, ISD::SETGE, ISD::SETUGT, ISD::SETUGE},
                    MVT::i64, Expand);
  for (unsigned Ext : {ISD::EXTLOAD, ISD::ZEXTLOAD, ISD::SEXTLOAD})
    setLoadExtAction(Ext, MVT::i64, MVT::i1, Promote);

  for (unsigned Op : {ISD::GlobalAddress, ISD::GlobalTLSAddress,
                      ISD::ConstantPool, ISD::DYNAMIC_STACKALLOC})
    setOperationAction(Op, MVT::i64, Custom);
  for (unsigned Op : {ISD::VASTART, ISD::STACKSAVE, ISD::STACKRESTORE})
    setOperationAction(Op, MVT::Other, Custom);
  setTargetDAGCombine(ISD::SETCC);
}

bool MilletLowering::isLegalAddressingMode(const DataLayout &,
                                           const AddrMode &AM, Type *,
                                           unsigned, Instruction *I) const {
  if (AM.BaseGV || AM.ScalableOffset || AM.Scale > 1 ||
      (AM.Scale && AM.HasBaseReg))
    return false;
  return isa_and_nonnull<StoreInst>(I) ? isInt<13>(AM.BaseOffs)
                                       : isInt<11>(AM.BaseOffs);
}

bool MilletLowering::isDesirableToCommuteWithShift(const SDNode *N,
                                                   CombineLevel) const {
  SDValue X = N->getOperand(0);
  auto *By = dyn_cast<ConstantSDNode>(N->getOperand(1));
  auto *C = X.getNumOperands() == 2 ? dyn_cast<ConstantSDNode>(X.getOperand(1))
                                    : nullptr;
  return !By || !C || !isInt<24>(C->getSExtValue()) ||
         isInt<24>(C->getSExtValue() << By->getZExtValue());
}

SDValue MilletLowering::LowerOperation(SDValue Op, SelectionDAG &DAG) const {
  SDLoc DL(Op);
  MachineFunction &MF = DAG.getMachineFunction();
  auto Addr = [&](SDValue Target) {
    return DAG.getNode(MilletISD::ADDR, DL, MVT::i64, Target);
  };
  auto GetSP = [&](SDValue Chain) {
    return DAG.getNode(MilletISD::GETSP, DL, {MVT::i64, MVT::Other}, Chain);
  };
  // Not between a call and the arguments that it has on the stack. LLVM keeps
  // what looks like two calls apart.
  auto SetSP = [&](SDValue Chain, SDValue To) {
    Chain = DAG.getCALLSEQ_START(Chain, 0, 0, DL);
    Chain = DAG.getNode(MilletISD::SETSP, DL, MVT::Other, Chain, To);
    return DAG.getCALLSEQ_END(Chain, 0, 0, SDValue(), DL);
  };
  switch (Op.getOpcode()) {
  case ISD::GlobalAddress:
  case ISD::GlobalTLSAddress: { // there is one thread
    auto *G = cast<GlobalAddressSDNode>(Op);
    return Addr(DAG.getTargetGlobalAddress(G->getGlobal(), DL, MVT::i64,
                                           G->getOffset()));
  }
  case ISD::ConstantPool: {
    auto *C = cast<ConstantPoolSDNode>(Op);
    return Addr(DAG.getTargetConstantPool(C->getConstVal(), MVT::i64,
                                          C->getAlign(), C->getOffset()));
  }
  case ISD::VASTART: {
    int FI = MF.getInfo<MilletFunctionInfo>()->VarArgs;
    return DAG.getStore(
        Op.getOperand(0), DL, DAG.getFrameIndex(FI, MVT::i64),
        Op.getOperand(1),
        MachinePointerInfo(cast<SrcValueSDNode>(Op.getOperand(2))->getValue()));
  }
  case ISD::DYNAMIC_STACKALLOC: {
    SDValue SP = GetSP(Op.getOperand(0));
    uint64_t Al = std::max<uint64_t>(Op.getConstantOperandVal(2), 16);
    // below it is the place for the arguments of calls
    SDValue Out = DAG.getNode(MilletISD::OUTSIZE, DL, MVT::i64);
    SDValue P = DAG.getNode(ISD::ADD, DL, MVT::i64, SP, Out);
    P = DAG.getNode(ISD::SUB, DL, MVT::i64, P, Op.getOperand(1));
    P = DAG.getNode(ISD::AND, DL, MVT::i64, P,
                    DAG.getSignedConstant(-Al, DL, MVT::i64));
    SDValue New = DAG.getNode(ISD::SUB, DL, MVT::i64, P, Out);
    return DAG.getMergeValues({P, SetSP(SP.getValue(1), New)}, DL);
  }
  case ISD::STACKSAVE:
    return GetSP(Op.getOperand(0));
  case ISD::STACKRESTORE:
    return SetSP(Op.getOperand(0), Op.getOperand(1));
  }
  // LLVM asks for some operations even though nobody said they are there
  reportFatalUsageError(Twine(Op->getOperationName(&DAG)) +
                        " is not supported on millet");
}

// Millet has no inline assembly. But one without any text is how a program
// hides a value from LLVM, and that needs places for its operands.
std::pair<unsigned, const TargetRegisterClass *>
MilletLowering::getRegForInlineAsmConstraint(const TargetRegisterInfo *,
                                             StringRef Constraint, MVT) const {
  return {0, Constraint == "r" ? &Millet::BeltRegClass : nullptr};
}

// A comparison of two numbers that have to be sign-extended first gives the
// same result in the upper half: one shift each instead of two.
SDValue MilletLowering::PerformDAGCombine(SDNode *N,
                                          DAGCombinerInfo &DCI) const {
  SelectionDAG &DAG = DCI.DAG;
  if (N->getOpcode() != ISD::SETCC || N->getOperand(0).getValueType() != MVT::i64)
    return SDValue();
  // by how much this one is shifted there and back
  auto Extended = [](SDValue V) -> uint64_t {
    if (V.getOpcode() != ISD::SRA || V.getOperand(0).getOpcode() != ISD::SHL ||
        V.getOperand(1) != V.getOperand(0).getOperand(1) || !V.hasOneUse())
      return 0;
    auto *C = dyn_cast<ConstantSDNode>(V.getOperand(1));
    return C ? C->getZExtValue() : 0;
  };
  uint64_t By = std::max(Extended(N->getOperand(0)), Extended(N->getOperand(1)));
  if (!By)
    return SDValue();
  SDLoc DL(N);
  SDValue Ops[2];
  for (unsigned I : {0, 1}) {
    SDValue V = N->getOperand(I);
    if (Extended(V) == By)
      Ops[I] = V.getOperand(0);
    else if (DAG.ComputeNumSignBits(V) > By)
      Ops[I] = DAG.getNode(ISD::SHL, DL, MVT::i64, V,
                           DAG.getConstant(By, DL, MVT::i64));
    else
      return SDValue();
  }
  return DAG.getSetCC(DL, N->getValueType(0), Ops[0], Ops[1],
                      cast<CondCodeSDNode>(N->getOperand(2))->get());
}

// ---- calls ----------------------------------------------------------------

static bool place(unsigned N, MVT VT, MVT LocVT, CCValAssign::LocInfo Info,
                  ISD::ArgFlagsTy Flags, Type *, CCState &State) {
  if (Flags.isByVal())
    reportFatalUsageError("byval arguments are not supported on millet");
  static const MCPhysReg Belt[MaxArgs] = {Millet::A0, Millet::A1, Millet::A2};
  if (!Flags.isVarArg())
    if (MCRegister R = State.AllocateReg(Belt)) {
      State.addLoc(CCValAssign::getReg(N, VT, R, LocVT, Info));
      return false;
    }
  // va_arg() skips to a multiple of 16 for a 16-byte number
  Align Al = std::max(Align(8), Flags.getNonZeroOrigAlign());
  int64_t Off = State.AllocateStack(8, std::min(Al, Align(16)));
  State.addLoc(CCValAssign::getMem(N, VT, Off, LocVT, Info));
  return false;
}

SDValue MilletLowering::LowerFormalArguments(
    SDValue Chain, CallingConv::ID CC, bool VarArg,
    const SmallVectorImpl<ISD::InputArg> &Ins, const SDLoc &DL,
    SelectionDAG &DAG, SmallVectorImpl<SDValue> &InVals) const {
  MachineFunction &MF = DAG.getMachineFunction();
  auto *Info = MF.getInfo<MilletFunctionInfo>();
  SmallVector<CCValAssign, 8> Locs;
  CCState State(CC, VarArg, MF, Locs, *DAG.getContext());
  State.AnalyzeFormalArguments(Ins, place);
  for (const CCValAssign &L : Locs) {
    if (L.isRegLoc()) {
      InVals.push_back(
          DAG.getNode(MilletISD::ARG, DL, MVT::i64,
                      DAG.getTargetConstant(Info->Args++, DL, MVT::i32)));
      continue;
    }
    int FI = MF.getFrameInfo().CreateFixedObject(8, L.getLocMemOffset(), true);
    InVals.push_back(DAG.getLoad(MVT::i64, DL, Chain,
                                 DAG.getFrameIndex(FI, MVT::i64),
                                 MachinePointerInfo::getFixedStack(MF, FI)));
  }
  if (VarArg)
    Info->VarArgs =
        MF.getFrameInfo().CreateFixedObject(8, State.getStackSize(), true);
  // a function that never returns has no `retn` that would say it
  const Function &F = MF.getFunction();
  SmallVector<ISD::OutputArg, 4> Outs;
  GetReturnInfo(CC, F.getReturnType(), F.getAttributes(), Outs, *this,
                DAG.getDataLayout());
  if (!Outs.empty() && Outs.size() <= MaxArgs)
    Info->Results = Outs.size();
  return Chain;
}

// N if a call to this is `sys N`
static int sysCode(SDValue Callee) {
  StringRef Name;
  if (auto *G = dyn_cast<GlobalAddressSDNode>(Callee))
    Name = G->getGlobal()->getName();
  else if (auto *E = dyn_cast<ExternalSymbolSDNode>(Callee))
    Name = E->getSymbol();
  int N;
  if (Name.consume_front("__sys") && !Name.getAsInteger(10, N) && N <= 6)
    return N;
  return -1;
}

SDValue MilletLowering::LowerCall(CallLoweringInfo &CLI,
                                  SmallVectorImpl<SDValue> &InVals) const {
  SelectionDAG &DAG = CLI.DAG;
  MachineFunction &MF = DAG.getMachineFunction();
  const SDLoc &DL = CLI.DL;
  if (CLI.CB && CLI.CB->isMustTailCall())
    reportFatalUsageError("a `musttail` call is not supported on millet");
  SDValue Chain = CLI.Chain, Callee = CLI.Callee;
  CLI.IsTailCall = false;

  SmallVector<CCValAssign, 8> Locs;
  CCState State(CLI.CallConv, CLI.IsVarArg, MF, Locs, *DAG.getContext());
  State.AnalyzeCallOperands(CLI.Outs, place);
  SmallVector<SDValue, 8> Ops = {Chain, Callee};

  uint64_t Size = State.getStackSize();
  if (Size) {
    Chain = DAG.getCALLSEQ_START(Chain, Size, 0, DL);
    SDValue SP =
        DAG.getNode(MilletISD::GETSP, DL, {MVT::i64, MVT::Other}, Chain);
    SmallVector<SDValue, 8> Stores;
    for (const CCValAssign &L : Locs)
      if (L.isMemLoc())
        Stores.push_back(DAG.getStore(
            SP.getValue(1), DL, CLI.OutVals[L.getValNo()],
            DAG.getMemBasePlusOffset(
                SP, TypeSize::getFixed(L.getLocMemOffset()), DL),
            MachinePointerInfo::getStack(MF, L.getLocMemOffset())));
    Ops[0] = DAG.getNode(ISD::TokenFactor, DL, MVT::Other, Stores);
  }
  for (const CCValAssign &L : Locs)
    if (L.isRegLoc())
      Ops.push_back(CLI.OutVals[L.getValNo()]);

  unsigned Node = MilletISD::CALL, Results = std::max<size_t>(CLI.Ins.size(), 1);
  if (int Code = sysCode(Callee); Code >= 0) {
    static const uint8_t Reads[] = {1, 3, 3, 0, 1, 0, 0};
    static const uint8_t Drops[] = {0, 1, 1, 1, 0, 1, 0};
    if (Ops.size() - 2 != Reads[Code] || CLI.Ins.size() > Drops[Code])
      reportFatalUsageError("a call to __sys" + Twine(Code) +
                            " that is not as in <millet.h>");
    Node = MilletISD::SYS;
    Results = Drops[Code];
    Ops[1] = DAG.getTargetConstant(Code, DL, MVT::i32);
  } else if (auto *G = dyn_cast<GlobalAddressSDNode>(Callee))
    Ops[1] = DAG.getTargetGlobalAddress(G->getGlobal(), DL, MVT::i64,
                                        G->getOffset());
  else if (auto *E = dyn_cast<ExternalSymbolSDNode>(Callee))
    Ops[1] = DAG.getTargetExternalSymbol(E->getSymbol(), MVT::i64);

  SmallVector<EVT, 4> VTs(Results, MVT::i64);
  VTs.push_back(MVT::Other);
  SDValue Call = DAG.getNode(Node, DL, VTs, Ops);
  Chain = Call.getValue(Results);
  if (Size)
    Chain = DAG.getCALLSEQ_END(Chain, Size, 0, SDValue(), DL);
  for (unsigned I = 0; I < CLI.Ins.size(); I++) {
    InVals.push_back(Call.getValue(I));
    if (Size) {
      InVals[I] = DAG.getNode(MilletISD::RESULT, DL,
                              DAG.getVTList(MVT::i64, MVT::Other), Chain,
                              InVals[I]);
      Chain = InVals[I].getValue(1);
    }
  }
  return Chain;
}

// If not, LLVM passes the address of some room for the result.
bool MilletLowering::CanLowerReturn(CallingConv::ID, MachineFunction &, bool,
                                    const SmallVectorImpl<ISD::OutputArg> &Outs,
                                    LLVMContext &, const Type *) const {
  return Outs.size() <= MaxArgs;
}

SDValue
MilletLowering::LowerReturn(SDValue Chain, CallingConv::ID, bool,
                            const SmallVectorImpl<ISD::OutputArg> &,
                            const SmallVectorImpl<SDValue> &OutVals,
                            const SDLoc &DL, SelectionDAG &DAG) const {
  SmallVector<SDValue, 4> Ops = {Chain};
  Ops.append(OutVals.begin(), OutVals.end());
  if (OutVals.empty())
    Ops.push_back(DAG.getConstant(0, DL, MVT::i64));
  return DAG.getNode(MilletISD::RETN, DL, MVT::Other, Ops);
}

// ---- selection ------------------------------------------------------------

namespace {

struct DAGToDAG : SelectionDAGISel {
  using SelectionDAGISel::SelectionDAGISel;

  // `con` has 24 bits.
  SDValue number(int64_t N, const SDLoc &DL) {
    auto Con = [&](SDValue C) {
      return SDValue(CurDAG->getMachineNode(Millet::CON, DL, MVT::i64, C), 0);
    };
    auto Short = [&](int64_t N) {
      return Con(CurDAG->getSignedTargetConstant(N, DL, MVT::i64));
    };
    auto Shift = [&](unsigned Op, int64_t Of, int By) {
      return SDValue(
          CurDAG->getMachineNode(Op, DL, MVT::i64, Short(Of), Short(By)), 0);
    };
    if (isInt<24>(N))
      return Short(N);
    unsigned Zeros = countr_zero(uint64_t(N));
    // most times there is a 32 on the belt
    if (Zeros >= 32 && isInt<24>(N >> 32))
      return Shift(Millet::SHL, N >> 32, 32);
    if (isInt<24>(N >> Zeros))
      return Shift(Millet::SHL, N >> Zeros, Zeros);
    if (isMask_64(N))
      return Shift(Millet::SHR, -1, countl_zero(uint64_t(N)));
    // a longer one comes from memory
    auto Imm = [&](int64_t N) {
      return CurDAG->getTargetConstant(N, DL, MVT::i32);
    };
    SDValue At = CurDAG->getTargetConstantPool(
        ConstantInt::getSigned(Type::getInt64Ty(*CurDAG->getContext()), N),
        MVT::i64, Align(8));
    MachineSDNode *Load = CurDAG->getMachineNode(
        Millet::LOAD, DL, MVT::i64,
        {Con(At), CurDAG->getTargetConstant(0, DL, MVT::i64), Imm(8), Imm(0)});
    CurDAG->setNodeMemRefs(
        Load, {MF->getMachineMemOperand(
                  MachinePointerInfo::getConstantPool(*MF),
                  MachineMemOperand::MOLoad | MachineMemOperand::MOInvariant |
                      MachineMemOperand::MODereferenceable,
                  8, Align(8))});
    return SDValue(Load, 0);
  }

  // `con` can have a symbol's address plus this. The address takes some of its
  // 24 bits, too.
  static bool fits(int64_t Off) { return isInt<22>(Off); }

  // `base, offset`, for the offset field of a load (11 bits) or a store (13)
  template <unsigned Bits>
  bool selectAddr(SDValue N, SDValue &Base, SDValue &Offset) {
    int64_t Off = 0, Rest = 0;
    if (CurDAG->isBaseWithConstantOffset(N)) {
      int64_t All = cast<ConstantSDNode>(N.getOperand(1))->getSExtValue();
      Off = SignExtend64<Bits>(All);
      Rest = All - Off;
      // the other fields of a struct can use the same sum
      if (!Rest || (N.getOperand(0).getOpcode() != ISD::FrameIndex &&
                    isInt<24>(Rest)))
        N = N.getOperand(0);
      else
        Off = Rest = 0;
    }
    Base = N;
    if (Rest) {
      SDLoc DL(N);
      auto *G = N.getOpcode() == MilletISD::ADDR
                    ? dyn_cast<GlobalAddressSDNode>(N.getOperand(0))
                    : nullptr;
      if (G && fits(G->getOffset() + Rest))
        Base = SDValue(CurDAG->getMachineNode(
                           Millet::CON, DL, MVT::i64,
                           CurDAG->getTargetGlobalAddress(
                               G->getGlobal(), DL, MVT::i64,
                               G->getOffset() + Rest)),
                       0);
      else
        Base = SDValue(CurDAG->getMachineNode(Millet::ADD, DL, MVT::i64, N,
                                              number(Rest, DL)),
                       0);
    }
    if (auto *FI = dyn_cast<FrameIndexSDNode>(N))
      Base = CurDAG->getTargetFrameIndex(FI->getIndex(), MVT::i64);
    Offset = CurDAG->getSignedTargetConstant(Off, SDLoc(N), MVT::i64);
    return true;
  }

  // N = (X << Left) >> Right
  void shifts(SDNode *N, SDValue X, unsigned Left, unsigned Op,
              unsigned Right) {
    SDLoc DL(N);
    if (Left)
      X = SDValue(CurDAG->getMachineNode(Millet::SHL, DL, MVT::i64, X,
                                         number(Left, DL)),
                  0);
    CurDAG->SelectNodeTo(N, Op, MVT::i64, X, number(Right, DL));
  }

  // A mask that is too long for `con`, and the shifts around it. Returns
  // false if they are not worth it.
  bool selectMask(SDNode *N) {
    auto *C = dyn_cast<ConstantSDNode>(N->getOperand(1));
    unsigned Low, Len;
    if (!C || isInt<24>(C->getSExtValue()) ||
        !isShiftedMask_64(C->getZExtValue(), Low, Len))
      return false;
    SDValue X = N->getOperand(0);
    uint64_t By = 0;
    bool Shifted = (X.getOpcode() == ISD::SHL || X.getOpcode() == ISD::SRL) &&
                   isa<ConstantSDNode>(X.getOperand(1));
    if (Shifted)
      By = X.getConstantOperandVal(1);
    if (Low == 0 && Shifted && X.getOpcode() == ISD::SRL && By + Len <= 64)
      shifts(N, X.getOperand(0), 64 - Len - By, Millet::SHR, 64 - Len);
    else if (Low == 0)
      shifts(N, X, 64 - Len, Millet::SHR, 64 - Len);
    else if (Shifted && X.getOpcode() == ISD::SHL && By == Low)
      shifts(N, X.getOperand(0), 64 - Len, Millet::SHR, 64 - Len - Low);
    else
      return false;
    return true;
  }

  // An array index: the shift is part of the extension.
  bool selectIndex(SDNode *N) {
    SDValue X = N->getOperand(0);
    if (X.getOpcode() != ISD::SRA || X.getOperand(0).getOpcode() != ISD::SHL ||
        X.getOperand(1) != X.getOperand(0).getOperand(1))
      return false;
    auto *By = dyn_cast<ConstantSDNode>(N->getOperand(1));
    auto *Ext = dyn_cast<ConstantSDNode>(X.getOperand(1));
    if (!By || !Ext || By->getZExtValue() >= Ext->getZExtValue())
      return false;
    shifts(N, X.getOperand(0).getOperand(0), Ext->getZExtValue(), Millet::SAR,
           Ext->getZExtValue() - By->getZExtValue());
    return true;
  }

  // a symbol or a local variable, plus a constant
  bool selectSum(SDNode *N) {
    if (!CurDAG->isBaseWithConstantOffset(SDValue(N, 0)))
      return false;
    int64_t Off = cast<ConstantSDNode>(N->getOperand(1))->getSExtValue();
    SDValue X = N->getOperand(0);
    SDLoc DL(N);
    if (auto *FI = dyn_cast<FrameIndexSDNode>(X)) {
      CurDAG->SelectNodeTo(
          N, Millet::LEA, MVT::i64,
          CurDAG->getTargetFrameIndex(FI->getIndex(), MVT::i64),
          CurDAG->getSignedTargetConstant(Off, DL, MVT::i64));
      return true;
    }
    if (X.getOpcode() != MilletISD::ADDR)
      return false;
    auto *G = dyn_cast<GlobalAddressSDNode>(X.getOperand(0));
    if (!G || !fits(G->getOffset() + Off))
      return false;
    CurDAG->SelectNodeTo(
        N, Millet::CON, MVT::i64,
        CurDAG->getTargetGlobalAddress(G->getGlobal(), DL, MVT::i64,
                                       G->getOffset() + Off));
    return true;
  }

  // The same node with the chain at the end, where machine nodes have it.
  void selectChained(SDNode *N, unsigned Op) {
    SmallVector<SDValue, 8> Ops(drop_begin(N->ops()));
    Ops.push_back(N->getOperand(0));
    ReplaceNode(N, CurDAG->getMachineNode(Op, SDLoc(N), N->getVTList(), Ops));
  }

  bool SelectInlineAsmMemoryOperand(const SDValue &Op, InlineAsm::ConstraintCode,
                                    std::vector<SDValue> &Ops) override {
    Ops.push_back(Op);
    return false;
  }

  void Select(SDNode *N) override {
    if (N->isMachineOpcode()) {
      N->setNodeId(-1);
      return;
    }
    SDLoc DL(N);
    switch (N->getOpcode()) {
    case ISD::AND:
      if (selectMask(N))
        return;
      break;
    case ISD::SHL:
      if (selectIndex(N))
        return;
      break;
    case ISD::ADD:
    case ISD::OR:
      if (selectSum(N))
        return;
      break;
    case ISD::Constant:
      ReplaceNode(N, number(cast<ConstantSDNode>(N)->getSExtValue(), DL).getNode());
      return;
    case ISD::FrameIndex:
      CurDAG->SelectNodeTo(
          N, Millet::LEA, MVT::i64,
          CurDAG->getTargetFrameIndex(cast<FrameIndexSDNode>(N)->getIndex(),
                                      MVT::i64),
          CurDAG->getTargetConstant(0, DL, MVT::i64));
      return;
    case MilletISD::ADDR:
      CurDAG->SelectNodeTo(N, Millet::CON, MVT::i64, N->getOperand(0));
      return;
    case MilletISD::ARG:
      CurDAG->SelectNodeTo(N, Millet::ARG, MVT::i64, N->getOperand(0));
      return;
    case MilletISD::OUTSIZE:
      CurDAG->SelectNodeTo(N, Millet::OUTSIZE, MVT::i64);
      return;
    case MilletISD::CALL:
      selectChained(N, Millet::CALL1 + N->getNumValues() - 2);
      return;
    case MilletISD::SYS:
      selectChained(N, N->getNumValues() == 1 ? Millet::SYS0 : Millet::SYS1);
      return;
    case MilletISD::RESULT:
      selectChained(N, Millet::RESULT);
      return;
    case MilletISD::RETN:
      selectChained(N, Millet::RETN);
      return;
    case MilletISD::GETSP:
      selectChained(N, Millet::GETSP);
      return;
    case MilletISD::SETSP:
      selectChained(N, Millet::SETSP);
      return;
    }
    SelectCode(N);
  }

#include "MilletGenDAGISel.inc"
};

struct ISelPass : SelectionDAGISelLegacy {
  static char ID;
  ISelPass(TargetMachine &TM, CodeGenOptLevel OL)
      : SelectionDAGISelLegacy(ID, std::make_unique<DAGToDAG>(TM, OL)) {}
  StringRef getPassName() const override { return "Millet ISel"; }
};
char ISelPass::ID;

} // namespace

FunctionPass *llvm::createMilletISel(TargetMachine &TM, CodeGenOptLevel OL) {
  return new ISelPass(TM, OL);
}
