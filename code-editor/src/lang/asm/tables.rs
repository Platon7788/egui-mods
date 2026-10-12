//! Единая таблица ассемблера, отсортированная по ключу для `binary_search`.
//! Ключи регистров, мнемоник и директив NASM/GAS — в нижнем регистре (слово
//! сворачивается перед поиском), директивы MASM — в верхнем (точное написание).
//! Порядок и отсутствие дубликатов проверяет тест.

/// Класс слова ассемблера.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Class {
    Register,
    Mnemonic,
    Directive,
}

use Class::{Directive as D, Mnemonic as M, Register as R};
use std::sync::OnceLock;

#[rustfmt::skip]
const ENTRIES: &[(&str, Class)] = &[
    ("%assign", D), ("%define", D), ("%elif", D), ("%else", D), ("%endif", D), ("%endmacro", D),
    ("%endrep", D), ("%if", D), ("%ifdef", D), ("%ifndef", D), ("%include", D), ("%macro", D),
    ("%rep", D), ("%undef", D), ("ASSUME", D), ("ELSE", D), ("END", D), ("ENDIF", D), ("ENDM", D),
    ("ENDP", D), ("ENDS", D), ("EXTRN", D), ("IF", D), ("IFDEF", D), ("IFNDEF", D), ("INCLUDE", D),
    ("INCLUDELIB", D), ("INVOKE", D), ("LOCAL", D), ("MACRO", D), ("PROC", D), ("PUBLIC", D),
    ("SEGMENT", D), ("STRUCT", D), ("TYPEDEF", D), ("UNION", D), ("abs", D), ("absolute", D),
    ("adc", M), ("add", M), ("addpd", M), ("addps", M), ("addsd", M), ("addss", M), ("addsubpd", M),
    ("addsubps", M), ("aesdec", M), ("aesdeclast", M), ("aesenc", M), ("aesenclast", M),
    ("aesimc", M), ("aeskeygenassist", M), ("ah", R), ("al", R), ("align", D), ("alignb", D),
    ("and", M), ("andn", M), ("andnpd", M), ("andnps", M), ("andpd", M), ("andps", M),
    ("assume", D), ("at", D), ("ax", R), ("bextr", M), ("bh", R), ("bits", D), ("bl", R),
    ("blendpd", M), ("blendps", M), ("blendvpd", M), ("blendvps", M), ("blsi", M), ("blsmsk", M),
    ("blsr", M), ("bnd0", R), ("bnd1", R), ("bnd2", R), ("bnd3", R), ("bp", R), ("bpl", R),
    ("bsf", M), ("bsr", M), ("bswap", M), ("bt", M), ("btc", M), ("btr", M), ("bts", M), ("bx", R),
    ("byte", M), ("bzhi", M), ("call", M), ("cbw", M), ("cdq", M), ("cdqe", M), ("ch", R),
    ("cl", R), ("clc", M), ("cld", M), ("clflush", M), ("clflushopt", M), ("clrssbsy", M),
    ("clts", M), ("clwb", M), ("clzero", M), ("cmc", M), ("cmov", M), ("cmova", M), ("cmovae", M),
    ("cmovb", M), ("cmovbe", M), ("cmove", M), ("cmovg", M), ("cmovge", M), ("cmovl", M),
    ("cmovle", M), ("cmovne", M), ("cmovno", M), ("cmovnp", M), ("cmovns", M), ("cmovnz", M),
    ("cmovo", M), ("cmovp", M), ("cmovpe", M), ("cmovpo", M), ("cmovs", M), ("cmovz", M),
    ("cmp", M), ("cmppd", M), ("cmpps", M), ("cmpsb", M), ("cmpsq", M), ("cmpsw", M),
    ("cmpxchg", M), ("cmpxchg16b", M), ("cmpxchg8b", M), ("comisd", M), ("comiss", M),
    ("common", D), ("cpu", D), ("cpuid", M), ("cqo", M), ("cr0", R), ("cr2", R), ("cr3", R),
    ("cr4", R), ("cr8", R), ("crc32", M), ("cs", R), ("cvtdq2pd", M), ("cvtdq2ps", M),
    ("cvtpd2dq", M), ("cvtpd2ps", M), ("cvtps2dq", M), ("cvtps2pd", M), ("cvtsd2si", M),
    ("cvtsd2ss", M), ("cvtsi2sd", M), ("cvtsi2ss", M), ("cvtss2sd", M), ("cvtss2si", M),
    ("cvttpd2dq", M), ("cvttps2dq", M), ("cvttsd2si", M), ("cvttss2si", M), ("cwd", M), ("cwde", M),
    ("cx", R), ("db", D), ("dd", D), ("dec", M), ("default", D), ("dh", R), ("di", R), ("dil", R),
    ("div", M), ("divpd", M), ("divps", M), ("divsd", M), ("divss", M), ("dl", R), ("do", D),
    ("dppd", M), ("dpps", M), ("dq", D), ("dr0", R), ("dr1", R), ("dr2", R), ("dr3", R), ("dr6", R),
    ("dr7", R), ("ds", R), ("dt", D), ("dw", D), ("dword", M), ("dx", R), ("dy", D), ("dz", D),
    ("eax", R), ("ebp", R), ("ebx", R), ("ecx", R), ("edi", R), ("edx", R), ("eflags", R),
    ("eip", R), ("endbr32", M), ("endbr64", M), ("ends", D), ("endstruc", D), ("enter", M),
    ("equ", D), ("es", R), ("esi", R), ("esp", R), ("even", D), ("extern", D), ("extractps", M),
    ("f2xm1", M), ("fabs", M), ("fadd", M), ("faddp", M), ("far", M), ("fbld", M), ("fbstp", M),
    ("fchs", M), ("fclex", M), ("fcom", M), ("fcomi", M), ("fcomip", M), ("fcomp", M),
    ("fcompp", M), ("fcos", M), ("fdecstp", M), ("fdiv", M), ("fdivp", M), ("fdivr", M),
    ("fdivrp", M), ("ffree", M), ("fiadd", M), ("fidiv", M), ("fild", M), ("fimul", M),
    ("fincstp", M), ("finit", M), ("fist", M), ("fistp", M), ("fisub", M), ("flags", R), ("fld", M),
    ("fld1", M), ("fldcw", M), ("fldl2e", M), ("fldl2t", M), ("fldlg2", M), ("fldln2", M),
    ("fldpi", M), ("fldz", M), ("fmul", M), ("fmulp", M), ("fnclex", M), ("fninit", M), ("fnop", M),
    ("fnstcw", M), ("fnstsw", M), ("fpatan", M), ("fprem", M), ("fprem1", M), ("fptan", M),
    ("frndint", M), ("fs", R), ("fscale", M), ("fsin", M), ("fsincos", M), ("fsqrt", M), ("fst", M),
    ("fstcw", M), ("fstp", M), ("fstsw", M), ("fsub", M), ("fsubp", M), ("fsubr", M), ("fsubrp", M),
    ("fucom", M), ("fucomi", M), ("fucomip", M), ("fucomp", M), ("fwait", M), ("fxch", M),
    ("fxrstor", M), ("fxsave", M), ("fyl2x", M), ("fyl2xp1", M), ("global", D), ("group", D),
    ("gs", R), ("haddpd", M), ("haddps", M), ("hlt", M), ("hsubpd", M), ("hsubps", M), ("idiv", M),
    ("iend", D), ("imul", M), ("in", M), ("inc", M), ("incbin", D), ("incsspd", M), ("incsspq", M),
    ("insb", M), ("insd", M), ("insertps", M), ("insw", M), ("int", M), ("int3", M), ("invd", M),
    ("invept", M), ("invlpg", M), ("invpcid", M), ("invvpid", M), ("ip", R), ("iret", M),
    ("iretq", M), ("istruc", D), ("ja", M), ("jae", M), ("jb", M), ("jbe", M), ("jcxz", M),
    ("je", M), ("jecxz", M), ("jg", M), ("jge", M), ("jl", M), ("jle", M), ("jmp", M), ("jne", M),
    ("jno", M), ("jnp", M), ("jns", M), ("jnz", M), ("jo", M), ("jp", M), ("jpe", M), ("jpo", M),
    ("jrcxz", M), ("js", M), ("jz", M), ("k0", R), ("k1", R), ("k2", R), ("k3", R), ("k4", R),
    ("k5", R), ("k6", R), ("k7", R), ("kaddw", M), ("kandnw", M), ("kandw", M), ("kmovb", M),
    ("kmovd", M), ("kmovq", M), ("kmovw", M), ("knotw", M), ("kortestw", M), ("korw", M),
    ("kshiftlw", M), ("kshiftrw", M), ("ktestw", M), ("kunpckbw", M), ("kxnorw", M), ("kxorw", M),
    ("label", D), ("lahf", M), ("lddqu", M), ("lea", M), ("leave", M), ("lengthof", D),
    ("lfence", M), ("lgdt", M), ("lidt", M), ("lldt", M), ("lmsw", M), ("lock", M), ("lodsb", M),
    ("lodsd", M), ("lodsq", M), ("lodsw", M), ("loop", M), ("loope", M), ("loopne", M), ("ltr", M),
    ("lzcnt", M), ("maskmovdqu", M), ("maxpd", M), ("maxps", M), ("maxsd", M), ("maxss", M),
    ("mfence", M), ("minpd", M), ("minps", M), ("minsd", M), ("minss", M), ("mm0", R), ("mm1", R),
    ("mm2", R), ("mm3", R), ("mm4", R), ("mm5", R), ("mm6", R), ("mm7", R), ("monitor", M),
    ("mov", M), ("movabs", M), ("movapd", M), ("movaps", M), ("movbe", M), ("movd", M),
    ("movddup", M), ("movdqa", M), ("movdqu", M), ("movhlps", M), ("movhps", M), ("movlhps", M),
    ("movlps", M), ("movmskpd", M), ("movmskps", M), ("movntdq", M), ("movntdqa", M), ("movnti", M),
    ("movntpd", M), ("movntps", M), ("movntq", M), ("movq", M), ("movsb", M), ("movsd", M),
    ("movshdup", M), ("movsldup", M), ("movsq", M), ("movss", M), ("movsw", M), ("movsx", M),
    ("movsxd", M), ("movupd", M), ("movups", M), ("movzx", M), ("mpsadbw", M), ("mul", M),
    ("mulpd", M), ("mulps", M), ("mulsd", M), ("mulss", M), ("mulx", M), ("mwait", M), ("near", M),
    ("neg", M), ("nop", M), ("nosplit", D), ("not", M), ("offset", D), ("option", D), ("or", M),
    ("org", D), ("orpd", M), ("orps", M), ("out", M), ("outsb", M), ("outsd", M), ("outsw", M),
    ("oword", M), ("pabsb", M), ("pabsd", M), ("pabsw", M), ("packssdw", M), ("packsswb", M),
    ("packusdw", M), ("packuswb", M), ("paddb", M), ("paddd", M), ("paddq", M), ("paddw", M),
    ("palignr", M), ("pand", M), ("pandn", M), ("pause", M), ("pavgb", M), ("pavgw", M),
    ("pblendvb", M), ("pblendw", M), ("pclmulqdq", M), ("pcmpeqb", M), ("pcmpeqd", M),
    ("pcmpeqw", M), ("pcmpestri", M), ("pcmpestrm", M), ("pcmpgtq", M), ("pcmpistri", M),
    ("pcmpistrm", M), ("pdep", M), ("pext", M), ("pextrb", M), ("pextrd", M), ("pextrq", M),
    ("phaddd", M), ("phaddw", M), ("phsubd", M), ("phsubw", M), ("pinsrb", M), ("pinsrd", M),
    ("pinsrq", M), ("pmaddubsw", M), ("pmaddwd", M), ("pmaxsd", M), ("pmaxsw", M), ("pmaxub", M),
    ("pmaxud", M), ("pminsd", M), ("pminsw", M), ("pminub", M), ("pminud", M), ("pmovmskb", M),
    ("pmovsxbd", M), ("pmovsxbq", M), ("pmovsxbw", M), ("pmovsxdq", M), ("pmovsxwd", M),
    ("pmovsxwq", M), ("pmovzxbd", M), ("pmovzxbq", M), ("pmovzxbw", M), ("pmovzxdq", M),
    ("pmovzxwd", M), ("pmovzxwq", M), ("pmuldq", M), ("pmulhrsw", M), ("pmulhuw", M), ("pmulhw", M),
    ("pmulld", M), ("pmullw", M), ("pmuludq", M), ("pop", M), ("popcnt", M), ("popf", M),
    ("por", M), ("prefetch", M), ("prefetchnta", M), ("prefetcht0", M), ("prefetcht1", M),
    ("prefetcht2", M), ("prefetchw", M), ("proto", D), ("psadbw", M), ("pshufb", M), ("pshufd", M),
    ("pshufhw", M), ("pshuflw", M), ("psignb", M), ("psignd", M), ("psignw", M), ("pslld", M),
    ("pslldq", M), ("psllq", M), ("psllw", M), ("psrad", M), ("psraw", M), ("psrld", M),
    ("psrldq", M), ("psrlq", M), ("psrlw", M), ("psubb", M), ("psubd", M), ("psubq", M),
    ("psubw", M), ("ptest", M), ("ptr", M), ("punpckhbw", M), ("punpckhqdq", M), ("punpcklbw", M),
    ("punpcklqdq", M), ("punpcklwd", M), ("push", M), ("pushf", M), ("pxor", M), ("qword", M),
    ("r10", R), ("r10b", R), ("r10d", R), ("r10w", R), ("r11", R), ("r11b", R), ("r11d", R),
    ("r11w", R), ("r12", R), ("r12b", R), ("r12d", R), ("r12w", R), ("r13", R), ("r13b", R),
    ("r13d", R), ("r13w", R), ("r14", R), ("r14b", R), ("r14d", R), ("r14w", R), ("r15", R),
    ("r15b", R), ("r15d", R), ("r15w", R), ("r8", R), ("r8b", R), ("r8d", R), ("r8w", R), ("r9", R),
    ("r9b", R), ("r9d", R), ("r9w", R), ("rax", R), ("rbp", R), ("rbx", R), ("rcl", M),
    ("rcpps", M), ("rcpss", M), ("rcr", M), ("rcx", R), ("rdfsbase", M), ("rdgsbase", M),
    ("rdi", R), ("rdmsr", M), ("rdpid", M), ("rdpkru", M), ("rdpmc", M), ("rdrand", M),
    ("rdseed", M), ("rdsspd", M), ("rdsspq", M), ("rdtsc", M), ("rdtscp", M), ("rdx", R),
    ("real10", D), ("real4", D), ("real8", D), ("record", D), ("rel", D), ("rep", M), ("repe", M),
    ("repne", M), ("repnz", M), ("repz", M), ("resb", D), ("resd", D), ("reso", D), ("resq", D),
    ("rest", D), ("resw", D), ("resy", D), ("resz", D), ("ret", M), ("retf", M), ("retn", M),
    ("rflags", R), ("rip", R), ("rol", M), ("ror", M), ("rorx", M), ("roundpd", M), ("roundps", M),
    ("roundsd", M), ("roundss", M), ("rsi", R), ("rsp", R), ("rsqrtps", M), ("rsqrtss", M),
    ("rstorssp", M), ("sahf", M), ("sal", M), ("sar", M), ("sarx", M), ("saveprevssp", M),
    ("sbb", M), ("scasb", M), ("scasd", M), ("scasq", M), ("scasw", M), ("section", D),
    ("segment", D), ("seta", M), ("setae", M), ("setb", M), ("setbe", M), ("sete", M), ("setg", M),
    ("setge", M), ("setl", M), ("setle", M), ("setne", M), ("setno", M), ("setnp", M), ("setns", M),
    ("seto", M), ("setp", M), ("setpe", M), ("setpo", M), ("sets", M), ("setssbsy", M),
    ("sfence", M), ("sgdt", M), ("sha1msg1", M), ("sha1msg2", M), ("sha1nexte", M),
    ("sha1rnds4", M), ("sha256msg1", M), ("sha256msg2", M), ("sha256rnds2", M), ("shl", M),
    ("shlx", M), ("short", M), ("shr", M), ("shrx", M), ("shufpd", M), ("shufps", M), ("si", R),
    ("sidt", M), ("sil", R), ("sizeof", D), ("sldt", M), ("smsw", M), ("sp", R), ("spl", R),
    ("sqrtpd", M), ("sqrtps", M), ("sqrtsd", M), ("sqrtss", M), ("ss", R), ("st0", R), ("st1", R),
    ("st2", R), ("st3", R), ("st4", R), ("st5", R), ("st6", R), ("st7", R), ("stc", M), ("std", M),
    ("stosb", M), ("stosd", M), ("stosq", M), ("stosw", M), ("strict", D), ("struc", D), ("sub", M),
    ("subpd", M), ("subps", M), ("subsd", M), ("subss", M), ("swapgs", M), ("syscall", M),
    ("sysenter", M), ("sysexit", M), ("sysret", M), ("test", M), ("textequ", D), ("this", D),
    ("times", D), ("tword", M), ("tzcnt", M), ("ucomisd", M), ("ucomiss", M), ("ud2", M),
    ("unpckhpd", M), ("unpckhps", M), ("unpcklpd", M), ("unpcklps", M), ("use16", D), ("use32", D),
    ("use64", D), ("vaddpd", M), ("vaddps", M), ("vaddsd", M), ("vaddss", M), ("vaesdec", M),
    ("vaesenc", M), ("valignd", M), ("valignq", M), ("vandps", M), ("vbroadcastsd", M),
    ("vbroadcastss", M), ("vdivpd", M), ("vdivps", M), ("vextractf128", M), ("vfixupimmpd", M),
    ("vfixupimmps", M), ("vfmadd132pd", M), ("vfmadd132ps", M), ("vfmadd132sd", M),
    ("vfmadd132ss", M), ("vfmadd213pd", M), ("vfmadd213ps", M), ("vfmadd213sd", M),
    ("vfmadd213ss", M), ("vfmadd231pd", M), ("vfmadd231ps", M), ("vfmadd231sd", M),
    ("vfmadd231ss", M), ("vfmaddsub132ps", M), ("vfmsub132ps", M), ("vfmsub213ps", M),
    ("vfmsub231ps", M), ("vfmsubadd132ps", M), ("vfnmadd132ps", M), ("vfnmadd213ps", M),
    ("vfnmadd231ps", M), ("vfnmsub132ps", M), ("vgatherdps", M), ("vgetexppd", M), ("vgetexpps", M),
    ("vgetmantpd", M), ("vgetmantps", M), ("vinsertf128", M), ("vmaxpd", M), ("vmaxps", M),
    ("vmcall", M), ("vmclear", M), ("vminpd", M), ("vminps", M), ("vmlaunch", M), ("vmload", M),
    ("vmovaps", M), ("vmovdqa", M), ("vmovdqu", M), ("vmovsd", M), ("vmovss", M), ("vmovups", M),
    ("vmptrld", M), ("vmptrst", M), ("vmread", M), ("vmresume", M), ("vmrun", M), ("vmsave", M),
    ("vmulpd", M), ("vmulps", M), ("vmulsd", M), ("vmulss", M), ("vmwrite", M), ("vmxoff", M),
    ("vmxon", M), ("vorps", M), ("vpaddb", M), ("vpaddd", M), ("vpaddq", M), ("vpaddw", M),
    ("vpand", M), ("vpandd", M), ("vpandn", M), ("vpandq", M), ("vpblendd", M), ("vpblendvb", M),
    ("vpbroadcastb", M), ("vpbroadcastd", M), ("vpbroadcastq", M), ("vpbroadcastw", M),
    ("vpclmulqdq", M), ("vpcmpeqb", M), ("vpcmpeqd", M), ("vpcmpeqw", M), ("vpcompressd", M),
    ("vpcompressq", M), ("vpconflictd", M), ("vpconflictq", M), ("vperm2f128", M), ("vpermd", M),
    ("vpermi2d", M), ("vpermi2q", M), ("vpermq", M), ("vpermt2d", M), ("vpermt2pd", M),
    ("vpermt2ps", M), ("vpermt2q", M), ("vpexpandd", M), ("vpexpandq", M), ("vpgatherdd", M),
    ("vplzcntd", M), ("vplzcntq", M), ("vpmadd52huq", M), ("vpmadd52luq", M), ("vpmovmskb", M),
    ("vpmulld", M), ("vpmullw", M), ("vpor", M), ("vpord", M), ("vporq", M), ("vpshufb", M),
    ("vpshufd", M), ("vpsubb", M), ("vpsubd", M), ("vpsubq", M), ("vpsubw", M), ("vpternlogd", M),
    ("vpternlogq", M), ("vptest", M), ("vpxor", M), ("vpxord", M), ("vpxorq", M), ("vrcp14pd", M),
    ("vrcp14ps", M), ("vrndscalepd", M), ("vrndscaleps", M), ("vrsqrt14pd", M), ("vrsqrt14ps", M),
    ("vsqrtpd", M), ("vsqrtps", M), ("vsubpd", M), ("vsubps", M), ("vsubsd", M), ("vsubss", M),
    ("vxorps", M), ("vzeroall", M), ("vzeroupper", M), ("wait", M), ("wbinvd", M), ("word", M),
    ("wrfsbase", M), ("wrgsbase", M), ("wrmsr", M), ("wrpkru", M), ("wrssd", M), ("wrssq", M),
    ("wrt", D), ("xacquire", M), ("xadd", M), ("xchg", M), ("xgetbv", M), ("xlat", M), ("xlatb", M),
    ("xmm0", R), ("xmm1", R), ("xmm10", R), ("xmm11", R), ("xmm12", R), ("xmm13", R), ("xmm14", R),
    ("xmm15", R), ("xmm16", R), ("xmm17", R), ("xmm18", R), ("xmm19", R), ("xmm2", R), ("xmm20", R),
    ("xmm21", R), ("xmm22", R), ("xmm23", R), ("xmm24", R), ("xmm25", R), ("xmm26", R),
    ("xmm27", R), ("xmm28", R), ("xmm29", R), ("xmm3", R), ("xmm30", R), ("xmm31", R), ("xmm4", R),
    ("xmm5", R), ("xmm6", R), ("xmm7", R), ("xmm8", R), ("xmm9", R), ("xor", M), ("xorpd", M),
    ("xorps", M), ("xrelease", M), ("xrstor", M), ("xrstors", M), ("xsave", M), ("xsavec", M),
    ("xsaveopt", M), ("xsaves", M), ("xsetbv", M), ("ymm0", R), ("ymm1", R), ("ymm10", R),
    ("ymm11", R), ("ymm12", R), ("ymm13", R), ("ymm14", R), ("ymm15", R), ("ymm16", R),
    ("ymm17", R), ("ymm18", R), ("ymm19", R), ("ymm2", R), ("ymm20", R), ("ymm21", R), ("ymm22", R),
    ("ymm23", R), ("ymm24", R), ("ymm25", R), ("ymm26", R), ("ymm27", R), ("ymm28", R),
    ("ymm29", R), ("ymm3", R), ("ymm30", R), ("ymm31", R), ("ymm4", R), ("ymm5", R), ("ymm6", R),
    ("ymm7", R), ("ymm8", R), ("ymm9", R), ("yword", M), ("zmm0", R), ("zmm1", R), ("zmm10", R),
    ("zmm11", R), ("zmm12", R), ("zmm13", R), ("zmm14", R), ("zmm15", R), ("zmm16", R),
    ("zmm17", R), ("zmm18", R), ("zmm19", R), ("zmm2", R), ("zmm20", R), ("zmm21", R), ("zmm22", R),
    ("zmm23", R), ("zmm24", R), ("zmm25", R), ("zmm26", R), ("zmm27", R), ("zmm28", R),
    ("zmm29", R), ("zmm3", R), ("zmm30", R), ("zmm31", R), ("zmm4", R), ("zmm5", R), ("zmm6", R),
    ("zmm7", R), ("zmm8", R), ("zmm9", R), ("zword", M),
];

/// Диапазоны `ENTRIES` по первому байту ключа: поиск идёт в узком срезе.
fn buckets() -> &'static [(u16, u16); 128] {
    static BUCKETS: OnceLock<[(u16, u16); 128]> = OnceLock::new();
    BUCKETS.get_or_init(|| {
        let mut table = [(0, 0); 128];
        for (index, (key, _)) in ENTRIES.iter().enumerate() {
            let first = usize::from(key.as_bytes()[0]);
            let end = u16::try_from(index + 1).unwrap_or(u16::MAX);
            if table[first].1 == 0 {
                table[first].0 = end - 1;
            }
            table[first].1 = end;
        }
        table
    })
}

/// Класс ключа `key` (в нижнем регистре либо точное написание MASM).
pub(super) fn lookup(key: &str) -> Option<Class> {
    let first = usize::from(*key.as_bytes().first()?);
    let &(from, to) = buckets().get(first)?;
    let bucket = &ENTRIES[usize::from(from)..usize::from(to)];
    bucket
        .binary_search_by(|(probe, _)| (*probe).cmp(key))
        .ok()
        .map(|index| bucket[index].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        for pair in ENTRIES.windows(2) {
            assert!(pair[0].0 < pair[1].0, "`{}` >= `{}`", pair[0].0, pair[1].0);
        }
    }

    #[test]
    fn keys_are_lower_case_except_masm_directives() {
        for (key, class) in ENTRIES {
            if *class == Class::Directive
                && *key == key.to_ascii_uppercase()
                && *key != key.to_ascii_lowercase()
            {
                continue;
            }
            assert_eq!(*key, key.to_ascii_lowercase(), "{key}");
        }
    }
}
