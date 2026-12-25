# The interpreter behind one kernel of the stand-in. It reads one request in each line and answers with the same
# messages as ipykernel, one JSON in each line. What a program that it starts writes to its own output goes
# nowhere, because only a notebook would show it.
import io, json, os, signal, sys, threading, time, uuid

wire = os.fdopen(os.dup(1), "w", encoding="utf-8")
asked = os.fdopen(os.dup(0), "r", encoding="utf-8")
nothing = os.open(os.devnull, os.O_RDWR)
for number in (0, 1, 2):
    os.dup2(nothing, number)
os.environ["STAND_IN_KERNEL_PROCESS"] = str(os.getpid())

lock = threading.Lock()
parent = {}


def say(channel, kind, content):
    message = {
        "channel": channel,
        "header": {"msg_id": str(uuid.uuid4()), "msg_type": kind, "username": "kernel", "session": "kernel",
                   "date": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "version": "5.3"},
        "parent_header": parent,
        "metadata": {},
        "content": content,
        "buffers": [],
    }
    # An interrupt in the middle of a line would leave half a message.
    signals = signal.pthread_sigmask(signal.SIG_BLOCK, [signal.SIGINT])
    try:
        with lock:
            wire.write(json.dumps(message) + "\n")
            wire.flush()
    finally:
        signal.pthread_sigmask(signal.SIG_SETMASK, signals)


class Output(io.TextIOBase):
    def __init__(self, name):
        self.called = name

    def writable(self):
        return True

    def write(self, text):
        if text:
            say("iopub", "stream", {"name": self.called, "text": text})
        return len(text)


sys.stdout, sys.stderr = Output("stdout"), Output("stderr")
scope = {"__name__": "__main__"}
count = 0
while True:
    # An interrupt while nothing runs changes nothing, as in ipykernel.
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    line = asked.readline()
    if not line:
        break
    request = json.loads(line)
    parent, count = request["header"], count + 1
    say("iopub", "status", {"execution_state": "busy"})
    say("iopub", "execute_input", {"code": request["code"], "execution_count": count})
    reply = {"status": "ok", "execution_count": count, "payload": [], "user_expressions": {}}
    try:
        signal.signal(signal.SIGINT, signal.default_int_handler)
        exec(compile(request["code"], "<code>", "exec"), scope)
        signal.signal(signal.SIGINT, signal.SIG_IGN)
    except BaseException as error:
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        # ipykernel colours its texts, so whoever shows them has to take that out.
        shown = {"ename": type(error).__name__, "evalue": str(error),
                 "traceback": ["\x1b[0;31m%s\x1b[0m: %s" % (type(error).__name__, error)]}
        say("iopub", "error", shown)
        reply = {"status": "error", "execution_count": count, "user_expressions": {}, "payload": [], **shown}
    say("shell", "execute_reply", reply)
    say("iopub", "status", {"execution_state": "idle"})
