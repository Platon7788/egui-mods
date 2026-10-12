use super::tables::{Class, lookup};
use crate::lang::Language;
use crate::lang::testutil::{lex, lex_doc, of_kind};
use crate::token::TokenKind::{
    self, Attribute, Comment, Keyword, MacroCall, Number, Operator, String, TypeName,
};

fn asm(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Asm, line)
}

#[test]
fn intel_basic() {
    let toks = asm("    mov eax, [rbx+8]");
    assert_eq!(of_kind(&toks, Keyword), ["mov"]);
    assert_eq!(of_kind(&toks, TypeName), ["eax", "rbx"]);
    assert_eq!(of_kind(&toks, Number), ["8"]);
}

#[test]
fn att_basic_and_immediates() {
    let toks = asm("    movq %rax, %rbx");
    assert_eq!(of_kind(&toks, Keyword), ["movq"]);
    assert_eq!(of_kind(&toks, TypeName), ["%rax", "%rbx"]);
    assert_eq!(of_kind(&asm("    addq $42, %rax"), Number), ["$42"]);
    assert_eq!(of_kind(&asm("    mov $-1, %rax"), Number), ["$-1"]);
    assert_eq!(of_kind(&asm("    mov $0x10, %rax"), Number), ["$0x10"]);
}

#[test]
fn dollar_symbol_and_current_position() {
    assert!(of_kind(&asm("    mov $sym, %rax"), Number).is_empty());
    assert_eq!(of_kind(&asm("    jmp $"), Operator), ["$"]);
}

#[test]
fn labels() {
    assert_eq!(asm("main:"), [(MacroCall, "main:")]);
    assert_eq!(asm(".Lloop:"), [(MacroCall, ".Lloop:")]);
    let toks = asm("loop_start: dec ecx");
    assert_eq!(of_kind(&toks, MacroCall), ["loop_start:"]);
    assert_eq!(of_kind(&toks, Keyword), ["dec"]);
    assert_eq!(of_kind(&toks, TypeName), ["ecx"]);
}

#[test]
fn numbers() {
    assert_eq!(of_kind(&asm("    mov eax, 0xFF"), Number), ["0xFF"]);
    assert_eq!(of_kind(&asm("    mov eax, 0FFh"), Number), ["0FFh"]);
    assert_eq!(
        of_kind(&asm("    mov al, 0b11001010"), Number),
        ["0b11001010"]
    );
    assert_eq!(of_kind(&asm("    mov 5, dword"), Number), ["5"]);
    assert_eq!(of_kind(&asm("    mov [rbx-8], 1.5"), Number), ["-8", "1.5"]);
    assert_eq!(of_kind(&asm("    mov al, 101b"), Number), ["101b"]);
}

#[test]
fn comments() {
    let toks = asm("    ret ; return to caller");
    assert_eq!(of_kind(&toks, Keyword), ["ret"]);
    assert_eq!(of_kind(&toks, Comment), ["; return to caller"]);
    assert_eq!(asm("# this is AT&T style comment")[0].0, Comment);
    assert_eq!(asm("// c++ style")[0].0, Comment);
}

#[test]
fn directives() {
    assert_eq!(of_kind(&asm("    .globl main"), Attribute), [".globl"]);
    assert_eq!(
        of_kind(&asm("section .text"), Attribute),
        ["section", ".text"]
    );
    assert_eq!(
        of_kind(&asm("%define BUFFER_SIZE 1024"), Attribute),
        ["%define"]
    );
    assert_eq!(of_kind(&asm("%DEFINE X 1"), Attribute), ["%DEFINE"]);
    assert_eq!(
        of_kind(&asm("SECTION .TEXT"), Attribute),
        ["SECTION", ".TEXT"]
    );
}

#[test]
fn masm_directives_need_exact_upper_case() {
    assert_eq!(of_kind(&asm("main PROC"), Attribute), ["PROC"]);
    assert_eq!(of_kind(&asm("main ENDP"), Attribute), ["ENDP"]);
    assert!(of_kind(&asm("jmp end"), Attribute).is_empty());
    assert!(of_kind(&asm("Proc"), Attribute).is_empty());
}

#[test]
fn strings() {
    assert_eq!(
        of_kind(&asm(r#"    .asciz "Hello, World!\n""#), String),
        [r#""Hello, World!\n""#]
    );
    assert_eq!(
        of_kind(&asm(r#"    db "unclosed"#), String),
        [r#""unclosed"#]
    );
    assert_eq!(
        of_kind(&asm(r#"    db "a;b", 0"#), String),
        [r#""a;b""#],
        "`;` внутри строки не комментарий"
    );
}

#[test]
fn registers_and_mnemonics_ignore_case() {
    let toks = asm("    MOV EAX, EBX");
    assert_eq!(of_kind(&toks, Keyword), ["MOV"]);
    assert_eq!(of_kind(&toks, TypeName), ["EAX", "EBX"]);
    let toks = asm("    movaps xmm0, xmm1");
    assert_eq!(of_kind(&toks, TypeName), ["xmm0", "xmm1"]);
}

#[test]
fn overlong_words_are_never_keywords() {
    let long = "mov".repeat(30);
    assert!(asm(&long).is_empty());
    let upper = "RAX".repeat(30);
    assert!(asm(&upper).is_empty());
}

#[test]
fn avx512_line_tokenizes() {
    let toks = asm("    vpaddd zmm0{k1}, zmm1, zmm31");
    assert_eq!(of_kind(&toks, Keyword), ["vpaddd"]);
    assert_eq!(of_kind(&toks, TypeName), ["zmm0", "k1", "zmm1", "zmm31"]);
}

#[test]
fn block_comments_inline() {
    assert_eq!(
        asm("    mov /* load */ eax, 1"),
        [
            (Keyword, "mov"),
            (Comment, "/* load */"),
            (TypeName, "eax"),
            (TokenKind::Punctuation, ","),
            (Number, "1")
        ]
    );
    assert_eq!(asm("\"/* x */\""), [(String, "\"/* x */\"")]);
}

#[test]
fn block_comment_carries_across_lines() {
    let lines = lex_doc(
        &Language::Asm,
        "mov eax, 1 /* start\nmov ebx, 2 ; inside\n\n end */ ret\nnop",
    );
    assert_eq!(lines[0].last(), Some(&(Comment, "/* start")));
    assert_eq!(lines[1], [(Comment, "mov ebx, 2 ; inside")]);
    assert!(lines[2].is_empty());
    assert_eq!(lines[3], [(Comment, " end */"), (Keyword, "ret")]);
    assert_eq!(lines[4], [(Keyword, "nop")]);
}

#[test]
fn table_lookups() {
    for r in ["rax", "eax", "al", "rip", "xmm0", "k7", "zmm31", "bnd0"] {
        assert_eq!(lookup(r), Some(Class::Register), "register `{r}` lost");
        assert_eq!(lookup(&format!("not_{r}")), None);
    }
    for m in [
        "mov",
        "add",
        "ret",
        "call",
        "jmp",
        "endbr64",
        "addps",
        "pshuflw",
        "movddup",
        "vpternlogd",
        "kmovq",
        "mulx",
        "vfmadd231ps",
        "aeskeygenassist",
        "sha256rnds2",
        "cmpxchg16b",
        "clflushopt",
        "rdrand",
        "rdfsbase",
        "fmulp",
        "vmxon",
        "cmovp",
    ] {
        assert_eq!(lookup(m), Some(Class::Mnemonic), "mnemonic `{m}` lost");
    }
    for d in [
        "align", "textequ", "use64", "strict", "section", "%define", "PROC",
    ] {
        assert_eq!(lookup(d), Some(Class::Directive), "directive `{d}` lost");
    }
    assert_eq!(lookup("Proc"), None);
    assert_eq!(lookup("hello"), None);
}
