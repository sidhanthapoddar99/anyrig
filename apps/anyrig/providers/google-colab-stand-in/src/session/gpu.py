# Stands in for `nvidia-smi` in a session, with the fields that a person can ask it for.
import json, os, sys

words = sys.argv[1:]
with open(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "gpu")) as file:
    shown = json.load(file)
asked = [word.split("=", 1)[1] for word in words if word.startswith("--query-gpu=")]
form = [word.split("=", 1)[1] for word in words if word.startswith("--format=")]
if len(asked) != 1 or len(form) != 1 or len(words) != 2 or not form[0].startswith("csv,noheader"):
    sys.exit("nvidia-smi: the stand-in does not know these words")
bare = "nounits" in form[0]
units = {"memory.total": " MiB", "memory.used": " MiB", "utilization.gpu": " %"}
values = []
for field in asked[0].split(","):
    if field not in shown:
        sys.exit('Field "%s" is not a valid field to query.' % field)
    values.append(str(shown[field]) + ("" if bare else units.get(field, "")))
print(", ".join(values))
