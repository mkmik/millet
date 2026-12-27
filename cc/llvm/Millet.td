// Millet for LLVM's code generator: its operations, and which LLVM nodes each
// one stands for. ISel.cpp has the nodes that take more than a pattern.
//
// An operation's mnemonic is its name here in small letters.

include "llvm/Target/Target.td"

// ---- registers ------------------------------------------------------------
//
// There are none. Every value stays in a virtual register until Emit.cpp
// prints its name. A0 to A2 count the arguments that a call passes on the
// belt, and SP is there because LLVM asks for one.

let Namespace = "Millet" in {
  foreach N = 0-2 in
    def A#N : Register<"a"#N>;
  def SP : Register<"sp">;
}
def Belt : RegisterClass<"Millet", [i64], 64, (add A0, A1, A2, SP)>;
defm : RemapAllTargetPseudoPointerOperands<Belt>;

// ---- operations -----------------------------------------------------------

class MilletOp<dag outs, dag ins, list<dag> pat = []> : Instruction {
  let Namespace = "Millet";
  let OutOperandList = outs;
  let InOperandList = ins;
  let Pattern = pat;
  let Size = 4;
  let hasSideEffects = 0;
}

class Alu<SDPatternOperator node, bit commutes = 0>
    : MilletOp<(outs Belt:$d), (ins Belt:$a, Belt:$b),
               [(set i64:$d, (node i64:$a, i64:$b))]> {
  let isCommutable = commutes;
}

def ADD : Alu<add, 1>;
def SUB : Alu<sub>;
def MUL : Alu<mul, 1>;
def AND : Alu<and, 1>;
def OR  : Alu<or, 1>;
def XOR : Alu<xor, 1>;
def SHL : Alu<shl>; // all three shift by the amount mod 64
def SHR : Alu<srl>;
def SAR : Alu<sra>;
// Not a side effect, but this keeps them behind the `if` that they are in. A
// division by 0 gives a NaR, and memory cannot hold one: that is where mspec
// puts a value if the scratchpad is full.
let hasSideEffects = 1 in {
def DIV  : Alu<sdiv>;
def DIVU : Alu<udiv>;
def REM  : Alu<srem>;
def REMU : Alu<urem>;
}
def EQ  : Alu<seteq, 1>;
def NE  : Alu<setne, 1>;
def LT  : Alu<setlt>;
def LE  : Alu<setle>;
def LTU : Alu<setult>;
def LEU : Alu<setule>;

def PICK : MilletOp<(outs Belt:$d), (ins Belt:$c, Belt:$t, Belt:$f),
                    [(set i64:$d, (select i64:$c, i64:$t, i64:$f))]>;
def : Pat<(select (i64 (setne i64:$c, 0)), i64:$t, i64:$f), (PICK $c, $t, $f)>;
def : Pat<(select (i64 (seteq i64:$c, 0)), i64:$t, i64:$f), (PICK $c, $f, $t)>;

// A number of 24 bits, or the address of a symbol. `number()` in ISel.cpp makes
// longer ones.
let isReMaterializable = 1, isAsCheapAsAMove = 1, isMoveImm = 1 in
def CON : MilletOp<(outs Belt:$d), (ins i64imm:$v)>;

// ---- memory ---------------------------------------------------------------

def mem : Operand<i64> { let MIOperandInfo = (ops Belt, i64imm); }
def loadaddr  : ComplexPattern<i64, 2, "selectAddr<11>">;
def storeaddr : ComplexPattern<i64, 2, "selectAddr<13>">;

let mayLoad = 1 in
def LOAD : MilletOp<(outs Belt:$d), (ins mem:$p, i32imm:$width, i32imm:$sign)>;
let mayStore = 1 in
def STORE : MilletOp<(outs), (ins Belt:$v, mem:$p, i32imm:$width)>;

multiclass Mem<int width, SDPatternOperator zero, SDPatternOperator any,
               SDPatternOperator sign, SDPatternOperator store> {
  def : Pat<(i64 (zero loadaddr:$p)), (LOAD loadaddr:$p, width, 0)>;
  def : Pat<(i64 (any loadaddr:$p)), (LOAD loadaddr:$p, width, 0)>;
  def : Pat<(i64 (sign loadaddr:$p)), (LOAD loadaddr:$p, width, 1)>;
  def : Pat<(store i64:$v, storeaddr:$p), (STORE $v, storeaddr:$p, width)>;
}
defm : Mem<1, zextloadi8, extloadi8, sextloadi8, truncstorei8>;
defm : Mem<2, zextloadi16, extloadi16, sextloadi16, truncstorei16>;
defm : Mem<4, zextloadi32, extloadi32, sextloadi32, truncstorei32>;
def : Pat<(i64 (load loadaddr:$p)), (LOAD loadaddr:$p, 8, 0)>;
def : Pat<(store i64:$v, storeaddr:$p), (STORE $v, storeaddr:$p, 8)>;

// ---- control flow ---------------------------------------------------------

def target : Operand<OtherVT>;

let isBranch = 1, isTerminator = 1 in {
  let isBarrier = 1 in
  def BR : MilletOp<(outs), (ins target:$to), [(br bb:$to)]>;
  def BRT : MilletOp<(outs), (ins Belt:$c, target:$to),
                     [(brcond i64:$c, bb:$to)]>;
  def BRF : MilletOp<(outs), (ins Belt:$c, target:$to),
                     [(brcond (i64 (seteq i64:$c, 0)), bb:$to)]>;
}
def : Pat<(brcond (i64 (setne i64:$c, 0)), bb:$to), (BRT $c, bb:$to)>;

let isTerminator = 1, isBarrier = 1, hasSideEffects = 1 in {
  let isReturn = 1 in
  def RETN : MilletOp<(outs), (ins variable_ops)>;
  def HALT : MilletOp<(outs), (ins), [(trap)]>;
}

// What they call, and the arguments. The number is that of the results.
let isCall = 1, mayLoad = 1, mayStore = 1, hasSideEffects = 1 in {
  def CALL1 : MilletOp<(outs Belt:$r), (ins variable_ops)>;
  def CALL2 : MilletOp<(outs Belt:$r, Belt:$s), (ins variable_ops)>;
  def CALL3 : MilletOp<(outs Belt:$r, Belt:$s, Belt:$t), (ins variable_ops)>;
}
// The code, and what it reads.
let mayLoad = 1, mayStore = 1, hasSideEffects = 1 in {
  def SYS0 : MilletOp<(outs), (ins i32imm:$code, variable_ops)>;
  def SYS1 : MilletOp<(outs Belt:$r), (ins i32imm:$code, variable_ops)>;
}

// ---- not operations: Emit.cpp puts others in their place ------------------

// Around a call that passes arguments in memory: the arguments of two calls
// go to the same place, so LLVM must not mix them.
def callstart : SDNode<"ISD::CALLSEQ_START",
                       SDCallSeqStart<[SDTCisVT<0, i64>, SDTCisVT<1, i64>]>,
                       [SDNPHasChain, SDNPOutGlue]>;
def callend : SDNode<"ISD::CALLSEQ_END",
                     SDCallSeqEnd<[SDTCisVT<0, i64>, SDTCisVT<1, i64>]>,
                     [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue]>;
let hasSideEffects = 1 in {
  def CALLSTART : MilletOp<(outs), (ins i64imm:$size, i64imm:$more),
                           [(callstart timm:$size, timm:$more)]>;
  def CALLEND : MilletOp<(outs), (ins i64imm:$size, i64imm:$popped),
                         [(callend timm:$size, timm:$popped)]>;
}
// What such a call returns. A call to the library has nothing else that waits
// for its CALLEND.
def RESULT : MilletOp<(outs Belt:$d), (ins Belt:$v)>;
// The function's argument number n.
def ARG : MilletOp<(outs Belt:$d), (ins i32imm:$n)>;
// The address of a local variable.
def LEA : MilletOp<(outs Belt:$d), (ins mem:$p)>;
// The stack pointer. alloca() moves it.
let mayLoad = 1 in
def GETSP : MilletOp<(outs Belt:$d), (ins)>;
let mayStore = 1, hasSideEffects = 1 in
def SETSP : MilletOp<(outs), (ins Belt:$v)>;
// How much of the frame is for arguments of the calls it makes.
def OUTSIZE : MilletOp<(outs Belt:$d), (ins)>;

// ---- the target -----------------------------------------------------------

def MilletInstrInfo : InstrInfo;
def Millet : Target { let InstructionSet = MilletInstrInfo; }
def : ProcessorModel<"generic", NoSchedModel, []>;
