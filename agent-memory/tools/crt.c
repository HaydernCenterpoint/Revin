/* Minimal program start for the UCRT, standing in for msvcrt.lib. */
typedef unsigned long long u64;
int main(int, char **, char **);
int _configure_narrow_argv(int); int _initialize_narrow_environment(void);
int *__p___argc(void); char ***__p___argv(void); char **_get_initial_narrow_environment(void);
void _set_app_type(int); __declspec(noreturn) void exit(int);
int _fltused = 0x9875;
void mainCRTStartup(void) {
    _set_app_type(1);
    _configure_narrow_argv(1);
    _initialize_narrow_environment();
    exit(main(*__p___argc(), *__p___argv(), _get_initial_narrow_environment()));
}
/* Thread-local storage directory the loader reads. */
unsigned int _tls_index = 0;
#pragma section(".tls", long, read, write)
#pragma section(".tls$ZZZ", long, read, write)
#pragma section(".CRT$XLA", long, read)
#pragma section(".CRT$XLZ", long, read)
__declspec(allocate(".tls")) char _tls_start = 0;
__declspec(allocate(".tls$ZZZ")) char _tls_end = 0;
typedef void (__stdcall *tls_cb)(void *, unsigned long, void *);
__declspec(allocate(".CRT$XLA")) const tls_cb __xl_a = 0;
__declspec(allocate(".CRT$XLZ")) const tls_cb __xl_z = 0;
#pragma section(".rdata$T", long, read)
struct tls_dir { u64 start, end, index, callbacks; unsigned int zero, flags; };
__declspec(allocate(".rdata$T")) const struct tls_dir _tls_used = {
    (u64)&_tls_start, (u64)&_tls_end, (u64)&_tls_index, (u64)(&__xl_a + 1), 0, 0 };
