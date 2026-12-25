# What stands in for `google.colab.runtime` in a session. The real one sends the same request to the machine that
# holds the session, and needs no login for it.
import os, urllib.request


def unassign():
    in_kernel = os.environ.get("STAND_IN_KERNEL_PROCESS") == str(os.getpid())
    request = urllib.request.Request(
        "http://%s/unassign" % os.environ["TBE_RUNTIME_ADDR"], b"",
        {"X-Session": os.environ["STAND_IN_SESSION"], "X-In-Kernel": "yes" if in_kernel else "no"})
    urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=60).close()
