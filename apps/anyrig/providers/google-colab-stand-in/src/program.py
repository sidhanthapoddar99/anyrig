# Stands in for a program of Google. It hands its words to the stand-in and says what that answers.
import json, os, sys, urllib.request

asked = json.dumps({
    "program": os.path.basename(sys.argv[0]),
    "words": sys.argv[1:],
    "folder": os.environ.get("CLOUDSDK_CONFIG"),
    "has_other_login": "GOOGLE_APPLICATION_CREDENTIALS" in os.environ,
}).encode()
request = urllib.request.Request("http://ADDRESS/program", asked, {"Content-Type": "application/json"})
answer = json.load(urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request))
sys.stdout.write(answer["out"])
sys.stderr.write(answer["error"])
sys.exit(answer["code"])
