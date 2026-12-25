# The half of a run that works on the machine. It does there what sshd does elsewhere: it holds the three
# streams of a script, and hands on what goes in and what comes out.
#
# It is sent with every call and never kept as a file, so what runs is always what this anyrig has sent.
# `both.py` stands before it.

SIZE = 8 * 1024 * 1024  # of one file with a part of a stream
WAITING = 64  # such files that nobody has fetched yet. Then the script waits, as it does over a slow connection
PIECE = 48 * 1024  # of one line that is handed over
WORD = 600  # seconds without a word or more input. Then the input ends, and a script without a word ends too
ALONE = 120  # seconds without anybody who follows a step of anyrig's own. Then it ends as with a cut connection


def path(there, *names):
    return os.path.join(there, *[str(name) for name in names])


def write(name, text):
    with open(name + ".new", "wb") as file:
        file.write(text)
        file.flush()
        os.fsync(file.fileno())
    os.rename(name + ".new", name)


def say(*what):
    sys.stdout.write(json.dumps(what) + "\n")
    sys.stdout.flush()


def is_there(name):
    return os.path.exists(name)


# While a command runs, its holder looks after the program that ends the machine, because the command can end that
# one by mistake. When it cannot be started again, the holder ends the machine itself at the time. The other way
# round nothing is ever started again, because the command would run twice.
def guard(folder, text, words):
    while True:
        try:
            is_well = is_running(text, words)
            if not is_well:
                start(text, words)
                time.sleep(1)
                is_well = is_running(text, words)
        except OSError:
            is_well = False
        if not is_well:
            try:
                with open(path(folder, "end")) as file:
                    record, second = file.read(200).split()
                is_over = record != words[0] or int(second) <= time.time()
            except (OSError, ValueError):
                is_over = True
            if is_over:
                subprocess.run(["sh", "-c", words[2]], stdin=subprocess.DEVNULL)
        time.sleep(10)


# What the program does that stays beside the script until both of its streams have ended.
#
# What the other side sends lies in `inbox`, a folder of its own. It comes as files and not with a call.
def hold(there, inbox, is_command, end):
    with open(path(there, "line")) as file:
        line = file.read()
    # The secret of the marks stands in it, and nothing of the command may read it.
    os.remove(path(there, "line"))
    home = os.path.expanduser("~")
    script = subprocess.Popen(
        ["sh", "-c", line],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        cwd=home if os.path.isdir(home) else "/",
        start_new_session=True,
        close_fds=True,
    )

    def is_left():
        if is_there(path(inbox, "closed")):
            return True
        if is_command:
            return False
        try:
            return time.time() - os.stat(path(there, "seen")).st_mtime > ALONE
        except OSError:
            return True

    def feed():
        at, since = 0, time.monotonic()
        try:
            while script.poll() is None:
                name = path(inbox, "in.%d" % at)
                part = None
                try:
                    with open(name, "rb") as file:
                        part = file.read()
                except OSError:
                    pass
                # The first line says how long the part is, so one that is still being written is left alone.
                head, _, body = (part or b"").partition(b"\n")
                words = head.split()
                if len(words) == 2 and words[1].isdigit() and int(words[1]) == len(body):
                    script.stdin.write(body)
                    script.stdin.flush()
                    os.remove(name)
                    at, since = at + 1, time.monotonic()
                    if words[0] == b"last":
                        break
                elif time.monotonic() - since > WORD or is_left():
                    break
                else:
                    time.sleep(0.05)
                    # A part whose answer was lost is sent again, and may come when it was read already. The other
                    # side takes a part that lies there for one that nobody has read, and would wait for ever.
                    for name in os.listdir(inbox):
                        if name[3:].isdigit() and int(name[3:]) < at:
                            os.remove(path(inbox, name))
        except OSError:
            pass
        try:
            script.stdin.close()
        except OSError:
            pass

    def keep(stream, name):
        at, size, file = 0, 0, open(path(there, "%s.0" % name), "wb")
        while True:
            ready, _, _ = select.select([stream], [], [], 1)
            if is_left():
                break
            if not ready:
                continue
            piece = os.read(stream.fileno(), 65536)
            if not piece:
                break
            while piece:
                part = piece[: SIZE - size]
                file.write(part)
                file.flush()
                size, piece = size + len(part), piece[len(part) :]
                if size == SIZE:
                    file.close()
                    at, size = at + 1, 0
                    while is_there(path(there, "%s.%d" % (name, at - WAITING))) and not is_left():
                        time.sleep(0.2)
                    file = open(path(there, "%s.%d" % (name, at)), "wb")
        file.close()
        # A script that goes on writing ends now, as it would in a pipe.
        stream.close()

    work = [
        threading.Thread(target=feed, daemon=True),
        threading.Thread(target=keep, args=(script.stdout, "out")),
        threading.Thread(target=keep, args=(script.stderr, "err")),
    ]
    if is_command:
        folder = os.path.dirname(os.path.dirname(there))
        threading.Thread(target=guard, args=(folder, *end), daemon=True).start()
    for one in work:
        one.start()
    for one in work[1:]:
        one.join()
    code = script.wait()
    write(path(there, "code"), str(code if code >= 0 else 128 - code).encode())
    clear(inbox)


# Starts a script that waits for its word. It answers once the script is there.
def begin(folder, inbox, name, line, is_command, end, text):
    runs = path(folder, "runs")
    os.makedirs(runs, 0o700, exist_ok=True)
    os.makedirs(os.path.dirname(inbox), 0o700, exist_ok=True)
    sweep(runs, os.path.dirname(inbox))
    there = path(runs, name)
    # The name is new for each try, so a call that comes twice starts nothing the second time.
    os.mkdir(there, 0o700)
    os.mkdir(inbox, 0o700)
    with open(path(there, "line"), "w") as file:
        file.write(line)
    with open(path(there, "seen"), "w"):
        pass
    call = "\nhold(%r, %r, %r, %r)\n" % (there, inbox, bool(is_command), end)
    subprocess.Popen(
        [sys.executable, "-c", text + call],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        # Another folder, because Python would load a module of the person's files from this one.
        cwd="/",
        start_new_session=True,
        close_fds=True,
    )


# Removes the runs whose code somebody has fetched. Not at once, because that answer may have been lost, and
# then somebody asks for it again. What came late for a run that is gone goes too.
def sweep(runs, inboxes):
    for name in os.listdir(runs):
        there = path(runs, name)
        try:
            if time.time() - os.stat(path(there, "fetched")).st_mtime > 600:
                clear(there)
        except OSError:
            pass
    for name in os.listdir(inboxes):
        if not is_there(path(runs, name)):
            clear(path(inboxes, name))


def clear(there):
    try:
        for name in os.listdir(there):
            os.remove(path(there, name))
        os.rmdir(there)
    except OSError:
        pass


# Hands over what the script has printed from these two places on, until `most` bytes are out or it has ended.
# With `first` it stops at the first mark, which has a zero byte at both ends.
def follow(there, places, most, first):
    names, sent, zeros, pause = ("out", "err"), 0, 0, 0.01
    for name, place in zip(names, places):
        for at in range(place // SIZE - 1, -1, -1):
            if not is_there(path(there, "%s.%d" % (name, at))):
                break
            os.remove(path(there, "%s.%d" % (name, at)))
    seen = 0
    while True:
        if time.monotonic() - seen > 5 or not seen:
            os.utime(path(there, "seen"))
            seen = time.monotonic()
            # Whoever follows a script that prints nothing knows by this that the connection still stands.
            say("still")
        # Looked at first: what was printed before the code is all there then.
        has_ended, moved = is_there(path(there, "code")), False
        for which, name in enumerate(names):
            for _ in range(16):
                place = places[which]
                piece = b""
                try:
                    with open(path(there, "%s.%d" % (name, place // SIZE)), "rb") as file:
                        file.seek(place % SIZE)
                        piece = file.read(PIECE)
                except OSError:
                    pass
                if not piece:
                    break
                say(which, place, base64.b64encode(piece).decode())
                places[which] += len(piece)
                sent, moved = sent + len(piece), True
                zeros += piece.count(b"\0") if which else 0
        if moved:
            pause = 0.01
            if sent >= most or first and zeros >= 2:
                return say("more")
            continue
        if has_ended:
            with open(path(there, "fetched"), "w"):
                pass
            with open(path(there, "code")) as file:
                return say("code", int(file.read()))
        time.sleep(pause)
        pause = min(pause * 1.5, 0.25)


# Runs one script to its end beside everything else, and hands over the first of what it printed.
def aside(line, seconds, most):
    done = subprocess.run(["sh", "-c", line], stdin=subprocess.DEVNULL, capture_output=True, timeout=seconds)
    say(done.returncode, base64.b64encode(done.stdout[:most]).decode())
