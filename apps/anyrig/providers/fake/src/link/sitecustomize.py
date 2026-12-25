# What Python loads by itself on one of the fake's machines. The clock there is the clock of the fake cloud, and
# nobody waits long, because that clock moves only when a test moves it. A machine sees only its own programs, although
# all of them run on this one computer.
import os, time

_folder = os.environ.get("FAKE_MACHINE", "")
_sleep = time.sleep
_listdir = os.listdir


def _now():
    try:
        with open(os.path.join(os.path.dirname(_folder), "now")) as file:
            return float(file.read()) + _off()
    except (OSError, ValueError):
        return 0.0


def _off():
    try:
        with open(os.path.join(_folder, "clock-off")) as file:
            return float(file.read())
    except (OSError, ValueError):
        return 0.0


# How much more has passed than did. It only grows, so the clock that counts what has passed never goes back.
def _passed():
    try:
        with open(os.path.join(_folder, "passed")) as file:
            return int(file.read())
    except (OSError, ValueError):
        return 0


def _wait(seconds):
    # A test that is over takes its folder away, and then nothing of the machine may stay.
    if not os.path.isdir(_folder):
        os._exit(0)
    _sleep(min(seconds, 0.05))


def _is_here(name):
    try:
        with open("/proc/%s/environ" % name, "rb") as file:
            return ("FAKE_MACHINE=" + _folder).encode() in file.read().split(b"\0")
    except OSError:
        return False


def _list(path="."):
    names = _listdir(path)
    if path != "/proc":
        return names
    return [name for name in names if not name.isdigit() or _is_here(name)]


if _folder:
    _monotonic = time.monotonic
    time.time = _now
    time.monotonic = lambda: _monotonic() + _passed()
    time.sleep = _wait
    os.listdir = _list
