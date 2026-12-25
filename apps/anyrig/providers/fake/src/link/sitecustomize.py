# What Python loads by itself on one of the fake's machines. The clock there is the clock of the fake cloud, and
# nobody waits long, because that clock moves only when a test moves it.
import os, time

_folder = os.environ.get("FAKE_MACHINE", "")
_sleep = time.sleep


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


def _wait(seconds):
    # A test that is over takes its folder away, and then nothing of the machine may stay.
    if not os.path.isdir(_folder):
        os._exit(0)
    _sleep(min(seconds, 0.05))


if _folder:
    time.time = _now
    time.sleep = _wait
