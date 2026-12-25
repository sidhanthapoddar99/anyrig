//! What a person needs to know before servers start while they do not look.

pub(crate) const FLEETS: &str = "\
A fleet is a number of servers of one kind, with one end and one limit in dollars for all of them together.
--max-usd counts all that it ever costs, also a server that replaces a lost one and what the pulls send.

The work:
  --each -- COMMAND        runs the command once on every server.
  --tasks FILE -- COMMAND  runs it once for each line of the file. The line is its last word.
  Neither                  leaves the servers to you: anyrig exec bench-1 -- ./run.sh
  The command finds ANYRIG_FLEET, ANYRIG_FLEET_NUMBER, ANYRIG_FLEET_COUNT and ANYRIG_TASK.
  Each task is a background job. Read what one printed: anyrig jobs output <job>
  With --pull, each task brings its files into the folder <LOCAL>/<number of the task>.

A task never runs on two servers at once. When its server is lost in the middle, it is named as lost and does not run
again, because nobody knows how much of it was done. With --repeat-lost it runs again, up to three times. A command
that ended with an error runs again only with --retries.

A lost server is replaced only with --replace, by the same choice and under the same limit, and for no more an hour
than the first ones. After three starts in a row that gave none it stops and says so.

A server without work ends sooner than its own end, unless --keep is given. One whose files could not come here stays
until the end of the fleet. To give one server more time: anyrig extend bench-3 --for 1h
The next tasks are handed out by the background service, or by anyrig fleets wait.

Exit codes of anyrig fleets wait:
   0  Every task is done.
   1  A task failed, was lost or was given up. The answer names each one.
  The others are those of anyrig --help.";

pub(crate) const POOLS: &str = "\
Describe a pool in config.toml first. Turning it on shows what it can cost, and asks once. From then on servers are
started without a question, up to its dollars a day, while the background service runs. A pool belongs to no project,
so turn it on outside of one.

  [pools.ci]
  type = \"c7i.2xlarge\"     # or need = \"cpus=8,mem=32G\"
  day = 10                  # the most dollars in 24 hours, for waiting and for working
  ready = 2                 # how many wait. 1 when left out
  hours = 2                 # how long each one may live. 2 when left out
  days = 7                  # after so many days it turns itself off. 7 when left out
  idle = \"30m\"              # the pool rests after so long without a request. 30m when left out
  open = \"09:00-19:00\"      # only then are servers kept, by this computer's clock
  image = \"tools\"           # start them from this image

Take a server from it: anyrig up --pool ci. With --for it shows what more time adds, and asks. A server that was in
use never goes back into its pool.
After a change in the config, turn the pool on again to agree to the new numbers. After three starts in a row that gave
no server it starts nothing until you turn it on again. Every waiting server ends by itself, also when nobody looks.";

pub(crate) const MODELS: &str = "\
A model runs on one server and answers there on 127.0.0.1 only. The background service opens a way to it from a port of
this computer, over ssh, or anyrig models open does. No other computer can reach it.

  --vllm MODEL                   vLLM with this model, on port 8000. anyrig makes a key for it.
  --container IMAGE --port N     any container image. The words behind two dashes go to it.
  --port N -- COMMAND            a program on the server. It has to listen on 127.0.0.1.
  Give --health PATH when it does not answer 200 on /health.

The server needs an NVIDIA driver, and for a container also Docker with the NVIDIA runtime. anyrig looks first and
installs neither. Where a server is a container itself, only the form with a command works. A container image is named
with its version or its digest, so that nobody else decides what runs there tomorrow.

A client that speaks the way of OpenAI takes the address that anyrig models shows, and the key:
  export OPENAI_BASE_URL=http://127.0.0.1:PORT/v1
  export OPENAI_API_KEY=$(anyrig models show chat --key)

A secret is given by its name. Its value goes from this computer's environment over ssh into a file on the server
that only its user can read. No record, no log and no command line has it.

A program that answered before and ends is started again up to three times. A model that never answers ends its
server after --ready-within. What it printed stays here, as the output of its job.";
