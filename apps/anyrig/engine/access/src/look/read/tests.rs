use super::*;

const UBUNTU: &str = "look 1\nup 5400.25\ncpu 1000 0 500 90000 200 0 50 10 0 0\ncores 4\n\
                      memory 16000000 12000000\ndisk 100000000 20000000\nnet 5000 7000\ngpu none\nend\n";

fn read(text: &str) -> Result<Look, String> {
    look(text.as_bytes(), Timestamp::UNIX_EPOCH)
}

#[test]
fn a_plain_server_is_read_whole() {
    let look = read(UBUNTU).expect("read");
    assert_eq!(look.up, Some(540_025));
    let cpu = Cpu {
        busy: 1550,
        all: 91_760,
    };
    assert_eq!((look.cpu, look.cores), (Some(cpu), Some(4)));
    let memory = look.memory.expect("known");
    assert_eq!((memory.used, memory.total), (4_096_000_000, 16_384_000_000));
    assert_eq!(look.gpus, Some(GpuLook::NONE));
}

#[test]
fn a_container_shows_its_own_share_and_never_the_host() {
    let share = "up 1000.00\nbox 5000000 200000 100000 64 3000 8000 1000\n";
    let look = read(&UBUNTU.replace("up 5400.25\n", share)).expect("read");
    // Two cores for 1000 seconds, of which it worked 5.
    let cpu = Cpu {
        busy: 5_000_000,
        all: 2_000_000_000,
    };
    assert_eq!((look.cpu, look.cores), (Some(cpu), Some(2)));
    let memory = Filled {
        used: 2000,
        total: 8000,
    };
    assert_eq!(look.memory, Some(memory));
    let look = read(&UBUNTU.replace("cpu 1", "box unread\ncpu 1")).expect("read");
    assert_eq!((look.cpu, look.cores, look.memory), (None, None, None));
}

#[test]
fn no_gpu_and_a_gpu_that_says_nothing_are_two_answers() {
    let with = |gpu: &str| read(&UBUNTU.replace("gpu none", gpu)).map(|look| look.gpus);
    let two = with("gpu 0, 50, 1000, 8000\ngpu 1, 70, 3000, 8000\ngpu asked");
    let two = two.expect("read").expect("known");
    assert_eq!((two.count, two.busy), (2, 600));
    assert_eq!(two.memory.used, 4000 * 1024 * 1024);
    for unread in [
        "gpu unread",
        "gpu asked",
        "gpu 0, [N/A], 1000, 8000\ngpu asked",
        "gpu NVIDIA-SMI has failed\ngpu asked",
    ] {
        assert_eq!(with(unread), Ok(None), "{unread}");
    }
}

#[test]
fn what_no_script_of_ours_prints_is_refused() {
    let many = "gpu 0, 1, 1, 1\n".repeat(65) + "gpu asked";
    for wrong in [
        String::new(),
        UBUNTU.replace("look 1", "look 2"),
        UBUNTU.replace("end\n", ""),
        UBUNTU.replace("cores 4", "cores four"),
        UBUNTU.replace("net 5000", "net 99999999999999999999999"),
        UBUNTU.replace("gpu none", &many),
        UBUNTU.replace("gpu none", "gpu 0, 101, 1, 1\ngpu asked"),
        UBUNTU.replace("cores 4", &format!("cores {}", " ".repeat(5000))),
        UBUNTU.replace("cores 4", "hello there"),
        format!("{UBUNTU}more\n"),
    ] {
        read(&wrong).expect_err(&wrong);
    }
}
