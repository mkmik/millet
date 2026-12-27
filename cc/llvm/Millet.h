// What the three parts of the target share. Target.cpp has the overview.
#pragma once

#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/SelectionDAGTargetInfo.h"
#include "llvm/CodeGen/TargetFrameLowering.h"
#include "llvm/CodeGen/TargetInstrInfo.h"
#include "llvm/CodeGen/TargetLowering.h"
#include "llvm/CodeGen/TargetSubtargetInfo.h"

#define GET_REGINFO_ENUM
#include "MilletGenRegisterInfo.inc"
#define GET_INSTRINFO_ENUM
#include "MilletGenInstrInfo.inc"
#define GET_REGINFO_HEADER
#include "MilletGenRegisterInfo.inc"
#define GET_INSTRINFO_HEADER
#include "MilletGenInstrInfo.inc"
#define GET_SUBTARGETINFO_HEADER
#include "MilletGenSubtargetInfo.inc"

namespace llvm {

// What a call or a return can pass on the belt.
constexpr unsigned MaxArgs = 3;

struct MilletFunctionInfo : MachineFunctionInfo {
  unsigned Args = 0;    // that arrive on the belt
  unsigned Results = 1; // see LowerFormalArguments
  int VarArgs = 0;      // the frame index of the first one after the `...`

  MilletFunctionInfo(const Function &, const TargetSubtargetInfo *) {}
};

struct MilletRegisterInfo : MilletGenRegisterInfo {
  MilletRegisterInfo() : MilletGenRegisterInfo(Millet::SP) {}
  const MCPhysReg *getCalleeSavedRegs(const MachineFunction *) const override;
  BitVector getReservedRegs(const MachineFunction &) const override;
  Register getFrameRegister(const MachineFunction &) const override {
    return Millet::SP;
  }
  // so many values may wait somewhere before LLVM finds them too many
  unsigned getRegPressureSetLimit(const MachineFunction &,
                                  unsigned) const override {
    return 40;
  }
  bool eliminateFrameIndex(MachineBasicBlock::iterator, int, unsigned,
                           RegScavenger *) const override {
    llvm_unreachable("Emit.cpp does this");
  }
};

struct MilletInstrInfo : MilletGenInstrInfo {
  MilletInstrInfo(const TargetSubtargetInfo &ST, const MilletRegisterInfo &RI)
      : MilletGenInstrInfo(ST, RI, Millet::CALLSTART, Millet::CALLEND) {}
};

class MilletFrameLowering : public TargetFrameLowering {
public:
  MilletFrameLowering()
      : TargetFrameLowering(StackGrowsDown, Align(16), 0, Align(1), false) {}
  void emitPrologue(MachineFunction &, MachineBasicBlock &) const override {}
  void emitEpilogue(MachineFunction &, MachineBasicBlock &) const override {}
  bool hasFPImpl(const MachineFunction &) const override { return false; }
};

struct MilletLowering : TargetLowering {
  MilletLowering(const TargetMachine &, const TargetSubtargetInfo &);

  SDValue LowerOperation(SDValue, SelectionDAG &) const override;
  SDValue PerformDAGCombine(SDNode *, DAGCombinerInfo &) const override;
  const char *getTargetNodeName(unsigned) const override;
  std::pair<unsigned, const TargetRegisterClass *>
  getRegForInlineAsmConstraint(const TargetRegisterInfo *, StringRef,
                               MVT) const override;

  SDValue LowerFormalArguments(SDValue, CallingConv::ID, bool,
                               const SmallVectorImpl<ISD::InputArg> &,
                               const SDLoc &, SelectionDAG &,
                               SmallVectorImpl<SDValue> &) const override;
  SDValue LowerCall(CallLoweringInfo &,
                    SmallVectorImpl<SDValue> &) const override;
  bool CanLowerReturn(CallingConv::ID, MachineFunction &, bool,
                      const SmallVectorImpl<ISD::OutputArg> &, LLVMContext &,
                      const Type *) const override;
  SDValue LowerReturn(SDValue, CallingConv::ID, bool,
                      const SmallVectorImpl<ISD::OutputArg> &,
                      const SmallVectorImpl<SDValue> &, const SDLoc &,
                      SelectionDAG &) const override;

  EVT getSetCCResultType(const DataLayout &, LLVMContext &,
                         EVT VT) const override {
    return VT.isVector() ? VT.changeVectorElementTypeToInteger() : MVT::i64;
  }
  bool isLegalAddressingMode(const DataLayout &, const AddrMode &, Type *,
                             unsigned, Instruction *) const override;
  bool isOffsetFoldingLegal(const GlobalAddressSDNode *) const override {
    return false; // selectAddr and MilletISel::Select do it
  }
  bool allowsMisalignedMemoryAccesses(EVT, unsigned, Align,
                                      MachineMemOperand::Flags,
                                      unsigned *Fast) const override {
    if (Fast)
      *Fast = 1;
    return true;
  }
  bool isTruncateFree(Type *From, Type *To) const override {
    return From->isIntegerTy() && To->isIntegerTy() &&
           From->getIntegerBitWidth() > To->getIntegerBitWidth();
  }
  bool isTruncateFree(EVT From, EVT To) const override {
    return From.isScalarInteger() && To.isScalarInteger() && From.bitsGT(To);
  }
  bool isZExtFree(SDValue V, EVT) const override {
    return V.getOpcode() == ISD::LOAD;
  }
  // (x + 1) << 32 is not x << 32 + 1 << 32: `con` has 24 bits
  bool isDesirableToCommuteWithShift(const SDNode *, CombineLevel) const override;
  // what is a C `int` is sign-extended already, most of the time
  bool isSExtCheaperThanZExt(EVT From, EVT) const override {
    return From == MVT::i32;
  }
};

struct MilletSubtarget : MilletGenSubtargetInfo {
  MilletRegisterInfo RI;
  MilletInstrInfo II;
  MilletFrameLowering FL;
  MilletLowering TL;
  SelectionDAGTargetInfo DAGInfo;

  MilletSubtarget(const Triple &, StringRef CPU, StringRef Features,
                  const TargetMachine &);
  void ParseSubtargetFeatures(StringRef, StringRef, StringRef);
  void initLibcallLoweringInfo(LibcallLoweringInfo &) const override;
  const MilletRegisterInfo *getRegisterInfo() const override { return &RI; }
  const MilletInstrInfo *getInstrInfo() const override { return &II; }
  const MilletFrameLowering *getFrameLowering() const override { return &FL; }
  const MilletLowering *getTargetLowering() const override { return &TL; }
  const SelectionDAGTargetInfo *getSelectionDAGInfo() const override {
    return &DAGInfo;
  }
  // `goto *p`: Emit.cpp wants to know where a block can go
  bool enableIndirectBrExpand() const override { return true; }
};

FunctionPass *createMilletISel(TargetMachine &, CodeGenOptLevel);
FunctionPass *createMilletEmitter(raw_ostream &);

} // namespace llvm
