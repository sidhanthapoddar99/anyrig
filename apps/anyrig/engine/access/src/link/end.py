# The program on a machine that ends it. It runs on without the link that started it, and looks at the clock and
# at the file `end` again and again, because the end can move and one long sleep could not follow it.
#
# Its words: "anyrig-end", the ID of the record, the folder, and the text for `sh` that ends the machine.
import os, subprocess, sys, time

EVERY = 10
_, record, folder, end = sys.argv[1:5]


def moment():
    # A missing or damaged file means that the time is over. Nobody could tell the end otherwise.
    try:
        with open(os.path.join(folder, "end")) as file:
            words = file.read(200).split()
        return int(words[1]) if len(words) == 2 and words[0] == record else 0
    except (OSError, ValueError):
        return 0


def tell(second):
    # The proof that this program lives and goes by that moment: it writes both down at each look.
    name = os.path.join(folder, "end.seen")
    try:
        with open(name + ".new", "w") as file:
            file.write("%s %d %d %d\n" % (record, second, time.time(), os.getpid()))
        os.rename(name + ".new", name)
    except OSError:
        pass


while True:
    second = moment()
    tell(second)
    left = second - time.time()
    if left <= 0:
        break
    time.sleep(max(0.1, min(EVERY, left)))

waits = [5, 10, 20]
while True:
    try:
        subprocess.run(["sh", "-c", end], stdin=subprocess.DEVNULL, timeout=120)
    except (OSError, subprocess.SubprocessError):
        pass
    time.sleep(waits.pop(0) if waits else 60)
