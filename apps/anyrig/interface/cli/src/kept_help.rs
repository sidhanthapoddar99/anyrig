//! What a person needs to know before servers start while they do not look.

pub(crate) const FLEETS: &str = "\
A fleet is a number of servers of one kind, with one end and one limit in dollars for all of them together.
--max-usd counts everything that it ever costs, also a server that replaces a lost one.

The work:
  --each -- COMMAND        runs the command once on every server.
  --tasks FILE -- COMMAND  runs it once for each line of the file. The line is its last word.
  Neither                  leaves the servers to you: anyrig exec bench-1 -- ./run.sh
  The command finds ANYRIG_FLEET, ANYRIG_FLEET_NUMBER, ANYRIG_FLEET_COUNT and ANYRIG_TASK.
  What it prints is kept in the home, in fleets/<ID>/<task>.out.
  With --pull, a task that left nothing at that path counts as failed.

A task can run twice. When a server is lost in the middle of one, the task begins again on another server, up to
three times. So a command that sends or pays something has to know whether it did so before. A command that ended
with an error is not repeated, unless --retries says so.

The next task is handed out while anyrig looks: anyrig fleets wait, or anyrig serve. With --spread even each
server gets its whole share at the start, and then it needs nobody. A server without work ends sooner than its own
end, unless --keep is given.

Exit codes of anyrig fleets wait:
   0  Every task is done.
   1  A task failed or was given up. The answer names each one.
  The others are those of anyrig --help.";

pub(crate) const POOLS: &str = "\
Describe a pool in config.toml first. Turning it on shows what it can cost, and asks once. From then on servers are
started without a question, up to its dollars a day, while anyrig serve runs.

  [pools.ci]
  type = \"c7i.2xlarge\"     # or need = \"cpus=8,mem=32G\"
  day = 10                  # the most dollars in 24 hours, for waiting and for working
  ready = 2                 # how many wait. 1 when left out
  hours = 2                 # how long each one may live. 2 when left out
  idle = \"30m\"              # the pool rests after so long without a request. 30m when left out
  open = \"09:00-19:00\"      # only then are servers kept, by this computer's clock

Take a server from it: anyrig up --pool ci. With --for it shows what more time adds, and asks. A server that was in
use never goes back into its pool.
After a change in the config, turn the pool on again to agree to the new numbers. Without anyrig serve nothing is
started, and every waiting server still ends by itself.";

pub(crate) const MODELS: &str = "\
A model runs on one server and answers there on 127.0.0.1 only. anyrig opens a way to it from a port of this
computer, over ssh, while anyrig serve or anyrig models open runs. No other computer can reach it.

  --vllm MODEL               vLLM with this model, on port 8000. anyrig makes a key for it.
  --image IMAGE --port N     any image. The words behind two dashes go to it.
  --port N -- COMMAND        a program on the server. It has to listen on 127.0.0.1.
  Give --health PATH when it does not answer 200 on /health.

The server needs an NVIDIA driver, and for an image also Docker with the NVIDIA runtime. anyrig looks first and
installs neither. Where a server is a container itself, only the form with a command works.

A client that speaks the way of OpenAI takes the address that anyrig models shows, and the key:
  export OPENAI_BASE_URL=http://127.0.0.1:PORT/v1
  export OPENAI_API_KEY=$(anyrig models show chat --key)

A secret is given by its name. Its value goes from this computer's environment over ssh into a file on the server
that only its user can read. No record, no log and no command line has it.

A program that answered before and ends is started again up to three times. A model that never answers ends its
server after --ready-within, and what it printed is kept here.";
