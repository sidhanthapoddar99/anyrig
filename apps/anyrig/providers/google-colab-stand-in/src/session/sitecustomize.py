# What Python loads by itself in a session of the stand-in. All sessions run on this one computer, and each sees only
# its own programs. Where the test shares a clock, a session goes by that one, and nobody in it waits long, because
# that clock moves on when somebody moves it.
import os, time

_mark = ("STAND_IN_SESSION=" + os.environ.get("STAND_IN_SESSION", "")).encode()
_clock = os.environ.get("STAND_IN_CLOCK")
_listdir, _time, _sleep = os.listdir, time.time, time.sleep


def _is_here(name):
    try:
        with open("/proc/%s/environ" % name, "rb") as file:
            return _mark in file.read().split(b"\0")
    except OSError:
        return False


def _list(path="."):
    names = _listdir(path)
    if path != "/proc":
        return names
    return [name for name in names if not name.isdigit() or _is_here(name)]


def _now():
    try:
        with open(_clock) as file:
            return _time() + sum(int(line) for line in file) / 1000
    except (OSError, ValueError):
        return _time()


def _wait(seconds):
    _sleep(min(seconds, 0.05))


os.listdir = _list
if _clock:
    time.time, time.sleep = _now, _wait
