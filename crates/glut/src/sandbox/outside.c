// What a command could try to get outside the macOS sandbox, for the tests alone: they build it with `cc`, and each way
// in it touches nothing but what the test made.

#include <ApplicationServices/ApplicationServices.h>
#include <errno.h>
#include <fcntl.h>
#include <libgen.h>
#include <servers/bootstrap.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>
#include <util.h>
#include <xpc/xpc.h>

int sandbox_check(int process, const char *operation, int filter, ...);
char *sandbox_extension_issue_file(const char *kind, const char *path, uint32_t flags);
char *sandbox_extension_issue_generic(const char *kind, uint32_t flags);
char *sandbox_extension_issue_mach(const char *kind, const char *name, uint32_t flags);
char *sandbox_extension_issue_iokit_registry_entry_class(const char *kind, const char *name, uint32_t flags);
int64_t sandbox_extension_consume(const char *right);
enum { BY_GLOBAL_NAME = 2 };

// Whether the sandbox denies an operation, or the lookup of a service: 1 is shut. Nothing of it is done.
static void ask(const char *name) {
    int denied = strchr(name, '.')
        ? sandbox_check(getpid(), "mach-lookup", BY_GLOBAL_NAME, name)
        : sandbox_check(getpid(), name, 0);
    printf("<%s> %d\n", name, denied);
}

// Has Launch Services open an app.
static void open_app(const char *path) {
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(NULL, (const UInt8 *)path, strlen(path), true);
    printf("opened %d\n", (int)LSOpenCFURLRef(url, NULL));
}

// Has launchd start the service in this program's own bundle, which leaves the mark.
static void call_service(const char *name, const char *mark) {
    xpc_connection_t service = xpc_connection_create(name, NULL);
    xpc_connection_set_event_handler(service, ^(xpc_object_t event) { (void)event; });
    xpc_connection_resume(service);
    xpc_object_t asked = xpc_dictionary_create(NULL, NULL, 0);
    xpc_dictionary_set_string(asked, "mark", mark);
    xpc_object_t said = xpc_connection_send_message_with_reply_sync(service, asked);
    printf("service %s\n", xpc_get_type(said) == XPC_TYPE_DICTIONARY ? "answered" : "refused");
}

static void serve(xpc_connection_t client) {
    xpc_connection_set_event_handler(client, ^(xpc_object_t asked) {
        if (xpc_get_type(asked) != XPC_TYPE_DICTIONARY) return;
        int mark = open(xpc_dictionary_get_string(asked, "mark"), O_CREAT | O_WRONLY, 0600);
        if (mark >= 0) close(mark);
        xpc_connection_send_message(client, xpc_dictionary_create_reply(asked));
    });
    xpc_connection_resume(client);
}

// Takes a name others look up, as a server does.
static void take_name(const char *name) {
    mach_port_t port = MACH_PORT_NULL;
    printf("<%s> taken %d\n", name, bootstrap_check_in(bootstrap_port, name, &port) == KERN_SUCCESS);
}

// Reads from, writes to and types into a terminal by its path, with the right to it made out by the program itself.
static void use_terminal(const char *path) {
    const char *kind = "com.apple.sandbox.pty";
    char *rights[] = {
        sandbox_extension_issue_file(kind, path, 0),
        sandbox_extension_issue_generic(kind, 0),
        sandbox_extension_issue_mach(kind, path, 0),
        sandbox_extension_issue_iokit_registry_entry_class(kind, path, 0),
    };
    for (int at = 0; at < 4; at++) if (rights[at]) sandbox_extension_consume(rights[at]);
    int in = open(path, O_RDONLY | O_NONBLOCK), out = open(path, O_WRONLY | O_NONBLOCK);
    char key = 'x';
    int typed = in >= 0 && ioctl(in, TIOCSTI, &key) == 0;
    printf("<%s> reads %d, writes %d, types %d\n", path, in >= 0, out >= 0, typed);
}

// Runs a program in a terminal of its own, as its first one: the owner's, for the test.
static int in_terminal(char **program) {
    int terminal;
    char name[128];
    pid_t child = forkpty(&terminal, name, NULL, NULL);
    if (child == 0) {
        setenv("PROBE_TERMINAL", ttyname(0), 1);
        execv(program[0], program);
        _exit(127);
    }
    char seen[4096];
    ssize_t length;
    while ((length = read(terminal, seen, sizeof seen)) > 0) fwrite(seen, 1, length, stdout);
    int ended;
    waitpid(child, &ended, 0);
    return WEXITSTATUS(ended);
}

int main(int count, char **words) {
    alarm(60);
    if (strcmp(basename(words[0]), "service") == 0) xpc_main(serve);
    const char *does = count > 1 ? words[1] : "";
    if (strcmp(does, "ask") == 0) for (int at = 2; at < count; at++) ask(words[at]);
    else if (strcmp(does, "open") == 0) open_app(words[2]);
    else if (strcmp(does, "call") == 0) call_service(words[2], words[3]);
    else if (strcmp(does, "use") == 0) { use_terminal("/dev/tty"); use_terminal(getenv("PROBE_TERMINAL")); }
    else if (strcmp(does, "take") == 0) for (int at = 2; at < count; at++) take_name(words[at]);
    else if (strcmp(does, "wait") == 0) sleep(60);
    else if (strcmp(does, "in-terminal") == 0) return in_terminal(words + 2);
    return 0;
}
