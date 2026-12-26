# Touches each page of a large stack frame; rax holds its size and every register is kept.
    .text
    .globl __chkstk
__chkstk:
    pushq %rcx
    pushq %rax
    leaq 24(%rsp), %rcx
1:  cmpq $4096, %rax
    jb 2f
    subq $4096, %rcx
    testb %cl, (%rcx)
    subq $4096, %rax
    jmp 1b
2:  subq %rax, %rcx
    testb %cl, (%rcx)
    popq %rax
    popq %rcx
    retq
