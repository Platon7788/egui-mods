//! Таблицы ассемблера, отсортированные для `binary_search`; порядок и
//! отсутствие дубликатов проверяет тест. Регистры и мнемоники — в нижнем
//! регистре, слово сворачивается перед поиском.

/// Регистры x86/x86-64, SIMD, служебные.
#[rustfmt::skip]
const REGISTERS: &[&str] = &[
    "ah", "al", "ax", "bh", "bl", "bnd0", "bnd1", "bnd2", "bnd3", "bp", "bpl", "bx", "ch", "cl",
    "cr0", "cr2", "cr3", "cr4", "cr8", "cs", "cx", "dh", "di", "dil", "dl", "dr0", "dr1", "dr2",
    "dr3", "dr6", "dr7", "ds", "dx", "eax", "ebp", "ebx", "ecx", "edi", "edx", "eflags", "eip",
    "es", "esi", "esp", "flags", "fs", "gs", "ip", "k0", "k1", "k2", "k3", "k4", "k5", "k6", "k7",
    "mm0", "mm1", "mm2", "mm3", "mm4", "mm5", "mm6", "mm7", "r10", "r10b", "r10d", "r10w", "r11",
    "r11b", "r11d", "r11w", "r12", "r12b", "r12d", "r12w", "r13", "r13b", "r13d", "r13w", "r14",
    "r14b", "r14d", "r14w", "r15", "r15b", "r15d", "r15w", "r8", "r8b", "r8d", "r8w", "r9", "r9b",
    "r9d", "r9w", "rax", "rbp", "rbx", "rcx", "rdi", "rdx", "rflags", "rip", "rsi", "rsp", "si",
    "sil", "sp", "spl", "ss", "st0", "st1", "st2", "st3", "st4", "st5", "st6", "st7", "xmm0",
    "xmm1", "xmm10", "xmm11", "xmm12", "xmm13", "xmm14", "xmm15", "xmm16", "xmm17", "xmm18",
    "xmm19", "xmm2", "xmm20", "xmm21", "xmm22", "xmm23", "xmm24", "xmm25", "xmm26", "xmm27",
    "xmm28", "xmm29", "xmm3", "xmm30", "xmm31", "xmm4", "xmm5", "xmm6", "xmm7", "xmm8", "xmm9",
    "ymm0", "ymm1", "ymm10", "ymm11", "ymm12", "ymm13", "ymm14", "ymm15", "ymm16", "ymm17", "ymm18",
    "ymm19", "ymm2", "ymm20", "ymm21", "ymm22", "ymm23", "ymm24", "ymm25", "ymm26", "ymm27",
    "ymm28", "ymm29", "ymm3", "ymm30", "ymm31", "ymm4", "ymm5", "ymm6", "ymm7", "ymm8", "ymm9",
    "zmm0", "zmm1", "zmm10", "zmm11", "zmm12", "zmm13", "zmm14", "zmm15", "zmm16", "zmm17", "zmm18",
    "zmm19", "zmm2", "zmm20", "zmm21", "zmm22", "zmm23", "zmm24", "zmm25", "zmm26", "zmm27",
    "zmm28", "zmm29", "zmm3", "zmm30", "zmm31", "zmm4", "zmm5", "zmm6", "zmm7", "zmm8", "zmm9",
];

/// Мнемоники и префиксы.
#[rustfmt::skip]
const MNEMONICS: &[&str] = &[
    "adc", "add", "addpd", "addps", "addsd", "addss", "addsubpd", "addsubps", "aesdec",
    "aesdeclast", "aesenc", "aesenclast", "aesimc", "aeskeygenassist", "and", "andn", "andnpd",
    "andnps", "andpd", "andps", "bextr", "blendpd", "blendps", "blendvpd", "blendvps", "blsi",
    "blsmsk", "blsr", "bsf", "bsr", "bswap", "bt", "btc", "btr", "bts", "byte", "bzhi", "call",
    "cbw", "cdq", "cdqe", "clc", "cld", "clflush", "clflushopt", "clrssbsy", "clts", "clwb",
    "clzero", "cmc", "cmov", "cmova", "cmovae", "cmovb", "cmovbe", "cmove", "cmovg", "cmovge",
    "cmovl", "cmovle", "cmovne", "cmovno", "cmovnp", "cmovns", "cmovnz", "cmovo", "cmovp", "cmovpe",
    "cmovpo", "cmovs", "cmovz", "cmp", "cmppd", "cmpps", "cmpsb", "cmpsq", "cmpsw", "cmpxchg",
    "cmpxchg16b", "cmpxchg8b", "comisd", "comiss", "cpuid", "cqo", "crc32", "cvtdq2pd", "cvtdq2ps",
    "cvtpd2dq", "cvtpd2ps", "cvtps2dq", "cvtps2pd", "cvtsd2si", "cvtsd2ss", "cvtsi2sd", "cvtsi2ss",
    "cvtss2sd", "cvtss2si", "cvttpd2dq", "cvttps2dq", "cvttsd2si", "cvttss2si", "cwd", "cwde",
    "dec", "div", "divpd", "divps", "divsd", "divss", "dppd", "dpps", "dword", "endbr32", "endbr64",
    "enter", "extractps", "f2xm1", "fabs", "fadd", "faddp", "far", "fbld", "fbstp", "fchs", "fclex",
    "fcom", "fcomi", "fcomip", "fcomp", "fcompp", "fcos", "fdecstp", "fdiv", "fdivp", "fdivr",
    "fdivrp", "ffree", "fiadd", "fidiv", "fild", "fimul", "fincstp", "finit", "fist", "fistp",
    "fisub", "fld", "fld1", "fldcw", "fldl2e", "fldl2t", "fldlg2", "fldln2", "fldpi", "fldz",
    "fmul", "fmulp", "fnclex", "fninit", "fnop", "fnstcw", "fnstsw", "fpatan", "fprem", "fprem1",
    "fptan", "frndint", "fscale", "fsin", "fsincos", "fsqrt", "fst", "fstcw", "fstp", "fstsw",
    "fsub", "fsubp", "fsubr", "fsubrp", "fucom", "fucomi", "fucomip", "fucomp", "fwait", "fxch",
    "fxrstor", "fxsave", "fyl2x", "fyl2xp1", "haddpd", "haddps", "hlt", "hsubpd", "hsubps", "idiv",
    "imul", "in", "inc", "incsspd", "incsspq", "insb", "insd", "insertps", "insw", "int", "int3",
    "invd", "invept", "invlpg", "invpcid", "invvpid", "iret", "iretq", "ja", "jae", "jb", "jbe",
    "jcxz", "je", "jecxz", "jg", "jge", "jl", "jle", "jmp", "jne", "jno", "jnp", "jns", "jnz", "jo",
    "jp", "jpe", "jpo", "jrcxz", "js", "jz", "kaddw", "kandnw", "kandw", "kmovb", "kmovd", "kmovq",
    "kmovw", "knotw", "kortestw", "korw", "kshiftlw", "kshiftrw", "ktestw", "kunpckbw", "kxnorw",
    "kxorw", "lahf", "lddqu", "lea", "leave", "lfence", "lgdt", "lidt", "lldt", "lmsw", "lock",
    "lodsb", "lodsd", "lodsq", "lodsw", "loop", "loope", "loopne", "ltr", "lzcnt", "maskmovdqu",
    "maxpd", "maxps", "maxsd", "maxss", "mfence", "minpd", "minps", "minsd", "minss", "monitor",
    "mov", "movabs", "movapd", "movaps", "movbe", "movd", "movddup", "movdqa", "movdqu", "movhlps",
    "movhps", "movlhps", "movlps", "movmskpd", "movmskps", "movntdq", "movntdqa", "movnti",
    "movntpd", "movntps", "movntq", "movq", "movsb", "movsd", "movshdup", "movsldup", "movsq",
    "movss", "movsw", "movsx", "movsxd", "movupd", "movups", "movzx", "mpsadbw", "mul", "mulpd",
    "mulps", "mulsd", "mulss", "mulx", "mwait", "near", "neg", "nop", "not", "or", "orpd", "orps",
    "out", "outsb", "outsd", "outsw", "oword", "pabsb", "pabsd", "pabsw", "packssdw", "packsswb",
    "packusdw", "packuswb", "paddb", "paddd", "paddq", "paddw", "palignr", "pand", "pandn", "pause",
    "pavgb", "pavgw", "pblendvb", "pblendw", "pclmulqdq", "pcmpeqb", "pcmpeqd", "pcmpeqw",
    "pcmpestri", "pcmpestrm", "pcmpgtq", "pcmpistri", "pcmpistrm", "pdep", "pext", "pextrb",
    "pextrd", "pextrq", "phaddd", "phaddw", "phsubd", "phsubw", "pinsrb", "pinsrd", "pinsrq",
    "pmaddubsw", "pmaddwd", "pmaxsd", "pmaxsw", "pmaxub", "pmaxud", "pminsd", "pminsw", "pminub",
    "pminud", "pmovmskb", "pmovsxbd", "pmovsxbq", "pmovsxbw", "pmovsxdq", "pmovsxwd", "pmovsxwq",
    "pmovzxbd", "pmovzxbq", "pmovzxbw", "pmovzxdq", "pmovzxwd", "pmovzxwq", "pmuldq", "pmulhrsw",
    "pmulhuw", "pmulhw", "pmulld", "pmullw", "pmuludq", "pop", "popcnt", "popf", "por", "prefetch",
    "prefetchnta", "prefetcht0", "prefetcht1", "prefetcht2", "prefetchw", "psadbw", "pshufb",
    "pshufd", "pshufhw", "pshuflw", "psignb", "psignd", "psignw", "pslld", "pslldq", "psllq",
    "psllw", "psrad", "psraw", "psrld", "psrldq", "psrlq", "psrlw", "psubb", "psubd", "psubq",
    "psubw", "ptest", "ptr", "punpckhbw", "punpckhqdq", "punpcklbw", "punpcklqdq", "punpcklwd",
    "push", "pushf", "pxor", "qword", "rcl", "rcpps", "rcpss", "rcr", "rdfsbase", "rdgsbase",
    "rdmsr", "rdpid", "rdpkru", "rdpmc", "rdrand", "rdseed", "rdsspd", "rdsspq", "rdtsc", "rdtscp",
    "rep", "repe", "repne", "repnz", "repz", "ret", "retf", "retn", "rol", "ror", "rorx", "roundpd",
    "roundps", "roundsd", "roundss", "rsqrtps", "rsqrtss", "rstorssp", "sahf", "sal", "sar", "sarx",
    "saveprevssp", "sbb", "scasb", "scasd", "scasq", "scasw", "seta", "setae", "setb", "setbe",
    "sete", "setg", "setge", "setl", "setle", "setne", "setno", "setnp", "setns", "seto", "setp",
    "setpe", "setpo", "sets", "setssbsy", "sfence", "sgdt", "sha1msg1", "sha1msg2", "sha1nexte",
    "sha1rnds4", "sha256msg1", "sha256msg2", "sha256rnds2", "shl", "shlx", "short", "shr", "shrx",
    "shufpd", "shufps", "sidt", "sldt", "smsw", "sqrtpd", "sqrtps", "sqrtsd", "sqrtss", "stc",
    "std", "stosb", "stosd", "stosq", "stosw", "sub", "subpd", "subps", "subsd", "subss", "swapgs",
    "syscall", "sysenter", "sysexit", "sysret", "test", "tword", "tzcnt", "ucomisd", "ucomiss",
    "ud2", "unpckhpd", "unpckhps", "unpcklpd", "unpcklps", "vaddpd", "vaddps", "vaddsd", "vaddss",
    "vaesdec", "vaesenc", "valignd", "valignq", "vandps", "vbroadcastsd", "vbroadcastss", "vdivpd",
    "vdivps", "vextractf128", "vfixupimmpd", "vfixupimmps", "vfmadd132pd", "vfmadd132ps",
    "vfmadd132sd", "vfmadd132ss", "vfmadd213pd", "vfmadd213ps", "vfmadd213sd", "vfmadd213ss",
    "vfmadd231pd", "vfmadd231ps", "vfmadd231sd", "vfmadd231ss", "vfmaddsub132ps", "vfmsub132ps",
    "vfmsub213ps", "vfmsub231ps", "vfmsubadd132ps", "vfnmadd132ps", "vfnmadd213ps", "vfnmadd231ps",
    "vfnmsub132ps", "vgatherdps", "vgetexppd", "vgetexpps", "vgetmantpd", "vgetmantps",
    "vinsertf128", "vmaxpd", "vmaxps", "vmcall", "vmclear", "vminpd", "vminps", "vmlaunch",
    "vmload", "vmovaps", "vmovdqa", "vmovdqu", "vmovsd", "vmovss", "vmovups", "vmptrld", "vmptrst",
    "vmread", "vmresume", "vmrun", "vmsave", "vmulpd", "vmulps", "vmulsd", "vmulss", "vmwrite",
    "vmxoff", "vmxon", "vorps", "vpaddb", "vpaddd", "vpaddq", "vpaddw", "vpand", "vpandd", "vpandn",
    "vpandq", "vpblendd", "vpblendvb", "vpbroadcastb", "vpbroadcastd", "vpbroadcastq",
    "vpbroadcastw", "vpclmulqdq", "vpcmpeqb", "vpcmpeqd", "vpcmpeqw", "vpcompressd", "vpcompressq",
    "vpconflictd", "vpconflictq", "vperm2f128", "vpermd", "vpermi2d", "vpermi2q", "vpermq",
    "vpermt2d", "vpermt2pd", "vpermt2ps", "vpermt2q", "vpexpandd", "vpexpandq", "vpgatherdd",
    "vplzcntd", "vplzcntq", "vpmadd52huq", "vpmadd52luq", "vpmovmskb", "vpmulld", "vpmullw", "vpor",
    "vpord", "vporq", "vpshufb", "vpshufd", "vpsubb", "vpsubd", "vpsubq", "vpsubw", "vpternlogd",
    "vpternlogq", "vptest", "vpxor", "vpxord", "vpxorq", "vrcp14pd", "vrcp14ps", "vrndscalepd",
    "vrndscaleps", "vrsqrt14pd", "vrsqrt14ps", "vsqrtpd", "vsqrtps", "vsubpd", "vsubps", "vsubsd",
    "vsubss", "vxorps", "vzeroall", "vzeroupper", "wait", "wbinvd", "word", "wrfsbase", "wrgsbase",
    "wrmsr", "wrpkru", "wrssd", "wrssq", "xacquire", "xadd", "xchg", "xgetbv", "xlat", "xlatb",
    "xor", "xorpd", "xorps", "xrelease", "xrstor", "xrstors", "xsave", "xsavec", "xsaveopt",
    "xsaves", "xsetbv", "yword", "zword",
];

/// Директивы NASM/GAS без учёта регистра (в нижнем регистре).
#[rustfmt::skip]
const DIRECTIVES_ANY_CASE: &[&str] = &[
    "%assign", "%define", "%elif", "%else", "%endif", "%endmacro", "%endrep", "%if", "%ifdef",
    "%ifndef", "%include", "%macro", "%rep", "%undef", "abs", "absolute", "align", "alignb",
    "assume", "at", "bits", "common", "cpu", "db", "dd", "default", "do", "dq", "dt", "dw", "dy",
    "dz", "ends", "endstruc", "equ", "even", "extern", "global", "group", "iend", "incbin",
    "istruc", "label", "lengthof", "nosplit", "offset", "option", "org", "proto", "real10", "real4",
    "real8", "record", "rel", "resb", "resd", "reso", "resq", "rest", "resw", "resy", "resz",
    "section", "segment", "sizeof", "strict", "struc", "textequ", "this", "times", "use16", "use32",
    "use64", "wrt",
];

/// Директивы MASM: только точное написание в верхнем регистре.
#[rustfmt::skip]
const DIRECTIVES_UPPER: &[&str] = &[
    "ASSUME", "ELSE", "END", "ENDIF", "ENDM", "ENDP", "ENDS", "EXTRN", "IF", "IFDEF", "IFNDEF",
    "INCLUDE", "INCLUDELIB", "INVOKE", "LOCAL", "MACRO", "PROC", "PUBLIC", "SEGMENT", "STRUCT",
    "TYPEDEF", "UNION",
];

fn contains(table: &[&str], word: &str) -> bool {
    table.binary_search_by(|probe| (*probe).cmp(word)).is_ok()
}

/// `word` — регистр; `folded` — слово в нижнем регистре.
pub(super) fn is_register(folded: &str) -> bool {
    contains(REGISTERS, folded)
}

/// `folded` — мнемоника или префикс (слово в нижнем регистре).
pub(super) fn is_mnemonic(folded: &str) -> bool {
    contains(MNEMONICS, folded)
}

/// Директива: `word` как написано (MASM, верхний регистр) либо `folded`.
pub(super) fn is_directive(word: &str, folded: &str) -> bool {
    contains(DIRECTIVES_ANY_CASE, folded) || contains(DIRECTIVES_UPPER, word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_sorted_unique(name: &str, table: &[&str]) {
        for pair in table.windows(2) {
            assert!(pair[0] < pair[1], "{name}: `{}` >= `{}`", pair[0], pair[1]);
        }
    }

    #[test]
    fn tables_are_sorted_and_unique() {
        assert_sorted_unique("REGISTERS", REGISTERS);
        assert_sorted_unique("MNEMONICS", MNEMONICS);
        assert_sorted_unique("DIRECTIVES_ANY_CASE", DIRECTIVES_ANY_CASE);
        assert_sorted_unique("DIRECTIVES_UPPER", DIRECTIVES_UPPER);
    }

    #[test]
    fn case_conventions_hold() {
        for table in [REGISTERS, MNEMONICS, DIRECTIVES_ANY_CASE] {
            assert!(table.iter().all(|w| *w == w.to_ascii_lowercase()));
        }
        assert!(DIRECTIVES_UPPER.iter().all(|w| *w == w.to_ascii_uppercase()));
    }
}
