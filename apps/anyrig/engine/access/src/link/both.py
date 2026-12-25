# What more than one of the calls needs: the program that ends the machine, found and started.
import base64, json, os, select, signal, subprocess, sys, threading, time


# Each program that calls itself the end of a machine, with its words and whether it can run.
def programs():
    found = []
    for name in os.listdir("/proc"):
        if not name.isdigit():
            continue
        try:
            with open("/proc/%s/cmdline" % name, "rb") as file:
                words = file.read().split(b"\0")[:-1]
            if len(words) < 4 or words[3] != b"anyrig-end":
                continue
            with open("/proc/%s/stat" % name, "rb") as file:
                state = file.read().rpartition(b") ")[2][:1].decode()
        except OSError:
            continue
        words = [base64.b64encode(word).decode() for word in words[2:]]
        found.append({"pid": int(name), "state": state, "words": words})
    return found


# The program loads nothing from the person's files, so it starts in another folder. The kernel ends the ones that
# take the most memory first, and this one has to stay.
def start(text, words):
    program = subprocess.Popen(
        [sys.executable, "-c", text, "anyrig-end", *words],
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        cwd="/", start_new_session=True, close_fds=True,
    )
    try:
        with open("/proc/%d/oom_score_adj" % program.pid, "w") as file:
            file.write("-1000")
    except OSError:
        pass


def is_running(text, words):
    fits = [base64.b64encode(word.encode()).decode() for word in [text, "anyrig-end", *words]]
    return any(one["words"] == fits and one["state"] in "RSDI" for one in programs())
