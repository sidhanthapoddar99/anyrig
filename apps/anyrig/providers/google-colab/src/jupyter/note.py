# Runs in a new kernel before the code itself.


# Jupyter drops what a kernel prints faster than 1,000,000 bytes a second over 3 seconds, and what is dropped is
# lost. So the code prints more slowly than that, and waits while it is too far ahead.
def slow():
    import json, sys, time

    a_second, ahead, a_message, piece = 700000, 0.5, 1000, 65536
    stream, now = sys.stdout, time.monotonic
    write, flush, due = stream.write, stream.flush, [0.0]

    def wait(cost):
        due[0] = max(due[0], now() - ahead) + cost / a_second
        time.sleep(max(0.0, due[0] - now()))

    def slowed(text):
        for at in range(0, len(text), piece):
            part = text[at : at + piece]
            # It travels as JSON, where some letters take more room.
            wait(len(json.dumps(part)))
            write(part)
        return len(text)

    # What is flushed goes as a message of its own, and that has a length too.
    def flushed():
        wait(a_message)
        flush()

    stream.write, stream.flush = slowed, flushed


# Writes the kernel's ID down for as long as the kernel lives, so that a later anyrig finds the kernels of one that
# was killed, and prints the IDs of the others that live. A note whose kernel is gone goes here and not through the
# files API, because Jupyter's server denies that there is a file in a folder with a dot in front.
def note():
    import atexit, os

    base = os.path.join(os.getcwd(), ".anyrig")
    folder = os.path.join(base, "kernels")
    own = os.path.join(folder, "KERNEL")

    def forget():
        try:
            os.remove(own)
        except OSError:
            pass

    # When a process began, because its number alone can belong to another one later.
    def born(process):
        with open("/proc/%s/stat" % process) as file:
            return file.read().rpartition(") ")[2].split()[19]

    def lives(name):
        with open(os.path.join(folder, name)) as file:
            words = file.read(100).split()
        # One that is just being written.
        if len(words) != 2:
            return True
        try:
            return born(int(words[0])) == words[1]
        except (OSError, ValueError, IndexError):
            return False

    try:
        # Whoever owns the machine makes this folder first, together with the mark that says whose it is.
        if not os.path.isdir(base):
            return
        os.makedirs(folder, 0o700, exist_ok=True)
        others = []
        for name in sorted(os.listdir(folder)):
            if lives(name):
                others.append(name)
            else:
                os.remove(os.path.join(folder, name))
        with open(own, "w") as file:
            file.write("%d %s" % (os.getpid(), born(os.getpid())))
        atexit.register(forget)
        print("\n".join(others[:20]))
    except OSError:
        pass


slow()
note()
del slow, note
