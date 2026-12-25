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
# was killed, and prints the IDs that already stand there.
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

    try:
        # Whoever owns the machine makes this folder first, together with the mark that says whose it is.
        if not os.path.isdir(base):
            return
        os.makedirs(folder, 0o700, exist_ok=True)
        others = sorted(os.listdir(folder))[:20]
        with open(own, "w"):
            pass
        atexit.register(forget)
        print("\n".join([folder, *others]))
    except OSError:
        pass


slow()
note()
del slow, note
