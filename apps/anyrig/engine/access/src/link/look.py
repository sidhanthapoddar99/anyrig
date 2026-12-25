# What a new link asks first, and what sets the end. Everything it finds goes back as one line of JSON.
# `both.py` stands before it.

NAMES = ("server", "end", "end.seen")
MOST = 4096


def text_of(folder, name):
    try:
        with open(os.path.join(folder, name), "rb") as file:
            return base64.b64encode(file.read(MOST)).decode()
    except FileNotFoundError:
        return None


def write(folder, name, text):
    name = os.path.join(folder, name)
    with open(name + ".new", "w") as file:
        file.write(text)
        file.flush()
        os.fsync(file.fileno())
    os.rename(name + ".new", name)


def sh(text, seconds):
    try:
        done = subprocess.run(
            ["sh", "-c", text], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            timeout=seconds,
        )
        return done.returncode
    except subprocess.TimeoutExpired:
        return None


# With `mark` it writes whose the machine is, but never over the mark of another record. With `end` it writes the
# moment of the end, and starts the program when none runs. With `test` it tries whether an end from inside works.
def look(folder, record, mark, end, program, test, wait):
    folder = folder or os.path.join(os.getcwd(), ".anyrig")
    before, was_running = text_of(folder, "server"), None
    # A machine without a mark is only for the start, which brings one.
    is_free = before is None and mark is not None
    if before is not None:
        try:
            is_free = json.loads(base64.b64decode(before)).get("server") == record
        except (ValueError, AttributeError):
            pass
    if is_free and mark is not None:
        os.makedirs(folder, 0o700, exist_ok=True)
        write(folder, "server", mark)
    if is_free and end is not None:
        write(folder, "end", "%s %d\n" % (record, end))
    if is_free and program is not None:
        text, words = program[0], [record, folder, program[1]]
        was_running = is_running(text, words)
        if not was_running:
            start(text, words)
    # The program looks at the file every ten seconds, so what it says about a new end takes that long.
    until = time.monotonic() + wait
    while is_free and time.monotonic() < until:
        now, seen = text_of(folder, "end"), text_of(folder, "end.seen")
        first = lambda text: base64.b64decode(text or "").split()[:2]
        if now is not None and first(now) == first(seen):
            break
        time.sleep(0.2)
    said = {name: text_of(folder, name) for name in NAMES}
    said.update(folder=folder, clock=int(time.time()), programs=programs(), was_running=was_running)
    said["test"] = None if test is None or not is_free else sh(test, 60)
    print(json.dumps(said), flush=True)
